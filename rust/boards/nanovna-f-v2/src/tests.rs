use super::*;
use vna_core::{cal::Grid, headless as wire};

#[derive(Default)]
struct Trace(Vec<String>);
impl synth::Bus for Trace {
    fn si(&mut self, reg: u8, data: &[u8]) -> Result<(), ()> {
        self.0.push(format!(
            "S {reg} {}",
            data.iter().map(|b| format!("{b:02x}")).collect::<String>()
        ));
        Ok(())
    }
    fn hmc(&mut self, ch: u8, r: u8, v: u32) {
        self.0.push(format!("H {ch} {r} {v}"));
    }
    fn select(&mut self, high: bool) {
        self.0.push(format!("B {}", u8::from(high)));
    }
}
#[test]
fn tuning_matches_revd() {
    let mut bus = Trace::default();
    synth::init_si(&mut bus).unwrap();
    for ch in 0..2 {
        synth::init_hmc(&mut bus, ch);
    }
    let mut source = synth::Source::default();
    let mut points = Vec::new();
    for hz in [
        50_000,
        500_000,
        500_001,
        4_000_000,
        4_000_001,
        14_200_000,
        100_000_000,
        100_000_001,
        134_999_999,
        135_000_000,
        135_000_000,
        433_920_000,
        1_000_000_000,
        1_500_000_000,
        1_500_000_001,
        2_450_000_000,
        3_000_000_000,
        101_000_000,
        50_000,
    ] {
        let ms = source.program(&mut bus, hz).unwrap();
        points.push(hz.to_string());
        bus.0.push(format!("W {ms}"));
    }
    assert!(source.program(&mut bus, 49_999).is_err());
    assert!(source.program(&mut bus, 3_000_000_001).is_err());
    let reference = std::process::Command::new("python3")
        .arg("reference.py")
        .args(points)
        .output()
        .unwrap();
    assert!(
        reference.status.success(),
        "{}",
        String::from_utf8_lossy(&reference.stderr)
    );
    let expected = String::from_utf8(reference.stdout).unwrap();
    for (i, (c, r)) in expected.lines().zip(&bus.0).enumerate() {
        assert_eq!(c, r, "command {i}");
    }
    assert_eq!(expected.lines().count(), bus.0.len());
}
#[test]
fn rf_preserves_phase_across_wrap() {
    let sample = |start: usize, n: usize, amp: f64, phase: f64| {
        let mut p = dsp::Phasor::default();
        for i in start..start + n {
            let x = 2048.0 + amp * (std::f64::consts::TAU * (i % 10) as f64 / 10.0 + phase).cos();
            p.add(i % 3000, x.round() as u16);
        }
        p.value()
    };
    for n in [900, 3000] {
        let reference = sample(2913, n, 1000., 0.4);
        let dut = sample(2913 + n + 159, n, 500., 0.4 + std::f64::consts::FRAC_PI_2);
        let [i, q] = dsp::ratio(dut, reference).unwrap();
        assert!(i.abs() < 0.001 && (q - 0.5).abs() < 0.001);
        assert_eq!(dsp::ratio(dut, [0., 0.]), None);
    }
}
#[test]
fn correct_known_load() {
    let mut terms = [[0.; 2]; 5];
    terms[0] = [0.01, -0.02];
    terms[1] = [0.1, 0.];
    terms[2] = [0.95, 0.];
    assert_eq!(dsp::correct(terms[0], &terms), [0., 0.]);
    assert!((dsp::correct([0.51, -0.02], &terms)[0] - 0.5).abs() < 1e-6);
}
#[test]
fn grid_and_frame_limits() {
    let g = Grid {
        start: 50_000,
        stop: 3_000_000_000,
        points: 101,
    };
    assert_eq!(frequency(g, 0), g.start);
    assert_eq!(frequency(g, 100), g.stop);
    assert_eq!(frequency(Grid { points: 1, ..g }, 0), g.start);
    let mut bytes = [0; wire::MAX_WIRE];
    for (f, valid) in [(g.stop, true), (g.stop + 1, false)] {
        let args = [
            g.start.to_le_bytes().as_slice(),
            &f.to_le_bytes(),
            &g.points.to_le_bytes(),
        ]
        .concat();
        let n = wire::encode(wire::SWEEP, 3, &args, &mut bytes).unwrap();
        let mut dec = wire::Decoder::new();
        let req = bytes[..n]
            .iter()
            .find_map(|&b| dec.push_with_limits(b, LIMITS))
            .unwrap();
        assert_eq!(req.operation.is_ok(), valid);
        let req = bytes[..n].iter().find_map(|&b| dec.push(b)).unwrap();
        assert!(req.operation.is_err());
    }
}

#[test]
fn contacts_ignore_a_bounce_and_count_one_release() {
    let mut k = keys::Keys::default();
    k.tick(2);
    k.tick(0);
    for _ in 0..12 {
        k.tick(2);
    }
    assert_eq!(k.encode(true)[..2], [4, 2]);
    for _ in 0..12 {
        k.tick(0);
    }
    let bytes = k.encode(false);
    assert_eq!((bytes[0], bytes[4], bytes[10], bytes[14]), (0, 4, 1, 1));
}
