use super::{modify, rd, wr};
use vna_hal::{Monotonic, Ticks};
const RCC_APB1ENR: usize = 0x4002101c;
include!("../rtc_clock.rs");
pub struct BoardClock;
impl Monotonic for BoardClock {
    fn now(&self) -> Ticks {
        Ticks(rd(0x40000024))
    }
    fn delay(&self, t: Ticks) {
        let start = self.now();
        while self.now().elapsed_since(start).0 < t.0 {}
    }
}
#[inline(never)]
#[unsafe(no_mangle)]
pub fn wait_for_interrupt() {
    cortex_m::asm::dsb();
    cortex_m::asm::wfi()
}
#[cortex_m_rt::exception]
fn SysTick() {}
pub fn init() -> embassy_stm32::Peripherals {
    use embassy_stm32::rcc::{Pll, PllMul, PllPreDiv, PllSource, Sysclk};
    let mut config = embassy_stm32::Config::default();
    config.rcc.ls = resolve_rtc_clock();
    config.rcc.pll = Some(Pll {
        src: PllSource::HSI,
        prediv: PllPreDiv::DIV2,
        mul: PllMul::MUL12,
    });
    config.rcc.sys = Sysclk::PLL1_P;
    config.rcc.hsi48.as_mut().unwrap().sync_from_usb = true;
    let p = embassy_stm32::init(config);
    // SYSCLK on I2C1, HSI48 on USB. TIM2 keeps the instrument's 10 us
    // timebase independent of the Embassy TIM3 alarm driver.
    modify(0x40021030, 1 << 7, 1 << 4);
    modify(RCC_APB1ENR, 0, 1);
    wr(0x40000028, 479);
    wr(0x4000002c, u32::MAX);
    wr(0x40000014, 1);
    wr(0x40000010, 0);
    wr(0x40000000, 1);
    // Mask the HAL DMA vectors before enabling the channel 4 audio IRQ.
    wr(0xe000e180, 7 << 9);
    wr(0xe000e280, 7 << 9);
    // M0 priorities use the top two bits. Writes must be word accesses.
    for (irq, level) in [(11, 0), (5, 1), (6, 1), (31, 1), (16, 2), (18, 3)] {
        let shift = 8 * (irq % 4);
        modify(
            0xe000e400 + 4 * (irq / 4),
            255 << shift,
            level << (shift + 6),
        );
    }
    // A bounded wakeup even if the codec stops producing interrupts.
    modify(0xe000ed20, 0xff000000, 0xc0000000);
    wr(0xe000e014, 47999);
    wr(0xe000e018, 0);
    wr(0xe000e010, 7);
    p
}
