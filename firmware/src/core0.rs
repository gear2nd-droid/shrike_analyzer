// 計測エンジン（core0）。
//
// - DI 8ch: PIO0 SM0 が変化点を [tick24 | GPIO8] で記録し、DMA ch0 がリングバッファへ書く。
//   CPU は DMA の転送数から未読分を読み、RP2040 TIMER を基準に 64bit tick へ復元する。
// - DO 8ch（GPIO14〜21）: PIO1 SM0 が [~tick32][levels] のイベントを予定tickで出力する。カウンタは止まらない。
//   出力（DO / DA / 電文 / DAC の先書き）は outputs.rs（RTIC の共有資源、タイマ割り込みで処理）。
//   ここ（優先度 1 のタスク）はロックして予約を入れるだけ。
// - AD/DA: PIO1 SM1 が 20µs ごとに FPGA と 64bit SPIフレームをやり取りする
//   （DMA ch1: MISO → AN_RING、DMA ch2: DAC_RING → MOSI）。AD のサンプル時刻は
//   フレーム番号から tick で確定する。AD の処理（足し込み・AD のトリガ・ブロック）は core1
//   （analog_in.rs）。ハードSPI0は起動時のバージョン確認だけに使う。
//
// sysclk 100MHz、PIO 1tick = 10命令、tick_hz = 10MHz / tick_div。
use crate::shrike::ShrikePinsSpi;
use crate::sigrok_mode::{Capture as SrCapture, SigrokSession};
use crate::spi_protocol;

use core::ptr::{addr_of, addr_of_mut};

use defmt::{info, warn};
use rp2040_hal as hal;

use hal::{
    Clock, Timer,
    clocks::ClocksManager,
    dma::{CH0, CH1, CH2, Channel, ReadTarget, WriteTarget},
    fugit::RateExtU32,
    gpio::bank0::{
        Gpio0, Gpio1, Gpio2, Gpio3, Gpio12, Gpio13, Gpio14, Gpio15, Gpio16, Gpio17, Gpio18,
        Gpio19, Gpio20, Gpio21, Gpio22, Gpio23, Gpio24, Gpio25, Gpio26, Gpio27, Gpio28, Gpio29,
    },
    gpio::{FunctionNull, FunctionPio0, FunctionPio1, FunctionSioOutput, FunctionSpi, Pin, PullDown},
    pac::{self, PIO0, PIO1, SPI0},
    pio::{
        Buffers, MovStatusConfig, PIO, PIOBuilder, PIOExt, PinDir, PinState, Rx, SM0, SM1,
        ShiftDirection, StateMachine, Stopped, Tx,
    },
    spi::{Enabled, Spi},
};

use pio::{
    Instruction, InstructionOperands, JmpCondition, MovDestination, MovOperation, MovSource,
    SetDestination,
};
use pio_proc::pio_file;

use replyzer_protocol::analog::{self, ANALOG_DECIM, FPGA_FRAME_VERSION};
use replyzer_protocol::msg::{
    CaptureConfig, DI_BLOCK_HEADER, DevMsg, DeviceInfo, HostMsg, Status, di_record, nack, overflow, ty,
};
use replyzer_protocol::tick::restore24;
use replyzer_protocol::trigger::{Action, Engine, MAX_RULES};
use replyzer_protocol::{BASE_TICK_HZ, MAX_PAYLOAD, PROTOCOL_VERSION};

use rtic::Mutex;

use crate::analog_in::{self as ain, AN_RING, AN_RING_BITS, AN_RING_LEN, SR_AD};
use crate::outputs::Outputs;
use crate::timebase::{TimeBase, timer_now_us};

const SETTLE_MS: u32 = 500;
pub(crate) const FIRMWARE_VERSION: u16 = 0x0003;

// DIリングバッファ: 4096ワード(16KiB)。DMAの書き込みリングは2^nバイト境界に揃える必要がある。
const DI_RING_LEN: usize = 4096;
const DI_RING_BITS: u8 = 14;
#[repr(C, align(16384))]
struct DiRing([u32; DI_RING_LEN]);
static mut DI_RING: DiRing = DiRing([0; DI_RING_LEN]);

/// 1回のpollで処理するDIレコードの上限（コマンドとハートビートの間隔を短く保つ。AD は core1、
/// 出力は割り込みのタスク）。DI のリングは 4096 件ある。
const DI_PER_POLL: u32 = 32;
/// DIブロックを溜める最大時間。
const DI_FLUSH_US: u64 = 5_000;
const HEARTBEAT_US: u64 = 10_000;
// トリガのエンジン。Core0Function の中に値で持つと、起動時にスタック上で作られてコピーされ、
// スタックがあふれた。const で初期化できるので static に置き、Core0Function は参照で持つ。
static mut TRIG_ENGINE: Engine = Engine::new();

type FpgaSpi = Spi<
    Enabled,
    SPI0,
    (
        Pin<Gpio3, FunctionSpi, PullDown>,
        Pin<Gpio0, FunctionSpi, PullDown>,
        Pin<Gpio2, FunctionSpi, PullDown>,
    ),
    8,
>;

type InputPins = (
    Pin<Gpio22, FunctionPio0, PullDown>,
    Pin<Gpio23, FunctionPio0, PullDown>,
    Pin<Gpio24, FunctionPio0, PullDown>,
    Pin<Gpio25, FunctionPio0, PullDown>,
    Pin<Gpio26, FunctionPio0, PullDown>,
    Pin<Gpio27, FunctionPio0, PullDown>,
    Pin<Gpio28, FunctionPio0, PullDown>,
    Pin<Gpio29, FunctionPio0, PullDown>,
);

type OutputPins = (
    Pin<Gpio14, FunctionPio1, PullDown>,
    Pin<Gpio15, FunctionPio1, PullDown>,
    Pin<Gpio16, FunctionPio1, PullDown>,
    Pin<Gpio17, FunctionPio1, PullDown>,
    Pin<Gpio18, FunctionPio1, PullDown>,
    Pin<Gpio19, FunctionPio1, PullDown>,
    Pin<Gpio20, FunctionPio1, PullDown>,
    Pin<Gpio21, FunctionPio1, PullDown>,
);

type FramePins = (
    Pin<Gpio0, FunctionPio1, PullDown>, // MISO
    Pin<Gpio1, FunctionPio1, PullDown>, // CS
    Pin<Gpio2, FunctionPio1, PullDown>, // SCK
    Pin<Gpio3, FunctionPio1, PullDown>, // MOSI
);

// 入力(18命令)はPIO0、出力(17命令)とSPIフレーム(11命令)はPIO1に置く。
// SMの有効/無効はPACで直接操作する（2つのPIOをほぼ同時に起動するため）。
type InputSm = StateMachine<(PIO0, SM0), Stopped>;
type OutputSm = StateMachine<(PIO1, SM0), Stopped>;
type FrameSm = StateMachine<(PIO1, SM1), Stopped>;

pub struct Core0Pins {
    pub input0: Pin<Gpio22, FunctionNull, PullDown>,
    pub input1: Pin<Gpio23, FunctionNull, PullDown>,
    pub input2: Pin<Gpio24, FunctionNull, PullDown>,
    pub input3: Pin<Gpio25, FunctionNull, PullDown>,
    pub input4: Pin<Gpio26, FunctionNull, PullDown>,
    pub input5: Pin<Gpio27, FunctionNull, PullDown>,
    pub input6: Pin<Gpio28, FunctionNull, PullDown>,
    pub input7: Pin<Gpio29, FunctionNull, PullDown>,
    /// GPIO14/15 は Shrike 上で FPGA の F18/F17 にもつながっている（FPGA 側は未使用の入力のまま）
    pub output0: Pin<Gpio14, FunctionNull, PullDown>,
    pub output1: Pin<Gpio15, FunctionNull, PullDown>,
    pub output2: Pin<Gpio16, FunctionNull, PullDown>,
    pub output3: Pin<Gpio17, FunctionNull, PullDown>,
    pub output4: Pin<Gpio18, FunctionNull, PullDown>,
    pub output5: Pin<Gpio19, FunctionNull, PullDown>,
    pub output6: Pin<Gpio20, FunctionNull, PullDown>,
    pub output7: Pin<Gpio21, FunctionNull, PullDown>,
}

#[macro_export]
macro_rules! core0_pins {
    ($pins:expr) => {
        $crate::core0::Core0Pins {
            input0: $pins.gpio22,
            input1: $pins.gpio23,
            input2: $pins.gpio24,
            input3: $pins.gpio25,
            input4: $pins.gpio26,
            input5: $pins.gpio27,
            input6: $pins.gpio28,
            input7: $pins.gpio29,
            output0: $pins.gpio14,
            output1: $pins.gpio15,
            output2: $pins.gpio16,
            output3: $pins.gpio17,
            output4: $pins.gpio18,
            output5: $pins.gpio19,
            output6: $pins.gpio20,
            output7: $pins.gpio21,
        }
    };
}

/// PCへ送るペイロードの出口（core1行きのキュー。CRC/COBSはcore1が付ける）。入らなければfalse。
pub type Out<'a> = &'a mut dyn FnMut(&[u8]) -> bool;

/// The outputs as the measurement task sees them: an RTIC lock (`app::Shared::outputs`).
pub trait Outs: Mutex<T = &'static mut Outputs> {}
impl<L: Mutex<T = &'static mut Outputs>> Outs for L {}

/// FPGAとのアナログSPIフレーム（PIO1 SM1 + DMA）。
struct FrameLink {
    _pins: FramePins,
    sm: FrameSm,
    _rx: Rx<(PIO1, SM1)>,
    _tx: Tx<(PIO1, SM1)>,
    offset: u8,
    rx_addr: u32,
    rx_dreq: u8,
    tx_addr: u32,
    tx_dreq: u8,
}

pub struct Core0Function {
    _en: Pin<Gpio13, FunctionSioOutput, PullDown>,
    _pwr: Pin<Gpio12, FunctionSioOutput, PullDown>,
    an_link: FrameLink,
    _input_pins: InputPins,
    _output_pins: OutputPins,
    _pio: PIO<PIO0>,
    _pio1: PIO<PIO1>,
    sm_in: InputSm,
    sm_out: OutputSm,
    _di_rx: Rx<(PIO0, SM0)>,
    _dma: (Channel<CH0>, Channel<CH1>, Channel<CH2>),
    di_rx_addr: u32,
    di_dreq: u8,
    input_offset: u8,
    output_offset: u8,
    _timer: Timer,
    fpga_version: u16,

    // 計測状態
    cfg: CaptureConfig,
    tick_hz: u32,
    /// µs ⇔ tick of the running capture
    tb: TimeBase,
    /// Buffer for `send_msg` (kept: zeroing 256 bytes per message was a call into flash).
    msg_buf: [u8; 256],
    running: bool,
    status: Status,
    di_read_total: u32,
    last_di: u8,
    di_buf: [u8; MAX_PAYLOAD],
    di_len: usize,
    di_base: u64,
    di_block_us: u64,
    last_hb_us: u64,

    // トリガ（大きいので static に置いて参照で持つ: 起動時にスタックを使わない）
    engine: &'static mut Engine,

    /// sigrok 互換モード（MODE1 ON）のときだけ Some。DI/AD はここへ流し、独自プロトコルは送らない。
    sigrok: Option<SigrokSession>,
}

impl Core0Function {
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        resets: &mut pac::RESETS,
        clocks: &ClocksManager,
        spi0_mod: SPI0,
        pio0_mod: PIO0,
        pio1_mod: PIO1,
        dma: (Channel<CH0>, Channel<CH1>, Channel<CH2>),
        core0_pins: Core0Pins,
        shrike_pins: ShrikePinsSpi,
        spi_speed: u32,
        timer: Timer,
        outputs: &mut Outputs,
    ) -> Self {
        // HIGHで渡ってくるFPGA制御ピンは機能を付け替えない。
        let mut ss = shrike_pins.ss;
        let en = shrike_pins.en;
        let pwr = shrike_pins.pwr;

        let sck = shrike_pins.sck.into_function::<FunctionSpi>();
        let mosi = shrike_pins.mosi.into_function::<FunctionSpi>();
        let miso = shrike_pins.miso.into_function::<FunctionSpi>();
        let mut spi: FpgaSpi = Spi::new(spi0_mod, (mosi, miso, sck)).init(
            resets,
            clocks.peripheral_clock.freq(),
            spi_speed.min(1_000_000).Hz(),
            &embedded_hal::spi::MODE_0,
        );

        // FPGAコンフィグ直後は待ってから通信する（すぐ触るとFPGAが起動状態を維持できない）。
        info!("[Core0Function] settling before switching pins to PIO");
        cortex_m::asm::delay(clocks.system_clock.freq().to_Hz() / 1000 * SETTLE_MS);

        let fpga_version =
            spi_protocol::transact(&mut spi, &mut ss, spi_protocol::READ_VERSION, 0).unwrap_or(0);
        info!("FPGA VERSION={=u16:#06x}", fpga_version);
        if fpga_version != FPGA_FRAME_VERSION {
            warn!("FPGA version mismatch: expected {=u16:#06x}", FPGA_FRAME_VERSION);
        }

        let input_pins: InputPins = (
            core0_pins.input0.into_function::<FunctionPio0>(),
            core0_pins.input1.into_function::<FunctionPio0>(),
            core0_pins.input2.into_function::<FunctionPio0>(),
            core0_pins.input3.into_function::<FunctionPio0>(),
            core0_pins.input4.into_function::<FunctionPio0>(),
            core0_pins.input5.into_function::<FunctionPio0>(),
            core0_pins.input6.into_function::<FunctionPio0>(),
            core0_pins.input7.into_function::<FunctionPio0>(),
        );
        let output_pins: OutputPins = (
            core0_pins.output0.into_function::<FunctionPio1>(),
            core0_pins.output1.into_function::<FunctionPio1>(),
            core0_pins.output2.into_function::<FunctionPio1>(),
            core0_pins.output3.into_function::<FunctionPio1>(),
            core0_pins.output4.into_function::<FunctionPio1>(),
            core0_pins.output5.into_function::<FunctionPio1>(),
            core0_pins.output6.into_function::<FunctionPio1>(),
            core0_pins.output7.into_function::<FunctionPio1>(),
        );

        // pio-proc 0.2でも.pioの変更を再ビルド対象にする。
        let _ = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pio_input.pio"));
        let _ = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pio_output.pio"));
        let _ = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pio_spi_frame.pio"));
        let program_input = pio_file!("src/pio_input.pio");
        let program_output = pio_file!("src/pio_output.pio");
        let program_frame = pio_file!("src/pio_spi_frame.pio");

        let (mut pio, sm0, _sm1, _sm2, _sm3) = pio0_mod.split(resets);
        let (mut pio1, p1sm0, p1sm1, _p1sm2, _p1sm3) = pio1_mod.split(resets);
        let installed_input = pio.install(&program_input.program).unwrap();
        let installed_output = pio1.install(&program_output.program).unwrap();
        let input_offset = installed_input.offset();
        let output_offset = installed_output.offset();

        let cfg = CaptureConfig::default();
        let (mut sm_in, sm0_rx, _sm0_tx) = PIOBuilder::from_installed_program(installed_input)
            .in_pin_base(22)
            .in_shift_direction(ShiftDirection::Left)
            .out_shift_direction(ShiftDirection::Right)
            .autopush(true)
            .push_threshold(8)
            .autopull(false)
            .buffers(Buffers::OnlyRx)
            .clock_divisor_fixed_point(cfg.tick_div, 0)
            .build(sm0);

        let (mut sm_out, _sm1_rx, mut sm1_tx) = PIOBuilder::from_installed_program(installed_output)
            .out_pins(14, 8)
            .out_shift_direction(ShiftDirection::Right)
            .autopull(false)
            .autopush(false)
            .set_mov_status_config(MovStatusConfig::Tx(2))
            .buffers(Buffers::OnlyTx)
            .clock_divisor_fixed_point(cfg.tick_div, 0)
            .build(p1sm0);

        sm_in.set_pindirs((22u8..=29).map(|pin| (pin, PinDir::Input)));
        sm_out.set_pins((14u8..=21).map(|pin| (pin, PinState::Low)));
        sm_out.set_pindirs((14u8..=21).map(|pin| (pin, PinDir::Output)));

        let (di_rx_addr, _) = sm0_rx.rx_address_count();
        let di_dreq = <Rx<(PIO0, SM0)> as ReadTarget>::rx_treq().unwrap_or(0);

        // ---- アナログSPIフレーム: SPIピンをPIO1へ移す ----
        let an_link = {
            let installed_frame = pio1.install(&program_frame.program).unwrap();
            let offset = installed_frame.offset();
            let (mut sm, rx, mut tx) = PIOBuilder::from_installed_program(installed_frame)
                .set_pins(1, 1)
                .side_set_pin_base(2)
                .out_pins(3, 1)
                .in_pin_base(0)
                .out_shift_direction(ShiftDirection::Left)
                .in_shift_direction(ShiftDirection::Left)
                .autopull(true)
                .pull_threshold(32)
                .autopush(true)
                .push_threshold(32)
                .buffers(Buffers::RxTx)
                .clock_divisor_fixed_point(2, 0)
                .build(p1sm1);
            // 機能を付け替える前にPIO側の出力値を決めておく（CSはHigh）
            sm.set_pins([(1, PinState::High), (2, PinState::Low), (3, PinState::Low)]);
            sm.set_pindirs([
                (0, PinDir::Input),
                (1, PinDir::Output),
                (2, PinDir::Output),
                (3, PinDir::Output),
            ]);
            let (_spi0, (mosi, miso, sck)) = spi.disable().free();
            let pins: FramePins = (
                miso.into_function::<FunctionPio1>(),
                ss.into_function::<FunctionPio1>(),
                sck.into_function::<FunctionPio1>(),
                mosi.into_function::<FunctionPio1>(),
            );
            let (rx_addr, _) = rx.rx_address_count();
            let (tx_addr, _) = tx.tx_address_count();
            FrameLink {
                _pins: pins,
                sm,
                _rx: rx,
                _tx: tx,
                offset,
                rx_addr,
                rx_dreq: <Rx<(PIO1, SM1)> as ReadTarget>::rx_treq().unwrap_or(0),
                tx_addr,
                tx_dreq: <Tx<(PIO1, SM1)> as WriteTarget>::tx_treq().unwrap_or(0),
            }
        };

        let mut this = Self {
            _en: en,
            _pwr: pwr,
            an_link,
            _input_pins: input_pins,
            _output_pins: output_pins,
            _pio: pio,
            _pio1: pio1,
            sm_in,
            sm_out,
            _di_rx: sm0_rx,
            _dma: dma,
            di_rx_addr,
            di_dreq,
            input_offset,
            output_offset,
            _timer: timer,
            fpga_version,
            cfg,
            tick_hz: cfg.tick_hz(),
            tb: TimeBase::new(),
            msg_buf: [0; 256],
            running: false,
            status: Status::default(),
            di_read_total: 0,
            last_di: 0,
            di_buf: [0; MAX_PAYLOAD],
            di_len: 0,
            di_base: 0,
            di_block_us: 0,
            last_hb_us: 0,
            // begin は1回だけ呼ばれるので、static への &mut はここで1つだけ作られる
            engine: unsafe { &mut *addr_of_mut!(TRIG_ENGINE) },
            sigrok: None,
        };
        outputs.init(sm1_tx.tx_address_count().0, <Tx<(PIO1, SM0)> as WriteTarget>::tx_treq().unwrap_or(0));
        // 計測していなくてもPIOは常時動かす（DOとDAを出せるように）。
        this.restart_pio(outputs);
        this
    }

    /// TIMER in µs (the HAL's reader is a call into flash).
    #[inline(always)]
    fn now_us(&self) -> u64 {
        timer_now_us()
    }

    #[inline(always)]
    fn us_to_tick_abs(&self, us: u64) -> u64 {
        self.tb.us_to_tick_abs(us)
    }

    #[inline(always)]
    fn now_tick(&self) -> u64 {
        self.tb.now_tick()
    }

    #[inline(always)]
    fn frame_ticks(&self) -> u64 {
        self.tb.ft as u64
    }

    // ---- PIO / DMA --------------------------------------------------------------

    /// 入力SM(PIO0 SM0)、出力SM(PIO1 SM0)、フレームSM(PIO1 SM1)を(再)スタートし、
    /// tick 0 を揃える。DMAリングも作り直す。
    fn restart_pio(&mut self, o: &mut Outputs) {
        let pio0 = unsafe { &*pac::PIO0::ptr() };
        let pio1 = unsafe { &*pac::PIO1::ptr() };
        // PIO1で使うSM: SM0(DO) + SM1(フレーム)
        let p1_mask: u32 = 0b11;
        o.stop_for_restart();
        // CTRL: SM_ENABLE[3:0] SM_RESTART[7:4] CLKDIV_RESTART[11:8]
        pio0.ctrl().modify(|r, w| unsafe { w.bits(r.bits() & !1) });
        pio1.ctrl().modify(|r, w| unsafe { w.bits(r.bits() & !p1_mask) });

        let div = self.cfg.tick_div;
        self.sm_in.clock_divisor_fixed_point(div, 0);
        self.sm_out.clock_divisor_fixed_point(div, 0);
        self.sm_in.clear_fifos();
        self.sm_out.clear_fifos();

        // SM内部状態(ISR/OSRのシフトカウンタ等)をリセット
        pio0.ctrl().modify(|r, w| unsafe { w.bits(r.bits() | (1 << 4)) });
        pio1.ctrl().modify(|r, w| unsafe { w.bits(r.bits() | (p1_mask << 4)) });

        let instr = |operands| Instruction { operands, delay: 0, side_set: None };
        // 入力: X=0（最初のjmp x--でtick0）、Y=~0（最初のサンプルを必ず記録）
        for operands in [
            InstructionOperands::SET { destination: SetDestination::X, data: 0 },
            InstructionOperands::MOV {
                destination: MovDestination::Y,
                op: MovOperation::Invert,
                source: MovSource::NULL,
            },
            InstructionOperands::JMP { condition: JmpCondition::Always, address: self.input_offset },
        ] {
            self.sm_in.exec_instruction(instr(operands));
        }
        // 出力: X=~0（tick0）、イベント待ちから開始
        for operands in [
            InstructionOperands::MOV {
                destination: MovDestination::X,
                op: MovOperation::Invert,
                source: MovSource::NULL,
            },
            InstructionOperands::JMP { condition: JmpCondition::Always, address: self.output_offset },
        ] {
            self.sm_out.exec_instruction(instr(operands));
        }

        start_ring_dma(0, self.di_rx_addr, addr_of!(DI_RING) as u32, DI_RING_BITS, true, self.di_dreq);
        self.di_read_total = 0;

        {
            let f = &mut self.an_link;
            f.sm.clear_fifos();
            // CS High、プログラム先頭から。side-set(SCK)は0。
            for operands in [
                InstructionOperands::SET { destination: SetDestination::PINS, data: 1 },
                InstructionOperands::JMP { condition: JmpCondition::Always, address: f.offset },
            ] {
                f.sm.exec_instruction(Instruction { operands, delay: 0, side_set: Some(0) });
            }
            // MOSI: DAC_RINGを読みリングで送り続ける（フレームjのワードはスロット j % 256）。
            // 先に先頭から書いておき、DMAがTX FIFOを満たす。
            o.restart_dac(analog::frame_ticks(self.cfg.tick_div), (f.tx_addr, f.tx_dreq));
            // MISO: AN_RINGへ書き込みリング
            start_ring_dma(1, f.rx_addr, addr_of!(AN_RING) as u32, AN_RING_BITS, true, f.rx_dreq);
            ain::with(|a| a.restarted());
        }

        self.tick_hz = self.cfg.tick_hz();
        // Start both PIOs and take the time base back to back from RAM (no flash access in between,
        // otherwise an XIP cache miss puts tens of us between the PIOs and the TIMER).
        let _ = (pio0, pio1);
        let started = cortex_m::interrupt::free(|_| ram_start_pios(1 | (1 << 8), p1_mask | (p1_mask << 8)));
        let now = self.now_us();
        let t_start = now - (now as u32).wrapping_sub(started) as u64;
        self.tb.set(self.cfg.tick_div as u32, analog::frame_ticks(self.cfg.tick_div), t_start);
        // tick 0 が変わるので、予約済みの出力は無効
        o.restarted(&self.tb);
    }

    // ---- PC commands --------------------------------------------------------------

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn handle(&mut self, cmd: HostMsg, out: Out, outs: &mut impl Outs) {
        match cmd {
            HostMsg::Hello => {
                let m = DevMsg::HelloAck(DeviceInfo {
                    protocol: PROTOCOL_VERSION,
                    firmware: FIRMWARE_VERSION,
                    fpga: self.fpga_version,
                    base_tick_hz: BASE_TICK_HZ,
                    mode: 0,
                    board_id: crate::board_id(),
                    cal: crate::calib::load(),
                    crash: crate::crash::last(),
                });
                self.send_msg(&m, out);
            }
            HostMsg::GetStatus => {
                let mut s = self.status;
                s.running = self.running;
                // a `once` AD rule disarms on core1 only
                let ((ad_armed, ad_rules), dropped, ov) = ain::with(|a| (a.armed(), a.dropped, a.overflow));
                s.armed = self.engine.armed() & (ad_armed | !ad_rules);
                s.late = outs.lock(|o| o.late);
                s.dropped_analog = dropped;
                s.overflow |= ov;
                // 診断用: DIピンの現在値と、最新のSPIフレーム（計測していなくてもDMAは回っている）
                let sio = unsafe { &*pac::SIO::ptr() };
                s.di = (sio.gpio_in().read().bits() >> 22) as u8;
                let written = u32::MAX.wrapping_sub(dma_trans_count(1)) & !1;
                s.an_frames = written / 2;
                if written >= 2 {
                    let i = written.wrapping_sub(2) as usize & (AN_RING_LEN - 1);
                    let ring = addr_of!(AN_RING) as *const u32;
                    s.miso = unsafe {
                        [core::ptr::read_volatile(ring.add(i)), core::ptr::read_volatile(ring.add(i + 1))]
                    };
                }
                self.send_msg(&DevMsg::Status(s), out);
            }
            // 設定は開始と一緒に来る（計測中なら新しい設定でやり直す）
            HostMsg::Start(c) => {
                self.cfg = c;
                self.start(out, outs);
            }
            HostMsg::Stop => {
                if self.running {
                    self.flush_di(out);
                    ain::with(|a| a.stop());
                    let tick = self.now_tick();
                    self.send_msg(&DevMsg::CaptureStopped { tick }, out);
                    self.running = false;
                    outs.lock(|o| o.set_events(false));
                }
            }
            HostMsg::SetDo { levels } => {
                if !outs.lock(|o| o.set_do(levels)) {
                    self.send_msg(&DevMsg::Nack { cmd: ty::SET_DO, code: nack::BUSY }, out);
                }
            }
            // 手動のDA/波形操作は、まだ書いていない最初のフレームから反映する（約4ms後）
            HostMsg::SetDa { ch, value } => outs.lock(|o| o.manual_da(Action::Da { ch, value })),
            HostMsg::Wave { ch, on } => outs.lock(|o| o.manual_da(Action::Wave { ch, on })),
            HostMsg::SetWaveTable { ch, chunk, data } => {
                outs.lock(|o| o.set_wave_table(ch as usize & 1, chunk as usize, &data))
            }
            HostMsg::SetWave { ch, cfg } => outs.lock(|o| o.set_wave(ch as usize & 1, cfg)),
            HostMsg::DoConfig { open_drain } => outs.lock(|o| o.do_config(open_drain)),
            HostMsg::SetSeq { slot, len } => {
                if !outs.lock(|o| o.set_seq(slot, len)) {
                    self.send_msg(&DevMsg::Nack { cmd: ty::SET_SEQ, code: nack::NO_ROOM }, out);
                }
            }
            HostMsg::SeqData { slot, index, n, ev } => {
                let n = (n as usize).min(ev.len());
                outs.lock(|o| o.seq_data(slot, index, &ev[..n]));
            }
            // main のループで処理する（ここには来ない）
            HostMsg::Reboot { .. } | HostMsg::SetCal(_) | HostMsg::DiPull { .. } | HostMsg::CrashTest { .. } => {}
            HostMsg::PlaySeq { slot } => outs.lock(|o| o.play_seq(slot)),
            HostMsg::SetRule { idx, rule } => {
                // the AD rules are checked on core1, with a copy
                if self.engine.set_rule(idx as usize, rule) {
                    ain::with(|a| a.set_rule(idx as usize, rule));
                } else {
                    self.send_msg(&DevMsg::Nack { cmd: ty::SET_RULE, code: nack::BAD_ARGUMENT }, out);
                }
            }
            HostMsg::Arm { mask } => {
                self.engine.arm(mask);
                ain::with(|a| a.arm(mask));
            }
        }
    }

    fn start(&mut self, out: Out, outs: &mut impl Outs) {
        outs.lock(|o| self.restart_pio(o));
        self.running = true;
        self.status = Status::default();
        self.engine.reset();
        self.di_len = 0;
        self.last_hb_us = self.now_us();
        // AD (core1): one sample per ANALOG_DECIM frames (10 kS/s), also for the AD rules when not
        // recorded
        let ft = self.frame_ticks() as u32;
        let period = if self.cfg.analog { ANALOG_DECIM * ft } else { 0 };
        let sigrok = self.sigrok.is_some();
        ain::with(|a| a.start(ft, period, sigrok));
        let m = DevMsg::CaptureStarted { tick_hz: self.tick_hz, analog_period_ticks: period };
        self.send_msg(&m, out);
        let (ch, waves) = outs.lock(|o| (o.da_hold(), [o.wave_on(0), o.wave_on(1)]));
        self.send_msg(&DevMsg::DaEvent { tick: 0, ch }, out);
        for ch in 0..2u8 {
            if waves[ch as usize] {
                self.send_msg(&DevMsg::WaveEvent { tick: 0, ch, on: true }, out);
            }
        }
        // the outputs report to the PC from now on (not in sigrok mode)
        let events = self.sigrok.is_none();
        outs.lock(|o| o.set_events(events));
    }

    /// トリガ発火: PCへ通知し、ルールの出力を予約する。
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn on_fire(&mut self, rule: usize, tick: u64, out: Out, outs: &mut impl Outs) {
        // TriggerFired written directly (same bytes as DevMsg::encode): the general encoder is a
        // large match and the fires come with the DI changes (a UART rule per received character)
        let mut m = [0u8; 10];
        m[0] = ty::TRIGGER_FIRED;
        m[1] = rule as u8;
        m[2..].copy_from_slice(&tick.to_le_bytes());
        out(&m);
        // one step at a time (copying the whole Rule was a memcpy call into flash). The outputs
        // task (alarm interrupt) does them when due; push moves its alarm earlier if needed.
        let engine = &*self.engine;
        let n = engine.rule(rule).map_or(0, |r| r.n_steps as usize);
        outs.lock(|o| {
            for k in 0..n {
                let Some(s) = engine.rule(rule).and_then(|r| r.steps.get(k).copied()) else { break };
                o.push(tick + s.offset as u64, s.action);
            }
        });
    }

    // ---- capture --------------------------------------------------------------------

    pub fn poll(&mut self, out: Out, outs: &mut impl Outs) {
        if !self.running {
            return;
        }
        let now_us = self.now_us();
        let hz = self.tick_hz as u64;
        // この時刻までのDIはDMAリングに入っている（PIO/DMAの遅れを2µs見込む）
        let complete_tick = self.us_to_tick_abs(now_us.saturating_sub(2).max(self.tb.t_start_us));
        // 24bit復元の基準: 少し未来側に寄せる（TIMER分解能の誤差対策）
        let restore_ref = self.us_to_tick_abs(now_us) + hz / 1000;

        let written = u32::MAX.wrapping_sub(dma_trans_count(0));
        let mut avail = written.wrapping_sub(self.di_read_total);
        if avail as usize > DI_RING_LEN * 3 / 4 {
            // 読み遅れ: 古い分を捨てて最新の半分から読む
            let keep = (DI_RING_LEN / 2) as u32;
            self.status.dropped_di = self.status.dropped_di.saturating_add(avail - keep);
            self.status.overflow |= overflow::DI;
            self.di_read_total = written.wrapping_sub(keep);
            avail = keep;
        }
        let n = avail.min(DI_PER_POLL);
        self.poll_di(n, restore_ref, now_us, out, outs);
        let caught_up = n == avail;
        if caught_up {
            // UART: ストップビットの後に変化が無くても、その時刻を過ぎたら判定する
            let mut fired = [(0usize, 0u64); MAX_RULES];
            let mut nf = 0;
            self.engine.advance(complete_tick, &mut |i, t| {
                if nf < fired.len() {
                    fired[nf] = (i, t);
                    nf += 1;
                }
            });
            for &(i, t) in &fired[..nf] {
                self.on_fire(i, t, out, outs);
            }
        }

        if self.di_len > 0 && now_us - self.di_block_us > DI_FLUSH_US {
            self.flush_di(out);
        }

        if caught_up && now_us - self.last_hb_us >= HEARTBEAT_US {
            self.flush_di(out);
            let di = self.last_di;
            self.send_msg(&DevMsg::Heartbeat { tick: complete_tick, di }, out);
            self.last_hb_us = now_us;
        }
        if caught_up {
            if let Some(mut s) = self.sigrok.take() {
                // the AD samples from core1
                while let Some((t, v)) = SR_AD.pop() {
                    s.ad(t, v);
                }
                s.progress(complete_tick, &mut SrCtx { f: self, outs });
                self.sigrok = Some(s);
            }
        }
    }

    // ---- sigrok 互換モード ----------------------------------------------------------

    /// MODE1 ON: 以後 PC とは sigrok-pico 互換の通信をする（AD 2ch あり）。
    pub fn enable_sigrok(&mut self) {
        self.sigrok = Some(SigrokSession::new(2));
    }

    /// sigrok 互換モードの受信バイト。
    pub fn sigrok_rx(&mut self, bytes: &[u8], outs: &mut impl Outs) {
        if let Some(mut s) = self.sigrok.take() {
            s.rx(bytes, &mut SrCtx { f: self, outs });
            self.sigrok = Some(s);
        }
    }

    /// `n` DI records from the ring: record, check the triggers, fire. In RAM (per DI change).
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn poll_di(&mut self, n: u32, restore_ref: u64, now_us: u64, out: Out, outs: &mut impl Outs) {
        let ring = addr_of!(DI_RING) as *const u32;
        // one array for the whole batch (zeroing it per record was a call into flash)
        let mut fired = [(0usize, 0u64); MAX_RULES];
        if self.sigrok.is_some() {
            for _ in 0..n {
                let idx = self.di_read_total as usize & (DI_RING_LEN - 1);
                let w = unsafe { core::ptr::read_volatile(ring.add(idx)) };
                self.di_read_total = self.di_read_total.wrapping_add(1);
                self.push_di(restore24(w >> 8, restore_ref), w as u8, now_us, out);
            }
            return;
        }
        // The block being built is kept in locals for the batch (about 250 cycles per record
        // through push_di, mostly loads and stores of fields of this large struct)
        let buf = self.di_buf.as_mut_ptr();
        let (mut len, mut base) = (self.di_len, self.di_base);
        let mut read = self.di_read_total;
        let mut last = self.last_di;
        for _ in 0..n {
            let w = unsafe { core::ptr::read_volatile(ring.add(read as usize & (DI_RING_LEN - 1))) };
            read = read.wrapping_add(1);
            let tick = restore24(w >> 8, restore_ref);
            let levels = w as u8;
            last = levels;
            // a new block: none yet, full, or the delta does not fit (a tick before the base
            // wraps to a huge delta)
            if len == 0 || len + 4 > MAX_PAYLOAD || tick.wrapping_sub(base) > 0x00FF_FFFF {
                self.di_len = len;
                self.di_new_block(tick, now_us, out);
                (len, base) = (self.di_len, self.di_base);
            }
            unsafe { (buf.add(len) as *mut [u8; 4]).write_unaligned(di_record((tick - base) as u32, levels)) };
            len += 4;
            let mut nf = 0;
            self.engine.di(tick, levels, &mut |i, t| {
                fired[nf] = (i, t);
                nf += 1;
            });
            if nf > 0 {
                // on_fire does not touch the DI block
                for k in 0..nf {
                    let (i, t) = fired[k];
                    self.on_fire(i, t, out, outs);
                }
            }
        }
        self.di_len = len;
        self.di_read_total = read;
        self.last_di = last;
    }

    /// Sends the DI block being built (if any) and starts a new one at `tick`.
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn di_new_block(&mut self, tick: u64, now_us: u64, out: Out) {
        if self.di_len > 0 {
            self.flush_di(out);
        }
        self.di_base = tick;
        self.di_block_us = now_us;
        self.di_buf[0] = ty::DI_BLOCK;
        self.di_buf[1..9].copy_from_slice(&tick.to_le_bytes());
        self.di_len = DI_BLOCK_HEADER;
    }

    // DI の変化ごとに呼ばれるので RAM に（poll_analog_frames と同じ理由）
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn push_di(&mut self, tick: u64, levels: u8, now_us: u64, out: Out) {
        self.last_di = levels;
        if let Some(s) = self.sigrok.as_mut() {
            s.di(tick, levels);
            return;
        }
        // (a tick before the base wraps to a huge delta)
        if self.di_len > 0 && (tick.wrapping_sub(self.di_base) > 0x00FF_FFFF || self.di_len + 4 > MAX_PAYLOAD) {
            self.flush_di(out);
        }
        if self.di_len == 0 {
            self.di_base = tick;
            self.di_block_us = now_us;
            self.di_buf[0] = ty::DI_BLOCK;
            self.di_buf[1..9].copy_from_slice(&tick.to_le_bytes());
            self.di_len = DI_BLOCK_HEADER;
        }
        let rec = di_record((tick - self.di_base) as u32, levels);
        // di_len + 4 <= MAX_PAYLOAD (checked above): no slice bounds checks for every DI change
        unsafe { (self.di_buf.as_mut_ptr().add(self.di_len) as *mut [u8; 4]).write_unaligned(rec) };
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

    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn send_msg(&mut self, m: &DevMsg, out: Out) -> bool {
        // HelloAck with the calibration and a crash message is the largest (about 230 bytes)
        match m.encode(&mut self.msg_buf) {
            Ok(n) => out(&self.msg_buf[..n]),
            Err(_) => false,
        }
    }
}


/// DMAチャネル `ch` をリングバッファ転送で（再）起動する。転送数は最大（実質止まらない）。
/// `ring_write` = true: 書き込み側がリング（PIO RX → RAM）、false: 読み側がリング（RAM → PIO TX）。
/// The capture with the outputs lock, for the sigrok session (which starts and stops it).
struct SrCtx<'a, L: Outs> {
    f: &'a mut Core0Function,
    outs: &'a mut L,
}

impl<L: Outs> SrCapture for SrCtx<'_, L> {
    fn sr_start(&mut self, rate: u64, analog: bool) -> u32 {
        // DI は 10MHz（分周1）。AD は 10 kS/s（ANALOG_HZ）で、sigrok の各サンプルには最新の値が入る
        let _ = rate;
        self.f.cfg = CaptureConfig { tick_div: 1, analog };
        self.f.start(&mut |_| true, self.outs);
        self.f.tick_hz
    }

    fn sr_stop(&mut self) {
        self.f.running = false;
    }

    fn sr_max_rate(&self) -> u64 {
        BASE_TICK_HZ as u64
    }
}

pub(crate) fn start_ring_dma(ch: usize, read_addr: u32, write_addr: u32, ring_bits: u8, ring_write: bool, dreq: u8) {
    let dma = unsafe { &*pac::DMA::ptr() };
    let mask = 1u32 << ch;
    dma.chan_abort().write(|w| unsafe { w.bits(mask) });
    while dma.chan_abort().read().bits() & mask != 0 {}
    let c = dma.ch(ch);
    c.ch_read_addr().write(|w| unsafe { w.bits(read_addr) });
    c.ch_write_addr().write(|w| unsafe { w.bits(write_addr) });
    c.ch_trans_count().write(|w| unsafe { w.bits(u32::MAX) });
    c.ch_ctrl_trig().write(|w| unsafe {
        w.data_size()
            .size_word()
            .incr_read()
            .bit(!ring_write)
            .incr_write()
            .bit(ring_write)
            .ring_sel()
            .bit(ring_write)
            .ring_size()
            .bits(ring_bits)
            .treq_sel()
            .bits(dreq)
            .chain_to()
            .bits(ch as u8)
            .irq_quiet()
            .set_bit()
            .en()
            .set_bit()
    });
}

const TIMERAWL: *const u32 = crate::timebase::TIMERAWL;
const PIO0_CTRL_SET: *mut u32 = 0x5020_2000 as *mut u32;
const PIO1_CTRL_SET: *mut u32 = 0x5030_2000 as *mut u32;

/// Enables the PIO0 / PIO1 state machines (CTRL set bits) and returns the TIMER low word.
#[unsafe(link_section = ".data.ram_func")]
#[inline(never)]
fn ram_start_pios(pio0_bits: u32, pio1_bits: u32) -> u32 {
    unsafe {
        PIO0_CTRL_SET.write_volatile(pio0_bits);
        PIO1_CTRL_SET.write_volatile(pio1_bits);
        core::ptr::read_volatile(TIMERAWL)
    }
}

/// DMAチャネルの残り転送数（u32::MAXから減っていく）。
pub(crate) fn dma_trans_count(ch: usize) -> u32 {
    let dma = unsafe { &*pac::DMA::ptr() };
    dma.ch(ch).ch_trans_count().read().bits()
}


