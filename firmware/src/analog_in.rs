// AD の入力（FPGA の SPI フレーム → 10 kS/s のサンプル → AD のトリガと PC へのブロック）。core1。
//
// core1 の TIMER_IRQ_2（ALARM2、100 µs ごと。core0 の RTIC は使わない割り込みで、core1 の NVIC
// だけで有効にする）が、届いたフレームを処理する。USB のループ（フラッシュ上の usb-device、
// 送るものが多いと長い）の途中でも割り込むので、AD のトリガは USB の処理を待たない。core0 は
// DI と出力だけになり、AD の処理（core0 の 2〜3 割）を待たない。
//
// - 状態（`AnalogIn`）は両コアで共有し、RP2040 のハードウェアスピンロック（SPINLOCK_AD）で守る。
//   core0 が触るのは計測の開始・停止・再起動・ステータス・ルールの設定のときだけ。
// - AD のルールは core1 のエンジン（写し）で判定する。ルールの設定とアームは core0 が両方に入れる。
//   ルールの DI の条件は、core1 がピンの今の値を読んで見る（サンプルの時刻の値ではない。最大
//   100 µs ほどずれる）。
// - 発火した出力は AD_ACTIONS で core0 へ渡し、SIO の FIFO に 1 語書いて core0 の割り込み
//   （SIO_IRQ_PROC0、`app::ad_actions`）で出力の予約に入れる。
// - AD のブロックと発火の通知（TriggerFired）は AN_TX に積み、core1 がそのまま USB へ送る。
//   AN_TX に積むのはスピンロックを持っているときだけ（書き手が1つになる）。
//
// フレームは PIO1 SM1 が 20 µs ごとに FPGA とやり取りし、DMA ch1 が MISO を AN_RING へ書く
// （フレームの番号から tick が決まる）。ANALOG_DECIM（5）フレームを足して 1 サンプル。

use core::ptr::{addr_of, addr_of_mut};
use core::sync::atomic::{AtomicU32, Ordering};

use rp2040_hal::pac::{self, interrupt};

use replyzer_protocol::analog::{self, ANALOG_DECIM, Accumulator};
use replyzer_protocol::msg::{ANALOG_BLOCK_HEADER, ANALOG_SAMPLE_BYTES, overflow, ty};
use replyzer_protocol::trigger::{Action, Engine, Rule, RuleMask};
use replyzer_protocol::{MAX_PAYLOAD, mul32x32};

use crate::core0::dma_trans_count;
use crate::timebase::{TIMERAWL, sio_udiv, timer_now_us};
use crate::xcore::{ByteQueue, Queue};

// ADフレーム受信リング: 2048ワード(8KiB) = 1024フレーム = 20ms分。
pub(crate) const AN_RING_LEN: usize = 2048;
pub(crate) const AN_RING_BITS: u8 = 13;
#[repr(C, align(8192))]
pub(crate) struct AnRing(pub [u32; AN_RING_LEN]);
pub(crate) static mut AN_RING: AnRing = AnRing([0; AN_RING_LEN]);

/// Frames per call at most (a backlog is worked off over the next loops).
const FRAMES_PER_POLL: u32 = 64;
const MAX_SAMPLES: usize = (FRAMES_PER_POLL / ANALOG_DECIM) as usize + 1;
/// A block is sent at the latest after this time (the PC's display).
const FLUSH_US: u64 = 10_000;

/// core1 → core0: outputs of the AD rules that fired (tick, action).
pub static AD_ACTIONS: Queue<(u64, Action), 32> = Queue::new();
/// core1's own payloads to the PC (AD blocks, TriggerFired of the AD rules).
pub static AN_TX: ByteQueue<4096> = ByteQueue::new();
/// sigrok mode: the samples go to the session (core0) through this queue.
pub static SR_AD: Queue<(u64, [u16; 2]), 64> = Queue::new();

static mut ANALOG: AnalogIn = AnalogIn::new();

/// RP2040 hardware spinlock for `ANALOG` (31 is the HAL's critical section).
const SPINLOCK_AD: usize = 0xD000_0100 + 4 * 8;

/// At start-up, before core1 runs: the spinlock free (a lock held at a reset may stay held).
pub fn init_lock() {
    unsafe { core::ptr::write_volatile(SPINLOCK_AD as *mut u32, 1) };
}

/// core0: `f` on the AD state (waits while core1 works on it: up to a few tens of µs).
pub fn with<R>(f: impl FnOnce(&mut AnalogIn) -> R) -> R {
    while unsafe { core::ptr::read_volatile(SPINLOCK_AD as *const u32) } == 0 {}
    let r = f(unsafe { &mut *addr_of_mut!(ANALOG) });
    unsafe { core::ptr::write_volatile(SPINLOCK_AD as *mut u32, 1) };
    r
}

/// The AD interrupt runs this often. A sample is complete after its 5th frame (100 µs) and
/// stamped at the middle of them: every 100 µs, a sample waited up to 100 µs more for the
/// interrupt (the AD trigger was seen 100-250 µs after its time). The work is the same.
const TICK_US: u32 = 25;
/// When core0 has the lock: again this much later.
const RETRY_US: u32 = 10;
/// TIMER µs of the next AD interrupt (core1 only).
static NEXT_US: AtomicU32 = AtomicU32::new(0);

const TIMER_ALARM2: *mut u32 = 0x4005_4018 as *mut u32;
const TIMER_INTR: *mut u32 = 0x4005_4034 as *mut u32;
const TIMER_INTE_SET: *mut u32 = (0x4005_4038 + 0x2000) as *mut u32;

/// ALARM2 at TIMER µs `at` (a time that has passed pends the interrupt: the alarm compares for
/// equality and would wait 71 minutes).
#[inline(always)]
fn arm_alarm2(at: u32) {
    unsafe { TIMER_ALARM2.write_volatile(at) };
    let now = unsafe { core::ptr::read_volatile(TIMERAWL) };
    if now.wrapping_sub(at) as i32 >= 0 {
        cortex_m::peripheral::NVIC::pend(pac::Interrupt::TIMER_IRQ_2);
    }
}

/// core1, once at its start: the AD interrupt (ALARM2 → TIMER_IRQ_2) on this core's NVIC.
pub fn core1_irq_init() {
    let now = unsafe { core::ptr::read_volatile(TIMERAWL) };
    NEXT_US.store(now.wrapping_add(TICK_US), Ordering::Relaxed);
    unsafe {
        TIMER_INTE_SET.write_volatile(1 << 2);
        cortex_m::peripheral::NVIC::unmask(pac::Interrupt::TIMER_IRQ_2);
        cortex_m::interrupt::enable();
    }
    arm_alarm2(NEXT_US.load(Ordering::Relaxed));
}

/// The AD interrupt (core1 only: core0 leaves it masked).
#[interrupt]
fn TIMER_IRQ_2() {
    core1_tick();
}

/// The AD work: the next interrupt, then the frames that came in (only this handler touches
/// the AD state on core1, so the lock cannot be held by the code it interrupts).
#[unsafe(link_section = ".data.ram_func")]
#[inline(never)]
fn core1_tick() {
    unsafe { TIMER_INTR.write_volatile(1 << 2) };
    let now = unsafe { core::ptr::read_volatile(TIMERAWL) };
    if unsafe { core::ptr::read_volatile(SPINLOCK_AD as *const u32) } == 0 {
        // core0 has it (start / stop / status): soon again
        arm_alarm2(now.wrapping_add(RETRY_US));
        return;
    }
    let mut next = NEXT_US.load(Ordering::Relaxed).wrapping_add(TICK_US);
    // late (a long lock or interrupts held off): not a burst of runs to catch up
    if (next.wrapping_sub(now) as i32) < 20 {
        next = now.wrapping_add(TICK_US);
    }
    NEXT_US.store(next, Ordering::Relaxed);
    let a = unsafe { &mut *addr_of_mut!(ANALOG) };
    if a.running {
        a.poll();
    }
    unsafe { core::ptr::write_volatile(SPINLOCK_AD as *mut u32, 1) };
    arm_alarm2(next);
}

pub struct AnalogIn {
    running: bool,
    sigrok: bool,
    /// frame period and AD sample period in ticks (period 0 = AD not recorded; the AD rules
    /// still get the samples)
    ft: u32,
    period: u32,
    /// 読んだワード数（DMAの書き込み総数と比較）
    read_total: u32,
    /// 次に読むフレームの番号（計測開始=0）
    frame_index: u64,
    acc: Accumulator,
    /// Centre tick of the first frame in `acc`.
    group_first: u64,
    buf: [u8; MAX_PAYLOAD],
    len: usize,
    block_us: u64,
    /// 現在のブロックで次に来るべきtick
    expect: u64,
    /// Status counters of this capture
    pub dropped: u32,
    pub overflow: u8,
    /// The AD rules (a copy of the rules core0 has; only the AD ones are checked here)
    engine: Engine,
}

impl AnalogIn {
    pub const fn new() -> Self {
        Self {
            running: false,
            sigrok: false,
            ft: 1,
            period: 0,
            read_total: 0,
            frame_index: 0,
            acc: Accumulator::new(),
            group_first: 0,
            buf: [0; MAX_PAYLOAD],
            len: 0,
            block_us: 0,
            expect: 0,
            dropped: 0,
            overflow: 0,
            engine: Engine::new(),
        }
    }

    /// The frame DMA was restarted (frame 0 = the new tick 0).
    pub fn restarted(&mut self) {
        self.read_total = 0;
        self.frame_index = 0;
        self.acc.reset();
    }

    /// A capture starts: AD recorded when `period` > 0; `sigrok`: the samples go to SR_AD.
    pub fn start(&mut self, ft: u32, period: u32, sigrok: bool) {
        self.ft = ft;
        self.period = period;
        self.sigrok = sigrok;
        self.len = 0;
        self.dropped = 0;
        self.overflow = 0;
        self.engine.reset();
        self.running = true;
    }

    /// The capture stops: what is left goes to the PC.
    pub fn stop(&mut self) {
        if self.running {
            self.flush();
        }
        self.running = false;
    }

    // ---- the AD rules (core0 keeps them in step with its own engine) ----

    pub fn set_rule(&mut self, i: usize, rule: Option<Rule>) {
        self.engine.set_rule(i, rule);
    }

    pub fn arm(&mut self, mask: RuleMask) {
        self.engine.arm(mask);
    }

    /// (armed, AD rules): a `once` AD rule disarms only here.
    pub fn armed(&self) -> (RuleMask, RuleMask) {
        (self.engine.armed(), self.engine.ad_rules())
    }

    /// SPIフレームのMISOをAN_RINGから読み、足し込んでADサンプルにする。
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn poll(&mut self) {
        let ft = self.ft;
        let (period, decim) = (self.period, ANALOG_DECIM);
        let written = u32::MAX.wrapping_sub(dma_trans_count(1));
        let mut avail = written.wrapping_sub(self.read_total) & !1;
        if avail < 2 {
            return;
        }
        if avail as usize > AN_RING_LEN * 3 / 4 {
            let keep = (AN_RING_LEN / 2) as u32;
            let lost_frames = (avail - keep) / 2;
            self.frame_index += lost_frames as u64;
            self.read_total = written.wrapping_sub(keep) & !1;
            self.acc.reset();
            avail = keep;
            self.dropped = self.dropped.saturating_add(lost_frames);
            self.overflow |= overflow::ANALOG;
        }
        let frames = (avail / 2).min(FRAMES_PER_POLL);
        if period == 0 && !self.engine.wants_ad() {
            // AD off and no AD trigger: only keep the frame count
            self.read_total = self.read_total.wrapping_add(frames * 2);
            self.frame_index += frames as u64;
            self.acc.reset();
            return;
        }
        // the DI levels the AD rules' qualifiers see: the pins now (DI = GPIO22..29)
        let di = unsafe { (core::ptr::read_volatile(0xD000_0004 as *const u32) >> 22) as u8 };
        self.engine.set_di_levels(di);
        let ring = addr_of!(AN_RING) as *const u32;
        let mut samples = [(0u64, [0u16; 2]); MAX_SAMPLES];
        let mut ns = 0usize;
        let mut fired = [(0usize, 0u64); 16];
        let mut nf = 0usize;
        for _ in 0..frames {
            let i0 = self.read_total as usize & (AN_RING_LEN - 1);
            let (w0, w1) = unsafe { (core::ptr::read_volatile(ring.add(i0)), core::ptr::read_volatile(ring.add(i0 + 1))) };
            self.read_total = self.read_total.wrapping_add(2);
            let k = self.frame_index;
            self.frame_index += 1;
            if k == 0 {
                continue; // 最初の窓はFPGAリセットからの残り
            }
            // a frame only adds to the sums (the conversion is once per sample)
            let first = self.acc.frames() == 0;
            if !self.acc.push(&analog::parse_miso(w0, w1)) {
                continue;
            }
            if first {
                // sinc2の中心は1つ前のCS立下り
                self.group_first = mul32x32((k - 1) as u32, ft);
            }
            if self.acc.frames() < decim {
                continue;
            }
            let Some(v) = self.acc.take(|n, d| sio_udiv(n, d).0) else { continue };
            // 平均の時刻はグループの中央（等間隔を保つため切り捨てで一定オフセット）
            let tick = self.group_first + ((decim - 1) * ft / 2) as u64;
            // AD rules on the samples (10 kS/s)
            self.engine.ad(tick, v, &mut |i, t| {
                if nf < fired.len() {
                    fired[nf] = (i, t);
                    nf += 1;
                }
            });
            if period != 0 && ns < MAX_SAMPLES {
                samples[ns] = (tick, v);
                ns += 1;
            }
        }
        if nf > 0 {
            for &(i, t) in &fired[..nf] {
                self.fire(i, t);
            }
            ring_core0();
        }
        let now_us = timer_now_us();
        for &(tick, v) in &samples[..ns] {
            self.push(tick, v, now_us);
        }
        if self.len > 0 && now_us - self.block_us > FLUSH_US {
            self.flush();
        }
    }

    /// An AD rule fired: TriggerFired to the PC, its outputs to core0.
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn fire(&mut self, rule: usize, tick: u64) {
        if !self.sigrok {
            let mut m = [0u8; 10];
            m[0] = ty::TRIGGER_FIRED;
            m[1] = rule as u8;
            m[2..].copy_from_slice(&tick.to_le_bytes());
            let _ = AN_TX.push(&m);
        }
        let n = self.engine.rule(rule).map_or(0, |r| r.n_steps as usize);
        for k in 0..n {
            let Some(s) = self.engine.rule(rule).and_then(|r| r.steps.get(k).copied()) else { break };
            if !AD_ACTIONS.push((tick + s.offset as u64, s.action)) {
                // core0 counts it as late when the outputs cannot take it; here it is lost
                self.dropped = self.dropped.saturating_add(1);
            }
        }
    }

    /// ADサンプルをブロックへ積む。等間隔が崩れたら（取りこぼし後）新しいブロックにする。
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn push(&mut self, tick: u64, v: [u16; 2], now_us: u64) {
        if self.sigrok {
            if !SR_AD.push((tick, v)) {
                self.dropped = self.dropped.saturating_add(1);
            }
            return;
        }
        if self.len > 0 && (tick != self.expect || self.len + ANALOG_SAMPLE_BYTES > MAX_PAYLOAD) {
            self.flush();
        }
        if self.len == 0 {
            self.buf[0] = ty::ANALOG_BLOCK;
            self.buf[1..9].copy_from_slice(&tick.to_le_bytes());
            self.buf[9..13].copy_from_slice(&self.period.to_le_bytes());
            self.len = ANALOG_BLOCK_HEADER;
            self.block_us = now_us;
        }
        let at = self.len;
        self.buf[at..at + 2].copy_from_slice(&v[0].to_le_bytes());
        self.buf[at + 2..at + 4].copy_from_slice(&v[1].to_le_bytes());
        self.len += ANALOG_SAMPLE_BYTES;
        self.expect = tick + self.period as u64;
    }

    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn flush(&mut self) {
        if self.len <= ANALOG_BLOCK_HEADER {
            self.len = 0;
            return;
        }
        let samples = ((self.len - ANALOG_BLOCK_HEADER) / ANALOG_SAMPLE_BYTES) as u32;
        if !AN_TX.push(&self.buf[..self.len]) {
            self.dropped = self.dropped.saturating_add(samples);
            self.overflow |= overflow::USB;
        }
        self.len = 0;
    }
}

// ---- core1 → core0 doorbell (SIO FIFO) ----------------------------------------------------------

const SIO_FIFO_ST: *mut u32 = 0xD000_0050 as *mut u32;
const SIO_FIFO_WR: *mut u32 = 0xD000_0054 as *mut u32;
const SIO_FIFO_RD: *const u32 = 0xD000_0058 as *const u32;

/// core1: wake core0's AD action task (one word into the inter-core FIFO; a full FIFO means
/// core0 is about to read anyway).
#[inline(always)]
fn ring_core0() {
    if unsafe { core::ptr::read_volatile(SIO_FIFO_ST) } & 2 != 0 {
        unsafe { core::ptr::write_volatile(SIO_FIFO_WR, 1) };
        cortex_m::asm::sev();
    }
}

/// core0, in the SIO interrupt: empties the FIFO and clears its error flags.
#[inline(always)]
pub fn ack_core1() {
    unsafe {
        while core::ptr::read_volatile(SIO_FIFO_ST) & 1 != 0 {
            let _ = core::ptr::read_volatile(SIO_FIFO_RD);
        }
        core::ptr::write_volatile(SIO_FIFO_ST, 0xFF);
    }
}

