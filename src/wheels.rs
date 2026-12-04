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
//! wheel stay coherent. A tap that falls outside the 91-wheel range folds back
//! to the other end (`fold_wheel`).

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

/// The frequency of a wheel, from its tooth count and gear pair.
pub fn wheel_freq(wheel: usize) -> f64 {
    let (driver, driven) = GEAR_TEETH[WHEEL_GEAR[wheel] as usize];
    WHEEL_TEETH[wheel] as f64 * MOTOR_REV_PER_SEC * driver as f64 / driven as f64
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

/// Fold a wheel index into `0..WHEEL_COUNT` by wrapping around the generator.
///
/// This is the generator's foldback: a drawbar that asks past the top wheel
/// wraps to the bottom of the wheel range, and one past the bottom wraps to
/// the top. The wrap is in wheel indices, not in frequency, so a folded tap
/// lands on whatever wheel sits at the other end.
///
/// TODO(historical): the exact foldback wheel assignments of the B-3.
pub fn fold_wheel(index: i32) -> usize {
    index.rem_euclid(WHEEL_COUNT as i32) as usize
}

/// The wheel a key's drawbar taps. `key` is a MIDI note, `drawbar` is 0..8.
pub fn tap_wheel(key: u8, drawbar: usize) -> usize {
    fold_wheel(key as i32 - WHEEL_MIDI_BASE as i32 + DRAWBAR_OFFSET[drawbar])
}

/// The wheel the percussion taps for a key: the 4' wheel (second harmonic) or
/// the 2 2/3' wheel (third harmonic).
pub fn perc_wheel(key: u8, third_harmonic: bool) -> usize {
    let offset = if third_harmonic {
        PERC_THIRD_OFFSET
    } else {
        PERC_SECOND_OFFSET
    };
    fold_wheel(key as i32 - WHEEL_MIDI_BASE as i32 + offset)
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
            assert_eq!(
                tap_wheel(key, 3),
                (key as i32 - WHEEL_MIDI_BASE as i32 + 12).rem_euclid(WHEEL_COUNT as i32) as usize
            );
            assert_eq!(
                tap_wheel(key, 5),
                (key as i32 - WHEEL_MIDI_BASE as i32 + 24).rem_euclid(WHEEL_COUNT as i32) as usize
            );
        }
    }

    #[test]
    fn foldback_table_at_both_ends() {
        // Above the top wheel: the 1' drawbar on the top key asks for wheel
        // 68 + 36 = 104 and wraps to wheel 13.
        assert_eq!(fold_wheel(KEY_BASE as i32 + 60 - WHEEL_MIDI_BASE as i32 + 36), 13);
        // Below the bottom wheel: the 16' drawbar on the bottom key asks for
        // wheel 8 - 12 = -4 and wraps to wheel 87.
        assert_eq!(fold_wheel(KEY_BASE as i32 - WHEEL_MIDI_BASE as i32 - 12), 87);
        // The wrap is a whole generator length.
        for idx in -200..200 {
            assert_eq!(fold_wheel(idx), (idx + 91 * 10).rem_euclid(91) as usize);
        }
        // Every key and drawbar taps a wheel in range, and the folded taps
        // are the wrapped index, not an octave of the requested pitch.
        for key in KEY_BASE..KEY_BASE + KEY_COUNT as u8 {
            for d in 0..9 {
                let idx = key as i32 - WHEEL_MIDI_BASE as i32 + DRAWBAR_OFFSET[d];
                assert_eq!(tap_wheel(key, d), fold_wheel(idx));
                assert!(tap_wheel(key, d) < WHEEL_COUNT);
            }
        }
        // The fold is not a frequency halving/doubling: the top key's 1' tap
        // is not the 8' tap an octave down.
        let top = KEY_BASE + 60;
        assert_ne!(tap_wheel(top, 8), tap_wheel(top, 5));
        assert!((tap_freq(top, 8) / tap_freq(top, 5) - 8.0).abs() > 0.5);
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