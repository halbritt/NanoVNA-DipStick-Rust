//! At 1.5 MS/s each 150 kHz IF period is exactly ten sample positions.
//! Index by physical DMA position so phase survives input switching and wrap.
use vna_core::cal::{self, ErrorTerms, Sample};
const COS: [i32; 10] = [
    32767, 26509, 10126, -10126, -26509, -32767, -26509, -10126, 10126, 26509,
];
const SIN: [i32; 10] = [
    0, 19260, 31163, 31163, 19260, 0, -19260, -31163, -31163, -19260,
];

#[derive(Default)]
pub struct Phasor {
    i: i64,
    q: i64,
}
impl Phasor {
    #[inline(always)]
    pub fn add(&mut self, pos: usize, sample: u16) {
        let k = pos % 10;
        self.i += i64::from(i32::from(sample) * COS[k]);
        self.q -= i64::from(i32::from(sample) * SIN[k]);
    }
    pub fn value(self) -> Sample {
        [self.i as f32, self.q as f32]
    }
}
pub fn ratio([i, q]: Sample, [a, b]: Sample) -> Option<Sample> {
    let power = a * a + b * b;
    if power <= 0.0 {
        return None;
    }
    Some([(i * a + q * b) / power, (q * a - i * b) / power])
}
pub fn correct(sample: Sample, terms: &ErrorTerms) -> Sample {
    let v = cal::correct_reflection(sample, terms);
    if v.iter().all(|x| x.is_finite()) {
        v
    } else {
        sample
    }
}
