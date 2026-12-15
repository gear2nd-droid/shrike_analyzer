// 高速DIモード（MODE0 スイッチ ON）: DI 8ch のみ、1 tick = 20ns（50MHz）。
//
// 1ch に PIO のステートマシンを1つずつ使う（PIO0 SM0-3 = DI0-3 = GPIO22-25、PIO1 SM0-3 = DI4-7 =
// GPIO26-29）。各 SM は自分のピンの変化の時刻（ダウンカウンタ X）だけを積み、DMA ch0-7 が
// チャンネルごとのリングへ書く。CPU は8本の列を時刻順にまとめ、全機能版と同じ DiBlock で送る。
// DO / AD / DA / 波形 / トリガは無い（PIO を全部使うため）。時刻の補正は
// replyzer_protocol::tick::fast_edge_tick32（PIO のサイクルモデルで確認済み）。
use core::ptr::addr_of;

use rp2040_hal as hal;

use hal::{
    Timer,
    dma::ReadTarget,
    gpio::{FunctionPio0, FunctionPio1},
    pac::{self, PIO0, PIO1},
    pio::{Buffers, PIOBuilder, PIOExt, ShiftDirection},
};
use pio::{Instruction, InstructionOperands, JmpCondition, SetDestination, SideSet};
use pio_proc::pio_file;

use replyzer_protocol::msg::{
    DI_BLOCK_HEADER, DevMsg, DeviceInfo, HostMsg, Status, di_record, mode, nack, overflow, ty,
};
use replyzer_protocol::tick::{fast_edge_tick32, restore32};
use replyzer_protocol::{MAX_PAYLOAD, PROTOCOL_VERSION};

use crate::core0::{Core0Pins, FIRMWARE_VERSION, Out, dma_trans_count, start_ring_dma};
use crate::sigrok_mode::{Capture as SrCapture, SigrokSession};

pub const FAST_TICK_HZ: u32 = 50_000_000;
const CH: usize = 8;
/// チャンネルごとのリング: 1024 ワード（4KiB）。
const RING_LEN: usize = 1024;
const RING_BITS: u8 = 12;
#[repr(C, align(4096))]
struct Ring([u32; RING_LEN]);
static mut RINGS: [Ring; CH] = [const { Ring([0; RING_LEN]) }; CH];

/// 1回の poll でまとめる変化の上限（USB 側の処理を止めないため）。
const RECORDS_PER_POLL: usize = 2048;
const DI_FLUSH_US: u64 = 5_000;
const HEARTBEAT_US: u64 = 10_000;

pub struct FastFunction {
    timer: Timer,
    /// PIO 上のプログラムの先頭と入口（PIO0 / PIO1 で同じ位置）
    entry_rise: [u8; 2],
    entry_fall: [u8; 2],
    rx_addr: [u32; CH],
    dreq: [u8; CH],

    running: bool,
    t_start_us: u64,
    status: Status,
    initial: u8,
    levels: u8,
    /// チャンネルごとに読んだ変化の数（= DMA の書き込み位置と比べる。変化番号でもある）
    read: [u32; CH],
    /// 先頭の変化の 64bit tick（読み直しを避けるキャッシュ）
    head: [Option<u64>; CH],

    di_buf: [u8; MAX_PAYLOAD],
    di_len: usize,
    di_base: u64,
    di_block_us: u64,
    last_hb_us: u64,
    sigrok: Option<SigrokSession>,
}

/// SM 番号 → (PIO, SM)
fn pio_of(ch: usize) -> (&'static pac::pio0::RegisterBlock, usize) {
    let p = if ch < 4 { unsafe { &*pac::PIO0::ptr() } } else { unsafe { &*pac::PIO1::ptr() } };
    (p, ch % 4)
}

fn exec(ch: usize, operands: InstructionOperands) {
    let (p, sm) = pio_of(ch);
    let code = Instruction { operands, delay: 0, side_set: None }.encode(SideSet::default());
    p.sm(sm).sm_instr().write(|w| unsafe { w.bits(code as u32) });
}

impl FastFunction {
    pub fn begin(resets: &mut pac::RESETS, pio0_mod: PIO0, pio1_mod: PIO1, pins: Core0Pins, timer: Timer) -> Self {
        // DI ピンを PIO の入力に（内蔵プルダウンはそのまま）
        let _ = (
            pins.input0.into_function::<FunctionPio0>(),
            pins.input1.into_function::<FunctionPio0>(),
            pins.input2.into_function::<FunctionPio0>(),
            pins.input3.into_function::<FunctionPio0>(),
            pins.input4.into_function::<FunctionPio1>(),
            pins.input5.into_function::<FunctionPio1>(),
            pins.input6.into_function::<FunctionPio1>(),
            pins.input7.into_function::<FunctionPio1>(),
        );

        let _ = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pio_fast_edge.pio"));
        let prog = pio_file!("src/pio_fast_edge.pio");
        let (mut pio0, s00, s01, s02, s03) = pio0_mod.split(resets);
        let (mut pio1, s10, s11, s12, s13) = pio1_mod.split(resets);
        let i0 = pio0.install(&prog.program).unwrap();
        let i1 = pio1.install(&prog.program).unwrap();
        let off = [i0.offset(), i1.offset()];
        let rise = prog.public_defines.wait_rise as u8;
        let fall = prog.public_defines.wait_fall as u8;

        // 設定（JMP PIN、autopush 32bit、RX FIFO 8段、分周1）は hal で行い、以後の操作は PAC で行う。
        macro_rules! sm {
            ($inst:expr, $sm:expr, $pin:expr) => {{
                let (sm, rx, tx) = PIOBuilder::from_installed_program(unsafe { $inst.share() })
                    .jmp_pin($pin)
                    .in_shift_direction(ShiftDirection::Left)
                    .autopush(true)
                    .push_threshold(32)
                    .buffers(Buffers::OnlyRx)
                    .clock_divisor_fixed_point(1, 0)
                    .build($sm);
                let (addr, _) = rx.rx_address_count();
                let dreq = rx_dreq(&rx);
                core::mem::forget((sm, rx, tx));
                (addr, dreq)
            }};
        }
        let c = [
            sm!(i0, s00, 22),
            sm!(i0, s01, 23),
            sm!(i0, s02, 24),
            sm!(i0, s03, 25),
            sm!(i1, s10, 26),
            sm!(i1, s11, 27),
            sm!(i1, s12, 28),
            sm!(i1, s13, 29),
        ];
        core::mem::forget((pio0, pio1, i0, i1));

        Self {
            timer,
            entry_rise: [off[0] + rise, off[1] + rise],
            entry_fall: [off[0] + fall, off[1] + fall],
            rx_addr: c.map(|x| x.0),
            dreq: c.map(|x| x.1),
            running: false,
            t_start_us: 0,
            status: Status::default(),
            initial: 0,
            levels: 0,
            read: [0; CH],
            head: [None; CH],
            di_buf: [0; MAX_PAYLOAD],
            di_len: 0,
            di_base: 0,
            di_block_us: 0,
            last_hb_us: 0,
            sigrok: None,
        }
    }

    fn now_us(&self) -> u64 {
        self.timer.get_counter().ticks()
    }

    /// 8つの SM を止め、X=0・ピンの今の値に合わせた入口から同時に再スタートする。
    fn restart(&mut self) {
        let pio0 = unsafe { &*pac::PIO0::ptr() };
        let pio1 = unsafe { &*pac::PIO1::ptr() };
        for p in [pio0, pio1] {
            p.ctrl().modify(|r, w| unsafe { w.bits(r.bits() & !0xF) });
            for sm in 0..4 {
                // FJOIN を2回反転すると FIFO が空になる（設定は元に戻る）
                let sc = p.sm(sm).sm_shiftctrl();
                sc.modify(|r, w| unsafe { w.bits(r.bits() ^ (1 << 31)) });
                sc.modify(|r, w| unsafe { w.bits(r.bits() ^ (1 << 31)) });
            }
            p.ctrl().modify(|r, w| unsafe { w.bits(r.bits() | (0xF << 4)) });
        }
        let sio = unsafe { &*pac::SIO::ptr() };
        let levels = (sio.gpio_in().read().bits() >> 22) as u8;
        for ch in 0..CH {
            exec(ch, InstructionOperands::SET { destination: SetDestination::X, data: 0 });
            let blk = ch / 4;
            // 読んだ値と開始時の値が違っても、SM は最初の周回でその変化を記録するので食い違わない
            let entry = if levels >> ch & 1 != 0 { self.entry_fall[blk] } else { self.entry_rise[blk] };
            exec(ch, InstructionOperands::JMP { condition: JmpCondition::Always, address: entry });
            let ring = unsafe { addr_of!(RINGS[ch]) } as u32;
            start_ring_dma(ch, self.rx_addr[ch], ring, RING_BITS, true, self.dreq[ch]);
        }
        self.initial = levels;
        self.levels = levels;
        self.read = [0; CH];
        self.head = [None; CH];
        self.t_start_us = self.now_us();
        // 2つの PIO を連続書き込みで起動（PIO1 は数サイクル遅れて始まる。1 tick 未満）
        cortex_m::interrupt::free(|_| {
            pio0.ctrl().modify(|r, w| unsafe { w.bits(r.bits() | 0xF | (0xF << 8)) });
            pio1.ctrl().modify(|r, w| unsafe { w.bits(r.bits() | 0xF | (0xF << 8)) });
        });
    }

    // ---- PC commands ------------------------------------------------------------------

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn handle(&mut self, cmd: HostMsg, out: Out) {
        match cmd {
            HostMsg::Hello => {
                let m = DevMsg::HelloAck(DeviceInfo {
                    protocol: PROTOCOL_VERSION,
                    firmware: FIRMWARE_VERSION,
                    fpga: 0,
                    base_tick_hz: FAST_TICK_HZ,
                    mode: mode::FAST_DI,
                    board_id: crate::board_id(),
                    cal: crate::calib::load(),
                    crash: crate::crash::last(),
                });
                self.send_msg(&m, out);
            }
            HostMsg::GetStatus => {
                let mut s = self.status;
                s.running = self.running;
                let sio = unsafe { &*pac::SIO::ptr() };
                s.di = (sio.gpio_in().read().bits() >> 22) as u8;
                self.send_msg(&DevMsg::Status(s), out);
            }
            // tick は 50MHz 固定、AD は無い（設定は使わない）
            HostMsg::Start(_) => self.start(out),
            HostMsg::Stop => {
                if self.running {
                    self.flush_di(out);
                    let tick = self.elapsed_ticks();
                    self.send_msg(&DevMsg::CaptureStopped { tick }, out);
                    self.running = false;
                }
            }
            other => {
                let cmd = match other {
                    HostMsg::SetDo { .. } => ty::SET_DO,
                    HostMsg::SetDa { .. } => ty::SET_DA,
                    HostMsg::SetRule { .. } => ty::SET_RULE,
                    HostMsg::Arm { .. } => ty::ARM,
                    HostMsg::SetWaveTable { .. } => ty::SET_WAVE_TABLE,
                    HostMsg::SetWave { .. } => ty::SET_WAVE,
                    HostMsg::DoConfig { .. } => ty::DO_CONFIG,
                    HostMsg::SetSeq { .. } => ty::SET_SEQ,
                    HostMsg::SeqData { .. } => ty::SEQ_DATA,
                    HostMsg::PlaySeq { .. } => ty::PLAY_SEQ,
                    _ => ty::WAVE,
                };
                self.send_msg(&DevMsg::Nack { cmd, code: nack::UNSUPPORTED }, out);
            }
        }
    }

    fn elapsed_ticks(&self) -> u64 {
        self.now_us().saturating_sub(self.t_start_us) * (FAST_TICK_HZ / 1_000_000) as u64
    }

    fn start(&mut self, out: Out) {
        self.restart();
        self.running = true;
        self.status = Status::default();
        self.di_len = 0;
        self.last_hb_us = self.now_us();
        let m = DevMsg::CaptureStarted { tick_hz: FAST_TICK_HZ, analog_period_ticks: 0 };
        self.send_msg(&m, out);
        let lv = self.initial;
        let now = self.now_us();
        self.push_di(0, lv, now, out);
    }

    // ---- capture -----------------------------------------------------------------------

    pub fn poll(&mut self, out: Out) {
        if !self.running {
            return;
        }
        let now_us = self.now_us();
        let elapsed = now_us.saturating_sub(self.t_start_us);
        let per_us = (FAST_TICK_HZ / 1_000_000) as u64;
        // この時刻までの変化は DMA リングに入っている（2µs の余裕）
        let complete = elapsed.saturating_sub(2) * per_us;
        // 32bit 復元の基準は少し未来側（1ms）
        let restore_ref = elapsed * per_us + FAST_TICK_HZ as u64 / 1000;

        let mut written = [0u32; CH];
        for ch in 0..CH {
            written[ch] = u32::MAX.wrapping_sub(dma_trans_count(ch));
            let avail = written[ch].wrapping_sub(self.read[ch]);
            if avail as usize > RING_LEN * 3 / 4 {
                // 読み遅れ: 古い分を捨てる。何番目の変化かは分かっているので、
                // そのチャンネルの値（初期値と変化回数の偶奇）と時刻の補正は崩れない。
                let keep = (RING_LEN / 2) as u32;
                let from = written[ch].wrapping_sub(keep);
                self.status.dropped_di = self.status.dropped_di.saturating_add(from.wrapping_sub(self.read[ch]));
                self.status.overflow |= overflow::DI;
                self.read[ch] = from;
                self.head[ch] = None;
                let bit = 1u8 << ch;
                let lv = (self.initial & bit) ^ if from & 1 != 0 { bit } else { 0 };
                self.levels = (self.levels & !bit) | lv;
            }
        }

        let mut caught_up = false;
        for _ in 0..RECORDS_PER_POLL {
            // 先頭の変化が最も早いチャンネル
            let mut min: Option<u64> = None;
            for ch in 0..CH {
                if self.read[ch] == written[ch] {
                    continue;
                }
                let t = match self.head[ch] {
                    Some(t) => t,
                    None => {
                        let idx = self.read[ch] as usize & (RING_LEN - 1);
                        let raw = unsafe { core::ptr::read_volatile(addr_of!(RINGS[ch].0[idx])) };
                        let t = restore32(fast_edge_tick32(raw, self.read[ch]), restore_ref);
                        self.head[ch] = Some(t);
                        t
                    }
                };
                min = Some(min.map_or(t, |m| m.min(t)));
            }
            let Some(t) = min.filter(|&t| t <= complete) else {
                caught_up = true;
                break;
            };
            // 同じ tick の変化はまとめて1レコードに
            for ch in 0..CH {
                if self.head[ch] == Some(t) {
                    self.levels ^= 1 << ch;
                    self.read[ch] = self.read[ch].wrapping_add(1);
                    self.head[ch] = None;
                }
            }
            let lv = self.levels;
            self.push_di(t, lv, now_us, out);
        }

        if self.sigrok.is_some() {
            if caught_up {
                if let Some(mut s) = self.sigrok.take() {
                    s.progress(complete, self);
                    self.sigrok = Some(s);
                }
            }
            return;
        }
        if self.di_len > 0 && now_us - self.di_block_us > DI_FLUSH_US {
            self.flush_di(out);
        }
        if caught_up && now_us - self.last_hb_us >= HEARTBEAT_US {
            self.flush_di(out);
            let di = self.levels;
            self.send_msg(&DevMsg::Heartbeat { tick: complete, di }, out);
            self.last_hb_us = now_us;
        }
    }

    fn push_di(&mut self, tick: u64, levels: u8, now_us: u64, out: Out) {
        if let Some(s) = self.sigrok.as_mut() {
            s.di(tick, levels);
            return;
        }
        if self.di_len > 0 {
            let delta = tick.wrapping_sub(self.di_base);
            if tick < self.di_base || delta > 0x00FF_FFFF || self.di_len + 4 > MAX_PAYLOAD {
                self.flush_di(out);
            }
        }
        if self.di_len == 0 {
            self.di_base = tick;
            self.di_block_us = now_us;
            self.di_buf[0] = ty::DI_BLOCK;
            self.di_buf[1..9].copy_from_slice(&tick.to_le_bytes());
            self.di_len = DI_BLOCK_HEADER;
        }
        let rec = di_record((tick - self.di_base) as u32, levels);
        self.di_buf[self.di_len..self.di_len + 4].copy_from_slice(&rec);
        self.di_len += 4;
    }

    fn flush_di(&mut self, out: Out) {
        if self.di_len <= DI_BLOCK_HEADER {
            self.di_len = 0;
            return;
        }
        let records = ((self.di_len - DI_BLOCK_HEADER) / 4) as u32;
        if !out(&self.di_buf[..self.di_len]) {
            self.status.dropped_di = self.status.dropped_di.saturating_add(records);
            self.status.overflow |= overflow::USB;
        }
        self.di_len = 0;
    }

    fn send_msg(&mut self, m: &DevMsg, out: Out) -> bool {
        // HelloAck with the calibration and a crash message is the largest (about 230 bytes)
        let mut payload = [0u8; 256];
        match m.encode(&mut payload) {
            Ok(n) => out(&payload[..n]),
            Err(_) => false,
        }
    }

    // ---- sigrok 互換モード ----------------------------------------------------------

    pub fn enable_sigrok(&mut self) {
        self.sigrok = Some(SigrokSession::new(0));
    }

    pub fn sigrok_rx(&mut self, bytes: &[u8]) {
        if let Some(mut s) = self.sigrok.take() {
            s.rx(bytes, self);
            self.sigrok = Some(s);
        }
    }
}

impl SrCapture for FastFunction {
    fn sr_start(&mut self, _rate: u64, _analog: bool) -> u32 {
        self.start(&mut |_| true);
        FAST_TICK_HZ
    }

    fn sr_stop(&mut self) {
        self.running = false;
    }

    fn sr_max_rate(&self) -> u64 {
        FAST_TICK_HZ as u64
    }
}

/// hal の Rx 型から DMA の DREQ 番号を取る（型ごとに違うのでジェネリックに）。
fn rx_dreq<R: ReadTarget>(_: &R) -> u8 {
    R::rx_treq().unwrap_or(0)
}
