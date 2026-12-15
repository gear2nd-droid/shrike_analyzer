// core0 ⇔ core1 の受け渡し（書き手1・読み手1のロックなしキュー）。
//
// - TX:  core0（計測・出力。RTIC）→ core1（USB）。送信するペイロードをそのまま積む。
//        CRC/COBSとUSBへの書き出しはcore1が行う。
// - CMD: core1 → core0。解読済みのPCコマンド。
//
// M0+ には比較交換命令がないが、書き手と読み手がそれぞれ1つなら、
// 位置（累計バイト数・累計個数）のアトミックな読み書き（Acquire/Release = DMB）だけで足りる。
use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use replyzer_protocol::msg::HostMsg;

/// 可変長レコード（[長さ u16 LE][データ]）のリング。N は2のべき乗。
pub struct ByteQueue<const N: usize> {
    buf: UnsafeCell<[u8; N]>,
    /// 書き込んだ累計バイト数（書き手だけが更新）
    head: AtomicUsize,
    /// 読み出した累計バイト数（読み手だけが更新）
    tail: AtomicUsize,
}

// 書き手・読み手が各1つという使い方の約束のもとで共有する。
unsafe impl<const N: usize> Sync for ByteQueue<N> {}

impl<const N: usize> ByteQueue<N> {
    pub const fn new() -> Self {
        assert!(N.is_power_of_two());
        Self { buf: UnsafeCell::new([0; N]), head: AtomicUsize::new(0), tail: AtomicUsize::new(0) }
    }

    /// 書き手: 1レコード積む。入らなければ何もせず false。RAM に置く（バイトごとのループ）。
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    pub fn push(&self, data: &[u8]) -> bool {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        let need = 2 + data.len();
        if data.len() > u16::MAX as usize || N - head.wrapping_sub(tail) < need {
            return false;
        }
        let p = self.buf.get() as *mut u8;
        let len = (data.len() as u16).to_le_bytes();
        for (i, &b) in len.iter().chain(data).enumerate() {
            // 読み手は head を見るまでこの範囲を読まない
            unsafe { p.add(head.wrapping_add(i) & (N - 1)).write_volatile(b) };
        }
        self.head.store(head.wrapping_add(need), Ordering::Release);
        true
    }

    /// 読み手: 1レコードを out に取り出して長さを返す。out に入らないレコードは捨てる（Some(0)）。
    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    pub fn pop(&self, out: &mut [u8]) -> Option<usize> {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        let p = self.buf.get() as *const u8;
        let at = |i: usize| unsafe { p.add(tail.wrapping_add(i) & (N - 1)).read_volatile() };
        let len = u16::from_le_bytes([at(0), at(1)]) as usize;
        let n = if len <= out.len() {
            for (i, o) in out[..len].iter_mut().enumerate() {
                *o = at(2 + i);
            }
            len
        } else {
            0
        };
        self.tail.store(tail.wrapping_add(2 + len), Ordering::Release);
        Some(n)
    }
}

/// 固定長要素のリング。N は2のべき乗。
pub struct Queue<T: Copy, const N: usize> {
    buf: UnsafeCell<[MaybeUninit<T>; N]>,
    head: AtomicUsize,
    tail: AtomicUsize,
}

unsafe impl<T: Copy + Send, const N: usize> Sync for Queue<T, N> {}

impl<T: Copy, const N: usize> Queue<T, N> {
    pub const fn new() -> Self {
        assert!(N.is_power_of_two());
        Self { buf: UnsafeCell::new([MaybeUninit::uninit(); N]), head: AtomicUsize::new(0), tail: AtomicUsize::new(0) }
    }

    pub fn push(&self, v: T) -> bool {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if head.wrapping_sub(tail) >= N {
            return false;
        }
        unsafe { (*self.buf.get())[head & (N - 1)].as_mut_ptr().write_volatile(v) };
        self.head.store(head.wrapping_add(1), Ordering::Release);
        true
    }

    pub fn pop(&self) -> Option<T> {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        let v = unsafe { (*self.buf.get())[tail & (N - 1)].as_ptr().read_volatile() };
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        Some(v)
    }
}

// ---- フラッシュ書き込み中の core1 の待機（calib.rs） ----
//
// core0 が PARK_REQ = 1 にする → core1 はループの先頭で気付き、RAM 上の park_core1 に入って
// PARKED = 1 にし、PARK_REQ が 0 に戻るまで回る。待っている間は命令もデータもフラッシュに触らない。

/// core1 のループの周回数（core0 が core1 の停止を見つけるため。crash.rs / main.rs の Alive）。
pub static CORE1_BEAT: AtomicU32 = AtomicU32::new(0);

/// core0 → core1: クラッシュの記録の自己テスト。1 で core1 のループを止める。
pub static HANG_CORE1: AtomicU32 = AtomicU32::new(0);

/// core0 → core1: 待機の要求（0 / 1）。
pub static PARK_REQ: AtomicU32 = AtomicU32::new(0);
/// core1 → core0: 待機中（0 / 1）。
pub static PARKED: AtomicU32 = AtomicU32::new(0);

/// core1: PARK_REQ が立っていれば、下がるまで RAM 上で待つ。
pub fn park_core1_if_requested() {
    if PARK_REQ.load(Ordering::Acquire) != 0 {
        // ポインタはここ（フラッシュ上）で取っておき、待つ部分は RAM の関数だけで済ませる
        unsafe { park_in_ram(PARK_REQ.as_ptr(), PARKED.as_ptr()) };
    }
}

/// デバッグビルドでも呼び出しが残らないよう、全部 asm で書く（関数本体は .data = RAM）。
/// core1 は割り込みを使わないが、念のため待つ間は止める（PRIMASK を戻す）。
#[inline(never)]
#[unsafe(link_section = ".data.ram_func")]
unsafe fn park_in_ram(req: *const u32, ack: *mut u32) {
    unsafe {
        core::arch::asm!(
            "mrs {pm}, PRIMASK",
            "cpsid i",
            "movs {t}, #1",
            "dmb",
            "str {t}, [{ack}]",
            "2:",
            "ldr {t}, [{req}]",
            "cmp {t}, #0",
            "bne 2b",
            "dmb",
            "str {t}, [{ack}]",
            "msr PRIMASK, {pm}",
            req = in(reg) req,
            ack = in(reg) ack,
            t = out(reg) _,
            pm = out(reg) _,
        );
    }
}

/// core0 → core1: 送信ペイロード（32KiB。旧 UsbIo の送信リングと同じ大きさ）。
pub static TX: ByteQueue<32768> = ByteQueue::new();
/// core1 → core0: PCコマンド。
pub static CMD: Queue<HostMsg, 16> = Queue::new();
/// core1 → core0: sigrok 互換モードの受信バイト（枠なし。コマンドは core0 が解読する）。
pub static RXB: ByteQueue<1024> = ByteQueue::new();
