use crate::usb;
use embassy_stm32::{
    Peri, bind_interrupts,
    peripherals::{PA11, PA12, USB},
};
use embassy_usb::{
    Builder,
    class::cdc_acm::{CdcAcmClass, State},
    driver::EndpointAddress,
};
use stm32_metapac::interrupt;
bind_interrupts!(struct Irqs {
    USB => embassy_stm32::usb::InterruptHandler<USB>;
});
static EXEC: embassy_executor::InterruptExecutor = embassy_executor::InterruptExecutor::new();
#[cortex_m_rt::interrupt]
fn TIM7() {
    unsafe { EXEC.on_interrupt() }
}
type Pins = (Peri<'static, USB>, Peri<'static, PA12>, Peri<'static, PA11>);
static mut PINS: Option<Pins> = None;
pub fn prepare(dev: Peri<'static, USB>, dp: Peri<'static, PA12>, dm: Peri<'static, PA11>) {
    // One boot-time handoff before enabling interrupts.
    unsafe {
        PINS = Some((dev, dp, dm));
    }
}
pub fn start() {
    usb::disconnect_pulse();
    let (dev, dp, dm) = unsafe { (&mut *(&raw mut PINS)).take().unwrap() };
    EXEC.start(stm32_metapac::Interrupt::TIM7)
        .spawn(pump(dev, dp, dm).unwrap());
}
#[embassy_executor::task]
async fn pump(dev: Peri<'static, USB>, dp: Peri<'static, PA12>, dm: Peri<'static, PA11>) {
    let driver = embassy_stm32::usb::Driver::new(dev, Irqs, dp, dm);
    // Only the singleton USB task takes these references, once at startup.
    static mut CONFIG: [u8; 72] = [0; 72];
    static mut BOS: [u8; 12] = [0; 12];
    static mut CONTROL: [u8; 64] = [0; 64];
    static mut HANDLER: usb::BusHandler = usb::BusHandler;
    static mut STATE: State<'static> = State::new();
    let (config, bos, control, handler, state) = unsafe {
        (
            &mut *(&raw mut CONFIG),
            &mut *(&raw mut BOS),
            &mut *(&raw mut CONTROL),
            &mut *(&raw mut HANDLER),
            &mut *(&raw mut STATE),
        )
    };
    let mut builder = Builder::new(
        driver,
        usb::device_config("400"),
        config,
        bos,
        &mut [],
        control,
    );
    builder.handler(handler);
    let class = CdcAcmClass::new_with_endpoints(
        &mut builder,
        state,
        64,
        Some(EndpointAddress::from(0x82u8)),
        Some(EndpointAddress::from(0x01u8)),
        Some(EndpointAddress::from(0x81u8)),
    );
    let device = builder.build();
    let (tx, rx) = class.split();
    embassy_futures::join::join3(usb::device_run(device), usb::rx_pump(rx), usb::tx_pump(tx)).await;
}
