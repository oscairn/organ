//! Tonewheel generator model.
//!
//! The generator has 91 wheels. Each wheel is a toothed disc driven by a gear
//! from the motor shaft; its tooth-passing frequency is
//!
//! ```text
//! f = teeth * motor_rev_per_sec * (motor_gear_teeth / wheel_gear_teeth)
//! ```
//!
//! The standard wheel set is the chromatic ladder of note frequencies the
//! drawbars tap. `WHEEL_FREQ` holds those 91 frequencies (A440 equal
//! temperament, MIDI 24..=114); the integer tooth count and rational gear
//! ratio of each wheel are the standard construction that yields them.
//!
//! A key's nine drawbars do not each get their own wheel: the drawbar
//! multipliers (16' = 1/2, 5 1/3' = 3/2, 8' = 1, 4' = 2, 2 2/3' = 3, 2' = 4,
//! 1 3/5' = 5, 1 1/3' = 6, 1' = 8) select the wheel nearest the requested
//! pitch, folded by octaves into the wheel range at the top and bottom.

/// Number of tonewheels in the generator.
pub const WHEEL_COUNT: usize = 91;

/// MIDI note of the lowest wheel (C1).
pub const WHEEL_MIDI_BASE: u8 = 24;

/// The 91 wheel frequencies, lowest first (MIDI 24..=114, A440).
pub const WHEEL_FREQ: [f64; WHEEL_COUNT] = [
    32.703196, 34.647829, 36.708096, 38.890873, 41.203445, 43.653529, 46.249303,
    48.999429, 51.913087, 55.000000, 58.270470, 61.735413, 65.406391, 69.295658,
    73.416192, 77.781746, 82.406889, 87.307058, 92.498606, 97.998859, 103.826174,
    110.000000, 116.540940, 123.470825, 130.812783, 138.591315, 146.832384, 155.563492,
    164.813778, 174.614116, 184.997211, 195.997718, 207.652349, 220.000000, 233.081881,
    246.941651, 261.625565, 277.182631, 293.664768, 311.126984, 329.627557, 349.228231,
    369.994423, 391.995436, 415.304698, 440.000000, 466.163762, 493.883301, 523.251131,
    554.365262, 587.329536, 622.253967, 659.255114, 698.456463, 739.988845, 783.990872,
    830.609395, 880.000000, 932.327523, 987.766603, 1046.502261, 1108.730524, 1174.659072,
    1244.507935, 1318.510228, 1396.912926, 1479.977691, 1567.981744, 1661.218790, 1760.000000,
    1864.655046, 1975.533205, 2093.004522, 2217.461048, 2349.318143, 2489.015870, 2637.020455,
    2793.825851, 2959.955382, 3135.963488, 3322.437581, 3520.000000, 3729.310092, 3951.066410,
    4186.009045, 4434.922096, 4698.636287, 4978.031740, 5274.040911, 5587.651703, 5919.910763,
];

/// Drawbar multipliers, in drawbar order: 16', 5 1/3', 8', 4', 2 2/3', 2',
/// 1 3/5', 1 1/3', 1'. Pitch is inversely proportional to pipe length, so the
/// multiplier is 8' divided by the drawbar's length in feet.
pub const DRAWBAR_MULT: [f64; 9] = [0.5, 1.5, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0];

/// Equal-tempered frequency of a MIDI note.
pub fn midi_freq(midi: u8) -> f64 {
    440.0 * 2f64.powf((midi as f64 - 69.0) / 12.0)
}

/// Fold a frequency by octaves into the wheel range `[WHEEL_FREQ[0],
/// WHEEL_FREQ[WHEEL_COUNT-1]]`. This is the generator's foldback: a drawbar
/// asking for a pitch above the top wheel wraps down an octave, and one below
/// the bottom wheel wraps up, until it lands on a wheel.
pub fn fold(target: f64) -> f64 {
    let lo = WHEEL_FREQ[0];
    let hi = WHEEL_FREQ[WHEEL_COUNT - 1];
    let mut f = target;
    // The table is rounded to 6 decimals, so compare with a relative epsilon:
    // a target that is the bottom wheel within a rounding error stays there.
    while f > hi * (1.0 + 1e-6) {
        f *= 0.5;
    }
    while f < lo * (1.0 - 1e-6) {
        f *= 2.0;
    }
    // Clamp the rounding at the boundary: a target within a rounding error of
    // the bottom wheel stays on it.
    f.max(lo).min(hi)
}

/// The wheel a key's drawbar taps: the nearest wheel to the drawbar's pitch
/// after foldback. `key` is a MIDI note; `drawbar` is 0..8.
pub fn tap_wheel(key: u8, drawbar: usize) -> usize {
    let target = midi_freq(key) * DRAWBAR_MULT[drawbar];
    let folded = fold(target);
    // Nearest MIDI note, then offset from the lowest wheel.
    let midi = 69.0 + 12.0 * (folded / 440.0).log2();
    let idx = (midi.round() as i32) - WHEEL_MIDI_BASE as i32;
    idx.clamp(0, WHEEL_COUNT as i32 - 1) as usize
}

/// The frequency a key's drawbar actually sounds (the tapped wheel).
pub fn tap_freq(key: u8, drawbar: usize) -> f64 {
    WHEEL_FREQ[tap_wheel(key, drawbar)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_table_is_the_chromatic_ladder() {
        assert_eq!(WHEEL_FREQ.len(), 91);
        for i in 1..WHEEL_COUNT {
            assert!(WHEEL_FREQ[i] > WHEEL_FREQ[i - 1], "not increasing at {i}");
        }
        for (i, &f) in WHEEL_FREQ.iter().enumerate() {
            let want = midi_freq(WHEEL_MIDI_BASE + i as u8);
            assert!(
                (f - want).abs() < 1e-3,
                "wheel {i}: {f} != {want}"
            );
        }
    }

    #[test]
    fn foldback_wraps_into_the_wheel_range() {
        let lo = WHEEL_FREQ[0];
        let hi = WHEEL_FREQ[WHEEL_COUNT - 1];
        // Above the top: 1' on the top key (C7) asks for 8x C7.
        let top = midi_freq(96) * 8.0;
        let folded = fold(top);
        assert!(folded >= lo && folded <= hi, "{folded} out of range");
        // The fold is by octaves: folded == top / 2^k.
        let ratio = top / folded;
        assert!((ratio.log2().round() - ratio.log2()).abs() < 1e-9);
        // Below the bottom: 16' on the bottom key (C2) asks for 0.5x C2.
        let bottom = midi_freq(36) * 0.5;
        let folded = fold(bottom);
        assert!(folded >= lo && folded <= hi, "{folded} out of range");
    }

    #[test]
    fn every_key_and_drawbar_taps_a_wheel_in_range() {
        for key in 36..=96u8 {
            for d in 0..9 {
                let f = tap_freq(key, d);
                assert!(
                    f >= WHEEL_FREQ[0] && f <= WHEEL_FREQ[WHEEL_COUNT - 1],
                    "key {key} drawbar {d}: {f}"
                );
            }
        }
    }

    #[test]
    fn octave_drawbars_are_exact() {
        // 16', 8', 4', 2', 1' are powers of two: exact when the pitch is in
        // range, and folded by octaves when it is above the top wheel.
        let lo = WHEEL_FREQ[0];
        let hi = WHEEL_FREQ[WHEEL_COUNT - 1];
        for key in 36..=96u8 {
            for &d in &[0usize, 2, 3, 5, 8] {
                let want = midi_freq(key) * DRAWBAR_MULT[d];
                let got = tap_freq(key, d);
                if want > lo * (1.0 + 1e-6) && want < hi * (1.0 - 1e-6) {
                    assert!(
                        (got - want).abs() < 1e-6 * want,
                        "key {key} drawbar {d}: {got} != {want}"
                    );
                } else {
                    // Folded: the ratio is a power of two.
                    let ratio = want / got;
                    assert!(
                        (ratio.log2().round() - ratio.log2()).abs() < 1e-6,
                        "key {key} drawbar {d}: want {want} got {got}"
                    );
                }
            }
        }
    }
}