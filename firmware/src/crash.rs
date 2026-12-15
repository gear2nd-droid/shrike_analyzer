// クラッシュの記録と自動リセット。
//
// - パニック（両コア）・ハードフォールト（両コア）・core1 の停止を記録して、ウォッチドッグでチップを
//   リセットする（USB が切れたままにならない）。core0 が止まったときはウォッチドッグがリセットする。
// - 記録の置き場所:
//   * ウォッチドッグの SCRATCH0〜3（リセットで消えない）: 種類・コア・PC・LR・起動からの時間
//     （SCRATCH4〜7 はブート ROM が使うので使わない）
//   * RAM の .uninit（起動時に初期化されない）: パニックの文章。CRC で確かめる
// - 起動時に `take_at_boot` が記録を読んで消し、この起動の間は HelloAck で PC に返す。
use core::fmt::Write;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, Ordering};

use replyzer_protocol::frame::crc16;
use replyzer_protocol::msg::{CRASH_MSG, CrashInfo, crash};
use rp2040_hal::pac;

/// SCRATCH0 = MAGIC | kind。
const MAGIC: u32 = 0x525A_4300; // "RZC"

/// パニックの文章: [長さ u16][CRC u16][文章]。
#[unsafe(link_section = ".uninit.CRASH_MSG")]
static mut MSG: MaybeUninit<[u8; 4 + CRASH_MSG]> = MaybeUninit::uninit();

/// 前回のクラッシュ（起動時に1回だけ書く。core0 だけが読む）。
static mut LAST: Option<CrashInfo> = None;

/// 記録中（パニックの中でさらにパニックしたら、記録せずにすぐリセットする）。
static RECORDING: AtomicBool = AtomicBool::new(false);

fn wd() -> &'static pac::watchdog::RegisterBlock {
    unsafe { &*pac::WATCHDOG::ptr() }
}

fn now_ms() -> u32 {
    // TIMER は 1 µs（起動時にウォッチドッグの tick を 1 µs にしている）
    let us = unsafe { (*pac::TIMER::ptr()).timerawl().read().bits() };
    us / 1000
}

pub fn core_id() -> u8 {
    unsafe { (*pac::SIO::ptr()).cpuid().read().bits() as u8 }
}

/// 起動時に1回（core1 の起動前）: 前回の記録を読んで消す。
pub fn take_at_boot() {
    let w = wd();
    let s0 = w.scratch0().read().bits();
    let timeout = w.reason().read().timer().bit_is_set();
    let mut info = None;
    if s0 & 0xFFFF_FF00 == MAGIC {
        let mut c = CrashInfo {
            kind: s0 as u8,
            core: 0,
            pc: w.scratch1().read().bits(),
            lr: w.scratch2().read().bits(),
            uptime_ms: 0,
            msg_len: 0,
            msg: [0; CRASH_MSG],
        };
        let s3 = w.scratch3().read().bits();
        c.core = (s3 >> 31) as u8;
        c.uptime_ms = s3 & 0x7FFF_FFFF;
        // 文章（RAM が残っていて CRC が合うときだけ）
        let m = unsafe { &*core::ptr::addr_of!(MSG).cast::<[u8; 4 + CRASH_MSG]>() };
        let len = u16::from_le_bytes([m[0], m[1]]) as usize;
        if len <= CRASH_MSG && crc16(&m[4..4 + len]).to_le_bytes() == [m[2], m[3]] {
            c.msg[..len].copy_from_slice(&m[4..4 + len]);
            c.msg_len = len as u8;
        }
        info = Some(c);
    } else if timeout {
        // ウォッチドッグの時間切れ: core0 のループが回らなくなった
        info = Some(CrashInfo { kind: crash::WATCHDOG, core: 0, pc: 0, lr: 0, uptime_ms: 0, msg_len: 0, msg: [0; CRASH_MSG] });
    }
    w.scratch0().write(|x| unsafe { x.bits(0) });
    unsafe { *core::ptr::addr_of_mut!(LAST) = info };
    if let Some(c) = info {
        defmt::warn!("previous run crashed: kind {} core {} pc {:08x} lr {:08x} at {} ms", c.kind, c.core, c.pc, c.lr, c.uptime_ms);
    }
}

/// 前回のクラッシュ（HelloAck 用）。
pub fn last() -> Option<CrashInfo> {
    unsafe { *core::ptr::addr_of!(LAST) }
}

/// ウォッチドッグのリセットでも、周辺回路を全部リセットする（発振器は除く。pico-sdk と同じ）。
/// 起動時と、自分でリセットする前に設定する。
pub fn select_full_reset() {
    let psm = unsafe { &*pac::PSM::ptr() };
    // bit0 = ROSC, bit1 = XOSC は残す
    psm.wdsel().write(|w| unsafe { w.bits(0x0001_FFFF & !0b11) });
}

/// 記録してチップをリセットする。
pub fn record_and_reset(kind: u8, pc: u32, lr: u32, msg: &[u8]) -> ! {
    // M0+ に swap は無い。両コアが同時に来ることはまず無く、来ても記録が混ざるだけでリセットはする
    if !RECORDING.load(Ordering::Acquire) {
        RECORDING.store(true, Ordering::Release);
        let n = msg.len().min(CRASH_MSG);
        unsafe {
            let m = &mut *core::ptr::addr_of_mut!(MSG).cast::<[u8; 4 + CRASH_MSG]>();
            m[0..2].copy_from_slice(&(n as u16).to_le_bytes());
            m[2..4].copy_from_slice(&crc16(&msg[..n]).to_le_bytes());
            m[4..4 + n].copy_from_slice(&msg[..n]);
        }
        let w = wd();
        w.scratch1().write(|x| unsafe { x.bits(pc) });
        w.scratch2().write(|x| unsafe { x.bits(lr) });
        w.scratch3().write(|x| unsafe { x.bits((core_id() as u32) << 31 | now_ms() & 0x7FFF_FFFF) });
        w.scratch0().write(|x| unsafe { x.bits(MAGIC | kind as u32) });
    }
    reset_now()
}

/// ウォッチドッグを今すぐ発火させてチップをリセットする。
pub fn reset_now() -> ! {
    select_full_reset();
    wd().ctrl().modify(|_, w| w.trigger().set_bit());
    loop {
        cortex_m::asm::nop();
    }
}

/// 固定長のバッファに書く（あふれた分は捨てる）。
struct Buf {
    b: [u8; CRASH_MSG],
    n: usize,
}

impl Write for Buf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &c in s.as_bytes() {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        Ok(())
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    cortex_m::interrupt::disable();
    let mut b = Buf { b: [0; CRASH_MSG], n: 0 };
    if !RECORDING.load(Ordering::Acquire) {
        if let Some(l) = info.location() {
            let _ = write!(b, "{}:{}: ", l.file(), l.line());
        }
        let _ = write!(b, "{}", info.message());
        defmt::error!("panic (core {}): {=[u8]:a}", core_id(), b.b[..b.n]);
    }
    record_and_reset(crash::PANIC, 0, 0, &b.b[..b.n])
}

#[cortex_m_rt::exception]
unsafe fn HardFault(ef: &cortex_m_rt::ExceptionFrame) -> ! {
    record_and_reset(crash::HARD_FAULT, ef.pc(), ef.lr(), b"")
}
