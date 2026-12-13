#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
mod dsp;
#[cfg(target_os = "none")]
mod hardware;
#[cfg(target_os = "none")]
mod instrument;
mod keys;
#[cfg(target_os = "none")]
mod serial;
mod synth;
#[cfg(test)]
mod tests;
#[cfg(not(target_os = "none"))]
fn main() {}

use vna_core::cal::Grid;
const LIMITS: Grid = Grid {
    start: 50_000,
    stop: 3_000_000_000,
    points: 101,
};
fn frequency(g: Grid, i: u16) -> u32 {
    g.start
        + (u64::from(g.stop - g.start) * u64::from(i)
            / u64::from(g.points.saturating_sub(1).max(1))) as u32
}

#[cfg(target_os = "none")]
mod startup {
    use crate::{hardware, instrument, serial};
    use cortex_m::peripheral::NVIC;
    use embassy_at32::{pac::at32f403a::Interrupt as Irq, time_driver};
    use embassy_executor::InterruptExecutor;
    // The SYSJOINT updater jumps to our reset vector without a complete reset.
    // Drop inherited interrupts before any Rust statics or .data are used.
    core::arch::global_asm!(
        r#"
    .section .text.__pre_init,"ax"
    .global __pre_init
    .thumb_func
    __pre_init:
        cpsid i
        movs r0,#0
        msr control,r0
        msr basepri,r0
        isb
        ldr r1,=0x20018000
        msr msp,r1
        ldr r1,=0xe000e010
        str r0,[r1]
        ldr r1,=0xe000ed04
        ldr r2,=0x0a000000
        str r2,[r1]
        ldr r1,=0xe000e180
        mvns r0,r0
        str r0,[r1]
        str r0,[r1,#4]
        str r0,[r1,#8]
        str r0,[r1,#256]
        str r0,[r1,#260]
        str r0,[r1,#264]
        dsb
        isb
        bx lr
    "#
    );
    unsafe extern "C" {
        fn hw_clock_init() -> i32;
        fn fv_panel_init(xtal: i32);
        fn fv_usb_init();
        fn fv_usb_irq();
    }
    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo) -> ! {
        loop {
            cortex_m::asm::wfi()
        }
    }
    #[cortex_m_rt::exception]
    fn SysTick() {
        time_driver::systick_tick();
        hardware::feed_watchdog();
    }
    static USB_TASK: InterruptExecutor = InterruptExecutor::new();
    // TMR7 is not clocked. Only its unused vector is used to pend the executor.
    #[unsafe(no_mangle)]
    extern "C" fn TMR7() {
        unsafe { USB_TASK.on_interrupt() }
    }
    #[unsafe(no_mangle)]
    extern "C" fn USBFS_H_CAN1_TX() {
        unsafe { fv_usb_irq() }
    }
    #[unsafe(no_mangle)]
    extern "C" fn USBFS_L_CAN1_RX0() {
        unsafe { fv_usb_irq() }
    }

    #[embassy_executor::main]
    async fn main(_spawner: embassy_executor::Spawner) {
        let mut cp = cortex_m::Peripherals::take().unwrap();
        // Keep the Rev.D-tested 12 MHz crystal / 168 MHz core / 21 MHz ADC setup.
        let xtal = unsafe { hw_clock_init() };
        unsafe {
            fv_panel_init(xtal);
        }
        cp.DCB.enable_trace();
        cp.DWT.enable_cycle_counter();
        time_driver::init(cp.SYST, 168_000_000).unwrap();
        unsafe {
            cp.NVIC.set_priority(Irq::TMR7, 0xc0);
            cp.NVIC.set_priority(Irq::USBFS_H_CAN1_TX, 0x80);
            cp.NVIC.set_priority(Irq::USBFS_L_CAN1_RX0, 0x80);
            cortex_m::interrupt::enable();
            embassy_at32::usb::enable_usb_clock(168_000_000).unwrap();
            fv_usb_init();
            NVIC::unmask(Irq::USBFS_H_CAN1_TX);
            NVIC::unmask(Irq::USBFS_L_CAN1_RX0);
        }
        USB_TASK.start(Irq::TMR7).spawn(serial::link().unwrap());
        instrument::run().await
    }
}
