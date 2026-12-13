//! Rev.D only. Foreground owns GPIO, RF, ADC1 and DMA1 channel 1.
//! Register addresses and switch truth table follow NANOVNA_F_V2/rf.c.
use crate::{
    dsp::{Phasor, ratio},
    synth::{self, Bus, Source},
};
use cortex_m::peripheral::DWT;
use vna_core::cal::Sample;

unsafe extern "C" {
    fn pin_mode(port: u32, pin: i32, mode: i32);
    fn delay_ms(n: u32);
    fn udelay(n: u32);
}
const A: u32 = 0x40010800;
const B: u32 = 0x40010c00;
const C: u32 = 0x40011000;
const E: u32 = 0x40011800;
const ADC: u32 = 0x40012400;
const DMA: u32 = 0x40020000;
const LEN: usize = 3000;
// DMA writes continuously. No Rust references to this memory may exist.
static mut RING: [u16; LEN] = [0; LEN];

#[inline(always)]
fn read(reg: u32) -> u32 {
    unsafe { (reg as *const u32).read_volatile() }
}
#[inline(always)]
fn write(reg: u32, value: u32) {
    unsafe { (reg as *mut u32).write_volatile(value) }
}
fn set(reg: u32, bits: u32) {
    write(reg, read(reg) | bits);
}
#[inline(always)]
fn pin(port: u32, n: u32, on: bool) {
    write(port + 16, 1 << (if on { n } else { n + 16 }));
}
pub fn wait(ms: u64) {
    unsafe { delay_ms(ms as u32) }
}
fn us(n: u32) {
    unsafe { udelay(n) }
}
pub fn feed_watchdog() {
    write(0x40003000, 0xaaaa);
}

struct Pins;
fn send(mut byte: u8) -> bool {
    for _ in 0..8 {
        pin(B, 9, byte & 128 != 0);
        us(2);
        pin(B, 8, true);
        us(2);
        pin(B, 8, false);
        byte <<= 1;
    }
    pin(B, 9, true);
    us(2);
    pin(B, 8, true);
    us(2);
    let ack = read(B + 8) & (1 << 9) == 0;
    pin(B, 8, false);
    us(2);
    ack
}
impl Bus for Pins {
    fn si(&mut self, reg: u8, data: &[u8]) -> Result<(), ()> {
        pin(B, 9, true);
        pin(B, 8, true);
        us(2);
        pin(B, 9, false);
        us(2);
        pin(B, 8, false);
        us(2);
        let ok = send(0xc0) && send(reg) && data.iter().all(|&b| send(b));
        pin(B, 9, false);
        us(2);
        pin(B, 8, true);
        us(2);
        pin(B, 9, true);
        us(2);
        if ok { Ok(()) } else { Err(()) }
    }
    fn hmc(&mut self, ch: u8, reg: u8, val: u32) {
        let (en, clk) = if ch == 0 { (2, 4) } else { (6, 5) };
        pin(E, en, false);
        us(1);
        pin(E, en, true);
        us(1);
        pin(E, clk, false);
        us(1);
        // Seven address bits, 24 data bits and a trailing zero.
        let word = (u32::from(reg & 31) << 25) | ((val & 0xffffff) << 1);
        for bit in (0..32).rev() {
            pin(E, clk, false);
            pin(E, 3, word & (1 << bit) != 0);
            us(1);
            pin(E, clk, true);
            us(1);
        }
        pin(E, clk, false);
        us(1);
        pin(E, en, false);
        us(1);
    }
    fn select(&mut self, high: bool) {
        pin(A, 7, !high);
        pin(B, 1, high);
        pin(C, 1, false);
        pin(C, 2, false);
    }
}

fn position() -> usize {
    let left = read(DMA + 12) as usize;
    if (1..=LEN).contains(&left) {
        LEN - left
    } else {
        0
    }
}
fn adc_start() -> bool {
    set(0x40021014, 1);
    set(0x40021018, 1 << 9);
    unsafe { pin_mode(A, 6, 0) };
    write(DMA + 8, 0);
    write(DMA + 16, ADC + 0x4c);
    write(DMA + 20, (&raw mut RING) as u32);
    write(DMA + 12, LEN as u32);
    write(DMA + 8, 0x15a1); // circular, increment memory, halfwords
    write(ADC + 4, 0);
    write(ADC + 8, 1);
    wait(2);
    for mask in [8, 4] {
        set(ADC + 8, mask);
        if !(0..200_000).any(|_| read(ADC + 8) & mask == 0) {
            return false;
        }
    }
    write(ADC + 0x10, 0);
    write(ADC + 0x2c, 0);
    write(ADC + 0x34, 6);
    write(ADC + 8, 3 | (1 << 8) | (7 << 17) | (1 << 20));
    set(ADC + 8, 1 << 22);
    wait(3);
    let start = position();
    us(100);
    position() != start
}

enum Input {
    Reference,
    Reflection,
    Transmission,
}
fn capture(which: Input, samples: usize) -> Option<Sample> {
    let tx = matches!(which, Input::Transmission);
    pin(C, 3, false);
    pin(C, 4, matches!(which, Input::Reference));
    pin(A, 5, !tx);
    pin(B, 0, tx);
    // Allow 100 us for switch settling. Preserve the phase of the continuous
    // sampling clock, even for a 3000-sample calibration crossing a ring wrap.
    us(100);
    let start = DWT::cycle_count();
    let mut cursor = position();
    let mut sum = Phasor::default();
    let mut consumed = 0;
    let mut idle = 0;
    while consumed < samples {
        let end = position();
        let cycles = DWT::cycle_count().wrapping_sub(start);
        // 168 MHz / 1.5 MS/s = 112 cycles/sample. Never accept stale data.
        if cycles > (consumed + LEN) as u32 * 112 || cycles > 168_000 * 6 {
            return None;
        }
        let avail = if end >= cursor {
            end - cursor
        } else {
            LEN - cursor
        };
        let count = avail.min(samples - consumed);
        if count == 0 {
            idle += 1;
            if idle > 50_000 {
                return None;
            }
            continue;
        }
        idle = 0;
        for k in cursor..cursor + count {
            let sample = unsafe { (&raw const RING).cast::<u16>().add(k).read_volatile() };
            sum.add(k, sample);
        }
        if DWT::cycle_count().wrapping_sub(start) > (consumed + LEN) as u32 * 112 {
            return None;
        }
        consumed += count;
        cursor += count;
        if cursor == LEN {
            cursor = 0;
        }
    }
    Some(sum.value())
}

pub struct Radio {
    source: Source,
}
impl Radio {
    pub fn start() -> (Self, i32) {
        for (p, pins, mode) in [
            (A, 0x1a0, 3),
            (B, 3, 3),
            (C, 0x41e, 3),
            (C, 0x1020, 2),
            (E, 0x7c, 2),
            (B, 128, 2),
            (B, 0x300, 7),
        ] {
            for n in 0..16 {
                if pins & (1 << n) != 0 {
                    pin(p, n, p == B && n >= 7 || p == C && n == 10);
                    unsafe {
                        pin_mode(p, n as i32, mode);
                    }
                }
            }
        }
        wait(20);
        let si = synth::init_si(&mut Pins).is_ok();
        wait(100);
        for value in [false, true] {
            for n in [2, 6, 4, 5] {
                pin(E, n, value);
            }
            if !value {
                wait(5);
            }
        }
        us(5);
        synth::init_hmc(&mut Pins, 0);
        wait(100);
        synth::init_hmc(&mut Pins, 1);
        let adc = adc_start();
        pin(A, 8, true);
        (
            Self {
                source: Source::default(),
            },
            i32::from(si) + 2 * i32::from(adc),
        )
    }
    pub fn tune(&mut self, hz: u32) -> Option<u64> {
        self.source.program(&mut Pins, hz).ok()
    }
    pub fn measure(&mut self, n: usize, both: bool) -> Option<[Sample; 2]> {
        let r = capture(Input::Reference, n)?;
        let s11 = ratio(capture(Input::Reflection, n)?, r)?;
        let s21 = if both {
            ratio(capture(Input::Transmission, n)?, r)?
        } else {
            [0.; 2]
        };
        Some([s11, s21])
    }
}
