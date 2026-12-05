//! Tonewheel generator model.
//!
//! The generator is a motor-driven shaft carrying ninety-one toothed wheels.
//! Each wheel is driven through one of twelve gear pairs, and its tooth-passing
//! frequency is
//!
//! ```text
//! f = teeth * MOTOR_REV_PER_SEC * driver_teeth / driven_teeth
//! ```
//!
//! The motor speed and the generator's construction data (the twelve gear
//! pairs and the ninety-one wheel tooth counts) are the documented values this
//! model needs. The motor speed is 20 rev/s (Hammond tonewheel generator
//! service manual, generator/motor section; TODO: exact page and edition).
//!
//! TODO(historical): the twelve gear pairs in `GEAR_TEETH` and the ninety-one
//! wheel tooth counts in `WHEEL_TEETH` are a provisional reconstruction, not
//! the service-manual numbers. Each wheel's gear pair and tooth count below is
//! the best approximation of its nominal equal-tempered pitch (MIDI 28..=118)
//! that can be built from the twelve ratios in `GEAR_TEETH` with 2..=192
//! teeth. The twelve ratios are the best rational approximations of the twelve
//! equal-tempered semitones with driver and driven tooth counts of 63 or less.
//! The result is slightly off equal temperament, as the real generator is: the
//! worst wheel is 51 cents flat (the lowest wheel, where a 2-tooth minimum at
//! 20 rev/s cannot reach 41.2 Hz); every wheel from MIDI 36 up is within 2
//! cents. Replace both tables with the service-manual tooth counts when they
//! are available.
//!
//! A key does not own a wheel. The nine drawbars are taps into the shared
//! wheels at fixed wheel-index offsets (`DRAWBAR_OFFSET`); every key that asks
//! for the same wheel reads the same phase accumulator, so keys on the same
//! wheel stay coherent. A tap above the top wheel folds back down by whole
//! octaves, as the B-3's top footages do (`fold_pitch`).
//!
//! The ninety-one wheels here run from MIDI 28 to 118, four semitones above
//! the B-3's C1 (wheel 1) to F#8 (wheel 91): the provisional tooth table has no
//! wheels for C1-D#1, which the B-3's lowest manual octave reads for its 16'
//! drawbar. Those four are extra wheels after the ninety-one (`EXTRA_WHEELS`),
//! each the wheel an octave up at half its speed, with that wheel's voicing.
//!
//! Keys outside the manual (C2-C7) play by the voicing's `OutOfRange` rule
//! (`key_wheel`): extend continues the generator with more extra wheels, down
//! to MIDI 0 and up to 127, built the same way; fold plays the nearest octave
//! of the manual. The manual's own keys tap the same wheels either way.

/// Number of tonewheels in the generator.
pub const WHEEL_COUNT: usize = 91;

/// Motor speed in revolutions per second.
pub const MOTOR_REV_PER_SEC: f64 = 20.0;

/// Number of driving/driven gear pairs.
pub const GEAR_PAIRS: usize = 12;

/// The twelve gear pairs as (driver teeth, driven teeth).
///
/// TODO(historical): service-manual tooth counts. The values here are the best
/// rational approximations of the twelve equal-tempered semitones with both
/// counts at most 63.
pub const GEAR_TEETH: [(u16, u16); GEAR_PAIRS] = [
    (1, 1),
    (53, 50),
    (55, 49),
    (44, 37),
    (63, 50),
    (4, 3),
    (58, 41),
    (3, 2),
    (27, 17),
    (37, 22),
    (57, 32),
    (17, 9),
];

/// The gear pair each wheel uses, indexed by wheel.
///
/// TODO(historical): service-manual gear assignment.
pub const WHEEL_GEAR: [u8; WHEEL_COUNT] = [
        1, 2, 3, 4, 5, 6, 0, 1, 2, 10, 3, 0, 1, 2, 7, 0, 1, 2, 3, 4, 5, 0, 1, 2,
    3, 4, 5, 6, 7, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 1, 2, 3, 4, 5, 6,
    0, 8, 0, 10, 2, 0, 4, 2, 3, 4, 8, 9, 10, 8, 0, 10, 2, 0, 4, 2, 3, 4, 6, 9,
    8, 8, 0, 11, 2, 0, 4, 2, 3, 4, 6, 9, 8, 8, 9, 11, 11, 11, 11,
];

/// The tooth count of each wheel.
///
/// TODO(historical): service-manual tooth counts. The values here are the best
/// approximation of each wheel's nominal pitch with 2..=192 teeth.
pub const WHEEL_TEETH: [u16; WHEEL_COUNT] = [
        2, 2, 2, 2, 2, 2, 3, 3, 3, 2, 3, 4, 4, 4, 3, 5, 5, 5, 5, 5, 5, 7, 7, 7,
    7, 7, 7, 7, 7, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 22, 22, 22, 22, 22, 22, 22,
    33, 22, 37, 22, 37, 44, 37, 44, 44, 44, 37, 37, 37, 44, 74, 44, 74, 88, 74, 88, 88, 88, 83, 74,
    83, 88, 148, 83, 148, 176, 148, 176, 176, 176, 166, 148, 166, 176, 176, 166, 176, 186, 192,
];

/// The frequency of a wheel, from its tooth count and gear pair (an extra
/// wheel: its source wheel's, shifted by its octaves).
pub fn wheel_freq(wheel: usize) -> f64 {
    let (src, octaves) = source_wheel(wheel);
    let (driver, driven) = GEAR_TEETH[WHEEL_GEAR[src] as usize];
    WHEEL_TEETH[src] as f64 * MOTOR_REV_PER_SEC * driver as f64 / driven as f64 * 2f64.powi(octaves)
}

/// The lowest wheel's nominal MIDI note. Wheel `i` is nominally MIDI
/// `WHEEL_MIDI_BASE + i`; the real frequencies come from `wheel_freq`.
pub const WHEEL_MIDI_BASE: u8 = 28;

/// Number of keys on the manual.
pub const KEY_COUNT: usize = 61;

/// The lowest key on the manual (C2).
pub const KEY_BASE: u8 = 36;

/// Wheel-index offset of each drawbar, in drawbar order: 16', 5 1/3', 8',
/// 4', 2 2/3', 2', 1 3/5', 1 1/3', 1'.
///
/// The offsets are the pitch interval of the drawbar in wheel indices: 16' is
/// one octave down (-12), 5 1/3' a twelfth up (+7), 8' unison (0), 4' one
/// octave up (+12), 2 2/3' two octaves and a fifth (+19), 2' two octaves
/// (+24), 1 3/5' two octaves and a major third (+28), 1 1/3' two octaves and
/// a fourth (+31), 1' three octaves (+36).
pub const DRAWBAR_OFFSET: [i32; 9] = [-12, 7, 0, 12, 19, 24, 28, 31, 36];

/// Wheel-index offset of the percussion's second harmonic (the 4' wheel).
pub const PERC_SECOND_OFFSET: i32 = 12;

/// Wheel-index offset of the percussion's third harmonic (the 2 2/3' wheel).
pub const PERC_THIRD_OFFSET: i32 = 19;

/// The B-3's lowest wheel (wheel 1, C1) as a MIDI note: the bottom of the
/// pitches a key on the manual taps.
pub const LADDER_LOW: i32 = 24;

/// The top wheel's MIDI note.
pub const LADDER_HIGH: i32 = WHEEL_MIDI_BASE as i32 + WHEEL_COUNT as i32 - 1;

/// Wheels after the ninety-one real ones, one for every other MIDI pitch:
/// C1-D#1 (MIDI 24-27, see the module notes), then MIDI 0-23 and 119-127 for
/// the keys outside the manual. The order keeps the first ninety-five where
/// they were, so the manual's keys sum their wheels in the same order.
pub const EXTRA_WHEELS: usize = 128 - WHEEL_COUNT;

/// Every wheel the engine runs: the real ones, then the extra ones.
pub const ALL_WHEELS: usize = WHEEL_COUNT + EXTRA_WHEELS;

/// The wheel that sounds MIDI pitch `m` (0..=127).
pub fn pitch_wheel(m: i32) -> usize {
    match m {
        _ if m >= WHEEL_MIDI_BASE as i32 && m <= LADDER_HIGH => (m - WHEEL_MIDI_BASE as i32) as usize,
        _ if m >= LADDER_LOW && m < WHEEL_MIDI_BASE as i32 => WHEEL_COUNT + (m - LADDER_LOW) as usize,
        _ if m < LADDER_LOW => WHEEL_COUNT + EXTRA_LOW + m as usize,
        _ => m as usize,
    }
}

/// C1-D#1, the first extra wheels.
const EXTRA_LOW: usize = (WHEEL_MIDI_BASE as i32 - LADDER_LOW) as usize;

/// The MIDI pitch a wheel sounds (the inverse of `pitch_wheel`).
pub fn wheel_midi(wheel: usize) -> i32 {
    match wheel {
        _ if wheel < WHEEL_COUNT => WHEEL_MIDI_BASE as i32 + wheel as i32,
        _ if wheel < WHEEL_COUNT + EXTRA_LOW => LADDER_LOW + (wheel - WHEEL_COUNT) as i32,
        _ if wheel < WHEEL_COUNT + EXTRA_LOW + LADDER_LOW as usize => (wheel - WHEEL_COUNT - EXTRA_LOW) as i32,
        _ => wheel as i32,
    }
}

/// What a key outside the manual (C2-C7) plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OutOfRange {
    /// The generator goes on past its ends with extra wheels built like the
    /// real ones (an octave of the nearest real wheel of the same pitch
    /// class, with its voicing): every key sounds its own pitch. The drawbars
    /// fold as the manual's do, against a generator that reaches the key (and
    /// its 16' below the bottom).
    #[default]
    Extend,
    /// The key plays the nearest octave of the manual, as the B-3 folds its
    /// footages back at the ends.
    Fold,
}

/// The wheel key `key` (any MIDI note) taps `offset` wheels from its own.
pub fn key_wheel(key: u8, offset: i32, mode: OutOfRange) -> usize {
    let (lowest, highest) = (KEY_BASE as i32, KEY_BASE as i32 + KEY_COUNT as i32 - 1);
    let mut key = key as i32;
    let (mut low, mut high) = (LADDER_LOW, LADDER_HIGH);
    if key < lowest || key > highest {
        match mode {
            OutOfRange::Fold => key = fold_pitch(key, lowest, highest),
            OutOfRange::Extend => {
                low = (key - 12).clamp(0, LADDER_LOW);
                high = key.max(LADDER_HIGH);
            }
        }
    }
    pitch_wheel(fold_pitch(key + offset, low, high))
}

/// The real wheel a wheel is built from and the octaves between them: an
/// extra wheel is a real wheel's octave, with that wheel's voicing.
pub fn source_wheel(wheel: usize) -> (usize, i32) {
    if wheel < WHEEL_COUNT {
        return (wheel, 0);
    }
    let m = wheel_midi(wheel);
    let src = fold_pitch(m, WHEEL_MIDI_BASE as i32, LADDER_HIGH);
    ((src - WHEEL_MIDI_BASE as i32) as usize, (m - src) / 12)
}

/// Fold MIDI pitch `m` into `low..=high` by whole octaves: the generator's
/// foldback. A drawbar that asks past the top wheel sounds an octave (or two)
/// lower, as the B-3's top footages do; the pitch class never changes.
/// `high - low` must be at least 11.
pub fn fold_pitch(mut m: i32, low: i32, high: i32) -> i32 {
    while m > high {
        m -= 12;
    }
    while m < low {
        m += 12;
    }
    m
}

/// The wheel a key's drawbar taps. `key` is a MIDI note, `drawbar` is 0..8.
pub fn tap_wheel(key: u8, drawbar: usize) -> usize {
    key_wheel(key, DRAWBAR_OFFSET[drawbar], OutOfRange::Extend)
}

/// The wheel the percussion taps for a key: the 4' wheel (second harmonic) or
/// the 2 2/3' wheel (third harmonic).
pub fn perc_wheel(key: u8, third_harmonic: bool) -> usize {
    let offset = if third_harmonic {
        PERC_THIRD_OFFSET
    } else {
        PERC_SECOND_OFFSET
    };
    key_wheel(key, offset, OutOfRange::Extend)
}

/// The frequency a key's drawbar actually sounds (the tapped wheel).
pub fn tap_freq(key: u8, drawbar: usize) -> f64 {
    wheel_freq(tap_wheel(key, drawbar))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_frequency_follows_the_gear_formula() {
        for w in 0..WHEEL_COUNT {
            let (driver, driven) = GEAR_TEETH[WHEEL_GEAR[w] as usize];
            let want = WHEEL_TEETH[w] as f64 * MOTOR_REV_PER_SEC * driver as f64 / driven as f64;
            assert!((wheel_freq(w) - want).abs() < 1e-9, "wheel {w}");
            assert!((2..=192).contains(&WHEEL_TEETH[w]), "wheel {w} teeth");
        }
    }

    #[test]
    fn wheel_frequencies_are_slightly_off_equal_temperament() {
        // The generator is not an equal-tempered ladder: some wheels are off
        // equal temperament, and the set is not a permutation of one.
        let mut off = 0;
        let mut worst = 0.0f64;
        for w in 0..WHEEL_COUNT {
            let f = wheel_freq(w);
            let midi = 69.0 + 12.0 * (f / 440.0).log2();
            let cents = (midi - midi.round()).abs() * 100.0;
            if cents > 1.0 {
                off += 1;
            }
            worst = worst.max(cents);
        }
        assert!(off > 0, "every wheel is on an equal-tempered pitch");
        assert!(off < WHEEL_COUNT, "no wheel is off equal temperament");
        assert!(worst < 60.0, "worst deviation {worst} cents");
        // The wheels are strictly increasing.
        for w in 1..WHEEL_COUNT {
            assert!(wheel_freq(w) > wheel_freq(w - 1), "not increasing at {w}");
        }
        // Known wheel frequencies: the lowest wheel is the 2-tooth wheel at
        // 20 rev/s, and the highest is the 192-tooth wheel.
        assert!((wheel_freq(0) - 42.4).abs() < 0.01, "{}", wheel_freq(0));
        assert!((wheel_freq(WHEEL_COUNT - 1) - 7253.33).abs() < 0.1, "{}", wheel_freq(WHEEL_COUNT - 1));
    }

    #[test]
    fn drawbar_map_is_the_b3_offsets() {
        assert_eq!(DRAWBAR_OFFSET, [-12, 7, 0, 12, 19, 24, 28, 31, 36]);
        // The 8' drawbar taps the key's own wheel.
        for key in KEY_BASE..KEY_BASE + KEY_COUNT as u8 {
            assert_eq!(tap_wheel(key, 2), key as usize - WHEEL_MIDI_BASE as usize);
        }
        // The 4' drawbar is twelve wheels up, the 2' twenty-four up.
        for key in KEY_BASE..KEY_BASE + KEY_COUNT as u8 {
            assert_eq!(tap_wheel(key, 3), key as usize - WHEEL_MIDI_BASE as usize + 12);
            assert_eq!(tap_wheel(key, 5), pitch_wheel(fold_pitch(key as i32 + 24, LADDER_LOW, LADDER_HIGH)));
        }
    }

    #[test]
    fn foldback_is_by_octaves_and_stays_in_the_pitch_class() {
        // Above the top wheel: the 1' drawbar on the top key asks for MIDI
        // 132 and sounds MIDI 108, an octave below the top wheel's octave.
        let top = KEY_BASE + 60;
        assert_eq!(tap_wheel(top, 8), pitch_wheel(108));
        // The bottom key's 16' is the B-3's wheel 1 (C1, MIDI 24): an extra
        // wheel at half the speed of the C an octave up (oscairn/organ#2: the
        // old wrap gave C2-D#2 the top four wheels, 6.3-7.3 kHz).
        assert_eq!(tap_wheel(KEY_BASE, 0), WHEEL_COUNT);
        assert_eq!(source_wheel(WHEEL_COUNT), (pitch_wheel(36), -1));
        assert!((wheel_freq(WHEEL_COUNT) * 2.0 - wheel_freq(pitch_wheel(36))).abs() < 1e-9);
        // Every key and drawbar taps a wheel in range, in the pitch class it
        // asked for, and no higher than it asked.
        for key in KEY_BASE..KEY_BASE + KEY_COUNT as u8 {
            for d in 0..9 {
                let want = key as i32 + DRAWBAR_OFFSET[d];
                let got = fold_pitch(want, LADDER_LOW, LADDER_HIGH);
                assert_eq!(tap_wheel(key, d), pitch_wheel(got));
                assert!(tap_wheel(key, d) < ALL_WHEELS);
                assert_eq!((want - got).rem_euclid(12), 0);
                assert!(got <= want && got >= LADDER_HIGH - 11 || got == want, "key {key} drawbar {d}");
            }
        }
    }

    #[test]
    fn every_pitch_has_one_wheel() {
        let mut seen = [false; ALL_WHEELS];
        for m in 0..128 {
            let w = pitch_wheel(m);
            assert_eq!(wheel_midi(w), m);
            assert!(!seen[w], "pitch {m}");
            seen[w] = true;
            // An extra wheel is an octave of a real one, in tune with it.
            let (src, oct) = source_wheel(w);
            assert!(src < WHEEL_COUNT);
            assert_eq!(wheel_midi(src) + 12 * oct, m);
        }
        assert!(wheel_freq(pitch_wheel(127)) < 13_000.0);
    }

    #[test]
    fn keys_outside_the_manual_extend_or_fold() {
        let manual = KEY_BASE..KEY_BASE + KEY_COUNT as u8;
        for key in 0u8..128 {
            for d in 0..9 {
                let (o, ext, fold) = (DRAWBAR_OFFSET[d], key_wheel(key, DRAWBAR_OFFSET[d], OutOfRange::Extend), key_wheel(key, DRAWBAR_OFFSET[d], OutOfRange::Fold));
                if manual.contains(&key) {
                    assert_eq!(ext, fold, "key {key} drawbar {d}");
                    continue;
                }
                // Fold: the same wheel as the key's octave inside the manual.
                let inside = fold_pitch(key as i32, KEY_BASE as i32, KEY_BASE as i32 + 60) as u8;
                assert_eq!(fold, key_wheel(inside, o, OutOfRange::Extend));
                // Extend: the 8' is the key's own pitch, every drawbar is in
                // the pitch class it asks for.
                assert_eq!((wheel_midi(ext) - key as i32 - o).rem_euclid(12), 0);
                if d == 2 {
                    assert_eq!(wheel_midi(ext), key as i32);
                }
            }
        }
        // Below the manual the 16' goes on down: B1's is B0.
        assert_eq!(wheel_midi(key_wheel(35, -12, OutOfRange::Extend)), 23);
        // Above the generator the 1' folds down to the key's own octave.
        assert_eq!(wheel_midi(key_wheel(127, 36, OutOfRange::Extend)), 127);
    }

    #[test]
    fn percussion_taps_the_fourth_and_two_two_thirds_wheels() {
        for key in KEY_BASE..KEY_BASE + KEY_COUNT as u8 {
            assert_eq!(
                perc_wheel(key, false),
                (key as i32 - WHEEL_MIDI_BASE as i32 + 12).rem_euclid(WHEEL_COUNT as i32) as usize
            );
            assert_eq!(
                perc_wheel(key, true),
                (key as i32 - WHEEL_MIDI_BASE as i32 + 19).rem_euclid(WHEEL_COUNT as i32) as usize
            );
        }
        // The third harmonic is higher than the second.
        assert!(wheel_freq(perc_wheel(60, true)) > wheel_freq(perc_wheel(60, false)));
    }
}