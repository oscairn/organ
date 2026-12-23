//! Default-sound fingerprint (oscairn/organ#2).
//!
//! Renders a fixed sequence with the default voicing: a chord, percussion, a
//! few note-offs, every drawbar out, several blocks. The checksum is the
//! fingerprint of the default sound; it must not change when the voicing model
//! gains a per-wheel waveform choice and sampled key clicks, because the
//! default voicing is all sine wheels, no clips and today's noise click.

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, PERC_ENABLE, PERC_LEVEL, PERC_TRIGGER, VOLUME};

/// The Robbing Depth parameter's id (the constant is new with this change).
const ROBBING_DEPTH_ID: usize = 21;
/// The two percussion settings' ids (the constants are new with this change).
const PERC_CANCEL_ID: usize = 22;
const PERC_DROP_ID: usize = 23;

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

/// The default sequence: a chord with the drawbars at every position, struck
/// at five offsets, two notes released and two struck, then everything
/// released and the release, percussion and clicks left to ring.
fn render_sequence(params: &Params) -> Vec<f32> {
    let mut engine = Engine::new();
    engine.activate(48000.0, &oscairn_organ::voicing::Voicing::default());
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut all = Vec::new();
    let mut block = |engine: &mut Engine, params: &Params, all: &mut Vec<f32>| {
        engine.render(params, &mut left, &mut right);
        all.extend_from_slice(&left);
        all.extend_from_slice(&right);
    };

    for (i, key) in [48u8, 55, 60, 64, 67].into_iter().enumerate() {
        engine.note_on(key, 1.0, i as u32);
    }
    block(&mut engine, params, &mut all);
    block(&mut engine, params, &mut all);
    engine.note_off(64, 5);
    engine.note_on(72, 1.0, 0);
    engine.note_on(76, 1.0, 3);
    block(&mut engine, params, &mut all);
    for key in [55u8, 60, 67, 72, 76] {
        engine.note_off(key, 0);
    }
    for _ in 0..8 {
        block(&mut engine, params, &mut all);
    }
    all
}

#[test]
fn default_sound_fingerprint() {
    let params = Params::new();
    for d in 0..9 {
        params.set(d, 8);
    }
    params.set(VOLUME, 1_000_000);
    params.set(PERC_ENABLE, 1);
    params.set(PERC_TRIGGER, 1);
    let all = render_sequence(&params);

    // Re-recorded when the wheel frequencies became the B-3's real gear
    // ratios and tooth counts (oscairn/organ#2): every wheel's pitch moved,
    // so the default sound's samples changed. The earlier value was recorded
    // when the output level, the Key Click parameter and the 1' cut with the
    // percussion on changed the default sound (oscairn/organ#1). Re-recorded
    // again when the loudness robbing (oscairn/organ#2) came on by default at
    // -9 dB: the same sequence is now 5 dB quieter at 10 keys.
    // Windows renders differently in the last bits (most likely its runtime's
    // sin, which fills the tables), so it has its own checksum. Linux and
    // macOS match main's render on macOS; the Windows value is recorded from
    // CI's output, not compared with main on Windows.
    // Re-recorded when key-click decay was shortened to 4 ms, band-limited
    // (800 Hz HPF + 4.5 kHz LPF), and key-off click attenuated by 0.27x.
    let want = if cfg!(target_os = "windows") {
        10939661247669236853
    } else {
        12854615765492519757
    };
    assert_eq!(checksum(&all), want);
}

#[test]
fn robbing_depth_0_renders_what_the_base_rendered() {
    // Robbing Depth 0 is off: the sequence must be bit for bit what the base
    // (main, before the loudness robbing) rendered. These are main's own
    // recorded values (`default_sound_fingerprint` above, before this
    // change), Windows included.
    let params = Params::new();
    for d in 0..9 {
        params.set(d, 8);
    }
    params.set(VOLUME, 1_000_000);
    params.set(PERC_ENABLE, 1);
    params.set(PERC_TRIGGER, 1);
    params.set(ROBBING_DEPTH_ID, 0);
    let all = render_sequence(&params);
    let base = if cfg!(target_os = "windows") {
        2165198172086094057
    } else {
        7639393909508664281
    };
    assert_eq!(checksum(&all), base);
}

#[test]
fn drop_0_and_cancel_on_render_what_the_base_rendered() {
    // The two percussion settings (oscairn/organ#2): with 1' Cancel On and
    // Drawbar Drop 0 dB, the sequence with the percussion at Normal (where
    // the drop applies) must be bit for bit what the base (the loudness
    // robbing branch, before these settings) rendered. The macOS/Linux value
    // was recorded on the base; the Windows value is from CI's output.
    let params = Params::new();
    for d in 0..9 {
        params.set(d, 8);
    }
    params.set(VOLUME, 1_000_000);
    params.set(PERC_ENABLE, 1);
    params.set(PERC_TRIGGER, 1);
    params.set(PERC_LEVEL, 1);
    params.set(PERC_DROP_ID, 0);
    params.set(PERC_CANCEL_ID, 1);
    let all = render_sequence(&params);
    let base = if cfg!(target_os = "windows") {
        13352364333556281797
    } else {
        17213343666772224953
    };
    assert_eq!(checksum(&all), base);
}
