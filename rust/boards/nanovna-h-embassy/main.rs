//! F072 DipStick. USB is an Embassy task on TIM7. Audio and contacts
//! preempt it. Thread mode exclusively owns the synchronous analyzer.
#![no_std]
#![no_main]

use clock::BoardClock;
use core::sync::atomic::{AtomicU32, Ordering};
use stm32_metapac::interrupt;
use vna_core::{app::AppState, storage::H_POINTS};
use vna_hal::{AudioBlock, Monotonic, SystemControl, workspace::HWorkspace};
#[allow(dead_code)]
#[path = "../nanovna-h4-embassy/src/spi.rs"]
mod bus;
mod clock;
#[allow(dead_code)]
#[path = "../nanovna-h4-embassy/src/flash.rs"]
mod flash;
#[allow(dead_code)]
#[path = "../nanovna-h4-embassy/src/gpio.rs"]
mod gpio;
#[allow(dead_code)]
#[path = "../nanovna-h4-embassy/src/i2c.rs"]
mod i2c;
mod io;
#[allow(dead_code)]
#[path = "../nanovna-h4-embassy/src/ring.rs"]
mod ring;
#[allow(dead_code)]
#[path = "../nanovna-h4-embassy/src/rtc.rs"]
mod rtc;
mod transport;
#[allow(dead_code)]
#[path = "../nanovna-h4-embassy/src/usb.rs"]
mod usb;
mod spi {
    pub use crate::bus::Spi1Dma as Spi;
}
mod peripherals {
    pub use crate::{System, flash::FlashPort, gpio::Pin, i2c::I2c1Port as I2cPort, usb::Usb};
    #[derive(Clone, Copy, PartialEq)]
    pub enum Input {
        Lever1,
        Push,
        Lever2,
    }
}
#[path = "../nanovna-h/audio.rs"]
mod audio;
#[path = "../nanovna-h/headless.rs"]
mod headless;
#[path = "../nanovna-h/rocker.rs"]
mod rocker;

type State = AppState<H_POINTS>;
#[unsafe(no_mangle)]
static mut T13_APP: State = State::zeroed();
#[unsafe(no_mangle)]
static mut spi_buffer: HWorkspace = HWorkspace::new();
#[unsafe(no_mangle)]
static BOOT_HEARTBEAT: AtomicU32 = AtomicU32::new(0);
static AUDIO_SINK: critical_section::Mutex<core::cell::Cell<Option<fn(u32, bool, &AudioBlock)>>> =
    critical_section::Mutex::new(core::cell::Cell::new(None));
struct Pins {
    lcd_reset: gpio::Pin,
}
struct Board {
    flash: flash::FlashPort,
    rtc: rtc::RtcPort,
    pins: Pins,
    spi: spi::Spi,
    workspace: &'static mut HWorkspace,
    system: System,
    i2c: i2c::I2c1Port,
    cdc: usb::Usb,
}
impl Board {
    fn take() -> Option<Self> {
        static TAKEN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        // Only called by the foreground at boot.
        if TAKEN.load(Ordering::Relaxed) {
            return None;
        }
        TAKEN.store(true, Ordering::Relaxed);
        Some(Self {
            flash: flash::FlashPort,
            rtc: rtc::RtcPort,
            pins: Pins {
                lcd_reset: gpio::Pin(15),
            },
            spi: spi::Spi::new(),
            workspace: unsafe { &mut *(&raw mut spi_buffer) },
            system: System,
            i2c: i2c::I2c1Port::new(),
            cdc: usb::Usb,
        })
    }
    fn set_audio_callback(&mut self, callback: fn(u32, bool, &AudioBlock)) {
        critical_section::with(|cs| AUDIO_SINK.borrow(cs).set(Some(callback)));
    }
}
pub struct System;
impl SystemControl for System {
    fn reset(&mut self) -> ! {
        cortex_m::peripheral::SCB::sys_reset()
    }
    fn enter_dfu(&mut self) -> ! {
        vna_dfu()
    }
    fn unique_id(&self) -> [u32; 3] {
        core::array::from_fn(|i| rd(0x1fff_f7ac + 4 * i))
    }
    fn idle(&mut self) {
        panel_idle()
    }
    fn wait_for_interrupt(&mut self) {
        clock::wait_for_interrupt()
    }
}

fn rd(a: usize) -> u32 {
    unsafe { core::ptr::read_volatile(a as *const u32) }
}
fn wr(a: usize, v: u32) {
    unsafe { core::ptr::write_volatile(a as *mut u32, v) }
}
fn modify(a: usize, clear: u32, bits: u32) {
    wr(a, (rd(a) & !clear) | bits)
}

const DFU_WORD: usize = 0x20003ff0;
#[unsafe(no_mangle)]
extern "C" fn vna_dfu() -> ! {
    wr(DFU_WORD, 0xdeadbeef);
    cortex_m::peripheral::SCB::sys_reset()
}
fn early_dfu() {
    modify(0x40021014, 0, 1 << 17);
    modify(0x4800000c, 0xfc, 0xa8);
    modify(0x48000000, 0xfc, 0);
    if rd(DFU_WORD) == 0xdeadbeef || rd(0x48000010) & 4 != 0 {
        while rd(0x48000010) & 4 != 0 {}
        wr(DFU_WORD, 0);
        let reset = rd(0x1fffc804);
        unsafe {
            core::arch::asm!("msr msp, {sp}", "cpsie i", "bx {reset}",sp=in(reg) 0x20002250u32,reset=in(reg) reset,options(noreturn))
        }
    }
}
unsafe fn vna_stack_guards() -> bool {
    unsafe extern "C" {
        static __euninit: u32;
    }
    rd((&raw const __euninit) as usize) == 0x55555555
}
unsafe fn vna_rocker_contacts() -> u8 {
    rd(0x48000010) as u8 & 14
}
unsafe fn vna_start_audio() {
    io::start_audio()
}
unsafe fn vna_start_console() {
    transport::start()
}
#[unsafe(no_mangle)]
extern "C" fn vna_drive_scan_led(high: bool) {
    wr(0x48000818, 1 << if high { 13 } else { 29 });
}
#[unsafe(no_mangle)]
extern "C" fn vna_sqrtf(x: f32) -> f32 {
    vna_core::math::sqrtf_f072(x)
}
#[unsafe(no_mangle)]
extern "C" fn vna_atan2f(y: f32, x: f32) -> f32 {
    vna_core::math::atan2f(y, x)
}
#[unsafe(no_mangle)]
extern "C" fn vna_log10f_x_10(x: f32) -> f32 {
    vna_core::math::log10f_x_10(x)
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        cortex_m::asm::wfi()
    }
}
#[cortex_m_rt::entry]
fn main() -> ! {
    early_dfu();
    unsafe extern "C" {
        static mut __euninit: u32;
        fn vna_rust_main() -> !;
    }
    wr((&raw mut __euninit) as usize, 0x55555555);
    cortex_m::interrupt::disable();
    let p = clock::init();
    gpio::init_board_pins();
    i2c::init(p.PB8, p.PB9);
    io::init();
    vna_app::load_config::<vna_core::plot::H, H_POINTS>(
        unsafe { &mut *(&raw mut T13_APP) },
        &flash::FlashPort,
    );
    transport::prepare(p.USB, p.PA12, p.PA11);
    // All active vectors now have priorities and initialized peripherals.
    unsafe {
        cortex_m::interrupt::enable();
    }
    unsafe { vna_rust_main() }
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn panel_idle() {
    cortex_m::asm::wfi()
}
