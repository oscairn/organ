//! The transistor generator's voicings play at the tonewheel's calibrated
//! level: a ten-note chord with every drawbar out peaks within the range the
//! tonewheel's full chord is held to (src/clap_tests.rs,
//! `output_levels_are_calibrated`).

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, GENERATOR, KEY_CLICK, VOICING};

const CHORD10: [u8; 10] = [36, 43, 48, 52, 55, 60, 64, 67, 72, 76];

/// The peak in dBFS of 0.5 s to 2 s of `keys` held, every drawbar out.
fn chord_peak(generator: u32, voicing: u32) -> f32 {
    let mut e = Engine::new();
    e.activate(48000.0, &oscairn_organ::voicing::Voicing::default());
    let p = Params::new();
    for i in 0..9 {
        p.set(i, 8);
    }
    p.set(KEY_CLICK, 0);
    p.set(GENERATOR, generator);
    p.set(VOICING, voicing);
    for k in CHORD10 {
        e.note_on(k, 1.0, 0);
    }
    let (mut l, mut r) = (vec![0.0f32; 96000], vec![0.0f32; 96000]);
    for c in 0..750 {
        e.render(&p, &mut l[c * 128..(c + 1) * 128], &mut r[c * 128..(c + 1) * 128]);
    }
    20.0 * l[24000..].iter().fold(0.0f32, |a, &v| a.max(v.abs())).log10()
}

#[test]
fn the_transistor_voicings_peak_like_the_tonewheel() {
    let tonewheel = chord_peak(0, 0);
    for voicing in 0..2 {
        // The loudness robbing (oscairn/organ#2) is on by default at -9 dB,
        // so a ten-note chord peaks about 5 dB lower than the -1.7 dBFS it
        // was before (the curve is -4.9998 dB at 10 keys,
        // src/tonegen.c:1885-1914).
        let peak = chord_peak(1, voicing);
        eprintln!("tonewheel {tonewheel:.1} dBFS, transistor voicing {voicing} {peak:.1} dBFS");
        assert!(peak < -6.0 && peak > -8.0, "transistor voicing {voicing}: {peak:.1} dBFS peak");
    }
}
