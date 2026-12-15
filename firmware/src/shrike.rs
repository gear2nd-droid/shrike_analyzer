// FPGA configuration loader for the Shrike Lite module.
//
// Ported from the Arduino library https://github.com/vicharak-in/shrike_arduino
// (ShrikeFlash), MIT License, Copyright (c) 2025 Vicharak Computers Pvt. Ltd.
// Changes for this project are MIT OR Apache-2.0 (see LICENSE.md at the repository root).
use defmt::{Debug2Format, error, info, warn};
use embedded_hal::digital::OutputPin;
use embedded_hal::spi::SpiBus;

use hal::{
    Clock,
    clocks::ClocksManager,
    fugit::RateExtU32,
    gpio::bank0::{Gpio0, Gpio1, Gpio2, Gpio3, Gpio12, Gpio13},
    gpio::{FunctionNull, FunctionSioOutput, FunctionSpi, Pin, PullDown},
    pac::{self, SPI0},
    spi::{Enabled, Spi},
};

use littlefs2_pure::{Fs, OpenOptions, Path, Storage};

use rp2040_hal as hal;

// ============================================================
// Shrike Lite pin assignment
// EN   = GPIO13
// PWR  = GPIO12
// SS   = GPIO1
// SCK  = GPIO2
// MOSI = GPIO3
// MISO = GPIO0
// ============================================================

pub struct ShrikePins {
    pub en: Pin<Gpio13, FunctionNull, PullDown>,
    pub pwr: Pin<Gpio12, FunctionNull, PullDown>,
    pub ss: Pin<Gpio1, FunctionNull, PullDown>,
    pub sck: Pin<Gpio2, FunctionNull, PullDown>,
    pub mosi: Pin<Gpio3, FunctionNull, PullDown>,
    pub miso: Pin<Gpio0, FunctionNull, PullDown>,
}
// release_shrike()の戻り値。
// EN/PWR/SSは「駆動状態のまま」渡す。
// FunctionNull + PullDownに落とすとプルダウンでLOWになり、
// コンフィグ直後のFPGAを無効化してしまうため。
pub struct ShrikePinsSpi {
    pub en: Pin<Gpio13, FunctionSioOutput, PullDown>,
    pub pwr: Pin<Gpio12, FunctionSioOutput, PullDown>,
    pub ss: Pin<Gpio1, FunctionSioOutput, PullDown>,
    pub sck: Pin<Gpio2, FunctionNull, PullDown>,
    pub mosi: Pin<Gpio3, FunctionNull, PullDown>,
    pub miso: Pin<Gpio0, FunctionNull, PullDown>,
}

// ============================================================
// main側で
// shrike_pins!(pins)
// と書くだけでShrike用6ピンを取り出す
// ============================================================

#[macro_export]
macro_rules! shrike_pins {
    ($pins:expr) => {
        $crate::shrike::ShrikePins {
            en: $pins.gpio13,
            pwr: $pins.gpio12,
            ss: $pins.gpio1,
            sck: $pins.gpio2,
            mosi: $pins.gpio3,
            miso: $pins.gpio0,
        }
    };
}

// LittleFS作業バッファ
const FS_BLOCK_SIZE: usize = 4096;

// FPGA bitstream転送用バッファ
const WORD_SIZE: usize = 4096;

// ============================================================
// ShrikeFlash
// ============================================================

pub struct ShrikeFlash {
    en: Pin<Gpio13, FunctionSioOutput, PullDown>,
    pwr: Pin<Gpio12, FunctionSioOutput, PullDown>,
    ss: Pin<Gpio1, FunctionSioOutput, PullDown>,

    spi: Spi<
        Enabled,
        SPI0,
        (
            Pin<Gpio3, FunctionSpi, PullDown>, // MOSI
            Pin<Gpio0, FunctionSpi, PullDown>, // MISO
            Pin<Gpio2, FunctionSpi, PullDown>, // SCK
        ),
        8,
    >,

}

// ============================================================
// implementation
// ============================================================
static BITSTREAM: &[u8] = include_bytes!("../data/FPGA_bitstream_MCU.bin");
impl ShrikeFlash {
    // --------------------------------------------------------
    // begin:Arduino版 ShrikeFlash::begin() 相当
    // --------------------------------------------------------

    pub fn begin(
        resets: &mut pac::RESETS,
        clocks: &ClocksManager,
        spi0: SPI0,
        pins: ShrikePins,
        spi_speed: u32,
    ) -> Self {
        // GPIO
        let mut en = pins.en.into_function::<FunctionSioOutput>();

        let mut pwr = pins.pwr.into_function::<FunctionSioOutput>();

        let mut ss = pins.ss.into_function::<FunctionSioOutput>();

        // SPI pins
        let sck = pins.sck.into_function::<FunctionSpi>();

        let mosi = pins.mosi.into_function::<FunctionSpi>();

        let miso = pins.miso.into_function::<FunctionSpi>();

        // Arduino版と同じ初期状態:SS = HIGH / EN = LOW / PWR = LOW
        ss.set_high().ok();
        en.set_low().ok();
        pwr.set_low().ok();

        // RP2040 SPI0:(MOSI, MISO, SCK)
        let spi_pins = (mosi, miso, sck);

        // Arduino:SPISettings(spi_speed,MSBFIRST,SPI_MODE0)
        let spi: Spi<_, _, _, 8> = Spi::new(spi0, spi_pins).init(
            resets,
            clocks.peripheral_clock.freq(),
            spi_speed.Hz(),
            &embedded_hal::spi::MODE_0,
        );

        // LittleFS は begin() ではマウントしない。
        // LittleFS の無いフラッシュでも起動できるよう、flash_file() を呼んだときだけマウントする。
        Self { en, pwr, ss, spi }
    }

    // --------------------------------------------------------
    // FPGA reset
    // --------------------------------------------------------

    pub fn reset(&mut self) {
        self.ss.set_low().ok();
        self.en.set_low().ok();
        self.pwr.set_low().ok();

        delay(100);

        self.en.set_high().ok();
        self.pwr.set_high().ok();

        delay(100);
    }

    pub fn release_shrike(self) -> (pac::SPI0, ShrikePinsSpi) {
        let spi_release = self.spi.disable().free();

        // SCK/MOSI/MISOはSPI0を解放するため一旦無効化する。
        // 受け取った側がSPI機能に付け替える。
        let sck_release = spi_release.1.2.into_pull_down_disabled();
        let mosi_release = spi_release.1.0.into_pull_down_disabled();
        let miso_release = spi_release.1.1.into_pull_down_disabled();

        (
            spi_release.0,
            ShrikePinsSpi {
                // EN/PWRはHIGHのまま、SSもHIGHのまま渡す。
                // into_pull_down_disabled()を挟むとLOWに落ちてFPGAを乱す。
                en: self.en,
                pwr: self.pwr,
                ss: self.ss,
                sck: sck_release,
                mosi: mosi_release,
                miso: miso_release,
            },
        )
    }

    pub fn flash_embedded(&mut self) -> bool {
        info!("[ShrikeFlash] ===============================");
        info!("[ShrikeFlash] flash_embedded start");
        info!("[ShrikeFlash] bitstream size: {} bytes", BITSTREAM.len());

        info!("[ShrikeFlash] Resetting FPGA...");
        self.reset();
        info!("[ShrikeFlash] FPGA reset complete");

        // Arduino版と同じく、reset後に待つ
        info!("[ShrikeFlash] Waiting 500 ms...");
        delay(500);

        // SS HIGH
        self.ss.set_high().ok();
        info!("[ShrikeFlash] SS HIGH");

        // 安定化タイマ
        delay(2);

        // 転送開始
        self.ss.set_low().ok();
        info!("[ShrikeFlash] SS LOW - SPI transfer starting");

        let mut total_sent = 0usize;

        for chunk in BITSTREAM.chunks(4096) {
            match self.spi.write(chunk) {
                Ok(()) => {
                    total_sent += chunk.len();

                    info!(
                        "[ShrikeFlash] SPI sent: {} / {} bytes",
                        total_sent,
                        BITSTREAM.len()
                    );
                }

                Err(_) => {
                    error!("[ShrikeFlash] SPI ERROR at offset {}", total_sent);

                    self.ss.set_high().ok();
                    return false;
                }
            }
        }

        info!("[ShrikeFlash] Flushing SPI...");

        if self.spi.flush().is_err() {
            error!("[ShrikeFlash] SPI flush ERROR");
            self.ss.set_high().ok();
            return false;
        }

        info!("[ShrikeFlash] SPI flush OK");

        self.ss.set_high().ok();
        info!("[ShrikeFlash] SS HIGH");

        delay(100);

        info!("[ShrikeFlash] Transfer COMPLETE: {} bytes", total_sent);

        true
    }

    // --------------------------------------------------------
    // FPGA bitstream転送（LittleFS 上のファイルから）
    //
    // 今は main.rs で呼んでいない（ファーム埋め込みの flash_embedded() を使用）。
    // 呼んだときだけ LittleFS をマウントする。
    // ※ 削除しないこと。main.rs の「A.」に切り替えて使うために残している。
    // --------------------------------------------------------
    #[allow(dead_code)]
    pub fn flash_file<S: Storage>(&mut self, storage: S, filename: &str) -> bool {
        info!("[ShrikeFlash] ===============================");
        info!("[ShrikeFlash] flash_file start");
        info!("[ShrikeFlash] filename: {}", filename);

        info!(
            "[ShrikeFlash] FS geometry: read={} prog={} block={} count={} cache={} lookahead={}",
            S::READ_SIZE,
            S::PROG_SIZE,
            S::BLOCK_SIZE,
            S::BLOCK_COUNT,
            S::CACHE_SIZE,
            S::LOOKAHEAD_SIZE,
        );

        // LittleFS work buffers
        let mut fs_buf_a = [0u8; FS_BLOCK_SIZE];

        let mut fs_buf_b = [0u8; FS_BLOCK_SIZE];

        // Arduino:LittleFS.begin()
        info!("[ShrikeFlash] Mounting LittleFS...");

        let mut fs = match Fs::mount(storage, &mut fs_buf_a, &mut fs_buf_b) {
            Ok(fs) => {
                info!("[ShrikeFlash] LittleFS mount OK");
                fs
            }

            Err(_) => {
                error!("[ShrikeFlash] LittleFS mount FAILED");
                return false;
            }
        };

        // ----------------------------------------------------
        // FPGA reset
        // ----------------------------------------------------

        info!("[ShrikeFlash] Resetting FPGA...");

        self.reset();

        info!("[ShrikeFlash] FPGA reset complete");

        // ----------------------------------------------------
        // filename -> Path
        // ----------------------------------------------------

        info!("[ShrikeFlash] Creating LittleFS path...");

        let path = match Path::new(filename) {
            Ok(path) => {
                info!("[ShrikeFlash] Path OK");
                path
            }

            Err(_) => {
                error!("[ShrikeFlash] Invalid filename/path");
                return false;
            }
        };

        // ----------------------------------------------------
        // File existence
        // ----------------------------------------------------

        info!("[ShrikeFlash] Checking file existence...");

        match fs.exists(path, &mut fs_buf_a, &mut fs_buf_b) {
            Ok(true) => {
                info!("[ShrikeFlash] File exists");
            }

            Ok(false) => {
                error!("[ShrikeFlash] File NOT found");
                return false;
            }

            Err(_) => {
                error!("[ShrikeFlash] LittleFS exists() ERROR");
                return false;
            }
        }

        // ----------------------------------------------------
        // Open
        // ----------------------------------------------------

        info!("[ShrikeFlash] Opening file...");

        let options = OpenOptions::new().read(true);

        let mut file = match fs.open(path, options, &mut fs_buf_a, &mut fs_buf_b) {
            Ok(file) => {
                info!("[ShrikeFlash] File open OK");
                file
            }

            Err(_) => {
                error!("[ShrikeFlash] File open FAILED");
                return false;
            }
        };

        // ----------------------------------------------------
        // File size
        // ----------------------------------------------------

        let file_size = file.size() as usize;

        info!("[ShrikeFlash] File size: {} bytes", file_size);

        if file_size == 0 {
            error!("[ShrikeFlash] File size is ZERO");
            return false;
        }

        // ----------------------------------------------------
        // FPGA configuration start sequence
        // ----------------------------------------------------

        info!("[ShrikeFlash] Waiting 500 ms...");

        delay(500);

        info!("[ShrikeFlash] SS HIGH");

        self.ss.set_high().ok();

        delay(2);

        info!("[ShrikeFlash] SS LOW - SPI transfer starting");

        self.ss.set_low().ok();

        // ----------------------------------------------------
        // Bitstream transfer
        // ----------------------------------------------------

        let mut buffer = [0u8; WORD_SIZE];

        let mut total_sent = 0usize;

        let mut transfer_ok = true;

        let mut next_progress = 64 * 1024;

        while total_sent < file_size {
            let remaining = file_size - total_sent;

            let read_size = remaining.min(WORD_SIZE);

            // LittleFS -> RAM
            let bytes_read = match file.read(&mut buffer[..read_size], &mut fs_buf_a, &mut fs_buf_b) {
                Ok(n) => n,

                Err(e) => {
                    error!(
                        "[ShrikeFlash] File read ERROR at offset {}: {:?}",
                        total_sent,
                        Debug2Format(&e)
                    );

                    transfer_ok = false;
                    break;
                }
            };

            if bytes_read == 0 {
                warn!(
                    "[ShrikeFlash] Unexpected EOF at {} / {} bytes",
                    total_sent, file_size
                );

                break;
            }

            // 最初のreadだけ詳しく表示
            if total_sent == 0 {
                info!("[ShrikeFlash] First read: {} bytes", bytes_read);

                // 最初の16 byteを表示
                if bytes_read >= 16 {
                    info!("[ShrikeFlash] First 16 bytes: {=[u8]:02x}", buffer[..16]);
                }
            }

            // RAM -> SPI
            if self.spi.write(&buffer[..bytes_read]).is_err() {
                error!("[ShrikeFlash] SPI write ERROR at offset {}", total_sent);

                transfer_ok = false;
                break;
            }

            total_sent += bytes_read;

            // 64 KiBごとに進捗表示
            if total_sent >= next_progress {
                info!(
                    "[ShrikeFlash] Progress: {} / {} bytes",
                    total_sent, file_size
                );

                next_progress += 64 * 1024;
            }
        }

        // ----------------------------------------------------
        // Finish SPI
        // ----------------------------------------------------

        info!(
            "[ShrikeFlash] SPI loop finished: {} / {} bytes",
            total_sent, file_size
        );

        info!("[ShrikeFlash] Flushing SPI...");

        if self.spi.flush().is_err() {
            error!("[ShrikeFlash] SPI flush FAILED");
            transfer_ok = false;
        } else {
            info!("[ShrikeFlash] SPI flush OK");
        }

        // Arduino版と同じ
        self.ss.set_high().ok();

        info!("[ShrikeFlash] SS HIGH");

        delay(100);

        // ----------------------------------------------------
        // Final result
        // ----------------------------------------------------

        if !transfer_ok {
            error!("[ShrikeFlash] Transfer FAILED");
            return false;
        }

        if total_sent != file_size {
            error!(
                "[ShrikeFlash] Size mismatch: sent={} expected={}",
                total_sent, file_size
            );

            return false;
        }

        info!("[ShrikeFlash] Transfer COMPLETE: {} bytes", total_sent);

        info!("[ShrikeFlash] ===============================");

        true
    }
}

// ============================================================
// Arduino風 ms delay
// CPU clock = 100 MHz 前提
// ============================================================
fn delay(ms: u32) {
    const CPU_HZ: u32 = crate::SYS_CLOCK_HZ;

    cortex_m::asm::delay(CPU_HZ / 1000 * ms);
}
