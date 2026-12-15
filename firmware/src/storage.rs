// ============================================================
// RP2040 内蔵フラッシュを LittleFS として読み書きするストレージ。
// shrike.rs の flash_file()（LittleFS 上のビットストリームで FPGA を書き込む）で使う。
//
// ※ このファイルは削除しないこと。
//    今は main.rs でファーム埋め込みのビットストリーム（flash_embedded()）を使っていて
//    LittleFS は呼んでいないが、切り替えて使えるように意図して残している。
//    「未使用だから」という理由で消さない。
// ============================================================
use littlefs2_pure::Storage;

const XIP_BASE: usize = 0x1000_0000;

// Shrike Lite: 4 MiB Flash
// 末尾 512 KiB を LittleFS 用に確保
//pub const FS_OFFSET: u32 = 0x0038_0000;
//pub const FS_SIZE: usize = 0x0008_0000;
// 末尾 1 MiB を LittleFS 用に確保
//pub const FS_OFFSET: u32 = 0x0030_0000;
//pub const FS_SIZE: usize = 0x0010_0000;
// 末尾 2 MiB を LittleFS 用に確保
pub const FS_OFFSET: u32 = 0x0020_0000;
pub const FS_SIZE: usize = 0x0020_0000;

const FLASH_PAGE_SIZE: usize = 256;
const FLASH_SECTOR_SIZE: usize = 4096;

#[derive(Debug, Clone, Copy)]
pub enum Rp2040StorageError {
    OutOfBounds,
    Unaligned,
}

pub struct Rp2040Storage<const OFFSET: u32, const SIZE: usize>;

impl<const OFFSET: u32, const SIZE: usize> Rp2040Storage<OFFSET, SIZE> {
    pub const fn new() -> Self {
        Self
    }

    /// LittleFS の (block, off) を
    /// RP2040 Flash先頭からのオフセットに変換する
    fn flash_address(block: u32, off: u32, len: usize) -> Result<u32, Rp2040StorageError> {
        if block >= (SIZE / FLASH_SECTOR_SIZE) as u32 {
            return Err(Rp2040StorageError::OutOfBounds);
        }

        let block_offset = (block as usize)
            .checked_mul(FLASH_SECTOR_SIZE)
            .ok_or(Rp2040StorageError::OutOfBounds)?;

        let relative = block_offset
            .checked_add(off as usize)
            .ok_or(Rp2040StorageError::OutOfBounds)?;

        let end = relative
            .checked_add(len)
            .ok_or(Rp2040StorageError::OutOfBounds)?;

        if end > SIZE {
            return Err(Rp2040StorageError::OutOfBounds);
        }

        let absolute = (OFFSET as usize)
            .checked_add(relative)
            .ok_or(Rp2040StorageError::OutOfBounds)?;

        // RP2040 Flash APIのアドレス上限
        if absolute + len > 0x0100_0000 {
            return Err(Rp2040StorageError::OutOfBounds);
        }

        Ok(absolute as u32)
    }
}

impl<const OFFSET: u32, const SIZE: usize> Storage for Rp2040Storage<OFFSET, SIZE> {
    type Error = Rp2040StorageError;

    /*// XIP経由なので1byte単位で読み出せる
    const READ_SIZE: usize = 1;

    // RP2040 Flash program単位
    const PROG_SIZE: usize = FLASH_PAGE_SIZE;

    // RP2040 Flash erase単位
    const BLOCK_SIZE: usize = FLASH_SECTOR_SIZE;

    const BLOCK_COUNT: u32 = (SIZE / FLASH_SECTOR_SIZE) as u32;

    const BLOCK_CYCLES: i32 = 500;

    const CACHE_SIZE: usize = FLASH_PAGE_SIZE;

    const LOOKAHEAD_SIZE: usize = 16;*/

    const READ_SIZE: usize = 256;
    const PROG_SIZE: usize = 256;
    const BLOCK_SIZE: usize = 4096;
    const BLOCK_COUNT: u32 = 512;
    const BLOCK_CYCLES: i32 = 16;
    const CACHE_SIZE: usize = 256;
    const LOOKAHEAD_SIZE: usize = 256;

    fn read(&mut self, block: u32, off: u32, buf: &mut [u8]) -> Result<(), Self::Error> {
        if buf.is_empty() {
            return Ok(());
        }

        let flash_offset = Self::flash_address(block, off, buf.len())?;

        let source = (XIP_BASE + flash_offset as usize) as *const u8;

        unsafe {
            core::ptr::copy_nonoverlapping(source, buf.as_mut_ptr(), buf.len());
        }

        if off == 0 && buf.len() >= 8 {
            let w0 = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);

            let w1 = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);

            defmt::info!(
                "[FLASH READ] block={} off={} len={} w0={} w1={}",
                block,
                off,
                buf.len(),
                w0,
                w1
            );
        }

        Ok(())
    }

    fn program(&mut self, block: u32, off: u32, data: &[u8]) -> Result<(), Self::Error> {
        if data.is_empty() {
            return Ok(());
        }

        let flash_offset = Self::flash_address(block, off, data.len())?;

        // RP2040 Flashは256 byte境界・256 byte単位
        if flash_offset as usize % FLASH_PAGE_SIZE != 0 || data.len() % FLASH_PAGE_SIZE != 0 {
            return Err(Rp2040StorageError::Unaligned);
        }

        cortex_m::interrupt::free(|_| unsafe {
            rp2040_flash::flash::flash_range_program(flash_offset, data, true);
        });

        Ok(())
    }

    fn erase(&mut self, block: u32) -> Result<(), Self::Error> {
        let flash_offset = Self::flash_address(block, 0, FLASH_SECTOR_SIZE)?;

        // RP2040 Flashは4096 byte境界
        if flash_offset as usize % FLASH_SECTOR_SIZE != 0 {
            return Err(Rp2040StorageError::Unaligned);
        }

        cortex_m::interrupt::free(|_| unsafe {
            rp2040_flash::flash::flash_range_erase(flash_offset, FLASH_SECTOR_SIZE as u32, true);
        });

        Ok(())
    }
}

// Shrike Lite 用の固定型
pub type ShrikeStorage = Rp2040Storage<FS_OFFSET, FS_SIZE>;
