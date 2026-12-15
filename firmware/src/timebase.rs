// µs (RP2040 TIMER) ⇔ capture ticks, and the low-level helpers both the measurement (core0 task,
// priority 1) and the outputs (TIMER alarm task, priority 2) use.
//
// tick_hz = 10 MHz / div, so ticks = µs × 10 / div. These run many times per loop, so they use
// no 64-bit multiply or divide (calls into flash on the M0+): differences against `anchor`
// stay below 2^32 and the 32-bit division is the SIO hardware divider.

use core::cell::Cell;

pub(crate) const TIMERAWL: *const u32 = 0x4005_4028 as *const u32;
const TIMERAWH: *const u32 = 0x4005_4024 as *const u32;

/// An event must be in the PIO FIFO this long before its time (the PIO takes it in).
pub(crate) const DO_GUARD_US: u64 = 3;

/// Time base of a capture. Each task keeps its own copy (the anchor moves on by itself).
#[derive(Clone)]
pub(crate) struct TimeBase {
    pub t_start_us: u64,
    /// PIO divider of the running capture (tick = div / 10 µs) and the analog frame in ticks.
    pub div: u32,
    pub ft: u32,
    /// 1e9 / div (ticks per 100 s) and 4e8 / div (longest tick span for `tick_deadline_us`).
    step_ticks: u64,
    span_ticks: u64,
    /// A point (TIMER µs, tick) moved forward in whole 100 s steps.
    anchor: Cell<(u64, u64)>,
}

impl TimeBase {
    pub const fn new() -> Self {
        Self { t_start_us: 0, div: 1, ft: 1, step_ticks: 1_000_000_000, span_ticks: 400_000_000, anchor: Cell::new((0, 0)) }
    }

    /// A new capture (PIOs started at `t_start_us`, divider `div`, frame `ft` ticks).
    pub fn set(&mut self, div: u32, ft: u32, t_start_us: u64) {
        self.div = div;
        self.ft = ft;
        self.step_ticks = 1_000_000_000 / div as u64;
        self.span_ticks = 400_000_000 / div as u64;
        self.t_start_us = t_start_us;
        self.anchor.set((t_start_us, 0));
    }

    /// Capture tick at TIMER µs `us` (not before the capture start).
    #[inline(always)]
    pub fn us_to_tick_abs(&self, us: u64) -> u64 {
        const STEP_US: u64 = 100_000_000; // 100 s: × 10 still fits 32 bits
        let (mut a_us, mut a_tick) = self.anchor.get();
        if us < a_us {
            // before the anchor (an old time): the slow way
            return slow_us_to_tick(us.saturating_sub(self.t_start_us), self.div);
        }
        if us - a_us >= STEP_US {
            while us - a_us >= STEP_US {
                a_us += STEP_US;
                a_tick += self.step_ticks; // exact for every divider
            }
            self.anchor.set((a_us, a_tick));
        }
        a_tick + sio_udiv((us - a_us) as u32 * 10, self.div).0 as u64
    }

    /// 現在tickの推定（TIMER 1µs分解能）。
    #[inline(always)]
    pub fn now_tick(&self) -> u64 {
        self.us_to_tick_abs(timer_now_us())
    }

    /// A duration (up to minutes) in ticks.
    #[inline(always)]
    pub fn us_to_ticks(&self, us: u64) -> u64 {
        sio_udiv(us.min(400_000_000) as u32 * 10, self.div).0 as u64
    }

    /// Microsecond (TIMER low word) by which an event at `tick` must be in the PIO FIFO.
    #[inline(always)]
    pub fn tick_deadline_us(&self, tick: u64) -> u32 {
        // TIMER µs of `tick` = anchor + (tick - anchor tick) × div / 10
        let (a_us, a_tick) = self.anchor.get();
        let us = match tick.checked_sub(a_tick) {
            Some(d) if d <= self.span_ticks => a_us + sio_udiv(d as u32 * self.div, 10).0 as u64,
            _ => self.t_start_us + slow_tick_to_us(tick, self.div),
        };
        us.saturating_sub(DO_GUARD_US) as u32
    }
}

/// Rare paths of the time conversions (64-bit math: calls into flash).
#[cold]
#[inline(never)]
fn slow_us_to_tick(el_us: u64, div: u32) -> u64 {
    el_us * 10 / div as u64
}

#[cold]
#[inline(never)]
fn slow_tick_to_us(tick: u64, div: u32) -> u64 {
    tick * div as u64 / 10
}

/// TIMER (µs, 64 bit) from the raw registers: high, low, high again until stable.
#[inline(always)]
pub(crate) fn timer_now_us() -> u64 {
    unsafe {
        loop {
            let hi = core::ptr::read_volatile(TIMERAWH);
            let lo = core::ptr::read_volatile(TIMERAWL);
            if core::ptr::read_volatile(TIMERAWH) == hi {
                return (hi as u64) << 32 | lo as u64;
            }
        }
    }
}

/// `n / d` and `n % d` with the SIO hardware divider of this core (8 cycles). Interrupts are
/// held off, and a division under way (the HAL's `/`, interrupted by us: DIV_CSR.DIRTY) is saved
/// and restored the way the HAL's own routines do, so this may run in an interrupt handler.
#[inline(always)]
pub(crate) fn sio_udiv(n: u32, d: u32) -> (u32, u32) {
    const SIO: usize = 0xD000_0000;
    let r = |o: usize| unsafe { core::ptr::read_volatile((SIO + o) as *const u32) };
    let w = |o: usize, v: u32| unsafe { core::ptr::write_volatile((SIO + o) as *mut u32, v) };
    cortex_m::interrupt::free(|_| {
        let dirty = r(0x078) & 2 != 0; // DIV_CSR
        let saved = if dirty {
            // a result may still be under way: 8 cycles
            for _ in 0..4 {
                cortex_m::asm::nop();
            }
            // quotient last (reading it clears DIRTY; it is restored below anyway)
            Some((r(0x060), r(0x064), r(0x074), r(0x070)))
        } else {
            None
        };
        w(0x060, n); // DIV_UDIVIDEND
        w(0x064, d); // DIV_UDIVISOR
        // 8 cycles until the result is ready
        cortex_m::asm::nop();
        cortex_m::asm::nop();
        cortex_m::asm::nop();
        cortex_m::asm::nop();
        cortex_m::asm::nop();
        cortex_m::asm::nop();
        cortex_m::asm::nop();
        cortex_m::asm::nop();
        let rem = r(0x074); // DIV_REMAINDER
        let q = r(0x070); // DIV_QUOTIENT (read last)
        if let Some((dd, ds, rr, qq)) = saved {
            w(0x060, dd);
            w(0x064, ds);
            w(0x074, rr);
            w(0x070, qq);
        }
        (q, rem)
    })
}
