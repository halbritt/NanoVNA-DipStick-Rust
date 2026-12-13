//! Rev.D tuning, following the register sequences in NANOVNA_F_V2/rf.c.
//! Keep the two clocks 150 kHz apart on either side of the source switch.
pub const SPLIT: u32 = 135_000_000;
const XTAL: u32 = 24_000_000;
const IF_HZ: u32 = 150_000;

pub trait Bus {
    fn si(&mut self, reg: u8, bytes: &[u8]) -> Result<(), ()>;
    fn hmc(&mut self, channel: u8, reg: u8, value: u32);
    fn select(&mut self, high: bool);
}

fn params(n: u32, d: u32, r: u8) -> ([u8; 8], bool) {
    let a = n / d;
    let mut b = n % d;
    let mut c = d;
    if b == 0 {
        c = 1;
    } else {
        let (mut x, mut y) = (b, c);
        while y != 0 {
            (x, y) = (y, x % y);
        }
        b /= x;
        c /= x;
        while c >= 1 << 20 {
            b >>= 1;
            c >>= 1;
        }
        if b == 0 {
            c = 1;
        }
    }
    let frac = 128 * b / c;
    let p1 = 128 * a + frac - 512;
    let p2 = 128 * b - frac * c;
    (
        [
            (c >> 8) as u8,
            c as u8,
            r | ((p1 >> 16) & 3) as u8,
            (p1 >> 8) as u8,
            p1 as u8,
            (((c >> 16) << 4) | (p2 >> 16)) as u8,
            (p2 >> 8) as u8,
            p2 as u8,
        ],
        b == 0,
    )
}

fn output(bus: &mut impl Bus, ch: u8, pll_b: bool, n: u32, d: u32, r: u8) -> Result<(), ()> {
    let (data, integer) = params(n, d, r);
    bus.si(42 + 8 * ch, &data)?;
    bus.si(
        16 + ch,
        &[0x0c | ((pll_b as u8) << 5) | ((integer as u8) << 6)],
    )
}

pub fn init_si(bus: &mut impl Bus) -> Result<(), ()> {
    bus.si(3, &[255])?;
    bus.si(16, &[128; 3])?;
    bus.si(183, &[0xc0])?;
    for reg in [26, 34] {
        bus.si(reg, &params(32, 1, 0).0)?;
    }
    bus.si(177, &[0xa0])?;
    output(bus, 2, true, 104, 1, 0)?;
    bus.si(3, &[0])
}

pub fn init_hmc(bus: &mut impl Bus, ch: u8) {
    for (r, v) in [
        (1, 1),
        (2, 1),
        (5, 0xe090),
        (5, 0x898),
        (5, 0),
        (6, 0xf4a),
        (7, 0xccd),
        (8, 0xc1beff),
        (9, 0x376e),
        (10, 0x2046),
        (11, 0x7c061),
        (15, 0x81),
    ] {
        bus.hmc(ch, r, v);
    }
}

fn high_frequency(bus: &mut impl Bus, ch: u8, hz: u32) {
    let k = 3_000_000_000 / hz;
    let div = (k & !1).clamp(1, 62);
    let vco = hz * div;
    let frac = ((u64::from(vco % XTAL) << 24) / u64::from(XTAL)) as u32;
    init_hmc(bus, ch);
    bus.hmc(
        ch,
        5,
        0x6010 | (div << 7) | if div <= 2 { 0x8000 } else { 0 },
    );
    bus.hmc(ch, 5, 0);
    bus.hmc(ch, 3, vco / XTAL);
    bus.hmc(ch, 4, frac);
}

#[derive(Default)]
pub struct Source {
    last: Option<u32>,
    si_tuned: Option<bool>,
}
impl Source {
    /// Return the settling interval in ms. Invalidate the cache on failed writes.
    pub fn program(&mut self, bus: &mut impl Bus, hz: u32) -> Result<u64, ()> {
        if !(50_000..=3_000_000_000).contains(&hz) {
            return Err(());
        }
        if self.last == Some(hz) {
            return Ok(0);
        }
        let old = self.last.take();
        let high = hz >= SPLIT;
        let switched = old.is_none_or(|f| (f >= SPLIT) != high);
        let mut wait = if switched {
            30
        } else if high {
            6
        } else {
            3
        };
        if high && switched {
            bus.si(3, &[255])?;
            bus.si(16, &[128])?;
        }
        if switched {
            for ch in 0..2 {
                bus.hmc(ch, 5, if high { 0xf88 } else { 8 });
            }
        }
        if high {
            high_frequency(bus, 0, hz);
            high_frequency(bus, 1, hz + IF_HZ);
        } else {
            let changed = switched || self.si_tuned != Some(hz > 100_000_000);
            if changed && old.is_none_or(|f| f < SPLIT) {
                bus.si(3, &[255])?;
                bus.si(16, &[128])?;
            }
            let previous = self.si_tuned.take();
            if hz <= 100_000_000 {
                if previous != Some(false) {
                    bus.si(26, &params(32, 1, 0).0)?;
                }
                let shift = if hz <= 500_000 {
                    6
                } else if hz <= 4_000_000 {
                    3
                } else {
                    0
                };
                output(bus, 0, false, XTAL * 32, (hz + IF_HZ) << shift, shift << 4)?;
                output(bus, 1, false, XTAL * 32, hz << shift, shift << 4)?;
            } else {
                for (ch, f) in [(0, hz + IF_HZ), (1, hz)] {
                    bus.si(26 + ch * 8, &params(f * 6, XTAL, 0).0)?;
                    output(bus, ch, ch == 1, 6, 1, 0)?;
                }
                output(bus, 2, true, hz * 6, 8_000_000, 0)?;
            }
            if changed {
                bus.si(177, &[0xac])?;
                bus.si(3, &[0])?;
                wait += 8;
            }
            self.si_tuned = Some(hz > 100_000_000);
        }
        bus.select(high);
        self.last = Some(hz);
        Ok(wait)
    }
}
