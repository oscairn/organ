//! The loudness robbing (setBfree's key compression, oscairn/organ#2): the
//! gain the engine applies by held key count, and the depth parameter that
//! scales it.
//!
//! The parameter id is written as 21 rather than `params::ROBBING_DEPTH` so
//! this test compiles against the base (where the parameter does not exist)
//! and fails there at run time.

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, KEY_CLICK, PERC_ENABLE};
use oscairn_organ::voicing::Voicing;

/// The Robbing Depth parameter's id.
const ROBBING_DEPTH: usize = 21;
/// The default depth, in millionths of a dB: -9 dB, the curve as setBfree has
/// it (oscairn/organ#2).
const DEFAULT_DEPTH: i32 = -9_000_000;

/// The curve in dB by held key count, transcribed from setBfree's
/// `initKeyCompTable` (src/tonegen.c:1885-1914): 0 dB at 0-1 keys, the
/// handcrafted values at 2-10 keys, then
/// `u + (v - u) * (i - 11) / (MAXKEYS - 12)` with `u = -5`, `v = -9` and
/// `MAXKEYS = 128` (src/tonegen.h:226) at 11..127 keys; past the end the last
/// value holds. The count is every held key (src/tonegen.c:3093).
fn curve_db(keys: usize) -> f64 {
    const TABLE: [f64; 11] = [
        0.0, 0.0, -1.1598, -2.0291, -2.4987, -2.9952, -3.5218, -4.0823, -4.6815, -4.9975, -4.9998,
    ];
    const MAXKEYS: usize = 128;
    if keys < TABLE.len() {
        return TABLE[keys];
    }
    if keys >= MAXKEYS {
        return -9.0;
    }
    -5.0 + (-9.0 - -5.0) * (keys - 11) as f64 / (MAXKEYS - 12) as f64
}

/// Render `keys` held for the whole of `frames`, every drawbar out, no key
/// click and no percussion, at `depth` millionths of a dB.
fn render(keys: &[u8], depth: i32, frames: usize) -> Vec<f32> {
    let mut e = Engine::new();
    e.activate(48000.0, &Voicing::default());
    let mut p = Params::new();
    for d in 0..9 {
        p.set(d, 8);
    }
    p.set(KEY_CLICK, 0);
    p.set(PERC_ENABLE, 0);
    p.set(ROBBING_DEPTH, depth as u32);
    for &k in keys {
        e.note_on(k, 1.0, 0);
    }
    let mut left = vec![0.0f32; frames];
    let mut right = vec![0.0f32; frames];
    e.render(&p, &mut left, &mut right);
    left
}

fn applied_gain_db(keys: &[u8], depth: i32) -> f64 {
    let off = render(keys, 0, 48000);
    let on = render(keys, depth, 48000);
    // The steady state: the peak of the reference in the last 4096 samples,
    // not the attack (where the glide has only begun).
    let tail = off.len() - 4096;
    let peak = off[tail..].iter().fold(0.0f32, |m, &v| m.max(v.abs()));
    assert!(peak > 0.0, "no signal with {keys:?}");
    let i = tail
        + off[tail..]
            .iter()
            .enumerate()
            .fold((0usize, 0.0f32), |best, (i, &v)| {
                if v.abs() > best.1 {
                    (i, v.abs())
                } else {
                    best
                }
            })
            .0;
    20.0 * (on[i] as f64 / off[i] as f64).log10()
}

#[test]
fn the_gain_matches_the_curve_at_1_2_10_11_and_127_keys() {
    for keys in [1usize, 2, 10, 11, 127] {
        let held: Vec<u8> = (0..keys).map(|i| i as u8).collect();
        let got = applied_gain_db(&held, DEFAULT_DEPTH);
        let want = curve_db(keys);
        assert!(
            (got - want).abs() < 0.01,
            "{keys} keys: {got} dB applied, the curve says {want} dB"
        );
    }
}

#[test]
fn the_depth_scales_the_curve() {
    // The applied gain in dB is curve_db(keys) * depth / -9: at -4.5 dB every
    // drop is halved, and at 0 dB the curve is not applied at all.
    let held: Vec<u8> = (0..10).map(|i| i as u8).collect();
    let half = applied_gain_db(&held, -4_500_000);
    let full = applied_gain_db(&held, DEFAULT_DEPTH);
    assert!(
        full < -4.9,
        "full depth: {full} dB, the curve is -4.9998 dB at 10 keys"
    );
    assert!(
        (half - full / 2.0).abs() < 0.01,
        "half depth: {half} dB, full depth {full} dB"
    );
    assert!(
        applied_gain_db(&held, 0).abs() < 0.001,
        "depth 0 still robbed the sound"
    );
    // The range's ends: -12 dB scales the curve by 12/9, 0 dB is off.
    let max = applied_gain_db(&held, -12_000_000);
    assert!(
        (max - full * 12.0 / 9.0).abs() < 0.01,
        "-12 dB: {max} dB, full depth {full} dB"
    );
}
