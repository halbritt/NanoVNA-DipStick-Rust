use super::*;
const A: usize = 0x48000000;
const B: usize = 0x48000400;
const ADC: usize = 0x40012400;
fn mode(base: usize, pin: usize, mode: u32, pull: u32) {
    let shift = 2 * pin;
    modify(base + 12, 3 << shift, pull << shift);
    modify(base, 3 << shift, mode << shift);
}
pub fn init() {
    modify(0x40021014, 0, (7 << 17) | 1);
    modify(0x40021018, 0, 1 | (1 << 9));
    modify(0x4002101c, 0, 1 << 14);
    vna_drive_scan_led(true);
    mode(0x48000800, 13, 1, 0);
    for n in [12, 13, 15] {
        modify(B + 36, 15 << (4 * (n - 8)), 0);
        mode(B, n, 2, 1);
    }
    // HSI14 auto-starts on ADC request. Calibration must be followed
    // by a retry of ADEN if the peripheral clears it on the first cycle.
    wr(ADC + 8, 1 << 31);
    let start = BoardClock.now();
    while rd(ADC + 8) & (1 << 31) != 0 {
        if BoardClock.now().elapsed_since(start).0 > 1000 {
            return;
        }
    }
    while rd(ADC) & 1 == 0 {
        if rd(ADC + 8) & 1 == 0 {
            wr(ADC + 8, 1);
        }
        if BoardClock.now().elapsed_since(start).0 > 2000 {
            return;
        }
    }
    wr(ADC + 0x308, (1 << 22) | (1 << 24));
    wr(ADC + 0x14, 7);
}
fn adc(channel: u32) -> i32 {
    if rd(ADC + 8) & 1 == 0 {
        return 0;
    }
    wr(ADC + 0x28, 1 << channel);
    let mut sum = 0;
    let start = BoardClock.now();
    for _ in 0..8 {
        wr(ADC + 8, 5);
        while rd(ADC + 8) & 4 != 0 {
            if BoardClock.now().elapsed_since(start).0 >= 200 {
                return 0;
            }
        }
        sum += rd(ADC + 0x40);
    }
    (sum / 8) as i32
}
#[unsafe(no_mangle)]
extern "C" fn battery_mv() -> i32 {
    let vref = adc(17);
    if vref == 0 {
        return -1;
    }
    let cal = unsafe { core::ptr::read_volatile(0x1ffff7ba as *const u16) };
    ((6600 * adc(18)) >> 12) * i32::from(cal) / vref
}
#[unsafe(no_mangle)]
extern "C" fn touch_prepare_sense() {
    mode(B, 1, 0, 0);
    mode(A, 7, 0, 2);
    wr(B + 24, 1);
    wr(A + 24, 1 << 6);
    mode(B, 0, 1, 0);
    mode(A, 6, 1, 0);
}
#[unsafe(no_mangle)]
extern "C" fn touch_status() -> i32 {
    i32::from(adc(7) > 2000)
}
#[unsafe(no_mangle)]
extern "C" fn touch_measure_y() -> i32 {
    wr(B + 24, 1 << 16);
    mode(A, 7, 3, 0);
    adc(7)
}
#[unsafe(no_mangle)]
extern "C" fn touch_measure_x() -> i32 {
    wr(B + 24, 2);
    wr(A + 24, 1 << 23);
    mode(B, 1, 1, 0);
    mode(A, 7, 1, 0);
    mode(B, 0, 0, 0);
    mode(A, 6, 3, 0);
    adc(6)
}
const EXTI: usize = 0x40010400;
#[unsafe(no_mangle)]
extern "C" fn vna_rocker_enable_release() {
    modify(EXTI + 8, 0, 14);
    modify(EXTI + 12, 0, 14);
    wr(EXTI + 20, 14);
    modify(EXTI, 0, 14);
    wr(0xe000e100, (1 << 5) | (1 << 6));
}
#[cortex_m_rt::interrupt]
fn EXTI0_1() {
    wr(EXTI + 20, 2);
    rocker::sample()
}
#[cortex_m_rt::interrupt]
fn EXTI2_3() {
    wr(EXTI + 20, 12);
    rocker::sample()
}

const DMA: usize = 0x40020000;
const CH4: usize = DMA + 0x44;
const SPI2: usize = 0x40003800;
#[unsafe(no_mangle)]
static mut audio_dma: [[u32; 48]; 2] = [[0; 48]; 2];
pub fn start_audio() {
    wr(CH4, 0);
    wr(DMA + 4, 15 << 12);
    wr(CH4 + 4, 192);
    wr(CH4 + 8, (SPI2 + 12) as u32);
    wr(CH4 + 12, (&raw mut audio_dma) as u32);
    wr(0xe000e100, 1 << 11);
    wr(CH4, 0x35a7); // very high priority, circular 16-bit, HT/TC interrupts
    wr(SPI2, 0);
    wr(SPI2 + 4, 1);
    wr(SPI2 + 0x20, 0);
    wr(SPI2 + 0x1c, 0x0db0); // I2S slave RX, DSP/PCM, codec frame sync
}
#[cortex_m_rt::interrupt]
fn DMA1_CHANNEL4_5_6_7() {
    let flags = (rd(DMA) >> 12) & 15;
    wr(DMA + 4, flags << 12);
    if !matches!(flags & 14, 2 | 4) {
        return;
    }
    let half = usize::from(flags & 2 != 0);
    let count = rd(CH4 + 4);
    if usize::from(count > 0 && count <= 96) == half {
        return;
    }
    // DMA retains ownership. Reject a copy if the other half completes.
    let ptr = (&raw const audio_dma).cast::<u32>();
    let data: [u32; 48] =
        core::array::from_fn(|i| unsafe { ptr.add(half * 48 + i).read_volatile() });
    if rd(DMA) & (14 << 12) != 0 {
        return;
    }
    let callback = critical_section::with(|cs| AUDIO_SINK.borrow(cs).get());
    if let Some(f) = callback {
        f(0, false, unsafe { &*data.as_ptr().cast::<AudioBlock>() })
    }
}
