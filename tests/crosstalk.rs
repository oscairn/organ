//! The compartment crosstalk is model data (oscairn/organ#2).
//!
//! setBfree's default compartment model (src/tonegen.c:850-861) mixes a
//! wheel's `wheelPairs` partner into its terminal at
//! `defaultCompartmentCrosstalk` (src/tonegen.c:311, 0.01 = -40 dB). The
//! engine applies the same mix to the per-wheel gains, so a held key's own
//! wheel sounds at `1 - level` and its partner at `level`: the partner is
//! `20 log10(level / (1 - level))` dB below the wheel, -39.96 dB for setBfree's
//! 0.01.

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, VOLUME};
use oscairn_organ::voicing::Voicing;
use oscairn_organ::wheels::{key_wheel, wheel_freq, OutOfRange, WHEEL_PAIR};

/// The magnitude of `x` at `freq`, Hann-windowed, over the whole slice.
fn magnitude(x: &[f32], freq: f64, rate: f64) -> f64 {
    let n = x.len() as f64;
    let w = 2.0 * std::f64::consts::PI * freq / rate;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &v) in x.iter().enumerate() {
        let win = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (n - 1.0)).cos();
        let a = w * i as f64;
        re += v as f64 * win * a.cos();
        im -= v as f64 * win * a.sin();
    }
    re.hypot(im)
}

/// The level of the held key's pair wheel below its own wheel, in dB.
fn pair_level(rate: f64, voicing: &Voicing) -> f64 {
    // MIDI 56's 8' tap is wheel 32 (setBfree's wheel 33, nominally MIDI
    // 24 + 32); its compartment partner is setBfree's wheel 81
    // (src/tonegen.c:181-191), four octaves up. Middle C's wheel (37) has no
    // partner.
    let own = key_wheel(56, 0, OutOfRange::Extend, 1);
    assert_eq!(own, 32);
    assert_ne!(WHEEL_PAIR[own], 0, "wheel {own} has no pair");
    let partner = WHEEL_PAIR[own] as usize - 1;
    let (f_own, f_partner) = (wheel_freq(own), wheel_freq(partner));

    let mut engine = Engine::new();
    engine.activate(rate, voicing);
    let params = Params::new();
    for d in 0..9 {
        params.set(d, 0);
    }
    // Only the 8' drawbar: the key sounds its own wheel and nothing else.
    params.set(2, 8);
    params.set(VOLUME, 1_000_000);
    engine.note_on(56, 1.0, 0);
    let (mut left, mut right) = ([0.0f32; 128], [0.0f32; 128]);
    // Past the key click.
    for _ in 0..(8192 / 128) {
        engine.render(&params, &mut left, &mut right);
    }
    let mut x = Vec::new();
    for _ in 0..(16384 / 128) {
        engine.render(&params, &mut left, &mut right);
        x.extend_from_slice(&left);
    }
    20.0 * (magnitude(&x, f_partner, rate) / magnitude(&x, f_own, rate)).log10()
}

#[test]
fn b3_crosstalk_puts_the_pair_wheel_at_minus_40_db() {
    for &rate in &[44100.0, 48000.0, 96000.0] {
        let on = pair_level(
            rate,
            &oscairn_organ::model::read(std::path::Path::new(
                "Models/hammond/Hammond B-3.ovoicing/voicing.json",
            ))
            .unwrap()
            .voicing,
        );
        assert!(
            (on + 40.0).abs() <= 0.5,
            "the B3's pair wheel at {rate} Hz: {on} dB"
        );
        // The default model has no crosstalk: only the table's own noise.
        let off = pair_level(rate, &Voicing::default());
        assert!(off < -60.0, "the default model at {rate} Hz: {off} dB");
    }
}
#[test]
fn a_released_key_leaves_no_crosstalk_behind() {
    // A note event updated the wheel sums without the partner mix: after a
    // key's release ended, the held sum kept a -40 dB trace of its partner
    // wheels and lacked 1% of its own, until the next rebuild.
    let voicing = Voicing {
        compartment_crosstalk: 0.01,
        ..Voicing::default()
    };
    let params = Params::new();
    let render = |release: bool| {
        let mut e = Engine::new();
        e.activate(48000.0, &voicing);
        e.note_on(56, 1.0, 0);
        if release {
            e.note_on(60, 1.0, 0);
        }
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        e.render(&params, &mut l, &mut r);
        if release {
            e.note_off(60, 0);
        }
        // One second: the release (0.41 s to the cutoff) is over.
        let mut out = Vec::new();
        for _ in 0..375 {
            e.render(&params, &mut l, &mut r);
            out.extend_from_slice(&l);
        }
        out
    };
    let (released, only) = (render(true), render(false));
    let tail = released.len() - 4800;
    let d = released[tail..]
        .iter()
        .zip(&only[tail..])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        d < 1e-5,
        "0.1 s after the release ended the output is {d} from the key held alone"
    );
}
