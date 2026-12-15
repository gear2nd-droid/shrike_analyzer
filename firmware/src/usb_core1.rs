// core1: USB CDC の入出力（締め切りのない処理）。
//
// RTIC は core0 でしか動かないので、締め切りのある計測・出力は core0、USB は core1 に置く。
// USB は割り込みを使わず、このループでポーリングする。
// - 受信: フレームを解読し、コマンドを xcore::CMD へ
// - 送信: xcore::TX（core0）と analog_in::AN_TX（このコアの AD）のペイロードに CRC と COBS を付けて書き出す
// - AD: このコアの TIMER_IRQ_2（100 µs ごと、analog_in.rs）がフレームの足し込み、AD のトリガ、AD のブロック
use rp2040_hal as hal;

use replyzer_protocol::frame::{self, FrameReceiver};
use replyzer_protocol::msg::HostMsg;
use replyzer_protocol::{MAX_FRAME, MAX_PAYLOAD};
use static_cell::StaticCell;
use usb_device::{class_prelude::UsbBusAllocator, device::UsbDeviceState, prelude::*};
use usbd_serial::SerialPort;

use crate::xcore;

type Bus = hal::usb::UsbBus;

static USB_BUS: StaticCell<UsbBusAllocator<Bus>> = StaticCell::new();

/// core1 の本体。`bus` は core0 の init で作った USB コントローラ。
/// `raw`: sigrok 互換モード。枠（COBS/CRC）を付けずにそのまま流す。
pub fn run(bus: Bus, raw: bool) -> ! {
    // usb-device のアロケータはコア間で共有できない（Sync でない）ので、ここで作る。
    let alloc: &'static UsbBusAllocator<Bus> = USB_BUS.init(UsbBusAllocator::new(bus));
    let mut serial = SerialPort::new(alloc);
    // シリアル番号 = ボードの固有 ID（16進）。複数台をつないでも見分けられる。
    static mut SERIAL: [u8; 16] = [b'0'; 16];
    let serial_str: &'static str = unsafe {
        let s = &mut *core::ptr::addr_of_mut!(SERIAL);
        for (i, b) in crate::board_id().iter().enumerate() {
            let hex = b"0123456789ABCDEF";
            s[2 * i] = hex[(b >> 4) as usize];
            s[2 * i + 1] = hex[(b & 0xF) as usize];
        }
        core::str::from_utf8_unchecked(&*core::ptr::addr_of!(SERIAL))
    };
    let mut dev = UsbDeviceBuilder::new(alloc, UsbVidPid(replyzer_protocol::USB_VID, replyzer_protocol::USB_PID))
        .strings(&[StringDescriptors::default()
            .manufacturer("gear2nd")
            .product("Shrike Analyzer")
            .serial_number(serial_str)])
        .unwrap()
        .device_class(usbd_serial::USB_CLASS_CDC)
        .build();

    // AD (frames, AD rules, blocks) in this core's TIMER_IRQ_2: see analog_in.rs
    crate::analog_in::core1_irq_init();

    let mut rx = FrameReceiver::<{ MAX_FRAME + 16 }>::new();
    let mut payload = [0u8; MAX_PAYLOAD];
    let mut out = [0u8; MAX_FRAME];
    // 書き出し中のフレーム out[pos..len]
    let (mut pos, mut len) = (0usize, 0usize);
    let mut buf = [0u8; 64];

    loop {
        // core0 がフラッシュ（校正値）を書いている間は RAM 上で待つ
        xcore::park_core1_if_requested();
        // 自己テスト: ここで止まる（core0 が見つけてリセットする）
        while xcore::HANG_CORE1.load(core::sync::atomic::Ordering::Acquire) != 0 {
            cortex_m::asm::nop();
        }
        // 生きている印（core0 が見る）
        // （M0+ に fetch_add は無い。書くのは core1 だけ）
        let b = xcore::CORE1_BEAT.load(core::sync::atomic::Ordering::Relaxed);
        xcore::CORE1_BEAT.store(b.wrapping_add(1), core::sync::atomic::Ordering::Relaxed);
        let mut busy = false;
        if dev.poll(&mut [&mut serial]) {
            busy = true;
            while let Ok(n @ 1..) = serial.read(&mut buf) {
                if raw {
                    let _ = xcore::RXB.push(&buf[..n]);
                    continue;
                }
                rx.feed(&buf[..n], |r| {
                    if let Ok(m) = r.and_then(HostMsg::decode) {
                        // 一杯なら捨てる（PCは応答で気付く）
                        let _ = xcore::CMD.push(m);
                    }
                });
            }
        }

        let configured = dev.state() == UsbDeviceState::Configured;
        loop {
            if pos == len {
                // core0's data, then the AD blocks of this core
                let Some(n) = xcore::TX.pop(&mut payload).or_else(|| crate::analog_in::AN_TX.pop(&mut payload)) else { break };
                if !configured {
                    // PC未接続中は古いデータを溜めない
                    continue;
                }
                if raw {
                    out[..n].copy_from_slice(&payload[..n]);
                    len = n;
                } else {
                    len = frame::encode(&payload[..n], &mut out).unwrap_or(0);
                }
                pos = 0;
                if len == 0 {
                    continue;
                }
            }
            match serial.write(&out[pos..len]) {
                Ok(n) if n > 0 => {
                    pos += n;
                    busy = true;
                }
                // USB側のバッファが一杯: 次のpollで送られる
                _ => break,
            }
        }
        if !configured {
            pos = len;
        }
        if !busy {
            // Nothing to do: wait a little in a tiny loop instead of running the USB stack again.
            // Both cores execute from flash through one XIP cache; a core1 spinning through the USB
            // code evicts core0's code and stalls its deadline work on cache misses.
            cortex_m::asm::delay(1_000); // ~10 us at 100 MHz
        }
    }
}
