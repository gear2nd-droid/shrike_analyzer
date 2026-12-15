// AD/DA の校正値をフラッシュに置く。
//
// - 場所: ファーム領域（先頭 2 MiB）の最後の 4 KiB セクタ。memory.x の FLASH はここを除いてある。
//   UF2 でファームを更新しても、このセクタは書き換わらない（UF2 はファームのブロックだけを書く）。
//   後半 2 MiB は LittleFS 用（storage.rs）なので使わない。
// - 中身: 先頭 256 バイトのページに [MAGIC 4][Calibration::BYTES][CRC-16 2]、残りは 0xFF。
// - 値は PC が計算する（組立チェック・校正ウィザード）。ファームは保存して HelloAck で返すだけ。
//
// フラッシュの消去・書き込み中は XIP（フラッシュからの実行）が止まる。core1（USB）もフラッシュから
// 動いているので、書く前に core1 を RAM 上の待ちループに入れる（xcore::park_core1）。
// 書いている間（約 50 ms）USB は止まるが、USB コントローラが NAK を返すので PC 側は待つだけ。
use core::sync::atomic::Ordering;

use replyzer_protocol::frame::crc16;
use replyzer_protocol::msg::Calibration;

use crate::xcore;

const XIP_BASE: usize = 0x1000_0000;
/// フラッシュ先頭からのオフセット（2 MiB - 4 KiB）。
pub const CAL_OFFSET: u32 = 0x001F_F000;
const SECTOR: u32 = 4096;
const PAGE: usize = 256;
const MAGIC: [u8; 4] = *b"RZCL";
const LEN: usize = MAGIC.len() + Calibration::BYTES + 2;

/// フラッシュの校正値。書かれていない / 壊れていれば None。
pub fn load() -> Option<Calibration> {
    let mut b = [0u8; LEN];
    // XIP 経由で読む（ふつうのメモリ読み出し）
    unsafe { core::ptr::copy_nonoverlapping((XIP_BASE + CAL_OFFSET as usize) as *const u8, b.as_mut_ptr(), LEN) };
    let (body, crc) = b.split_at(LEN - 2);
    if body[..4] != MAGIC || crc16(body).to_le_bytes() != crc {
        return None;
    }
    Some(Calibration::from_bytes(body[4..].try_into().unwrap()))
}

/// 校正値をフラッシュに書き、読み戻して確かめる。core0 から、計測していないときに呼ぶ。
pub fn store(cal: &Calibration) -> bool {
    let mut page = [0xFFu8; PAGE];
    page[..4].copy_from_slice(&MAGIC);
    page[4..4 + Calibration::BYTES].copy_from_slice(&cal.to_bytes());
    let crc = crc16(&page[..LEN - 2]);
    page[LEN - 2..LEN].copy_from_slice(&crc.to_le_bytes());

    // core1 を RAM 上で待たせる。来なければ（ありえないはずだが）書かない。
    xcore::PARK_REQ.store(1, Ordering::Release);
    let mut parked = false;
    for _ in 0..1_000_000 {
        // 1 周 数十 ns、約 100 ms まで待つ。core1 のループは 1 周 十数 µs
        if xcore::PARKED.load(Ordering::Acquire) != 0 {
            parked = true;
            break;
        }
        cortex_m::asm::nop();
    }
    if parked {
        // rp2040_flash の関数は RAM に置かれている。割り込み（core0 のハンドラはフラッシュ上）は止める
        cortex_m::interrupt::free(|_| unsafe {
            rp2040_flash::flash::flash_range_erase(CAL_OFFSET, SECTOR, true);
            rp2040_flash::flash::flash_range_program(CAL_OFFSET, &page, true);
        });
    }
    xcore::PARK_REQ.store(0, Ordering::Release);
    parked && load() == Some(*cal)
}
