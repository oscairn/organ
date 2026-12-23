//! The manual's own keys (C2-C7) render bit for bit as they did before keys
//! outside the range could sound (oscairn/organ#2), with either generator.

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, GENERATOR, KEY_CLICK, PERC_ENABLE, VOLUME};
use oscairn_organ::voicing::Voicing;
use oscairn_organ::wheels::OutOfRange;

/// FNV-1a over the bit patterns of every rendered sample, left then right.
fn checksum(samples: &[f32]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &s in samples {
        for b in s.to_bits().to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

/// Every key of the manual alone, then all sixty-one together, at 888888888
/// with the percussion on, through the tonewheel and the transistor
/// generators.
fn render_manual(voicing: &Voicing) -> u64 {
    let mut all = Vec::new();
    for generator in 0..2 {
        let mut engine = Engine::new();
        engine.activate(48000.0, voicing);
        let params = Params::new();
        params.set(VOLUME, 1_000_000);
        params.set(PERC_ENABLE, 1);
        params.set(KEY_CLICK, 3);
        params.set(GENERATOR, generator);
        let mut left = [0.0f32; 128];
        let mut right = [0.0f32; 128];
        let mut block = |engine: &mut Engine, all: &mut Vec<f32>| {
            engine.render(&params, &mut left, &mut right);
            all.extend_from_slice(&left);
            all.extend_from_slice(&right);
        };
        for key in 36u8..=96 {
            engine.note_on(key, 1.0, 0);
            block(&mut engine, &mut all);
            block(&mut engine, &mut all);
            engine.note_off(key, 0);
            block(&mut engine, &mut all);
        }
        for key in 36u8..=96 {
            engine.note_on(key, 1.0, (key as u32 - 36) % 128);
        }
        for _ in 0..4 {
            block(&mut engine, &mut all);
        }
    }
    checksum(&all)
}

/// Recorded before keys outside C2-C7 could sound. Re-recorded when the wheel
/// frequencies became the B-3's real gear ratios and tooth counts
/// (oscairn/organ#2): the tonewheel generator's samples changed; and again
/// when the loudness robbing (oscairn/organ#2) came on by default at -9 dB
/// on the tonewheel generator.
/// Windows renders differently in the last bits (its runtime's sin fills the
/// tables, see `tests/fingerprint.rs`), so it has its own value, recorded
/// from CI's output.
/// Re-recorded when key-click decay was shortened to 4 ms, band-limited
/// (800 Hz HPF + 4.5 kHz LPF), and key-off click attenuated by 0.27x.
const WANT: u64 = if cfg!(target_os = "windows") {
    8972929939110162061
} else {
    17705754539623122637
};

#[test]
fn the_manual_renders_as_before() {
    for mode in [OutOfRange::Extend, OutOfRange::Fold] {
        assert_eq!(
            render_manual(&Voicing {
                out_of_range: mode,
                ..Voicing::default()
            }),
            WANT,
            "{mode:?}"
        );
    }
}
