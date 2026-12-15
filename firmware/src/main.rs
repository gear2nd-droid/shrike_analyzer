#![no_std]
#![no_main]

#[unsafe(link_section = ".boot2")]
#[used]
static BOOT2: [u8; 256] = rp2040_boot2::BOOT_LOADER_W25Q080;

mod analog_in;
mod calib;
mod crash;
mod shrike;
#[allow(dead_code)] // LittleFS から書き込むとき用（今は未使用、init の「A.」参照）。削除しないこと
mod storage;
mod core0;
mod fast_di;
mod outputs;
mod sigrok_mode;
mod spi_protocol;
mod timebase;
mod usb_core1;
mod xcore;

// パニックは crash.rs（記録してリセット）
use defmt as _;
use defmt_rtt as _;
use rp2040_hal as hal;
use rtic_monotonics::systick::prelude::*;
use static_cell::StaticCell;
use hal::{
    Timer,
    sio::Sio,
    gpio::Pins,
    clocks::ClocksManager,
    fugit::{HertzU32, RateExtU32},
    multicore::{Multicore, Stack},
    dma::DMAExt,
    pll::{PLLConfig, common_configs::PLL_USB_48MHZ, setup_pll_blocking},
    usb::UsbBus,
    xosc::setup_xosc_blocking,
};

pub const SYS_CLOCK_HZ: u32 = 100_000_000;
const XOSC_HZ: u32 = 12_000_000;

/// sysclk 100MHz: VCO 1200MHz / 6 / 2。PIOの1tick=10命令で10MHz、整数分周で1-2-5系列になる。
const PLL_SYS_100MHZ: PLLConfig = PLLConfig {
    vco_freq: HertzU32::MHz(1200),
    refdiv: 1,
    post_div1: 6,
    post_div2: 2,
};

systick_monotonic!(Mono, 1_000);

static CORE1_STACK: StaticCell<Stack<4096>> = StaticCell::new();

/// フラッシュの固有 ID（起動時に1回だけ書く）。HelloAck と USB のシリアル番号に使う。
pub static mut BOARD_ID: [u8; 8] = [0; 8];

pub fn board_id() -> [u8; 8] {
    unsafe { *core::ptr::addr_of!(BOARD_ID) }
}

/// ウォッチドッグの時間。フラッシュの消去（最大 約 0.4 s）より十分長く。
const WATCHDOG_US: u32 = 2_000_000;
/// core1 のループがこれだけ回らなければ止まったとみなす（フラッシュ書込み中の待機は 0.5 s 以内）。
const CORE1_STALL_US: u32 = 1_000_000;

/// core0 のループが回っている間、ウォッチドッグに餌をやる。core1（USB）のループも回っているかを
/// 見て、止まっていたら記録してリセットする（core0 が止まればウォッチドッグがリセットする）。
pub struct Alive<'a> {
    wd: &'a mut hal::Watchdog,
    beat: u32,
    beat_us: u32,
}

impl<'a> Alive<'a> {
    fn start(wd: &'a mut hal::Watchdog) -> Self {
        // デバッガで止めている間は数えない
        wd.pause_on_debug(true);
        wd.start(hal::fugit::MicrosDurationU32::micros(WATCHDOG_US));
        Self { wd, beat: xcore::CORE1_BEAT.load(core::sync::atomic::Ordering::Relaxed), beat_us: now_us() }
    }

    /// ループの1周ごとに呼ぶ。
    fn check(&mut self) {
        let b = xcore::CORE1_BEAT.load(core::sync::atomic::Ordering::Relaxed);
        let now = now_us();
        if b != self.beat {
            self.beat = b;
            self.beat_us = now;
            self.wd.feed();
        } else if now.wrapping_sub(self.beat_us) > CORE1_STALL_US {
            crash::record_and_reset(replyzer_protocol::msg::crash::CORE1_STALL, 0, 0, b"core1 (USB) loop stopped");
        }
    }

    /// 長くかかる処理の前に。
    fn feed_now(&mut self) {
        self.wd.feed();
        self.beat_us = now_us();
    }
}

/// クラッシュの記録の自己テスト（HostMsg::CrashTest）。わざと落とす。
fn crash_test(kind: u8) {
    use replyzer_protocol::msg::crash;
    defmt::warn!("crash test {}", kind);
    match kind {
        crash::PANIC => panic!("crash test (requested by the PC)"),
        // 存在しないアドレスを読む → バスフォールト → HardFault
        crash::HARD_FAULT => unsafe {
            let _ = core::ptr::read_volatile(0xF000_0000 as *const u32);
        },
        // core0 のループを止める → ウォッチドッグの時間切れ
        crash::WATCHDOG => loop {
            cortex_m::asm::nop();
        },
        // core1 のループを止める → core0 が見つける
        crash::CORE1_STALL => xcore::HANG_CORE1.store(1, core::sync::atomic::Ordering::Release),
        _ => {}
    }
}

fn now_us() -> u32 {
    unsafe { (*hal::pac::TIMER::ptr()).timerawl().read().bits() }
}

/// core0 の送信の出口（RAM に置く: クロージャだとフラッシュ上のコードになり、メッセージごとに
/// XIP を待った）。core0 では計測のタスク（優先度 1）と出力のタスク（割り込み、優先度 2）の
/// 両方が書くので、割り込みを止めて積む（キューは書き手 1 つ用）。
#[unsafe(link_section = ".data.ram_func")]
#[inline(never)]
pub(crate) fn tx_out(b: &[u8]) -> bool {
    cortex_m::interrupt::free(|_| xcore::TX.push(b))
}

/// DI（GPIO22..29）の内蔵プル抵抗。bit n = DI n。起動時は全部プルダウン（core0_pins! の型どおり）。
/// キャリア基板の DIN は 100Ω で直結なので、内蔵プルアップでスイッチ（GND へ短絡）を読める。
/// ピンの型（PullDown）はそのままで、パッドのレジスタだけを書き換える（HAL はこの後パッドに触らない）。
pub fn set_di_pulls(up: u8, down: u8) {
    let pads = unsafe { &*hal::pac::PADS_BANK0::ptr() };
    for i in 0..8 {
        let (u, d) = (up >> i & 1 != 0, down >> i & 1 != 0);
        pads.gpio(22 + i).modify(|_, w| w.pue().bit(u).pde().bit(d));
    }
}

/// PC からの再起動。`bootsel`: RP2040 の USB ブートローダ（RPI-RP2 ドライブ）へ。
fn reboot(bootsel: bool) -> ! {
    // USB の送信中のデータは気にしない（PC 側は切断として扱う）
    cortex_m::asm::delay(SYS_CLOCK_HZ / 100);
    if bootsel {
        hal::rom_data::reset_to_usb_boot(0, 0);
    }
    cortex_m::peripheral::SCB::sys_reset();
}

/// 起動時の MODE0 スイッチで選ぶ計測エンジン。
/// 本体（Core0Function は 12 KB 超）は static に置いて参照で持つ。値で持つと init の中で
/// スタック上に何度もコピーされ、64 KB のスタックの大半を使っていた。
pub enum Engine {
    /// MODE0 OFF: DI 10MHz・DO・AD・DA・波形・トリガ
    Full(&'static mut core0::Core0Function),
    /// MODE0 ON: DI のみ 50MHz（1ch = 1 SM）
    Fast(&'static mut fast_di::FastFunction),
}

static CORE0_FN: StaticCell<core0::Core0Function> = StaticCell::new();
static FAST_FN: StaticCell<fast_di::FastFunction> = StaticCell::new();

impl Engine {
    fn handle(&mut self, cmd: replyzer_protocol::msg::HostMsg, out: core0::Out, outs: &mut impl core0::Outs) {
        match self {
            Engine::Full(e) => e.handle(cmd, out, outs),
            Engine::Fast(e) => e.handle(cmd, out),
        }
    }

    fn running(&self) -> bool {
        match self {
            Engine::Full(e) => e.running(),
            Engine::Fast(e) => e.running(),
        }
    }

    fn poll(&mut self, out: core0::Out, outs: &mut impl core0::Outs) {
        match self {
            Engine::Full(e) => e.poll(out, outs),
            Engine::Fast(e) => e.poll(out),
        }
    }

    fn enable_sigrok(&mut self) {
        match self {
            Engine::Full(e) => e.enable_sigrok(),
            Engine::Fast(e) => e.enable_sigrok(),
        }
    }

    fn sigrok_rx(&mut self, bytes: &[u8], outs: &mut impl core0::Outs) {
        match self {
            Engine::Full(e) => e.sigrok_rx(bytes, outs),
            Engine::Fast(e) => e.sigrok_rx(bytes),
        }
    }
}

#[rtic::app(device = rp2040_hal::pac,
    peripherals = true,
    dispatchers = [RTC_IRQ]
)]
mod app {
    use crate::Engine;
    use crate::core0::Core0Function;
    use crate::fast_di::FastFunction;
    use crate::xcore;
    use embedded_hal::digital::InputPin;

    use super::*;

    #[shared]
    struct Shared {
        /// 出力（DO / DA / 電文 / DAC の先書き）。計測のタスクはロックして予約を入れ、
        /// タイマの割り込み（outputs_alarm）が期限に処理する。
        outputs: &'static mut crate::outputs::Outputs,
    }

    #[local]
    struct Local {
        engine: Engine,
        /// MODE1 ON: sigrok-pico 互換の通信
        sigrok: bool,
        /// core0 のループで餌をやる（core1 が回っているときだけ）
        watchdog: hal::Watchdog,
    }

    #[idle]
    fn idle(_: idle::Context) -> ! {
        loop {
            cortex_m::asm::wfi();
        }
    }

    #[init]
    fn init(ctx: init::Context) -> (Shared, Local) {
        let mut pac = ctx.device;
        // 前回のクラッシュの記録（ウォッチドッグの SCRATCH と RAM）を読んで消す
        crash::take_at_boot();
        analog_in::init_lock();
        crash::select_full_reset();
        let mut watchdog = hal::Watchdog::new(pac.WATCHDOG);

        // ---- clocks: 100MHz ----
        let xosc = setup_xosc_blocking(pac.XOSC, XOSC_HZ.Hz()).ok().unwrap();
        // TIMER(1µs)用のtick
        watchdog.enable_tick_generation((XOSC_HZ / 1_000_000) as u8);
        let mut clocks = ClocksManager::new(pac.CLOCKS);
        let pll_sys = setup_pll_blocking(
            pac.PLL_SYS, xosc.operating_frequency(), PLL_SYS_100MHZ, &mut clocks, &mut pac.RESETS,
        ).ok().unwrap();
        let pll_usb = setup_pll_blocking(
            pac.PLL_USB, xosc.operating_frequency(), PLL_USB_48MHZ, &mut clocks, &mut pac.RESETS,
        ).ok().unwrap();
        clocks.init_default(&xosc, &pll_sys, &pll_usb).ok().unwrap();

        Mono::start(ctx.core.SYST, SYS_CLOCK_HZ);

        let sio = Sio::new(pac.SIO);
        let pins = Pins::new(pac.IO_BANK0, pac.PADS_BANK0, sio.gpio_bank0, &mut pac.RESETS);
        // GPIO14/15 は DO0/DO1（core0_pins!）。Shrike 上で FPGA の F18/F17 にもつながっているが、
        // FPGA 側は I/O Planner で割り当てない（入力のまま）。FPGA の電源を入れてから DO を駆動する。

        // ---- MODE スイッチ（SW1、ON = Low）。起動時に1回だけ読む ----
        // キャリア基板（rev0.7）には 10k のプルアップがある。Shrike 単体でも OFF になるよう内蔵プルアップも使う。
        let mut mode0 = pins.gpio5.into_pull_up_input();
        let mut mode1 = pins.gpio6.into_pull_up_input();
        cortex_m::asm::delay(SYS_CLOCK_HZ / 10_000); // 100µs: プルアップで落ち着くまで
        let fast_di = mode0.is_low().unwrap_or(false);
        let sigrok = mode1.is_low().unwrap_or(false);
        defmt::info!("MODE0 fast_di={} MODE1 sigrok={}", fast_di, sigrok);

        // フラッシュの固有 ID。フラッシュに触るので、core1 の起動前（割り込み禁止）に読む。
        cortex_m::interrupt::free(|_| unsafe {
            let id = &mut *core::ptr::addr_of_mut!(BOARD_ID);
            rp2040_flash::flash::flash_unique_id(id, true);
        });
        defmt::info!("board id {=[u8]:02x}", board_id());

        let mut shrike = shrike::ShrikeFlash::begin(&mut pac.RESETS, &clocks, pac.SPI0, shrike_pins!(pins), 1_600_000);

        // ------------------------------------------------------------
        // FPGA の書き込み方法は 2 通りある。
        //   A. LittleFS 上のファイルから書き込む（今はコメントアウト）
        //   B. ファームに埋め込んだビットストリームから書き込む（今は有効）
        //
        // ・A と B は、どちらか一方のみを有効にすること（両方有効にしない）。
        //   切り替えるときは、使わない方をコメントアウトする。
        // ・この部分のコメントアウトされたコードブロックは、勝手に消し去らないこと。
        //   未使用に見えても、切り替えて使うために意図して残している。
        // ------------------------------------------------------------

        /*// A. LittltFSにFPGAのbinを書き込む方法
        let ok = shrike.flash_file(storage::ShrikeStorage::new(), "/FPGA_bitstream_MCU.bin"); // exampleのLED
        if ok {
            defmt::info!("FPGA configured from LittleFS");
        } else {
            defmt::warn!("LittleFS FPGA configuration failed");
            defmt::warn!("Falling back to embedded bitstream");

            if shrike.flash_embedded() {
                defmt::info!("FPGA configured from embedded bitstream");
            } else {
                defmt::error!("FPGA configuration FAILED");
            }
        }*/

        // B. プログラム領域にFPGAのbinを書き込む方法
        let result = shrike.flash_embedded();
        if result {
            defmt::info!("Embedded FPGA configuration SUCCESS");
        } else {
            defmt::error!("Embedded FPGA configuration FAILED");
        }

        let (spi_release, shrike_pins) = shrike.release_shrike();
        let dma = pac.DMA.split(&mut pac.RESETS);
        let timer = Timer::new(pac.TIMER, &mut pac.RESETS, &clocks);
        // init は1回だけ: static への &mut はここで1つだけ作る（高速 DI モードでは使わない）
        let outputs = unsafe { &mut *core::ptr::addr_of_mut!(crate::outputs::OUTPUTS) };

        let mut engine = if fast_di {
            // FPGA は使わない（AD/DA なし）。SPI のピンはそのまま
            let _ = (spi_release, shrike_pins, dma);
            Engine::Fast(FAST_FN.init_with(|| FastFunction::begin(&mut pac.RESETS, pac.PIO0, pac.PIO1, core0_pins!(pins), timer)))
        } else {
            Engine::Full(CORE0_FN.init_with(|| Core0Function::begin(
                &mut pac.RESETS,
                &clocks,
                spi_release,
                pac.PIO0,
                pac.PIO1,
                (dma.ch0, dma.ch1, dma.ch2),
                core0_pins!(pins),
                shrike_pins,
                1_600_000,
                timer,
                outputs,
            )))
        };
        if sigrok {
            engine.enable_sigrok();
        }

        // ---- core1: USB CDC（締め切りのない処理）----
        // RTICはcore0でしか動かない。締め切りのある計測・出力はcore0、USBはcore1に置く。
        // USBコントローラはRESETSが要るのでここで作り、core1へ渡す（割り込みは使わない）。
        let usb_bus = UsbBus::new(
            pac.USBCTRL_REGS,
            pac.USBCTRL_DPRAM,
            clocks.usb_clock,
            true,
            &mut pac.RESETS,
        );
        let stack = CORE1_STACK.init(Stack::new());
        let mut siofifo = sio.fifo;
        let mut multicore = Multicore::new(&mut pac.PSM, &mut pac.PPB, &mut siofifo);
        let cores = multicore.cores();
        let _core1 = cores[1].spawn(stack.take().unwrap(), move || crate::usb_core1::run(usb_bus, sigrok)).unwrap();

        core0_task::spawn().ok();

        (Shared { outputs }, Local { engine, sigrok, watchdog })
    }

    /// メインループ: コマンド処理と計測・出力。送信データはcore1行きのキューに積むだけ。
    /// 出力: TIMER の ALARM0（期限 = 次の DO / DA / 電文の開始、なければ 1 ms ごとの DAC の先書き）。
    /// 計測のタスクより優先度が高いので、DI / AD の処理の途中でも予定どおりに出す。
    #[task(binds = TIMER_IRQ_0, priority = 2, shared = [outputs])]
    fn outputs_alarm(mut ctx: outputs_alarm::Context) {
        crate::outputs::clear_alarm();
        ctx.shared.outputs.lock(|o| o.service());
    }

    /// AD のトリガの出力: core1（AD）が AD_ACTIONS に積み、SIO の FIFO で知らせる。
    #[task(binds = SIO_IRQ_PROC0, priority = 2, shared = [outputs])]
    fn ad_actions(mut ctx: ad_actions::Context) {
        crate::analog_in::ack_core1();
        ctx.shared.outputs.lock(|o| {
            while let Some((t, a)) = crate::analog_in::AD_ACTIONS.pop() {
                o.push(t, a);
            }
        });
    }

    #[task(priority = 1, local = [engine, sigrok, watchdog], shared = [outputs])]
    async fn core0_task(ctx: core0_task::Context) {
        let engine = ctx.local.engine;
        let mut outs = ctx.shared.outputs;
        let mut alive = crate::Alive::start(ctx.local.watchdog);
        if *ctx.local.sigrok {
            // sigrok 互換: 受信バイトはセッションが解読し、データもセッションが直接送る。
            // エンジンの独自プロトコルのメッセージは捨てる。
            let mut discard = |_: &[u8]| true;
            let mut buf = [0u8; 256];
            loop {
                alive.check();
                while let Some(n) = xcore::RXB.pop(&mut buf) {
                    engine.sigrok_rx(&buf[..n], &mut outs);
                }
                engine.poll(&mut discard, &mut outs);
            }
        }
        let mut out = tx_out;
        loop {
            alive.check();
            while let Some(cmd) = xcore::CMD.pop() {
                use replyzer_protocol::msg::{DevMsg, HostMsg, nack, ty};
                match cmd {
                    HostMsg::Reboot { bootsel } => crate::reboot(bootsel),
                    // 校正値の保存はどちらのエンジンでも同じ。計測中はフラッシュを書かない（core0 が止まる）
                    HostMsg::SetCal(cal) => {
                        // 書込み（最大 約 0.5 s）の前に餌をやる。ウォッチドッグは 2 s
                        alive.feed_now();
                        let reply = if engine.running() {
                            DevMsg::Nack { cmd: ty::SET_CAL, code: nack::BUSY }
                        } else if crate::calib::store(&cal) {
                            DevMsg::CalSaved
                        } else {
                            DevMsg::Nack { cmd: ty::SET_CAL, code: nack::FLASH }
                        };
                        let mut buf = [0u8; 8];
                        if let Ok(n) = reply.encode(&mut buf) {
                            out(&buf[..n]);
                        }
                    }
                    // パッドのプルだけなので、どちらのエンジンでも同じ。計測中でもすぐ反映
                    HostMsg::DiPull { up, down } => crate::set_di_pulls(up, down),
                    HostMsg::CrashTest { kind } => crate::crash_test(kind),
                    cmd => engine.handle(cmd, &mut out, &mut outs),
                }
            }
            engine.poll(&mut out, &mut outs);
        }
    }
}
