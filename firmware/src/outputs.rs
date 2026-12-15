// 出力（DO / DA / 電文の再生 / DAC の先書き）。
//
// RTIC の共有資源で、TIMER の ALARM0 の割り込み（優先度 2、`app::outputs_alarm`）が期限
// （`due_us`）に `service` を実行する。計測（core0 のタスク、優先度 1）は DI / AD の処理の
// 途中でもロックして予約を入れ、期限を早める。割り込みなので、DI の変化が多い間（電文の受信中）
// も出力は予定どおりに出る。
//
// - DO: PIO1 SM0 が [~tick32][levels] のイベントを予定 tick で出す。イベントは予定の DO_HORIZON_US
//   前から FIFO に入れる。電文（DMA ch3 が SEQ_PLAY を流す）の再生中の DO は、まだ送っていない
//   再生データに書き込んで合流させる（ram_merge_seq）。
// - DA: DAC_RING（256 フレーム）を DMA ch2 が FPGA へ送り続ける。DAC_FILL_AHEAD フレーム先まで
//   書き、書いた後に来た DA の予約はそのフレームから書き直す。値の計算は 1 サンプル（5 フレーム）
//   に 1 回。

use core::ptr::{addr_of, addr_of_mut};

use rp2040_hal::pac;

use replyzer_protocol::analog;
use replyzer_protocol::msg::DevMsg;
use replyzer_protocol::seq::{MAX_SEQ_EVENTS, MAX_SEQ_SLOTS, MIN_SEQ_SPACING, SEQ_POOL_EVENTS, SeqEv, SeqTable, do_word};
use replyzer_protocol::trigger::{Action, Schedule};
use replyzer_protocol::wave::{WAVE_CHUNK, WAVE_POINTS, WaveCfg, WaveRun};
use replyzer_protocol::{DO_MASK, mul32x32};

use crate::timebase::{TIMERAWL, TimeBase, sio_udiv, timer_now_us};

// DAC送信リング: 256フレーム分（1フレーム=2ワード、2KiB = 5.12ms）。DMA ch2が読みリングで送り続け、
// CPUはフレーム番号jのDAC値をスロット j % 256 に先書きする（ファンクションジェネレータ）。
const DAC_RING_FRAMES: usize = 256;
pub(crate) const DAC_RING_BITS: u8 = 11;
#[repr(C, align(2048))]
struct DacRing([u32; 2 * DAC_RING_FRAMES]);
static mut DAC_RING: DacRing = DacRing([0; 2 * DAC_RING_FRAMES]);
/// 先書きは 200 フレーム（4 ms）。書いた後に来た DA の予約は、その時刻のフレームから書き直す
/// （dac_rewrite）ので遅れない。
const DAC_FILL_AHEAD: u64 = 200;

// DOシーケンス（UART/SPI/I2C の送信波形。PC が tick で作る）。16本で 4096 変化を共有
// （1本は最大 1024 変化）。どこに置くかは SeqTable が決める。
static mut SEQ_POOL: [SeqEv; SEQ_POOL_EVENTS] = [SeqEv { offset: 0, mask: 0, levels: 0 }; SEQ_POOL_EVENTS];
// 再生用: [~tick, do_word] × 変化数。DMA ch3 が DO の PIO の TX FIFO へ流す。
static mut SEQ_PLAY: [u32; 2 * MAX_SEQ_EVENTS] = [0; 2 * MAX_SEQ_EVENTS];
const SEQ_DMA_CH: usize = 3;

/// PC からの手動操作（SetDo / DoConfig / PlaySeq）の反映までの余裕。
const DO_LEAD_US: u64 = 1000;
/// DOイベントをPIOのFIFOへ渡すのは予定時刻のこの時間前から（FIFOに入れた後は順番を変えられない）。
const DO_HORIZON_US: u64 = 500;
/// PIOへ渡す予定tickは現在からこれ以上先にする（過去のtickを渡すとPIOが2^32 tick待ってしまう）。
const DO_MARGIN_US: u64 = 20;
/// Longest time between two services (the DAC frames are written DAC_FILL_AHEAD = 4 ms ahead).
const IDLE_US: u32 = 1000;
/// Shortest time to the next service when the work left is waiting for something (a full FIFO,
/// the end of a message): without it the alarm would fire again at once, over and over.
const RECHECK_US: u32 = 20;
/// 電文の準備（絶対 tick への変換、ram_fill_seq）の見積もり: 1 変化 19/32 µs（約 0.6 µs。
/// 32 bit のシフトで: 64 bit の積や割り算はフラッシュの呼び出し）。足りなければ start_seq が
/// 実際にかかった時間で開始をずらす。
const FILL_US_PER_EVENT_X32: u32 = 19;

/// 予約できる出力の数。トリガの出力は「発火 + 遅延」まで残るので、遅延の長い出力（例: 10 秒後）が
/// 繰り返し発火すると溜まる。溜まって入らなかった出力は捨てて late に数える。
const DO_QUEUE: usize = 256;
const DA_QUEUE: usize = 128;
/// 再生待ちの電文の数（1つのルールの出力は 8 個まで）
const SEQ_QUEUE: usize = 16;

/// The outputs (an RTIC shared resource: `app::Shared::outputs`). Const-initialised in a static,
/// so that the 10 KB of schedules are never built on the stack.
pub static mut OUTPUTS: Outputs = Outputs::new();

pub struct Outputs {
    tb: TimeBase,
    /// DoEvent etc. go to the PC (while capturing, not in sigrok mode).
    events: bool,
    horizon_ticks: u64,
    margin_ticks: u64,
    /// TIMER µs (low word) of the next service (ALARM0).
    due_us: u32,
    /// Outputs later than scheduled (Status.late).
    pub late: u32,
    do_tx_addr: u32,
    do_tx_dreq: u8,
    /// 波形を出していないときのDAC値（SetDa）
    da_hold: [u16; 2],
    /// 次に書くDACフレームの番号（restart=0）
    dac_fill_next: u64,
    wave_table: [[u16; WAVE_POINTS]; 2],
    wave_cfg: [WaveCfg; 2],
    wave_run: [Option<WaveRun>; 2],
    do_sched: Schedule<DO_QUEUE>,
    da_sched: Schedule<DA_QUEUE>,
    /// PIOへ最後に渡したDOの値とtick（tickは単調増加でなければならない）
    do_level: u8,
    do_last_tick: Option<u64>,
    /// オープンドレインの DO（I2C）。Low のときだけ駆動し、High は手を離す。
    od_mask: u8,
    /// SEQ_POOL の中の各シーケンスの位置と長さ
    seqs: SeqTable,
    /// 再生待ち（開始 tick, Action::Seq）を時刻順に。前の再生が終わってから次を始める。
    seq_q: Schedule<SEQ_QUEUE>,
    /// DMA で再生中（この間の他の DO 出力は、まだ送っていない再生データに書き込む）
    seq_active: bool,
    /// 再生中のシーケンスのイベント数と最後のイベントの tick
    seq_play_n: u32,
    seq_end: u64,
    /// 再生中のシーケンスが動かす DO（この間の他の出力からは、このビットを除いて合流させる）
    seq_pins: u8,
    /// 再生中のシーケンスに合流させて、最後まで決まった値にしたビット（mask, levels）
    seq_forced: (u8, u8),
    msg_buf: [u8; 32],
}

impl Outputs {
    pub const fn new() -> Self {
        const W: WaveCfg = WaveCfg { phase_inc: 0, phase0: 0, cycles: 0, interp: false };
        Self {
            tb: TimeBase::new(),
            events: false,
            horizon_ticks: 0,
            margin_ticks: 2,
            due_us: 0,
            late: 0,
            do_tx_addr: 0,
            do_tx_dreq: 0,
            da_hold: [0, 0],
            dac_fill_next: 0,
            wave_table: [[0; WAVE_POINTS]; 2],
            wave_cfg: [W; 2],
            wave_run: [None; 2],
            do_sched: Schedule::new(),
            da_sched: Schedule::new(),
            do_level: 0,
            do_last_tick: None,
            od_mask: 0,
            seqs: SeqTable::new(),
            seq_q: Schedule::new(),
            seq_active: false,
            seq_play_n: 0,
            seq_end: 0,
            seq_pins: 0,
            seq_forced: (0, 0),
            msg_buf: [0; 32],
        }
    }

    /// The DO PIO's TX FIFO (address, DREQ). Once, at start-up.
    pub fn init(&mut self, do_tx_addr: u32, do_tx_dreq: u8) {
        self.do_tx_addr = do_tx_addr;
        self.do_tx_dreq = do_tx_dreq;
        // ALARM0 → TIMER_IRQ_0
        unsafe { TIMER_INTE_SET.write_volatile(1) };
    }

    /// Events to the PC on / off (capture start / stop).
    pub fn set_events(&mut self, on: bool) {
        self.events = on;
    }

    pub fn da_hold(&self) -> [u16; 2] {
        self.da_hold
    }

    pub fn wave_on(&self, ch: usize) -> bool {
        self.wave_run[ch].is_some()
    }

    // ---- restart (new tick 0) -------------------------------------------------------------

    /// Before the PIOs are stopped: a sequence DMA still running (e.g. stuck behind a full FIFO)
    /// must stop before the FIFOs are cleared, otherwise it refills the fresh FIFO with events of
    /// the old time base and the PIO waits for a tick that has already passed (2^32 ticks).
    pub fn stop_for_restart(&mut self) {
        abort_dma(SEQ_DMA_CH);
        self.seq_q.clear();
        self.seq_active = false;
    }

    /// The DAC ring from frame 0 and its DMA (ch2) to the frame PIO's TX FIFO `tx`.
    pub fn restart_dac(&mut self, ft: u32, tx: (u32, u8)) {
        self.tb.ft = ft;
        self.dac_fill_next = 0;
        self.da_sched.clear();
        for ch in 0..2 {
            // tick 0 が変わるので、出力中の波形は先頭から出し直す
            if self.wave_run[ch].is_some() {
                self.wave_run[ch] = Some(WaveRun::start(&self.wave_cfg[ch]));
            }
        }
        let events = core::mem::replace(&mut self.events, false);
        self.dac_fill_to(DAC_FILL_AHEAD);
        self.events = events;
        crate::core0::start_ring_dma(2, addr_of!(DAC_RING) as u32, tx.0, DAC_RING_BITS, false, tx.1);
    }

    /// After the PIOs started: the new time base; reserved outputs are void (tick 0 moved).
    pub(crate) fn restarted(&mut self, tb: &TimeBase) {
        self.tb = tb.clone();
        self.do_sched.clear();
        self.da_sched.clear();
        self.do_last_tick = None;
        self.horizon_ticks = self.tb.us_to_ticks(DO_HORIZON_US);
        self.margin_ticks = self.tb.us_to_ticks(DO_MARGIN_US).max(2);
        self.late = 0;
        self.refresh_due();
    }

    // ---- reservations (from the measurement task, under the lock) ---------------------------

    /// A trigger action at `t`. False when its queue is full (counted as late).
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    pub fn push(&mut self, t: u64, action: Action) {
        let ok = match action {
            Action::Do { .. } => self.do_sched.push(t, action),
            Action::Da { .. } | Action::Wave { .. } => self.da_sched.push(t, action),
            Action::Seq { slot } => self.request_seq(slot, t),
        };
        if !ok {
            // 予約が一杯: 出力できなかった分も遅れとして数える
            self.late = self.late.saturating_add(1);
            return;
        }
        let lead = match action {
            Action::Seq { slot } => self.fill_ticks(slot),
            _ => 0,
        };
        self.due_by(t.saturating_sub(lead));
    }

    /// Manual DO (all 8 bits) about DO_LEAD_US from now. False when the queue is full.
    pub fn set_do(&mut self, levels: u8) -> bool {
        let tick = self.tb.now_tick() + self.tb.us_to_ticks(DO_LEAD_US);
        if !self.do_sched.push(tick, Action::Do { mask: DO_MASK, levels }) {
            return false;
        }
        self.due_by(tick);
        true
    }

    /// Manual DA / waveform: from the first frame not written yet (about 4 ms later).
    pub fn manual_da(&mut self, action: Action) {
        self.dac_apply(action);
    }

    pub fn set_wave_table(&mut self, ch: usize, chunk: usize, data: &[u16; WAVE_CHUNK]) {
        let at = chunk * WAVE_CHUNK;
        self.wave_table[ch][at..at + WAVE_CHUNK].copy_from_slice(data);
    }

    pub fn set_wave(&mut self, ch: usize, cfg: WaveCfg) {
        self.wave_cfg[ch] = cfg;
    }

    /// Open-drain DO (I2C).
    pub fn do_config(&mut self, open_drain: u8) {
        self.od_mask = open_drain & DO_MASK;
        // Open-drain pins (I2C) without the pad pull-down: released, the line must be pulled
        // high by the pull-ups alone. With it, a 50k pull-down against a 50k pull-up (the DI
        // pin's, in a loop-back) held the line near 1.65 V and I2C above 100 kHz failed.
        let pads = unsafe { &*pac::PADS_BANK0::ptr() };
        for i in 0..8 {
            let od = self.od_mask >> i & 1 != 0;
            pads.gpio(14 + i).modify(|_, w| w.pde().bit(!od));
        }
        // 今の値を新しい向きで出し直す
        let tick = self.tb.now_tick() + self.tb.us_to_ticks(DO_LEAD_US);
        if self.do_sched.push(tick, Action::Do { mask: 0, levels: 0 }) {
            self.due_by(tick);
        }
    }

    /// Room for sequence `slot`. False when the pool has no room.
    pub fn set_seq(&mut self, slot: u8, len: u16) -> bool {
        // 再生待ちのスロットを消すなら取り消す（再生中のものは SEQ_PLAY に写してあるので影響なし）
        self.seq_q.retain(|e| e.1 != Action::Seq { slot });
        let pool = unsafe { &mut *addr_of_mut!(SEQ_POOL) };
        self.seqs.resize(slot as usize, len as usize, pool)
    }

    pub fn seq_data(&mut self, slot: u8, index: u16, ev: &[SeqEv]) {
        // only inside the slot's space. After a refused SetSeq (NO_ROOM) the slot is empty and
        // its start may be the end of the pool: the data is then dropped.
        let r = self.seqs.range(slot as usize);
        let at = index as usize;
        let n = ev.len().min(r.len().saturating_sub(at));
        let pool = unsafe { &mut *addr_of_mut!(SEQ_POOL) };
        if let Some(dst) = pool.get_mut(r.start + at..r.start + at + n) {
            dst.copy_from_slice(&ev[..n]);
        }
    }

    pub fn play_seq(&mut self, slot: u8) {
        let tick = self.tb.now_tick() + self.tb.us_to_ticks(DO_LEAD_US);
        self.push(tick, Action::Seq { slot });
    }

    /// シーケンスの再生を予約する。待ち行列が一杯なら false。
    fn request_seq(&mut self, slot: u8, tick: u64) -> bool {
        (slot as usize) < MAX_SEQ_SLOTS && self.seq_q.push(tick, Action::Seq { slot })
    }

    /// Time to prepare sequence `slot` (ticks): it is started this much before its time.
    #[inline(always)]
    fn fill_ticks(&self, slot: u8) -> u64 {
        let n = self.seqs.len(slot as usize) as u32;
        self.tb.us_to_ticks(((n * FILL_US_PER_EVENT_X32) >> 5) as u64 + DO_MARGIN_US)
    }

    // ---- the alarm --------------------------------------------------------------------------

    /// Work at `t` (tick): the next service by `t` minus the horizon.
    #[inline(always)]
    fn due_by(&mut self, t: u64) {
        let due = self.tb.tick_deadline_us(t.saturating_sub(self.horizon_ticks));
        if (due.wrapping_sub(self.due_us) as i32) < 0 {
            self.due_us = due;
            arm_alarm(due);
        }
    }

    /// Next service from the queues (after a service).
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn refresh_due(&mut self) {
        let now = timer_now_us() as u32;
        // DO and messages wait for a playing message to end (merges into it are handled when due)
        let after_seq = if self.seq_active { self.seq_end } else { 0 };
        let mut first = u64::MAX;
        if let Some((t, _)) = self.do_sched.peek() {
            // during a message: merged into it when due (before its end); a change after its end
            // waits for the end (seq_end), so no earlier service can do it
            first = if self.seq_active && t > self.seq_end { self.seq_end } else { t };
        }
        if let Some((t0, Action::Seq { slot })) = self.seq_q.peek() {
            first = first.min(t0.saturating_sub(self.fill_ticks(slot)).max(after_seq));
        }
        if let Some((t, _)) = self.da_sched.peek() {
            first = first.min(t);
        }
        let idle = now.wrapping_add(IDLE_US);
        let mut due = if first == u64::MAX {
            idle
        } else {
            let d = self.tb.tick_deadline_us(first.saturating_sub(self.horizon_ticks));
            if (d.wrapping_sub(idle) as i32) < 0 { d } else { idle }
        };
        // what is due already could not be done now (full FIFO, message still playing)
        let soon = now.wrapping_add(RECHECK_US);
        if (due.wrapping_sub(soon) as i32) < 0 {
            due = soon;
        }
        self.due_us = due;
        arm_alarm(due);
    }

    // ---- service (the alarm task) -------------------------------------------------------------

    /// 予約済みの出力を時刻順に実行する。DOは予定の少し前にPIOへ渡し、DAはフレームを先書きする。
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    pub fn service(&mut self) {
        let now = self.tb.now_tick();
        let (horizon, margin) = (self.horizon_ticks, self.margin_ticks);
        let pio1 = unsafe { &*pac::PIO1::ptr() };
        if self.seq_active && !dma_busy(SEQ_DMA_CH) {
            // DMA は全部 FIFO に渡し終えた（最後の数イベントは PIO が予定どおり出す）
            self.seq_active = false;
        }
        while let Some((t, action)) = self.do_sched.peek() {
            if t > now + horizon {
                break;
            }
            if self.seq_active {
                // A message is being played and holds the DO FIFO: write the change into the events
                // it has not sent yet (it then comes out with the next event of the message, a few
                // us late at most). Changes after its end wait for the end.
                let Action::Do { mask, levels } = action else {
                    self.do_sched.pop();
                    continue;
                };
                // the pins the message drives are its own while it plays (a SetDo carries all 8 bits)
                let mask = mask & !self.seq_pins;
                // Merges come in time order, each to the end of the message: bits an earlier merge
                // already set to the same levels need no rewrite.
                let (fm, fl) = self.seq_forced;
                let patch = mask & !fm != 0 || (levels ^ fl) & mask != 0;
                let play = addr_of_mut!(SEQ_PLAY) as *mut u32;
                let n = self.seq_play_n;
                let i = cortex_m::interrupt::free(|_| {
                    ram_merge_seq(play, n, t as u32, mask as u32, levels as u32, self.od_mask as u32, patch)
                });
                if i == u32::MAX {
                    break;
                }
                // the rest is far ahead of the DMA: with interrupts on (rewriting a long message
                // to its end took about 60 µs and held off the other tasks of this core)
                if patch {
                    ram_patch_seq(play, (i + MERGE_NEAR).min(n), n, mask as u32, levels as u32, self.od_mask as u32);
                }
                if patch {
                    self.seq_forced = (fm | mask, (fl & !mask) | (levels & mask));
                }
                self.do_sched.pop();
                self.do_level = ((self.do_level & !mask) | (levels & mask)) & DO_MASK;
                if self.events {
                    let (t32, w) = unsafe { (!play.add(2 * i as usize).read_volatile(), play.add(2 * i as usize + 1).read_volatile()) };
                    let tick = t + t32.wrapping_sub(t as u32) as u64;
                    let levels = word_levels(w, self.od_mask as u32) as u8;
                    self.send(&DevMsg::DoEvent { tick, levels });
                }
                continue;
            }
            // シーケンスの開始より後のイベントは、シーケンスを出し終えてから
            if self.seq_q.peek().is_some_and(|(t0, _)| t >= t0) {
                break;
            }
            // PIO1 SM0 TX FIFO（8ワード、1イベント=2ワード）
            if pio1.flevel().read().bits() & 0xF > 6 {
                break;
            }
            self.do_sched.pop();
            let Action::Do { mask, levels } = action else { continue };
            // the PIO needs MIN_SEQ_SPACING ticks to take the next event: a closer tick has passed when it
            // is compared and the PIO would wait 2^32 ticks
            let after_last = self.do_last_tick.map_or(0, |l| l + MIN_SEQ_SPACING as u64);
            let mut tick = t.max(after_last);
            self.do_level = ((self.do_level & !mask) | (levels & mask)) & DO_MASK;
            let word = do_word(self.do_level, self.od_mask);
            // The time is checked again right before the FIFO write, in RAM with interrupts off.
            let mut late = false;
            while !cortex_m::interrupt::free(|_| {
                ram_push_before(self.tb.tick_deadline_us(tick), self.do_tx_addr as *mut u32, !(tick as u32), word)
            }) {
                late = true;
                tick = (self.tb.now_tick() + margin).max(after_last);
            }
            if late {
                self.late = self.late.saturating_add(1);
            }
            self.do_last_tick = Some(tick);
            if self.events {
                let levels = self.do_level;
                self.send(&DevMsg::DoEvent { tick, levels });
            }
        }

        if let Some((t0, Action::Seq { slot })) = self.seq_q.peek() {
            // prepared a little before its time (start_seq puts it after the previous one's last
            // event if its time has come already)
            if !self.seq_active && t0 <= now + horizon + self.fill_ticks(slot) {
                self.seq_q.pop();
                self.start_seq(slot, t0, now + margin);
            }
        }

        // DAC: DMAが読み取ったフレームの少し先まで書く
        // 1ワードでも読まれたフレームはもう書き換えられない（切り上げ）
        let read = (u32::MAX.wrapping_sub(crate::core0::dma_trans_count(2)) as u64).div_ceil(2);
        if self.dac_fill_next < read {
            // 書き込みが間に合わなかった（リングの古い値が送られた）。飛ばしたフレームの分、
            // 波形も進める: 出力が PC の描く時間（開始からのフレーム数）からずれないように
            self.late = self.late.saturating_add(1);
            let skipped = (read + 1 - self.dac_fill_next) as u32;
            for ch in 0..2 {
                if let Some(run) = &mut self.wave_run[ch] {
                    run.skip_frames(&self.wave_cfg[ch], &self.wave_table[ch], skipped);
                }
            }
            self.dac_fill_next = read + 1;
        }
        self.dac_retro(read);
        self.dac_fill_to(read + DAC_FILL_AHEAD);
        self.refresh_due();
    }

    /// DA actions due in frames that are already written (but not sent yet): rewrite those frames
    /// from the action's frame on, so that the action comes out on time.
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn dac_retro(&mut self, read: u64) {
        let ft = self.tb.ft;
        let written_end = mul32x32(self.dac_fill_next as u32, ft);
        while let Some((t, action)) = self.da_sched.peek() {
            if t >= written_end {
                break;
            }
            self.da_sched.pop();
            // first frame at or after t (the written range is at most DAC_FILL_AHEAD frames)
            let back = sio_udiv((written_end - t).min(u32::MAX as u64) as u32, ft).0 as u64;
            let mut j = self.dac_fill_next.saturating_sub(back);
            // the DMA may have read up to `read` and goes on while we write: keep 2 frames clear
            if j < read + 2 {
                self.late = self.late.saturating_add(1);
                j = read + 2;
            }
            self.dac_rewrite(j, action);
        }
    }

    /// Applies `action` from frame `j0` and rewrites its channel up to `dac_fill_next`.
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn dac_rewrite(&mut self, j0: u64, action: Action) {
        let ft = self.tb.ft;
        let tick = mul32x32(j0 as u32, ft);
        let ring = addr_of_mut!(DAC_RING) as *mut u32;
        // frame word of channel c: DA0 = low half of word 0, DA1 = high half of word 1
        let put = |j: u64, c: usize, v: u16| unsafe {
            let slot = (j as usize % DAC_RING_FRAMES) * 2;
            if c == 0 {
                let w = core::ptr::read_volatile(ring.add(slot));
                core::ptr::write_volatile(ring.add(slot), (w & 0xFFFF_0000) | v as u32);
            } else {
                core::ptr::write_volatile(ring.add(slot + 1), (v as u32) << 16);
            }
        };
        match action {
            Action::Da { ch, value } => {
                let c = ch as usize & 1;
                if self.wave_run[c].take().is_some() {
                    self.send(&DevMsg::WaveEvent { tick, ch, on: false });
                }
                self.da_hold[c] = value;
                for j in j0..self.dac_fill_next {
                    put(j, c, value);
                }
                let ch = self.da_hold;
                self.send(&DevMsg::DaEvent { tick, ch });
            }
            Action::Wave { ch, on } => {
                let c = ch as usize & 1;
                let was = self.wave_run[c].is_some();
                self.wave_run[c] = on.then(|| WaveRun::start(&self.wave_cfg[c]));
                if on || was {
                    self.send(&DevMsg::WaveEvent { tick, ch, on });
                }
                for j in j0..self.dac_fill_next {
                    let v = match &mut self.wave_run[c] {
                        Some(run) => match run.frame(&self.wave_cfg[c], &self.wave_table[c]) {
                            Some(x) => x,
                            None => {
                                // the configured cycles end inside the rewritten range
                                self.wave_run[c] = None;
                                let t = mul32x32(j as u32, ft);
                                self.send(&DevMsg::WaveEvent { tick: t, ch, on: false });
                                self.da_hold[c]
                            }
                        },
                        None => self.da_hold[c],
                    };
                    put(j, c, v);
                }
            }
            Action::Do { .. } | Action::Seq { .. } => {}
        }
    }

    /// DAC値をフレーム `end` の手前まで書く。予約されたDA操作はそのフレームの時刻で反映する。
    /// Per frame only an addition for its tick, a comparison with the next DA action and the held
    /// wave samples.
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn dac_fill_to(&mut self, end: u64) {
        let ft = self.tb.ft as u64;
        let first = mul32x32(self.dac_fill_next as u32, self.tb.ft);
        let mut tick = first;
        let mut next_t = self.da_sched.peek().map_or(u64::MAX, |e| e.0);
        let ring = addr_of_mut!(DAC_RING) as *mut u32;
        while self.dac_fill_next < end {
            if next_t <= tick {
                while let Some((t, action)) = self.da_sched.peek() {
                    if t > tick {
                        break;
                    }
                    self.da_sched.pop();
                    if t + ft < first {
                        // 予約時刻のフレームは既に書いてあった
                        self.late = self.late.saturating_add(1);
                    }
                    self.dac_apply(action);
                }
                next_t = self.da_sched.peek().map_or(u64::MAX, |e| e.0);
            }
            let mut v = self.da_hold;
            for ch in 0..2 {
                if let Some(run) = &mut self.wave_run[ch] {
                    match run.frame(&self.wave_cfg[ch], &self.wave_table[ch]) {
                        Some(x) => v[ch] = x,
                        None => {
                            // 指定回数の出力が終わった
                            self.wave_run[ch] = None;
                            self.send(&DevMsg::WaveEvent { tick, ch: ch as u8, on: false });
                        }
                    }
                }
            }
            let w = analog::mosi_words(v);
            let slot = (self.dac_fill_next as usize % DAC_RING_FRAMES) * 2;
            unsafe {
                core::ptr::write_volatile(ring.add(slot), w[0]);
                core::ptr::write_volatile(ring.add(slot + 1), w[1]);
            }
            self.dac_fill_next += 1;
            tick += ft;
        }
    }

    /// DA操作を、次に書くフレーム（dac_fill_next）から反映する。
    fn dac_apply(&mut self, action: Action) {
        let tick = mul32x32(self.dac_fill_next as u32, self.tb.ft);
        match action {
            Action::Da { ch, value } => {
                let c = ch as usize & 1;
                if self.wave_run[c].take().is_some() {
                    self.send(&DevMsg::WaveEvent { tick, ch, on: false });
                }
                self.da_hold[c] = value;
                let ch = self.da_hold;
                self.send(&DevMsg::DaEvent { tick, ch });
            }
            Action::Wave { ch, on } => {
                let c = ch as usize & 1;
                let was = self.wave_run[c].is_some();
                self.wave_run[c] = on.then(|| WaveRun::start(&self.wave_cfg[c]));
                if on || was {
                    self.send(&DevMsg::WaveEvent { tick, ch, on });
                }
            }
            Action::Do { .. } | Action::Seq { .. } => {}
        }
    }

    /// シーケンスを絶対 tick に直して再生バッファに書き、DMA で DO の PIO へ流す。
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn start_seq(&mut self, slot: u8, t0: u64, earliest: u64) {
        let r = self.seqs.range(slot as usize);
        let n = r.len();
        if n == 0 {
            return;
        }
        let ev = unsafe { (addr_of!(SEQ_POOL) as *const SeqEv).add(r.start) };
        let play = addr_of_mut!(SEQ_PLAY) as *mut u32;
        let first = unsafe { (*ev).offset } as u64;
        // 先に FIFO に入れたイベントより後、かつ今より少し先から
        let after_last = self.do_last_tick.map_or(0, |l| l + MIN_SEQ_SPACING as u64);
        let mut start = t0;
        let mut late = false;
        abort_dma(SEQ_DMA_CH);
        let ctrl = dma_ctrl_word(SEQ_DMA_CH, self.do_tx_dreq);
        // Only the first `k` events are written before the DMA starts, the rest right after: the
        // DMA runs at most a few events ahead of the PIO, which waits for each event's time, so
        // writing (about 0.6 µs per event at most) stays ahead of it when the events are far
        // enough apart. `k` comes from the offsets (a fast SPI message needs more written first).
        let r_x32 = (self.tb.us_to_ticks(FILL_US_PER_EVENT_X32 as u64) as u32).max(1);
        let k = ram_prefill_len(ev, n as u32, r_x32);
        loop {
            let earliest = earliest.max(after_last);
            if start + first < earliest {
                late = true;
                start = earliest - first;
            }
            // 32-bit ticks: the PIO compares the low word only
            let s32 = start as u32;
            let f0 = unsafe { core::ptr::read_volatile(TIMERAWL) };
            let (lv, last32) = ram_fill_seq(play, ev, 0, k, s32, s32.wrapping_sub(MIN_SEQ_SPACING), self.do_level, self.od_mask);
            let fill_us = unsafe { core::ptr::read_volatile(TIMERAWL) }.wrapping_sub(f0);
            let started = cortex_m::interrupt::free(|_| {
                ram_start_dma_before(
                    self.tb.tick_deadline_us(start + first),
                    SEQ_DMA_CH,
                    play as u32,
                    self.do_tx_addr,
                    2 * n as u32,
                    ctrl,
                )
            });
            if started {
                // the rest while the DMA is under way
                let (lv, last32) = ram_fill_seq(play, ev, k, n as u32, s32, last32, lv, self.od_mask);
                self.do_level = lv;
                let end = start + last32.wrapping_sub(s32) as u64;
                self.do_last_tick = Some(end);
                self.seq_end = end;
                self.seq_play_n = n as u32;
                let mut pins = 0u8;
                for i in 0..n {
                    pins |= unsafe { (*ev.add(i)).mask };
                }
                self.seq_pins = pins;
                self.seq_forced = (0, 0);
                break;
            }
            // the first event's time passed while filling: again, later by what it took and a margin
            late = true;
            let again = fill_us + fill_us / 4 + DO_MARGIN_US as u32;
            start = (self.tb.now_tick() + self.tb.us_to_ticks(again as u64)).saturating_sub(first);
        }
        if late {
            self.late = self.late.saturating_add(1);
        }
        self.seq_active = true;
        self.send(&DevMsg::SeqPlayed { slot, tick: start });
    }

    /// A message to the PC (while capturing).
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn send(&mut self, m: &DevMsg) {
        if !self.events {
            return;
        }
        if let Ok(n) = m.encode(&mut self.msg_buf) {
            crate::tx_out(&self.msg_buf[..n]);
        }
    }
}

// ---- TIMER ALARM0 ------------------------------------------------------------------------------

const TIMER_ALARM0: *mut u32 = 0x4005_4010 as *mut u32;
const TIMER_INTR: *mut u32 = 0x4005_4034 as *mut u32;
const TIMER_INTE_SET: *mut u32 = (0x4005_4038 + 0x2000) as *mut u32;

/// ALARM0 at TIMER µs `due` (low word). A time that has passed already pends the interrupt (the
/// alarm compares for equality and would wait 71 minutes).
#[inline(always)]
fn arm_alarm(due: u32) {
    unsafe { TIMER_ALARM0.write_volatile(due) };
    let now = unsafe { core::ptr::read_volatile(TIMERAWL) };
    if now.wrapping_sub(due) as i32 >= 0 {
        cortex_m::peripheral::NVIC::pend(pac::Interrupt::TIMER_IRQ_0);
    }
}

/// In the alarm task: acknowledge ALARM0.
#[inline(always)]
pub fn clear_alarm() {
    unsafe { TIMER_INTR.write_volatile(1) };
}

// ---- RAM helpers (touch only RAM and peripherals; call with interrupts disabled where noted) -----

const DMA_BASE: usize = 0x5000_0000;

/// CTRL_TRIG value for a one-shot word DMA into a paced FIFO.
fn dma_ctrl_word(ch: usize, dreq: u8) -> u32 {
    1 | (2 << 2) | (1 << 4) | ((ch as u32) << 11) | ((dreq as u32) << 15) | (1 << 21)
}

/// Writes events `from..to` of a sequence (pool entries at `ev`) into the play buffer: at `start`
/// (low 32 bits of the tick) + offset, at least MIN_SEQ_SPACING after the previous one (`prev`),
/// levels from `lv`. Returns the levels after them and the tick (low word) of the last one.
/// 32-bit only, in RAM (the 64-bit version from flash took 1.5 µs per event).
#[unsafe(link_section = ".data.ram_func")]
#[inline(never)]
fn ram_fill_seq(play: *mut u32, ev: *const SeqEv, from: u32, to: u32, start: u32, mut prev: u32, mut lv: u8, od: u8) -> (u8, u32) {
    for i in from as usize..to as usize {
        let e = unsafe { *ev.add(i) };
        let mut tick = start.wrapping_add(e.offset);
        // PIO は次のイベントの取り込みに 2 tick かかる（PC 側でも保証しているが念のため）
        if (tick.wrapping_sub(prev) as i32) < MIN_SEQ_SPACING as i32 {
            tick = prev.wrapping_add(MIN_SEQ_SPACING);
        }
        lv = ((lv & !e.mask) | (e.levels & e.mask)) & DO_MASK;
        unsafe {
            play.add(2 * i).write(!tick);
            play.add(2 * i + 1).write(do_word(lv, od));
        }
        prev = tick;
    }
    (lv, prev)
}

/// Events to write before the DMA may start (see `start_seq`): event i (written (i - k) × r after
/// the start) must be in place before the DMA fetches it, which is not before event i - DMA_LEAD
/// is due. `r_x32` = writing time per event in ticks × 32. At least 16, at most `n`.
#[unsafe(link_section = ".data.ram_func")]
#[inline(never)]
fn ram_prefill_len(ev: *const SeqEv, n: u32, r_x32: u32) -> u32 {
    // the TX FIFO holds 4 events and the PIO's OSR one more
    const DMA_LEAD: u32 = 6;
    let off = |i: u32| unsafe { (*ev.add(i as usize)).offset };
    let o0 = off(0);
    let mut k = 16u32.min(n);
    let end = mul32x32(n, r_x32);
    for i in DMA_LEAD..n {
        let d = off(i - DMA_LEAD).wrapping_sub(o0);
        // far enough on: every later event is fine too
        if (d as u64) << 5 >= end {
            break;
        }
        // (i - k) × r <= d  ⇔  k >= i - d × 32 / r
        let q = sio_udiv(d << 5, r_x32).0;
        if i > q && i - q > k {
            k = i - q;
        }
    }
    k.min(n)
}

/// Writes one DO event (2 words) to the PIO FIFO if `deadline` (TIMER us) has not passed.
#[unsafe(link_section = ".data.ram_func")]
#[inline(never)]
fn ram_push_before(deadline: u32, fifo: *mut u32, w0: u32, w1: u32) -> bool {
    let now = unsafe { core::ptr::read_volatile(TIMERAWL) };
    if now.wrapping_sub(deadline) as i32 > 0 {
        return false;
    }
    unsafe {
        fifo.write_volatile(w0);
        fifo.write_volatile(w1);
    }
    true
}

/// DO levels (bit n = DO n) of a DO PIO word (`do_word`): open-drain bits are high when released.
#[inline(always)]
const fn word_levels(w: u32, od: u32) -> u32 {
    let (pins, dirs) = (w & 0xFF, (w >> 8) & 0xFF);
    (pins & !od | !dirs & od) & 0xFF
}

/// Merges a DO change into the sequence the DMA is playing (`n` events in `play`): from the first
/// event at or after tick `t` (low 32 bits) that the DMA has not fetched yet, the bits in `mask`
/// become `levels`. Returns that event's index, or `u32::MAX` when there is none (the change then
/// waits for the end of the sequence). In RAM with interrupts off: a flash stall here would let
/// the DMA overtake the patching.
#[unsafe(link_section = ".data.ram_func")]
#[inline(never)]
fn ram_merge_seq(play: *mut u32, n: u32, t: u32, mask: u32, levels: u32, od: u32, patch: bool) -> u32 {
    let read = unsafe { ((DMA_BASE + SEQ_DMA_CH * 0x40) as *const u32).read_volatile() };
    // next word the DMA reads; the event it is in (or the next one) may be under way: skip one more
    let word = read.wrapping_sub(play as u32) / 4;
    let mut i = word.div_ceil(2) + 1;
    unsafe {
        while i < n && (!play.add(2 * i as usize).read_volatile()).wrapping_sub(t) as i32 <= -1 {
            i += 1;
        }
        if i >= n {
            return u32::MAX;
        }
        // nothing to write when these bits already have these levels to the end (an earlier
        // merge). Only the events near the DMA here; the caller does the rest.
        if patch {
            ram_patch_seq(play, i, (i + MERGE_NEAR).min(n), mask, levels, od);
        }
        i
    }
}

/// Events written by ram_merge_seq itself (interrupts off): the DMA is at most a few events
/// ahead of the PIO, so the rest cannot be reached while it is written.
const MERGE_NEAR: u32 = 16;

/// The bits in `mask` become `levels` in the play events `from..to`.
#[unsafe(link_section = ".data.ram_func")]
#[inline(never)]
fn ram_patch_seq(play: *mut u32, from: u32, to: u32, mask: u32, levels: u32, od: u32) {
    for i in from..to {
        unsafe {
            let p = play.add(2 * i as usize + 1);
            let lv = word_levels(p.read_volatile(), od) & !mask | levels & mask;
            p.write_volatile((lv & !od) | ((!od | (od & !lv)) & 0xFF) << 8);
        }
    }
}

/// Starts DMA channel `ch` (already idle) if `deadline` (TIMER us) has not passed.
#[unsafe(link_section = ".data.ram_func")]
#[inline(never)]
fn ram_start_dma_before(deadline: u32, ch: usize, read: u32, write: u32, count: u32, ctrl: u32) -> bool {
    let now = unsafe { core::ptr::read_volatile(TIMERAWL) };
    if now.wrapping_sub(deadline) as i32 > 0 {
        return false;
    }
    let regs = (DMA_BASE + ch * 0x40) as *mut u32;
    unsafe {
        regs.write_volatile(read);
        regs.add(1).write_volatile(write);
        regs.add(2).write_volatile(count);
        regs.add(3).write_volatile(ctrl);
    }
    true
}

fn abort_dma(ch: usize) {
    let dma = unsafe { &*pac::DMA::ptr() };
    let mask = 1u32 << ch;
    dma.chan_abort().write(|w| unsafe { w.bits(mask) });
    while dma.chan_abort().read().bits() & mask != 0 {}
}

fn dma_busy(ch: usize) -> bool {
    let dma = unsafe { &*pac::DMA::ptr() };
    dma.ch(ch).ch_ctrl_trig().read().busy().bit_is_set()
}
