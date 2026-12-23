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
//! The motor speed is 20 rev/s (setBfree `src/tonegen.c:1463`, the 60 Hz
//! generator's shaft speed).
//!
//! The twelve gear pairs are the published Hammond ratios, one per pitch
//! class (setBfree `src/tonegen.c:144-157`, `gears60ratios`): C 85/104,
//! C# 71/82, D 67/73, D# 35/36, E 69/67, F 12/11, F# 37/32, G 49/40,
//! G# 48/37, A 11/8, A# 67/46, B 54/35.
//!
//! The ninety-one wheels are C1..F#8. The seven octaves C1..B7 have 2, 4, 8,
//! 16, 32, 64 and 128 teeth (the low wheels have fewer teeth), and the top
//! seven (C8..F#8) have 192 teeth and the gear pair five semitones up, as the
//! B-3's top octave does (setBfree `src/tonegen.c:1449-1457`: `teeth` is
//! `2^(octave+1)`, `192` and `select += 5` from frequency number 84). The
//! result is slightly off equal temperament, as the real generator is.
//!
//! A key does not own a wheel. The nine drawbars are taps into the shared
//! wheels at fixed wheel-index offsets (`DRAWBAR_OFFSET`); every key that asks
//! for the same wheel reads the same phase accumulator, so keys on the same
//! wheel stay coherent. A tap above the top wheel folds back down by whole
//! octaves, as the B-3's top footages do (`fold_pitch`).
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

/// The twelve gear pairs as (driver teeth, driven teeth), one per pitch class
/// C..B.
///
/// The published Hammond ratios for a 60 Hz generator (setBfree
/// `src/tonegen.c:144-157`, `gears60ratios`).
pub const GEAR_TEETH: [(u16, u16); GEAR_PAIRS] = [
    (85, 104),
    (71, 82),
    (67, 73),
    (35, 36),
    (69, 67),
    (12, 11),
    (37, 32),
    (49, 40),
    (48, 37),
    (11, 8),
    (67, 46),
    (54, 35),
];

/// The gear pair each wheel uses, indexed by wheel.
///
/// Wheel `i` is the pitch class `i % 12` of the octave `i / 12`. The top
/// octave (wheels 84-90, C8-F#8) uses the pair five semitones up, as the
/// B-3's 192-tooth top wheels do (setBfree `src/tonegen.c:1449-1457`).
pub const WHEEL_GEAR: [u8; WHEEL_COUNT] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, // C1-B1
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, // C2-B2
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, // C3-B3
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, // C4-B4
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, // C5-B5
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, // C6-B6
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, // C7-B7
    5, 6, 7, 8, 9, 10, 11, // C8-F#8
];

/// The tooth count of each wheel.
///
/// The B-3's wheels: the low octaves have fewer teeth, 2, 4, 8, 16, 32, 64
/// and 128 for C1-B7, and the top seven (C8-F#8) have 192 (setBfree
/// `src/tonegen.c:1451-1455`).
pub const WHEEL_TEETH: [u16; WHEEL_COUNT] = [
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, // C1-B1
    4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, // C2-B2
    8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, // C3-B3
    16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, // C4-B4
    32, 32, 32, 32, 32, 32, 32, 32, 32, 32, 32, 32, // C5-B5
    64, 64, 64, 64, 64, 64, 64, 64, 64, 64, 64, 64, // C6-B6
    128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, // C7-B7
    192, 192, 192, 192, 192, 192, 192, // C8-F#8
];

/// The frequency of a wheel, from its tooth count and gear pair (an extra
/// wheel: its source wheel's, shifted by its octaves).
pub fn wheel_freq(wheel: usize) -> f64 {
    let (src, octaves) = source_wheel(wheel);
    let (driver, driven) = GEAR_TEETH[WHEEL_GEAR[src] as usize];
    WHEEL_TEETH[src] as f64 * MOTOR_REV_PER_SEC * driver as f64 / driven as f64 * 2f64.powi(octaves)
}

/// The lowest wheel's nominal MIDI note (C1, wheel 1). Wheel `i` is nominally
/// MIDI `WHEEL_MIDI_BASE + i`; the real frequencies come from `wheel_freq`.
pub const WHEEL_MIDI_BASE: u8 = 24;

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

/// The wheel each wheel is paired with in its compartment, or 0 for none.
///
/// setBfree's `wheelPairs` (src/tonegen.c:181-191), one-based with 0 = not
/// used: wheel 1 pairs with 49, ... 36 with 84, 42 with 85, ... 48 with 91,
/// and wheels 37-41 have no pair. Stored zero-based as the partner index plus
/// one, so 0 is none and `WHEEL_PAIR[WHEEL_PAIR[w] - 1] == w + 1` for every
/// paired wheel.
pub const WHEEL_PAIR: [u16; WHEEL_COUNT] = [
    49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72,
    73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 0, 0, 0, 0, 0, 85, 86, 87, 88, 89, 90, 91, 1,
    2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27,
    28, 29, 30, 31, 32, 33, 34, 35, 36, 42, 43, 44, 45, 46, 47, 48,
];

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
/// MIDI 0-23 below C1 and 115-127 above F#8, for the keys outside the manual.
/// The real wheels come first, so the manual's keys sum their wheels in the
/// same order.
pub const EXTRA_WHEELS: usize = 128 - WHEEL_COUNT;

/// Every wheel the engine runs: the real ones, then the extra ones.
pub const ALL_WHEELS: usize = WHEEL_COUNT + EXTRA_WHEELS;

/// The wheel that sounds MIDI pitch `m` (0..=127).
pub fn pitch_wheel(m: i32) -> usize {
    match m {
        _ if m >= WHEEL_MIDI_BASE as i32 && m <= LADDER_HIGH => {
            (m - WHEEL_MIDI_BASE as i32) as usize
        }
        _ if m < LADDER_LOW => WHEEL_COUNT + m as usize,
        _ => m as usize,
    }
}

/// The MIDI pitch a wheel sounds (the inverse of `pitch_wheel`).
pub fn wheel_midi(wheel: usize) -> i32 {
    match wheel {
        _ if wheel < WHEEL_COUNT => WHEEL_MIDI_BASE as i32 + wheel as i32,
        _ if wheel < WHEEL_COUNT + LADDER_LOW as usize => (wheel - WHEEL_COUNT) as i32,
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

/// The pitch a key's drawbar asks for, and the ladder it is folded into: the
/// key (folded into the manual first under `OutOfRange::Fold`), and the low
/// and high wheel pitches `key_wheel` folds against. The Out of Range rule's
/// own fold of a key outside the manual is part of the key, not of the ladder.
/// `lowest_wheel` (1 to 13) is the lowest wheel the manual's drawbars play
/// (`Voicing::lowest_wheel`).
fn key_ladder(key: u8, mode: OutOfRange, lowest_wheel: u8) -> (i32, i32, i32) {
    let (lowest, highest) = (KEY_BASE as i32, KEY_BASE as i32 + KEY_COUNT as i32 - 1);
    let mut key = key as i32;
    let skip = lowest_wheel as i32 - 1;
    let (mut low, mut high) = (LADDER_LOW + skip, LADDER_HIGH);
    if key < lowest || key > highest {
        match mode {
            OutOfRange::Fold => key = fold_pitch(key, lowest, highest),
            OutOfRange::Extend => {
                low = (key - 12 + skip).clamp(0, LADDER_LOW + skip);
                high = key.max(LADDER_HIGH);
            }
        }
    }
    (key, low, high)
}

/// The wheel key `key` (any MIDI note) taps `offset` wheels from its own.
pub fn key_wheel(key: u8, offset: i32, mode: OutOfRange, lowest_wheel: u8) -> usize {
    let (key, low, high) = key_ladder(key, mode, lowest_wheel);
    pitch_wheel(fold_pitch(key + offset, low, high))
}

/// The octaves the ladder fold shifted key `key`'s drawbar `offset` by, in
/// either direction: 0 when the tap is inside the ladder, 1 for one octave
/// folded, and so on. The same ladder `key_wheel` folds into, so the count and
/// the wheel agree; the Out of Range rule's own fold of a key outside the
/// manual is not counted, since it happens before the ladder (oscairn/organ#2).
pub fn fold_octaves(key: u8, offset: i32, mode: OutOfRange, lowest_wheel: u8) -> i32 {
    let (key, low, high) = key_ladder(key, mode, lowest_wheel);
    let asked = key + offset;
    (asked - fold_pitch(asked, low, high)).abs() / 12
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
    key_wheel(key, DRAWBAR_OFFSET[drawbar], OutOfRange::Extend, 1)
}

/// The wheel the percussion taps for a key: the 4' wheel (second harmonic) or
/// the 2 2/3' wheel (third harmonic).
pub fn perc_wheel(key: u8, third_harmonic: bool) -> usize {
    let offset = if third_harmonic {
        PERC_THIRD_OFFSET
    } else {
        PERC_SECOND_OFFSET
    };
    key_wheel(key, offset, OutOfRange::Extend, 1)
}

/// The frequency a key's drawbar actually sounds (the tapped wheel).
pub fn tap_freq(key: u8, drawbar: usize) -> f64 {
    wheel_freq(tap_wheel(key, drawbar))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sourced generator data, one (teeth, gear pair) per wheel: the
    /// twelve published Hammond ratios (setBfree `src/tonegen.c:144-157`,
    /// `gears60ratios`) and the B-3's tooth counts (2, 4, 8, 16, 32, 64 and
    /// 128 for C1-B7, 192 for C8-F#8; setBfree `src/tonegen.c:1451-1455`),
    /// at the generator's 20 rev/s shaft speed (`src/tonegen.c:1463`).
    const SOURCED: [(u16, u8); WHEEL_COUNT] = [
        (2, 0),
        (2, 1),
        (2, 2),
        (2, 3),
        (2, 4),
        (2, 5),
        (2, 6),
        (2, 7),
        (2, 8),
        (2, 9),
        (2, 10),
        (2, 11),
        (4, 0),
        (4, 1),
        (4, 2),
        (4, 3),
        (4, 4),
        (4, 5),
        (4, 6),
        (4, 7),
        (4, 8),
        (4, 9),
        (4, 10),
        (4, 11),
        (8, 0),
        (8, 1),
        (8, 2),
        (8, 3),
        (8, 4),
        (8, 5),
        (8, 6),
        (8, 7),
        (8, 8),
        (8, 9),
        (8, 10),
        (8, 11),
        (16, 0),
        (16, 1),
        (16, 2),
        (16, 3),
        (16, 4),
        (16, 5),
        (16, 6),
        (16, 7),
        (16, 8),
        (16, 9),
        (16, 10),
        (16, 11),
        (32, 0),
        (32, 1),
        (32, 2),
        (32, 3),
        (32, 4),
        (32, 5),
        (32, 6),
        (32, 7),
        (32, 8),
        (32, 9),
        (32, 10),
        (32, 11),
        (64, 0),
        (64, 1),
        (64, 2),
        (64, 3),
        (64, 4),
        (64, 5),
        (64, 6),
        (64, 7),
        (64, 8),
        (64, 9),
        (64, 10),
        (64, 11),
        (128, 0),
        (128, 1),
        (128, 2),
        (128, 3),
        (128, 4),
        (128, 5),
        (128, 6),
        (128, 7),
        (128, 8),
        (128, 9),
        (128, 10),
        (128, 11),
        (192, 5),
        (192, 6),
        (192, 7),
        (192, 8),
        (192, 9),
        (192, 10),
        (192, 11),
    ];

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
    fn every_wheel_matches_the_sourced_frequency() {
        // The tables are the sourced ones, and every wheel sounds the
        // frequency that source's tooth count and gear pair give at 20 rev/s.
        for w in 0..WHEEL_COUNT {
            let (teeth, gear) = SOURCED[w];
            assert_eq!(WHEEL_TEETH[w], teeth, "wheel {w} teeth");
            assert_eq!(WHEEL_GEAR[w], gear, "wheel {w} gear");
            let (driver, driven) = GEAR_TEETH[gear as usize];
            let want = teeth as f64 * MOTOR_REV_PER_SEC * driver as f64 / driven as f64;
            let cents = 1200.0 * (wheel_freq(w) / want).log2();
            assert!(cents.abs() < 0.1, "wheel {w}: {cents} cents");
        }
    }

    #[test]
    fn no_two_adjacent_keys_are_closer_than_90_cents() {
        // The twelve ratios are a semitone apart by construction; no key is
        // closer than 90 cents to its neighbour.
        for m in 1..128 {
            let cents =
                1200.0 * (wheel_freq(pitch_wheel(m)) / wheel_freq(pitch_wheel(m - 1))).log2();
            assert!(cents > 90.0, "keys {} and {}: {cents} cents", m - 1, m);
        }
    }

    #[test]
    fn a4_eighth_footage_is_the_b3_a() {
        // A4's 8' taps the A wheel: 16 teeth on the 11/8 pair at 20 rev/s
        // (setBfree `src/tonegen.c:144-157,1451-1463`), 440.0 Hz. The issue's
        // 439.4 Hz is 2.4 cents below the gear table's A. The wheel is the
        // sourced one, not merely a wheel at the same frequency.
        let wheel = tap_wheel(69, 2);
        assert_eq!(WHEEL_TEETH[wheel], 16, "A4's wheel teeth");
        assert_eq!(WHEEL_GEAR[wheel], 9, "A4's wheel gear");
        let cents = 1200.0 * (tap_freq(69, 2) / 440.0).log2();
        assert!(cents.abs() < 1.0, "A4's 8' is {cents} cents from 440.0 Hz");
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
        // Known wheel frequencies: the lowest wheel is the 2-tooth C1 at
        // 20 rev/s, the highest the 192-tooth F#8.
        assert!((wheel_freq(0) - 32.6923).abs() < 0.01, "{}", wheel_freq(0));
        assert!(
            (wheel_freq(WHEEL_COUNT - 1) - 5924.57).abs() < 0.1,
            "{}",
            wheel_freq(WHEEL_COUNT - 1)
        );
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
                key as usize - WHEEL_MIDI_BASE as usize + 12
            );
            assert_eq!(
                tap_wheel(key, 5),
                pitch_wheel(fold_pitch(key as i32 + 24, LADDER_LOW, LADDER_HIGH))
            );
        }
    }

    #[test]
    fn foldback_is_by_octaves_and_stays_in_the_pitch_class() {
        // Above the top wheel: the 1' drawbar on the top key asks for MIDI
        // 132 and sounds MIDI 108, an octave below the top wheel's octave.
        let top = KEY_BASE + 60;
        assert_eq!(tap_wheel(top, 8), pitch_wheel(108));
        // The bottom key's 16' is the B-3's wheel 1 (C1, MIDI 24), a real
        // wheel (oscairn/organ#2: the old wrap gave C2-D#2 the top four
        // wheels, 6.3-7.3 kHz).
        assert_eq!(tap_wheel(KEY_BASE, 0), 0);
        assert_eq!(source_wheel(0), (0, 0));
        assert!((wheel_freq(0) * 2.0 - wheel_freq(pitch_wheel(36))).abs() < 1e-9);
        // Every key and drawbar taps a wheel in range, in the pitch class it
        // asked for, and no higher than it asked.
        for key in KEY_BASE..KEY_BASE + KEY_COUNT as u8 {
            for (d, &dw) in DRAWBAR_OFFSET.iter().enumerate() {
                let want = key as i32 + dw;
                let got = fold_pitch(want, LADDER_LOW, LADDER_HIGH);
                assert_eq!(tap_wheel(key, d), pitch_wheel(got));
                assert!(tap_wheel(key, d) < ALL_WHEELS);
                assert_eq!((want - got).rem_euclid(12), 0);
                assert!(
                    got <= want && got >= LADDER_HIGH - 11 || got == want,
                    "key {key} drawbar {d}"
                );
            }
        }
    }

    #[test]
    fn fold_octaves_counts_the_ladder_fold_and_nothing_else() {
        // The count is how far the ladder fold moved the tap, in octaves, and
        // the wheel it names is the wheel `key_wheel` taps.
        for key in 0u8..128 {
            for (d, &dw) in DRAWBAR_OFFSET.iter().enumerate() {
                let n = fold_octaves(key, dw, OutOfRange::Extend, 1);
                let asked = key as i32 + dw;
                let got = wheel_midi(key_wheel(key, dw, OutOfRange::Extend, 1));
                assert_eq!(
                    (asked - got).abs(),
                    12 * n,
                    "key {key} drawbar {d}: asked {asked}, sounds {got}, {n} octaves"
                );
            }
        }
        // Inside the ladder: no fold. The 8' of the manual's own keys, and
        // the 1' of a key low enough that it stays inside.
        assert_eq!(fold_octaves(60, 0, OutOfRange::Extend, 1), 0);
        assert_eq!(fold_octaves(60, 36, OutOfRange::Extend, 1), 0);
        assert_eq!(fold_octaves(84, 0, OutOfRange::Extend, 1), 0);
        // One octave past the top wheel (MIDI 114): the 1' of key 84 asks for
        // 120, so it folds once to 108.
        assert_eq!(fold_octaves(84, 36, OutOfRange::Extend, 1), 1);
        // Two octaves past it: the 1' of the top key asks for 132 and folds
        // to 108.
        assert_eq!(fold_octaves(96, 36, OutOfRange::Extend, 1), 2);
        // Below the bottom wheel: the 16' of the manual's low C asks for 24,
        // the bottom wheel itself, so it does not fold.
        assert_eq!(fold_octaves(36, -12, OutOfRange::Extend, 1), 0);
        // A key outside the manual under Extend: the ladder reaches the key,
        // and only the drawbar's own ask past the top folds (127 + 36 = 163
        // to 127, three octaves).
        assert_eq!(fold_octaves(127, 36, OutOfRange::Extend, 1), 3);
        assert_eq!(fold_octaves(0, -12, OutOfRange::Extend, 1), 1);
        // Under Fold the key is folded into the manual first; that fold is
        // the Out of Range rule, not the ladder, so it is not counted. Key
        // 127 becomes 91, whose 1' asks for 127 and folds twice to 103.
        assert_eq!(fold_octaves(0, -12, OutOfRange::Fold, 1), 0);
        assert_eq!(fold_octaves(127, 36, OutOfRange::Fold, 1), 2);
        // The count never runs past the table the engine sizes for: the
        // largest ask is MIDI 127's 1' (163) against a ladder bottom of 0.
        for key in 0u8..128 {
            for mode in [OutOfRange::Extend, OutOfRange::Fold] {
                for (d, &dw) in DRAWBAR_OFFSET.iter().enumerate() {
                    assert!(
                        fold_octaves(key, dw, mode, 1) <= 13,
                        "key {key} drawbar {d} {mode:?}"
                    );
                }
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
            for (d, &dw) in DRAWBAR_OFFSET.iter().enumerate() {
                let (o, ext, fold) = (
                    dw,
                    key_wheel(key, dw, OutOfRange::Extend, 1),
                    key_wheel(key, dw, OutOfRange::Fold, 1),
                );
                if manual.contains(&key) {
                    assert_eq!(ext, fold, "key {key} drawbar {d}");
                    continue;
                }
                // Fold: the same wheel as the key's octave inside the manual.
                let inside = fold_pitch(key as i32, KEY_BASE as i32, KEY_BASE as i32 + 60) as u8;
                assert_eq!(fold, key_wheel(inside, o, OutOfRange::Extend, 1));
                // Extend: the 8' is the key's own pitch, every drawbar is in
                // the pitch class it asks for.
                assert_eq!((wheel_midi(ext) - key as i32 - o).rem_euclid(12), 0);
                if d == 2 {
                    assert_eq!(wheel_midi(ext), key as i32);
                }
            }
        }
        // Below the manual the 16' goes on down: B1's is B0.
        assert_eq!(wheel_midi(key_wheel(35, -12, OutOfRange::Extend, 1)), 23);
        // Above the generator the 1' folds down to the key's own octave.
        assert_eq!(wheel_midi(key_wheel(127, 36, OutOfRange::Extend, 1)), 127);
    }

    #[test]
    fn percussion_taps_the_fourth_and_two_two_thirds_wheels() {
        for key in KEY_BASE..KEY_BASE + KEY_COUNT as u8 {
            assert_eq!(
                perc_wheel(key, false),
                pitch_wheel(fold_pitch(
                    key as i32 + PERC_SECOND_OFFSET,
                    LADDER_LOW,
                    LADDER_HIGH
                ))
            );
            assert_eq!(
                perc_wheel(key, true),
                pitch_wheel(fold_pitch(
                    key as i32 + PERC_THIRD_OFFSET,
                    LADDER_LOW,
                    LADDER_HIGH
                ))
            );
        }
        // The third harmonic is higher than the second.
        assert!(wheel_freq(perc_wheel(60, true)) > wheel_freq(perc_wheel(60, false)));
    }

    #[test]
    fn lowest_wheel_13_moves_only_the_16ft_of_the_lowest_twelve_keys() {
        for key in KEY_BASE..KEY_BASE + KEY_COUNT as u8 {
            for o in DRAWBAR_OFFSET {
                let whole = key_wheel(key, o, OutOfRange::Extend, 1);
                let want = if whole < 12 { whole + 12 } else { whole };
                assert_eq!(key_wheel(key, o, OutOfRange::Extend, 13), want);
                let n = fold_octaves(key, o, OutOfRange::Extend, 13);
                assert_eq!(n == 1 && o == -12, whole < 12, "key {key} offset {o}");
            }
        }
        // Every key and rule stays inside the generator and keeps its pitch class.
        for key in 0..=127u8 {
            for lowest in 1..=13 {
                for o in DRAWBAR_OFFSET {
                    let m = wheel_midi(key_wheel(key, o, OutOfRange::Extend, lowest));
                    assert_eq!((m - key as i32 - o).rem_euclid(12), 0);
                    // Below the manual the 16' goes on down from the bottom key's.
                    if key < KEY_BASE && lowest == 13 && o == -12 {
                        assert_eq!(m, key as i32);
                    }
                }
            }
        }
    }
}
