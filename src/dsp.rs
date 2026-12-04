//! The organ engine.
//!
//! Every key is a set of nine wheel taps, not a voice: a key is either held or
//! not, and all 61 keys can sound at once with no stealing. The engine holds a
//! phase accumulator per key per drawbar, a key-click envelope and a
//! percussion envelope per key. Nothing here allocates, locks or touches the
//! file system; `activate` fills the wavetable and the per-tap phase
//! increments, and `render` runs on the audio thread using only stack and the
//! engine's own arrays.
//!
//! The rotary speaker is not part of this slice. `render` writes the dry mix;
//! the CLAP output stage is where a rotary would go.

use crate::params::Params;
use crate::wheels::{midi_freq, tap_freq};

pub const KEYS: usize = 61;
pub const KEY_BASE: u8 = 36; // C2, the bottom key of a 61-key manual
pub const TAPS: usize = 9;
const TABLE_BITS: u32 = 11;
const TABLE_SIZE: usize = 1 << TABLE_BITS; // 2048
const PHASE_SHIFT: u32 = 32 - TABLE_BITS; // 21
const FRAC_SHIFT: u32 = PHASE_SHIFT - 16; // 5
const FRAC_SCALE: f32 = 1.0 / 65536.0;
const OUT_SCALE: f32 = 0.1;
const TAP_AMP: f32 = 1.0 / TAPS as f32;

// Vibrato/chorus: peak pitch deviation as a fraction of the LFO rate, in
// cycles of phase offset per sample of LFO. Modes 1-3 are vibrato (V1-V3),
// 4-6 are chorus (C1-C3) and add an amplitude spread.
const VIB_DEPTH: [f32; 7] = [0.0, 0.002, 0.004, 0.008, 0.003, 0.006, 0.012];
const AM_DEPTH: [f32; 3] = [0.10, 0.20, 0.30];
const LFO_HZ: f64 = 6.0;

pub struct Engine {
    table: [f32; TABLE_SIZE + 1],
    tap_inc: [[u32; TAPS]; KEYS],
    phase: [u32; KEYS * TAPS],
    held: u64,
    click: [f32; KEYS],
    perc: [f32; KEYS],
    perc_phase: [u32; KEYS],
    perc_inc: [u32; KEYS],
    lfo_phase: u32,
    lfo_inc: u32,
    click_decay: f32,
    perc_decay_fast: f32,
    perc_decay_slow: f32,
    rng: u32,
    sample_rate: f64,
}

impl Engine {
    pub fn new() -> Self {
        Engine {
            table: [0.0; TABLE_SIZE + 1],
            tap_inc: [[0; TAPS]; KEYS],
            phase: [0; KEYS * TAPS],
            held: 0,
            click: [0.0; KEYS],
            perc: [0.0; KEYS],
            perc_phase: [0; KEYS],
            perc_inc: [0; KEYS],
            lfo_phase: 0,
            lfo_inc: 0,
            click_decay: 0.999,
            perc_decay_fast: 0.9995,
            perc_decay_slow: 0.99996,
            rng: 0x1234_5678,
            sample_rate: 48000.0,
        }
    }

    /// Prepare for a sample rate. Fills the wavetable and the per-tap phase
    /// increments. Called on the main thread before processing starts.
    pub fn activate(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate;
        for i in 0..=TABLE_SIZE {
            self.table[i] = (2.0 * std::f64::consts::PI * i as f64 / TABLE_SIZE as f64).sin() as f32;
        }
        for k in 0..KEYS {
            let key = KEY_BASE + k as u8;
            for d in 0..TAPS {
                self.tap_inc[k][d] = ((tap_freq(key, d) / sample_rate) * 4294967296.0) as u32;
            }
        }
        self.lfo_inc = ((LFO_HZ / sample_rate) * 4294967296.0) as u32;
        // Per-sample exponential decay factors.
        self.click_decay = (-1.0f64 / (0.02 * sample_rate)).exp() as f32;
        self.perc_decay_fast = (-1.0f64 / (0.05 * sample_rate)).exp() as f32;
        self.perc_decay_slow = (-1.0f64 / (0.50 * sample_rate)).exp() as f32;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.phase.fill(0);
        self.held = 0;
        self.click.fill(0.0);
        self.perc.fill(0.0);
        self.perc_phase.fill(0);
        self.lfo_phase = 0;
    }

    #[inline]
    fn key_index(key: u8) -> Option<usize> {
        if key < KEY_BASE || key >= KEY_BASE + KEYS as u8 {
            None
        } else {
            Some((key - KEY_BASE) as usize)
        }
    }

    pub fn note_on(&mut self, key: u8, velocity: f64, params: &Params) {
        let Some(k) = Self::key_index(key) else { return };
        let was_empty = self.held == 0;
        self.held |= 1u64 << k;
        // A key click is the key's mechanical noise; with every drawbar at 0
        // there is no tone to click against, so stay silent.
        if params.drawbars().iter().any(|&d| d != 0) {
            self.click[k] = 1.0;
        }
        let perc_on = params.get(crate::params::PERC_ENABLE) != 0;
        let trigger_single = params.get(crate::params::PERC_TRIGGER) == 0;
        if perc_on && (!trigger_single || was_empty) {
            let harmonic = if params.get(crate::params::PERC_HARMONIC) == 0 { 2.0 } else { 3.0 };
            let freq = midi_freq(key) * harmonic;
            self.perc_inc[k] = ((freq / self.sample_rate) * 4294967296.0) as u32;
            let level = if params.get(crate::params::PERC_LEVEL) == 0 { 0.3 } else { 0.6 };
            self.perc[k] = level * velocity as f32;
        }
    }

    pub fn note_off(&mut self, key: u8) {
        if let Some(k) = Self::key_index(key) {
            self.held &= !(1u64 << k);
        }
    }

    pub fn all_notes_off(&mut self) {
        self.held = 0;
    }

    pub fn held_count(&self) -> u32 {
        self.held.count_ones()
    }

    /// Render one block of `frames` stereo frames into `left` and `right`.
    pub fn render(&mut self, params: &Params, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let drawbars = params.drawbars();
        let vol = params.volume();
        let mode = params.get(crate::params::VIBRATO).min(6) as usize;
        let vib_depth = VIB_DEPTH[mode];
        let am_depth = if mode >= 4 { AM_DEPTH[mode - 4] } else { 0.0 };
        let table = &self.table;
        let mut lfo_phase = self.lfo_phase;
        let mut rng = self.rng;
        let lfo_inc = self.lfo_inc;
        let click_decay = self.click_decay;
        let perc_decay = if params.get(crate::params::PERC_DECAY) == 0 {
            self.perc_decay_fast
        } else {
            self.perc_decay_slow
        };

        for s in 0..frames {
            let lfo = table[(lfo_phase >> PHASE_SHIFT) as usize];
            lfo_phase = lfo_phase.wrapping_add(lfo_inc);
            let mul = if vib_depth > 0.0 {
                ((1.0 + vib_depth * lfo) as f64 * 4294967296.0) as u64
            } else {
                1u64 << 32
            };
            let am = am_depth * lfo;
            let mut mix = 0.0f32;
            let mut k = 0;
            while k < KEYS {
                if self.held & (1u64 << k) != 0 || self.click[k] > 0.0 || self.perc[k] > 0.0 {
                    let base = k * TAPS;
                    let mut tap_sum = 0.0f32;
                    let mut d = 0;
                    while d < TAPS {
                        if drawbars[d] != 0 {
                            let idx = base + d;
                            let ph = self.phase[idx]
                                .wrapping_add(((self.tap_inc[k][d] as u64 * mul) >> 32) as u32);
                            self.phase[idx] = ph;
                            let ti = (ph >> PHASE_SHIFT) as usize;
                            let fr = ((ph >> FRAC_SHIFT) & 0xFFFF) as f32 * FRAC_SCALE;
                            tap_sum += table[ti] + fr * (table[ti + 1] - table[ti]);
                        }
                        d += 1;
                    }
                    mix += tap_sum * TAP_AMP;
                    let c = self.click[k];
                    if c > 0.0 {
                        rng ^= rng << 13;
                        rng ^= rng >> 7;
                        rng ^= rng << 17;
                        let noise = (rng as i32 as f32) / 2147483648.0;
                        mix += noise * c * 0.3;
                        self.click[k] = c * click_decay;
                    }
                    let p = self.perc[k];
                    if p > 0.0 {
                        let ph = self.perc_phase[k].wrapping_add(self.perc_inc[k]);
                        self.perc_phase[k] = ph;
                        let ti = (ph >> PHASE_SHIFT) as usize;
                        let fr = ((ph >> FRAC_SHIFT) & 0xFFFF) as f32 * FRAC_SCALE;
                        mix += (table[ti] + fr * (table[ti + 1] - table[ti])) * p;
                        self.perc[k] = p * perc_decay;
                    }
                }
                k += 1;
            }
            mix *= OUT_SCALE * vol;
            left[s] = mix * (1.0 + am);
            right[s] = mix * (1.0 - am);
        }
        self.lfo_phase = lfo_phase;
        self.rng = rng;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{Params, PERC_ENABLE, PERC_HARMONIC, PERC_TRIGGER};

    fn engine() -> Engine {
        let mut e = Engine::new();
        e.activate(48000.0);
        e
    }

    #[test]
    fn silent_with_no_keys() {
        let mut e = engine();
        let p = Params::new();
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        e.render(&p, &mut l, &mut r);
        assert!(l.iter().all(|&x| x == 0.0));
        assert!(r.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn held_key_produces_signal() {
        let mut e = engine();
        let p = Params::new();
        e.note_on(60, 1.0, &p);
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        e.render(&p, &mut l, &mut r);
        assert!(l.iter().any(|&x| x.abs() > 1e-4));
    }

    #[test]
    fn percussion_single_trigger_fires_only_on_first_key() {
        let mut e = engine();
        let mut p = Params::new();
        p.set(PERC_ENABLE, 1);
        p.set(PERC_TRIGGER, 0); // single
        e.note_on(60, 1.0, &p);
        assert!(e.perc[60 - KEY_BASE as usize] > 0.0);
        e.note_on(64, 1.0, &p);
        assert_eq!(e.perc[64 - KEY_BASE as usize], 0.0);
    }

    #[test]
    fn percussion_multi_trigger_fires_on_every_key() {
        let mut e = engine();
        let mut p = Params::new();
        p.set(PERC_ENABLE, 1);
        p.set(PERC_TRIGGER, 1); // multi
        e.note_on(60, 1.0, &p);
        e.note_on(64, 1.0, &p);
        assert!(e.perc[60 - KEY_BASE as usize] > 0.0);
        assert!(e.perc[64 - KEY_BASE as usize] > 0.0);
    }

    #[test]
    fn percussion_harmonic_selects_second_or_third() {
        let mut e = engine();
        let mut p = Params::new();
        p.set(PERC_ENABLE, 1);
        p.set(PERC_TRIGGER, 1);
        p.set(PERC_HARMONIC, 0); // 2nd
        e.note_on(60, 1.0, &p);
        let second = e.perc_inc[60 - KEY_BASE as usize];
        let mut e2 = engine();
        p.set(PERC_HARMONIC, 1); // 3rd
        e2.note_on(60, 1.0, &p);
        let third = e2.perc_inc[60 - KEY_BASE as usize];
        assert!(third > second);
    }

    #[test]
    fn all_61_keys_can_sound_without_stealing() {
        let mut e = engine();
        let p = Params::new();
        for key in KEY_BASE..KEY_BASE + KEYS as u8 {
            e.note_on(key, 1.0, &p);
        }
        assert_eq!(e.held_count(), KEYS as u32);
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        e.render(&p, &mut l, &mut r);
        assert!(l.iter().any(|&x| x.abs() > 1e-4));
    }

    #[test]
    fn drawbar_at_zero_is_silent() {
        let mut e = engine();
        let mut p = Params::new();
        for i in 0..9 {
            p.set(i, 0);
        }
        e.note_on(60, 1.0, &p);
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        e.render(&p, &mut l, &mut r);
        assert!(l.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn foldback_keeps_every_tap_in_the_wheel_range() {
        // The top key with 1' out folds down; the bottom key with 16' out
        // folds up. Both must still produce a signal.
        let mut e = engine();
        let p = Params::new();
        e.note_on(96, 1.0, &p);
        e.note_on(36, 1.0, &p);
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        e.render(&p, &mut l, &mut r);
        assert!(l.iter().any(|&x| x.abs() > 1e-4));
    }
}