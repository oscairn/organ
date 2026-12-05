//! Default-sound fingerprint (oscairn/organ#2).
//!
//! Renders a fixed sequence with the default voicing: a chord, percussion, a
//! few note-offs, every drawbar out, several blocks. The checksum is the
//! fingerprint of the default sound; it must not change when the voicing model
//! gains a per-wheel waveform choice and sampled key clicks, because the
//! default voicing is all sine wheels, no clips and today's noise click.

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, PERC_ENABLE, PERC_TRIGGER, VOLUME};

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

#[test]
fn default_sound_fingerprint() {
    let mut engine = Engine::new();
    engine.activate(48000.0, &oscairn_organ::voicing::Voicing::default());
    let mut params = Params::new();
    for d in 0..9 {
        params.set(d, 8);
    }
    params.set(VOLUME, 1_000_000);
    params.set(PERC_ENABLE, 1);
    params.set(PERC_TRIGGER, 1);

    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut all = Vec::new();
    let mut block = |engine: &mut Engine, params: &Params, all: &mut Vec<f32>| {
        engine.render(params, &mut left, &mut right);
        all.extend_from_slice(&left);
        all.extend_from_slice(&right);
    };

    // A chord with the drawbars at every position, struck at five offsets.
    for (i, key) in [48u8, 55, 60, 64, 67].into_iter().enumerate() {
        engine.note_on(key, 1.0, i as u32);
    }
    block(&mut engine, &params, &mut all);
    // Two notes released inside the second block, two more struck.
    block(&mut engine, &params, &mut all);
    engine.note_off(64, 5);
    engine.note_on(72, 1.0, 0);
    engine.note_on(76, 1.0, 3);
    block(&mut engine, &params, &mut all);
    // Everything released; the release, percussion and clicks ring on.
    for key in [55u8, 60, 67, 72, 76] {
        engine.note_off(key, 0);
    }
    for _ in 0..8 {
        block(&mut engine, &params, &mut all);
    }

    // Re-recorded when the wheel frequencies became the B-3's real gear
    // ratios and tooth counts (oscairn/organ#2): every wheel's pitch moved,
    // so the default sound's samples changed. The earlier value was recorded
    // when the output level, the Key Click parameter and the 1' cut with the
    // percussion on changed the default sound (oscairn/organ#1).
    // Windows renders differently in the last bits (most likely its runtime's
    // sin, which fills the tables), so it has its own checksum. Linux and
    // macOS match main's render on macOS; the Windows value was recorded by
    // CI (re-recorded from CI's output with the new wheels), not compared
    // with main on Windows.
    let want = if cfg!(target_os = "windows") { 2165198172086094057 } else { 172901788541195481 };
    assert_eq!(checksum(&all), want);
}