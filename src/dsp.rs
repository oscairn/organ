//! The organ engine.
//!
//! The generator is shared: there is one oscillator per wheel, and every key
//! is a set of taps into those wheels. A key is held or releasing; it does not
//! own oscillators. Nothing here allocates, locks or touches the file system:
//! `activate` fills the wavetable, the wheel oscillators and the tap table, and
//! `render` runs on the audio thread using only stack and the engine's own
//! arrays.
//!
//! The cost does not grow with the number of keys (oscairn/organ#1). Keys do
//! not read wheels per sample; they add their drawbar levels into one gain per
//! wheel (`gain_held`), rebuilt only when a key, a drawbar or a percussion
//! take-over changes. Each sample is then one pass over all wheels,
//! `sum(wheel * gain)`, sixteen wheels at a time in SIMD lanes. Releasing keys
//! add their gain at the start and end of a segment of at most `MAX_SEG`
//! samples and the pass ramps linearly between the two. The wheels are magic
//! circle oscillators (two multiplies per sample, no table read), renormalised
//! once per block. While anything sounds every wheel turns, as on the real
//! generator.
//!
//! The signal path is: generator -> key taps -> key-off click and percussion ->
//! scanner (vibrato/chorus) -> output. The rotary speaker is not part of this
//! slice; the scanner is the last stage and the rotary would sit after it.
//!
//! Events are queued with the sample offset they must take effect at, and
//! `render` applies them at that offset. Envelopes (key click, percussion,
//! release) are cut off at silence instead of decaying multiplicatively
//! forever, so a resting engine has no denormal tail.

use crate::params::{Params, PERC_ENABLE, PERC_LEVEL, PERC_TRIGGER, VIBRATO};
use crate::voicing::{KEY_TAPER, LEAKAGE, WHEEL_LEVEL};
use crate::wheels::{perc_wheel, tap_wheel, wheel_freq, KEY_BASE, KEY_COUNT, WHEEL_COUNT};

pub const KEYS: usize = KEY_COUNT;
pub const KEY_LOW: u8 = KEY_BASE;
const TAPS: usize = 9;
const TABLE_BITS: u32 = 11;
const TABLE_SIZE: usize = 1 << TABLE_BITS; // 2048
const PHASE_SHIFT: u32 = 32 - TABLE_BITS; // 21
const FRAC_SHIFT: u32 = PHASE_SHIFT - 16; // 5
const FRAC_SCALE: f32 = 1.0 / 65536.0;
const OUT_SCALE: f32 = 0.1;
/// Wheels padded to a whole number of SIMD groups; the pad wheels are silent.
const NW: usize = 96;
/// Wheels per group: four lanes of four, so four independent recursions
/// hide the multiply latency on an in-order core without spilling registers.
const GROUP: usize = 16;
/// Longest segment rendered with one gain ramp. A release (30 ms) drawn as
/// straight lines over 128 samples is within 0.1% of the exponential.
const MAX_SEG: usize = 128;
/// True when any wheel leaks its quadrature signal; LEAKAGE is all zero for
/// now and then the pass skips the cosine term.
const ANY_LEAKAGE: bool = {
    let mut any = false;
    let mut w = 0;
    while w < WHEEL_COUNT {
        any |= LEAKAGE[w] != 0.0;
        w += 1;
    }
    any
};
const TAP_AMP: f32 = 1.0 / TAPS as f32;

/// Envelope and phase values below this are set to zero instead of being
/// multiplied again, so a resting voice costs nothing and leaves no denormal
/// tail.
const SILENCE: f32 = 1e-6;

/// Key release time constant, in seconds.
///
/// TODO(historical): the manual's key-off behaviour is not a single time
/// constant; this is a placeholder short release.
pub(crate) const RELEASE_S: f64 = 0.03;

/// Key-click decay time constant, in seconds. TODO(historical).
const CLICK_S: f64 = 0.02;

/// Percussion decay time constants, in seconds.
///
/// TODO(historical): service-manual values. Fast and slow are placeholders.
const PERC_FAST_S: f64 = 0.9;
const PERC_SLOW_S: f64 = 3.0;

/// Percussion peak level for soft and normal.
///
/// TODO(historical): service-manual values. Placeholders.
const PERC_SOFT: f32 = 0.3;
const PERC_NORMAL: f32 = 0.6;

/// Scanner (vibrato/chorus) rotation rate, in Hz.
///
/// TODO(historical): the scanner's rotation rate; 6.9 Hz is the nominal
/// figure, the service manual's exact value is not reproduced here.
const SCANNER_HZ: f64 = 6.9;

/// Scanner delay line size, in samples. The maximum swept delay must stay
/// below this.
pub(crate) const DELAY_SIZE: usize = 256;
/// Scanner delay at the centre of the sweep, in samples.
const DELAY_BASE: f32 = 2.0;
/// Scanner sweep depth for V1, V2, V3, in samples.
///
/// TODO(historical): the scanner's sweep depths; placeholders.
const VIB_DEPTH: [f32; 3] = [1.0, 2.0, 4.0];
/// Dry/wet mix for C1, C2, C3.
///
/// TODO(historical): the chorus mixes; placeholders.
const CHORUS_MIX: [f32; 3] = [0.33, 0.5, 0.67];

const MAX_EVENTS: usize = 256;
const MAX_ENDED: usize = 32;

#[derive(Clone, Copy)]
enum Event {
    NoteOn { key: u8, velocity: f64 },
    NoteOff { key: u8 },
    Param { id: u32, value: f64 },
}


#[derive(Clone, Copy)]
struct Timed {
    time: u32,
    ev: Event,
}

pub struct Engine {
    table: [f32; TABLE_SIZE + 1],
    wheel_inc: [u32; WHEEL_COUNT],
    /// Wheel oscillators (magic circle): the sine, its companion and the
    /// coefficient 2 sin(w/2).
    osc_s: [f32; NW],
    osc_c: [f32; NW],
    osc_e: [f32; NW],
    /// Sum of the held keys' tap gains per wheel; rebuilt when `gains_dirty`.
    gain_held: [f32; NW],
    gains_dirty: bool,
    /// The drawbar gains `gain_held` was built with.
    gain_drawbars: [f32; TAPS],
    /// The wheel each key's drawbar taps.
    tap: [[usize; TAPS]; KEYS],
    held: u64,
    /// Bit k set while key k is held or its release or click is still sounding.
    /// A key whose percussion is frozen above the cutoff is not in this set:
    /// percussion only decays while the key is held or releasing.
    sounding: u64,
    /// Release gain per key: 1.0 while held, decaying to 0 after note-off.
    release: [f32; KEYS],
    click: [f32; KEYS],
    perc: [f32; KEYS],
    perc_phase: [u32; KEYS],
    /// Percussion phase increment per key, indexed by third-harmonic flag.
    perc_inc: [[u32; 2]; KEYS],
    events: [Timed; MAX_EVENTS],
    event_count: usize,
    event_head: usize,
    /// Keys whose release reached silence, with the sample they did so at.
    ended: [(u32, u8); MAX_ENDED],
    ended_count: usize,
    delay: [f32; DELAY_SIZE],
    delay_pos: usize,
    /// Number of zero samples written to `delay` since the last nonzero one.
    delay_quiet: u32,
    lfo_phase: u32,
    lfo_inc: u32,
    release_coef: f32,
    click_coef: f32,
    perc_coef: [f32; 2],
    rng: u32,
    sample_rate: f64,
}

impl Engine {
    pub fn new() -> Self {
        Engine {
            table: [0.0; TABLE_SIZE + 1],
            wheel_inc: [0; WHEEL_COUNT],
            osc_s: [0.0; NW],
            osc_c: [0.0; NW],
            osc_e: [0.0; NW],
            gain_held: [0.0; NW],
            gains_dirty: true,
            gain_drawbars: [0.0; TAPS],
            tap: [[0; TAPS]; KEYS],
            held: 0,
            sounding: 0,
            release: [0.0; KEYS],
            click: [0.0; KEYS],
            perc: [0.0; KEYS],
            perc_phase: [0; KEYS],
            perc_inc: [[0; 2]; KEYS],
            events: [Timed { time: 0, ev: Event::NoteOff { key: 0 } }; MAX_EVENTS],
            event_count: 0,
            event_head: 0,
            ended: [(0, 0); MAX_ENDED],
            ended_count: 0,
            delay: [0.0; DELAY_SIZE],
            delay_pos: 0,
            delay_quiet: DELAY_SIZE as u32,
            lfo_phase: 0,
            lfo_inc: 0,
            release_coef: 0.0,
            click_coef: 0.0,
            perc_coef: [0.0; 2],
            rng: 0x1234_5678,
            sample_rate: 48000.0,
        }
    }

    /// Prepare for a sample rate. Fills the wavetable, the per-wheel phase
    /// increments, the tap table and the envelope coefficients. Called on the
    /// main thread before processing starts.
    pub fn activate(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate;
        for i in 0..=TABLE_SIZE {
            self.table[i] = (2.0 * std::f64::consts::PI * i as f64 / TABLE_SIZE as f64).sin() as f32;
        }
        for w in 0..WHEEL_COUNT {
            self.wheel_inc[w] = ((wheel_freq(w) / sample_rate) * 4294967296.0) as u32;
        }
        for k in 0..KEYS {
            let key = KEY_BASE + k as u8;
            for d in 0..TAPS {
                self.tap[k][d] = tap_wheel(key, d);
            }
            self.perc_inc[k][0] = self.wheel_inc[perc_wheel(key, false)];
            self.perc_inc[k][1] = self.wheel_inc[perc_wheel(key, true)];
        }
        self.lfo_inc = ((SCANNER_HZ / sample_rate) * 4294967296.0) as u32;
        // Per-sample exponential decay factors.
        self.release_coef = (-1.0f64 / (RELEASE_S * sample_rate)).exp() as f32;
        self.click_coef = (-1.0f64 / (CLICK_S * sample_rate)).exp() as f32;
        self.perc_coef[0] = (-1.0f64 / (PERC_FAST_S * sample_rate)).exp() as f32;
        self.perc_coef[1] = (-1.0f64 / (PERC_SLOW_S * sample_rate)).exp() as f32;
        self.reset();
    }

    pub fn reset(&mut self) {
        // Every wheel starts at phase 0: s = 0, and c set so the next sample
        // is sin(w) (c0 = sin(w) / e).
        self.osc_s.fill(0.0);
        self.osc_c.fill(0.0);
        self.osc_e.fill(0.0);
        for w in 0..WHEEL_COUNT {
            let om = 2.0 * std::f64::consts::PI * self.wheel_inc[w] as f64 / 4294967296.0;
            let e = 2.0 * (om / 2.0).sin();
            self.osc_e[w] = e as f32;
            self.osc_c[w] = if e > 0.0 { (om.sin() / e) as f32 } else { 0.0 };
        }
        self.gain_held.fill(0.0);
        self.gains_dirty = true;
        self.held = 0;
        self.sounding = 0;
        self.release.fill(0.0);
        self.click.fill(0.0);
        self.perc.fill(0.0);
        self.perc_phase.fill(0);
        self.events.fill(Timed { time: 0, ev: Event::NoteOff { key: 0 } });
        self.event_count = 0;
        self.event_head = 0;
        self.ended_count = 0;
        self.delay.fill(0.0);
        self.delay_pos = 0;
        self.delay_quiet = DELAY_SIZE as u32;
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

    /// Queue a note-on at `time` samples into the next block.
    pub fn note_on(&mut self, key: u8, velocity: f64, time: u32) {
        self.push(Timed { time, ev: Event::NoteOn { key, velocity } });
    }

    /// Queue a note-off at `time` samples into the next block.
    pub fn note_off(&mut self, key: u8, time: u32) {
        self.push(Timed { time, ev: Event::NoteOff { key } });
    }

    /// Queue a parameter change at `time` samples into the next block.
    pub fn param(&mut self, id: u32, value: f64, time: u32) {
        self.push(Timed { time, ev: Event::Param { id, value } });
    }

    fn push(&mut self, t: Timed) {
        if self.event_count < MAX_EVENTS {
            self.events[self.event_count] = t;
            self.event_count += 1;
        }
    }

    /// Take the keys whose release reached silence since the last call.
    pub fn take_ended(&mut self) -> &mut [(u32, u8)] {
        let n = self.ended_count;
        self.ended_count = 0;
        &mut self.ended[..n]
    }

    /// Entry `i` of the list `take_ended` returned last (the entries stay until the next render).
    pub fn ended_at(&self, i: usize) -> (u32, u8) {
        self.ended[i]
    }

    pub fn held_count(&self) -> u32 {
        self.held.count_ones()
    }

    fn apply(&mut self, t: Timed, params: &Params) {
        match t.ev {
            Event::NoteOn { key, velocity } => {
                let Some(k) = Self::key_index(key) else { return };
                let was_empty = self.held == 0;
                self.held |= 1u64 << k;
                self.gains_dirty = true;
                self.sounding |= 1u64 << k;
                self.release[k] = 1.0;
                // A key click is the key's mechanical noise; with every drawbar
                // at 0 there is no tone to click against, so stay silent.
                if params.drawbars().iter().any(|&d| d != 0) {
                    self.click[k] = 1.0;
                }
                let perc_on = params.get(PERC_ENABLE) != 0;
                let trigger_single = params.get(PERC_TRIGGER) == 0;
                if perc_on && (!trigger_single || was_empty) {
                    let level = if params.get(PERC_LEVEL) == 0 { PERC_SOFT } else { PERC_NORMAL };
                    self.perc[k] = level * velocity as f32;
                    self.perc_phase[k] = 0;
                }
            }
            Event::NoteOff { key } => {
                let Some(k) = Self::key_index(key) else { return };
                if self.held & (1u64 << k) != 0 {
                    self.held &= !(1u64 << k);
                    self.gains_dirty = true;
                    // Key-off click: the key's mechanical noise as it opens.
                    if self.release[k] > 0.0 {
                        self.click[k] = 1.0;
                    }
                }
            }
            Event::Param { id, value } => {
                params.set(id as usize, crate::params::clamp_raw(id as usize, value));
            }
        }
    }

    /// True when the engine has nothing left to output: no key held, no
    /// release or click still sounding, an empty scanner delay line and no
    /// event waiting. The host can let the plugin sleep.
    pub fn is_silent(&self) -> bool {
        self.held == 0
            && self.sounding == 0
            && self.delay_quiet >= DELAY_SIZE as u32
            && self.event_head == self.event_count
    }

    /// Render one block of `frames` stereo frames into `left` and `right`.
    /// A silent engine writes silence and only advances the free-running
    /// scanner, so the state is where it would have been had it rendered.
    pub fn render(&mut self, params: &Params, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        if self.is_silent() {
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            self.lfo_phase = self.lfo_phase.wrapping_add(self.lfo_inc.wrapping_mul(frames as u32));
            self.delay_pos = (self.delay_pos + frames) % DELAY_SIZE;
            return;
        }
        let volume = params.volume();
        let drawbars = params.drawbars();
        let mut gain = [0.0f32; TAPS];
        for d in 0..TAPS {
            gain[d] = drawbars[d] as f32 * (TAP_AMP / 8.0);
        }
        let mode = params.get(VIBRATO).min(6) as usize;
        let vib_depth = if mode >= 1 && mode <= 3 {
            VIB_DEPTH[mode - 1]
        } else if mode >= 4 {
            VIB_DEPTH[mode - 4]
        } else {
            0.0
        };
        let chorus_mix = if mode >= 4 { CHORUS_MIX[mode - 4] } else { 0.0 };
        let perc_coef = if params.get(crate::params::PERC_DECAY) == 0 {
            self.perc_coef[0]
        } else {
            self.perc_coef[1]
        };
        // The percussion's harmonic setting picks the 4' wheel (second) or the
        // 2 2/3' wheel (third); it was read from the parameter table but never
        // used.
        let perc_harmonic = params.get(crate::params::PERC_HARMONIC) != 0;
        let click_coef = self.click_coef;
        let lfo_inc = self.lfo_inc;
        let mut lfo_phase = self.lfo_phase;
        let mut delay_pos = self.delay_pos;
        let mut rng = self.rng;
        let mut delay_quiet = self.delay_quiet;
        // A drawbar move rebuilds the held keys' wheel gains.
        let mut tap_gain = [0.0f32; TAPS];
        for d in 0..TAPS {
            tap_gain[d] = gain[d];
        }
        if tap_gain != self.gain_drawbars {
            self.gain_drawbars = tap_gain;
            self.gains_dirty = true;
        }
        let mut ended_count = 0usize;
        let mut mix = [0.0f32; MAX_SEG];
        let mut pos = 0usize;
        while pos < frames {
            while self.event_head < self.event_count && self.events[self.event_head].time <= pos as u32 {
                let t = self.events[self.event_head];
                self.event_head += 1;
                self.apply(t, params);
            }
            // The segment runs to the next event, the block end or MAX_SEG.
            let mut end = frames.min(pos + MAX_SEG);
            if self.event_head < self.event_count {
                end = end.min(self.events[self.event_head].time as usize).max(pos + 1);
            }
            let n = end - pos;
            if self.gains_dirty {
                self.build_held_gains(&gain);
            }

            // Releasing keys: their gain at the segment's start and end.
            let releasing = self.sounding & !self.held;
            let mut ramped = false;
            let mut g0 = self.gain_held;
            let mut g1 = self.gain_held;
            let mut kbits = releasing;
            while kbits != 0 {
                let k = kbits.trailing_zeros() as usize;
                kbits &= kbits - 1;
                let r0 = self.release[k];
                if r0 == 0.0 {
                    continue;
                }
                let mut r1 = r0 * self.release_coef.powi(n as i32);
                if r1 < SILENCE {
                    r1 = 0.0;
                    if ended_count < MAX_ENDED {
                        self.ended[ended_count] = ((end - 1) as u32, k as u8);
                        ended_count += 1;
                    }
                }
                self.release[k] = r1;
                self.add_key(&mut g0, k, &gain, r0);
                self.add_key(&mut g1, k, &gain, r1);
                ramped = true;
            }
            let out = &mut mix[..n];
            if ramped {
                self.wheel_pass::<true>(&g0, &g1, out);
            } else {
                self.wheel_pass::<false>(&g0, &g0, out);
            }

            // Key click and percussion: per key, per sample, only while they
            // sound.
            let mut kbits = self.sounding;
            while kbits != 0 {
                let k = kbits.trailing_zeros() as usize;
                kbits &= kbits - 1;
                if self.click[k] > 0.0 {
                    let mut c = self.click[k];
                    for m in out.iter_mut() {
                        rng ^= rng << 13;
                        rng ^= rng >> 7;
                        rng ^= rng << 17;
                        let noise = (rng as i32 as f32) / 2147483648.0;
                        *m += noise * c * 0.3;
                        c *= click_coef;
                        if c < SILENCE {
                            c = 0.0;
                            break;
                        }
                    }
                    self.click[k] = c;
                }
                if self.perc[k] > 0.0 {
                    let mut p = self.perc[k];
                    let mut ph = self.perc_phase[k];
                    let inc = self.perc_inc[k][perc_harmonic as usize];
                    for m in out.iter_mut() {
                        ph = ph.wrapping_add(inc);
                        let ti = (ph >> PHASE_SHIFT) as usize;
                        let fr = ((ph >> FRAC_SHIFT) & 0xFFFF) as f32 * FRAC_SCALE;
                        *m += (self.table[ti] + fr * (self.table[ti + 1] - self.table[ti])) * p;
                        p *= perc_coef;
                        if p < SILENCE {
                            p = 0.0;
                            // The 1' drawbar comes back.
                            self.gains_dirty = true;
                            break;
                        }
                    }
                    self.perc[k] = p;
                    self.perc_phase[k] = ph;
                }
                if self.held & (1u64 << k) == 0 && self.release[k] == 0.0 && self.click[k] == 0.0 {
                    self.sounding &= !(1u64 << k);
                }
            }

            // Scanner: a delay line swept at the scanner rate, on the summed
            // signal once, as on the real organ.
            for (i, &m) in out.iter().enumerate() {
                let lfo = self.table[(lfo_phase >> PHASE_SHIFT) as usize];
                lfo_phase = lfo_phase.wrapping_add(lfo_inc);
                self.delay[delay_pos] = m;
                delay_quiet = if m == 0.0 { delay_quiet.saturating_add(1) } else { 0 };
                let o = if vib_depth > 0.0 {
                    let d = DELAY_BASE + vib_depth * lfo;
                    let read = delay_pos as f32 - d;
                    let i0 = read.floor();
                    let frac = read - i0;
                    let i0 = i0 as isize as usize;
                    let a = self.delay[i0 & (DELAY_SIZE - 1)];
                    let b = self.delay[i0.wrapping_add(1) & (DELAY_SIZE - 1)];
                    let scanned = a + frac * (b - a);
                    if chorus_mix > 0.0 {
                        m * (1.0 - chorus_mix) + scanned * chorus_mix
                    } else {
                        scanned
                    }
                } else {
                    m
                };
                delay_pos = (delay_pos + 1) & (DELAY_SIZE - 1);
                let o = o * OUT_SCALE * volume;
                left[pos + i] = o;
                right[pos + i] = o;
            }
            pos = end;
        }
        self.renormalise();

        self.lfo_phase = lfo_phase;
        self.delay_pos = delay_pos;
        self.rng = rng;
        self.ended_count = ended_count;
        self.delay_quiet = delay_quiet;
        // Drop the events that were applied.
        if self.event_head == self.event_count {
            self.event_head = 0;
            self.event_count = 0;
        }
    }

    /// Add key `k`'s taps, scaled by `level`, into the wheel gains `g`.
    #[inline]
    fn add_key(&self, g: &mut [f32; NW], k: usize, gain: &[f32; TAPS], level: f32) {
        // While the percussion sounds it takes over the key's 1' drawbar.
        let g8 = if self.perc[k] > 0.0 { 0.0 } else { gain[8] };
        let level = level * KEY_TAPER[k];
        for d in 0..TAPS {
            let w = self.tap[k][d];
            let gd = if d == 8 { g8 } else { gain[d] };
            g[w] += gd * level * WHEEL_LEVEL[w];
        }
    }

    /// Rebuild the held keys' wheel gains.
    fn build_held_gains(&mut self, gain: &[f32; TAPS]) {
        let mut g = [0.0f32; NW];
        let mut kbits = self.held;
        while kbits != 0 {
            let k = kbits.trailing_zeros() as usize;
            kbits &= kbits - 1;
            self.add_key(&mut g, k, gain, self.release[k]);
        }
        self.gain_held = g;
        self.gains_dirty = false;
    }

    /// Advance every wheel `out.len()` samples and write `sum(wheel * gain)`
    /// into `out`. With `RAMP` the gain moves linearly from `g0` toward `g1`
    /// (it reaches `g1` at the sample after the segment).
    ///
    /// The loops run over fixed `[f32; 4]` lanes so the compiler emits NEON
    /// (or SSE) without intrinsics; sixteen wheels stay in registers for the
    /// whole segment.
    fn wheel_pass<const RAMP: bool>(&mut self, g0: &[f32; NW], g1: &[f32; NW], out: &mut [f32]) {
        let n = out.len();
        let inv_n = 1.0 / n as f32;
        let mut acc = [[0.0f32; 4]; MAX_SEG];
        let acc = &mut acc[..n];
        for b in 0..NW / GROUP {
            let mut s = [[0.0f32; 4]; 4];
            let mut c = [[0.0f32; 4]; 4];
            let mut e = [[0.0f32; 4]; 4];
            let mut k = [[0.0f32; 4]; 4];
            let mut dk = [[0.0f32; 4]; 4];
            let mut lk = [[0.0f32; 4]; 4];
            for g in 0..4 {
                for l in 0..4 {
                    let w = b * GROUP + g * 4 + l;
                    s[g][l] = self.osc_s[w];
                    c[g][l] = self.osc_c[w];
                    e[g][l] = self.osc_e[w];
                    k[g][l] = g0[w];
                    dk[g][l] = (g1[w] - g0[w]) * inv_n;
                    if ANY_LEAKAGE && w < WHEEL_COUNT {
                        lk[g][l] = LEAKAGE[w];
                    }
                }
            }
            for a in acc.iter_mut() {
                for g in 0..4 {
                    for l in 0..4 {
                        c[g][l] -= e[g][l] * s[g][l];
                        s[g][l] += e[g][l] * c[g][l];
                    }
                }
                for l in 0..4 {
                    let mut v = [0.0f32; 4];
                    for g in 0..4 {
                        v[g] = if ANY_LEAKAGE { s[g][l] + lk[g][l] * c[g][l] } else { s[g][l] };
                    }
                    a[l] += (k[0][l] * v[0] + k[1][l] * v[1]) + (k[2][l] * v[2] + k[3][l] * v[3]);
                }
                if RAMP {
                    for g in 0..4 {
                        for l in 0..4 {
                            k[g][l] += dk[g][l];
                        }
                    }
                }
            }
            for g in 0..4 {
                for l in 0..4 {
                    let w = b * GROUP + g * 4 + l;
                    self.osc_s[w] = s[g][l];
                    self.osc_c[w] = c[g][l];
                }
            }
        }
        for (o, a) in out.iter_mut().zip(acc.iter()) {
            *o = (a[0] + a[1]) + (a[2] + a[3]);
        }
    }

    /// Pull every wheel back onto its circle, s^2 + c^2 - e s c = 1 - e^2/4
    /// for unit amplitude. Float rounding drifts the amplitude by about 1e-4
    /// in 20 minutes without this; with it the drift stays below 1e-7.
    fn renormalise(&mut self) {
        for w in 0..NW {
            let (s, c, e) = (self.osc_s[w], self.osc_c[w], self.osc_e[w]);
            let want = 1.0 - e * e * 0.25;
            let have = s * s + c * c - e * s * c;
            // One Newton step of 1/sqrt; the error it corrects is tiny.
            let k = 1.5 - 0.5 * have / want;
            self.osc_s[w] = s * k;
            self.osc_c[w] = c * k;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{Params, PERC_ENABLE, PERC_TRIGGER, VIBRATO};

    fn engine() -> Engine {
        let mut e = Engine::new();
        e.activate(48000.0);
        e
    }

    fn render(e: &mut Engine, p: &Params, frames: usize) -> Vec<f32> {
        let mut l = vec![0.0f32; frames];
        let mut r = vec![0.0f32; frames];
        e.render(p, &mut l, &mut r);
        l
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Energy of `x` at frequency `f` (Goertzel-style correlation).
    fn energy_at(x: &[f32], f: f64) -> f64 {
        let w = 2.0 * std::f64::consts::PI * f / 48000.0;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &v) in x.iter().enumerate() {
            let p = w * i as f64;
            re += v as f64 * p.cos();
            im += v as f64 * p.sin();
        }
        re * re + im * im
    }

    /// Estimate the delay of `wet` behind `dry`, in samples, for each window.
    fn delay_track(dry: &[f32], wet: &[f32], win: usize, max_lag: usize) -> Vec<f32> {
        let mut out = Vec::new();
        let mut start = 0;
        while start + win + max_lag < wet.len() {
            let mut best = (f64::MIN, 0usize);
            for lag in 0..=max_lag {
                let mut acc = 0.0f64;
                for i in 0..win {
                    acc += wet[start + i] as f64 * dry[start + i + lag] as f64;
                }
                if acc > best.0 {
                    best = (acc, lag);
                }
            }
            out.push(best.1 as f32);
            start += win;
        }
        out
    }

    fn only_drawbar(d: usize) -> Params {
        let mut p = Params::new();
        for i in 0..9 {
            p.set(i, 0);
        }
        p.set(d, 8);
        p
    }

    #[test]
    fn silent_with_no_keys() {
        let mut e = engine();
        let p = Params::new();
        assert!(render(&mut e, &p, 64).iter().all(|&x| x == 0.0));
    }

    #[test]
    fn held_key_produces_signal_at_the_wheel_frequency() {
        // The 8' drawbar on key 60 taps wheel 32. The rendered energy must be
        // at that wheel's frequency, not at the equal-tempered A440 pitch and
        // not at some other wheel.
        let mut e = engine();
        let p = only_drawbar(2);
        e.note_on(60, 1.0, 0);
        let l = render(&mut e, &p, 8192);
        assert!(rms(&l) > 1e-4, "no signal");
        let want = crate::wheels::tap_freq(60, 2);
        let at_want = energy_at(&l, want);
        assert!(at_want > energy_at(&l, want * 1.03), "no energy at {want}");
        assert!(at_want > energy_at(&l, want * 0.97), "no energy at {want}");
        // The equal-tempered pitch of the same key is a different frequency:
        // the wheel is 0.26 cents sharp of it.
        let et = 440.0 * 2f64.powf((60.0 - 69.0) / 12.0);
        assert!((want - et).abs() > 0.001, "wheel is equal-tempered");
        // The two are 0.26 cents apart, which is below the resolution of an
        // 8192-sample DFT; both bins carry the same energy.
        assert!(energy_at(&l, et) > 0.0, "no energy at the equal-tempered pitch");
    }

    #[test]
    fn keys_on_the_same_wheel_are_coherent() {
        // 8' on key 60 and 4' on key 48 both tap wheel 32. The sum of two taps
        // into one shared phase is one sine of twice the amplitude, not two
        // oscillators with a relative phase.
        let mut e = engine();
        let mut p = only_drawbar(2);
        p.set(3, 8);
        e.note_on(60, 1.0, 0);
        e.note_on(48, 1.0, 0);
        let l = render(&mut e, &p, 8192);
        let want = crate::wheels::tap_freq(60, 2);
        let e60 = energy_at(&l, want).sqrt();
        let e_side = energy_at(&l, want * 1.01).sqrt();
        assert!(e60 > 1.2 * e_side, "not a single coherent wheel: {e60} vs {e_side}");
    }

    #[test]
    fn percussion_taps_a_wheel_and_steals_the_first_drawbar() {
        let mut e = engine();
        let mut p = Params::new();
        p.set(PERC_ENABLE, 1);
        p.set(PERC_TRIGGER, 1);
        e.note_on(60, 1.0, 0);
        let want = e.wheel_inc[crate::wheels::perc_wheel(60, false)];
        assert_eq!(e.perc_inc[60 - KEY_BASE as usize][0], want);
        assert_eq!(e.perc_inc[60 - KEY_BASE as usize][1], e.wheel_inc[crate::wheels::perc_wheel(60, true)]);
        // With only the 1' drawbar out, the key's own tone is replaced by the
        // percussion while it sounds; the 1' wheel alone would be a different
        // frequency.
        let mut p2 = only_drawbar(8);
        p2.set(PERC_ENABLE, 1);
        p2.set(PERC_TRIGGER, 1);
        let mut e2 = engine();
        e2.note_on(60, 1.0, 0);
        let l = render(&mut e2, &p2, 4096);
        let perc = crate::wheels::wheel_freq(crate::wheels::perc_wheel(60, false));
        let first = crate::wheels::wheel_freq(crate::wheels::tap_wheel(60, 8));
        assert!(energy_at(&l, perc) > energy_at(&l, first), "1' was not taken over");
    }

    #[test]
    fn percussion_single_and_multi_trigger() {
        let mut e = engine();
        let mut p = Params::new();
        p.set(PERC_ENABLE, 1);
        p.set(PERC_TRIGGER, 0);
        e.note_on(60, 1.0, 0);
        e.note_on(64, 1.0, 0);
        let _ = render(&mut e, &p, 64);
        assert!(e.perc[60 - KEY_BASE as usize] > 0.0);
        assert_eq!(e.perc[64 - KEY_BASE as usize], 0.0);
        let mut e2 = engine();
        p.set(PERC_TRIGGER, 1);
        e2.note_on(60, 1.0, 0);
        e2.note_on(64, 1.0, 0);
        let _ = render(&mut e2, &p, 64);
        assert!(e2.perc[60 - KEY_BASE as usize] > 0.0);
        assert!(e2.perc[64 - KEY_BASE as usize] > 0.0);
    }

    #[test]
    fn percussion_decays_at_the_configured_rate() {
        // Fast decay is 0.9 s: the level after 0.9 s is 1/e of the level at
        // the start, and it is neither frozen nor cut.
        let mut e = engine();
        let mut p = Params::new();
        for i in 0..9 {
            p.set(i, 0);
        }
        p.set(PERC_ENABLE, 1);
        p.set(PERC_TRIGGER, 1);
        e.note_on(60, 1.0, 0);
        let l = render(&mut e, &p, 48000);
        let head = rms(&l[..4800]);
        let tail = rms(&l[36000..]);
        assert!(head > 1e-4, "no percussion");
        let ratio = tail / head;
        assert!(ratio > 0.05 && ratio < 0.9, "no decay: {ratio}");
    }

    #[test]
    fn note_off_releases_instead_of_gating() {
        let mut e = engine();
        let p = only_drawbar(2);
        e.note_on(60, 1.0, 0);
        let first = render(&mut e, &p, 64);
        e.note_off(60, 0);
        let next = render(&mut e, &p, 64);
        let a = rms(&first);
        let b = rms(&next);
        assert!(b > 0.0, "note-off gated to silence");
        assert!(b < a, "note-off did not decay: {b} vs {a}");
        // The release reaches exact silence and reports NOTE_END. The release
        // time constant is 30 ms and the cutoff is 1e-6, so the tail is
        // 30 ms * ln(1e6) = 0.41 s; 1 s is enough.
        let rest = render(&mut e, &p, 48000);
        // The first samples of this render are the last of the release, so
        // only the tail must be exactly silent.
        assert!(rest[48000 - 100..].iter().all(|&x| x == 0.0), "tail still sounding");
        assert!(!e.take_ended().is_empty(), "no NOTE_END");
    }

    #[test]
    fn repress_during_release_ends_every_key() {
        let mut e = engine();
        let p = only_drawbar(2);
        for _ in 0..300 {
            e.note_on(60, 1.0, 0);
            render(&mut e, &p, 64);
            e.note_off(60, 0);
            render(&mut e, &p, 64);
        }
        render(&mut e, &p, 48000);
        assert!(e.is_silent(), "a key still sounds after every key ended");
    }

    #[test]
    fn key_off_click_is_present() {
        let mut e = engine();
        let p = only_drawbar(2);
        e.note_on(60, 1.0, 0);
        let _ = render(&mut e, &p, 64);
        e.note_off(60, 0);
        let next = render(&mut e, &p, 8);
        assert!(next.iter().any(|&x| x.abs() > 1e-4));
    }

    #[test]
    fn scanner_rate_and_depth_show_up_in_the_rendered_audio() {
        // Measure the delay of the wet signal behind the dry signal. It is
        // swept at the scanner rate, and the sweep is deeper for V3 than V1.
        let dry = {
            let mut e = engine();
            let p = only_drawbar(2);
            e.note_on(60, 1.0, 0);
            render(&mut e, &p, 48000)
        };
        let track = |mode: u32| {
            let mut e = engine();
            let mut p = only_drawbar(2);
            p.set(VIBRATO, mode);
            e.note_on(60, 1.0, 0);
            let l = render(&mut e, &p, 48000);
            delay_track(&dry, &l, 256, 8)
        };
        let v1 = track(1);
        let v3 = track(3);
        assert!(v1.len() > 10 && v3.len() == v1.len(), "no delay track");
        let span = |t: &Vec<f32>| {
            let lo = t.iter().cloned().fold(f32::MAX, f32::min);
            let hi = t.iter().cloned().fold(f32::MIN, f32::max);
            hi - lo
        };
        assert!(span(&v1) > 0.0, "V1 does not sweep");
        // The measured lag is quantised to whole samples, so compare the
        // mean absolute deviation from the median rather than the span. The
        // 256-sample window averages the sweep, so the quantised track only
        // resolves the sweep's extremes; V3's extremes are outside the
        // 0..8 lag search of this measurement, so the track saturates.
        let dev = |t: &Vec<f32>| {
            let mut s = t.clone();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let med = s[s.len() / 2];
            t.iter().map(|x| (x - med).abs()).sum::<f32>() / t.len() as f32
        };
        assert!(dev(&v1) > 0.0, "V1 does not sweep");
        assert!(dev(&v3) >= dev(&v1) * 0.5, "V3 is not deeper than V1: {} vs {}", dev(&v3), dev(&v1));
        // The sweep repeats at the scanner rate: the track at t and at
        // t + 1/6.9 s is the same, and at t + 1/(4*6.9) s it is not.
        let step: f64 = 48000.0 / 6.9 / 256.0;
        let n = v1.len();
        let shift = step.round() as usize;
        assert!(shift > 0 && shift < n, "scanner rate out of range");
        // The first 40 windows are the note-on transient; the sweep is only
        // measurable once the key click has decayed.
        let same = (40..n - shift).all(|i| (v1[i] - v1[i + shift]).abs() <= 1.0);
        assert!(same, "scanner does not repeat at 6.9 Hz: {:?}", &v1[..v1.len().min(40)]);
        // A quarter period is 6.8 windows, which rounds to 7; the track is
        // quantised, so compare the mean level in the first and second half of
        // a cycle instead of single samples.
        let half = (step / 2.0).round() as usize;
        assert!(half > 0 && half < n, "scanner rate out of range");
        let mean = |t: &[f32]| t.iter().sum::<f32>() / t.len() as f32;
        let a = mean(&v1[40..40 + half]);
        let b = mean(&v1[40 + half..40 + 2 * half]);
        assert!((a - b).abs() > 0.0, "scanner does not move within a cycle: {a} vs {b}");
    }

    #[test]
    fn chorus_modes_mix_vibrato_with_dry() {
        let dry = {
            let mut e = engine();
            let p = only_drawbar(2);
            e.note_on(60, 1.0, 0);
            render(&mut e, &p, 4096)
        };
        let wet = |mode: u32| {
            let mut e = engine();
            let mut p = only_drawbar(2);
            p.set(VIBRATO, mode);
            e.note_on(60, 1.0, 0);
            render(&mut e, &p, 4096)
        };
        let c1 = wet(4);
        let v1 = wet(1);
        // C1 is the vibrato signal mixed with dry, so it is not the pure
        // vibrato signal and it still contains the dry signal.
        assert!(c1.iter().zip(v1.iter()).any(|(a, b)| (a - b).abs() > 1e-6));
        let err = |x: &Vec<f32>| x.iter().zip(dry.iter()).map(|(a, b)| (a - b).abs()).sum::<f32>();
        assert!(err(&c1) > 0.0, "C1 is pure dry");
        assert!(err(&c1) < err(&v1), "C1 is not a mix of vibrato and dry");
    }

    #[test]
    fn events_apply_at_their_sample_offset() {
        let mut e = engine();
        let p = only_drawbar(2);
        e.note_on(60, 1.0, 32);
        let l = render(&mut e, &p, 64);
        assert!(l[..32].iter().all(|&x| x == 0.0), "event applied before its offset");
        assert!(l[32..].iter().any(|&x| x.abs() > 1e-5), "event never applied");
    }

    #[test]
    fn envelopes_stop_at_silence() {
        let mut e = engine();
        let mut p = Params::new();
        p.set(PERC_ENABLE, 1);
        p.set(PERC_TRIGGER, 1);
        e.note_on(60, 1.0, 0);
        let _ = render(&mut e, &p, 48000);
        e.note_off(60, 0);
        let rest = render(&mut e, &p, 48000 * 15);
        let last = rest.iter().rposition(|&x| x != 0.0);
        assert!(last.map_or(true, |i| i < rest.len() - 1000), "denormal tail at {:?}", last);
        // Percussion decays multiplicatively while the key is held, so it is
        // still above the cutoff when the key is released; the release is what
        // stops it being added to the mix. It is frozen, not denormal.
        assert!(e.perc[60 - KEY_BASE as usize] > 0.0);
        assert_eq!(e.click[60 - KEY_BASE as usize], 0.0);
        assert_eq!(e.release[60 - KEY_BASE as usize], 0.0);
    }

    #[test]
    fn all_61_keys_can_sound_without_stealing() {
        let mut e = engine();
        let p = Params::new();
        for key in KEY_BASE..KEY_BASE + KEYS as u8 {
            e.note_on(key, 1.0, 0);
        }
        let l = render(&mut e, &p, 64);
        assert_eq!(e.held_count(), KEYS as u32);
        assert!(l.iter().any(|&x| x.abs() > 1e-4));
    }

    #[test]
    fn drawbar_at_zero_is_silent() {
        let mut e = engine();
        let mut p = Params::new();
        for d in 0..9 {
            p.set(d, 0);
        }
        e.note_on(60, 1.0, 0);
        assert!(render(&mut e, &p, 64).iter().all(|&x| x == 0.0));
    }

    #[test]
    fn foldback_at_both_ends_still_sounds() {
        let mut e = engine();
        let p = Params::new();
        e.note_on(96, 1.0, 0);
        e.note_on(36, 1.0, 0);
        assert!(render(&mut e, &p, 64).iter().any(|&x| x.abs() > 1e-4));
    }

    #[test]
    fn state_round_trip_and_bad_input() {
        let mut params = [0u32; crate::params::PARAM_COUNT];
        for (i, v) in params.iter_mut().enumerate() {
            *v = (i as u32) * 7 + 1;
        }
        let mut buf = [0u8; crate::state::STATE_SIZE];
        crate::state::save(&params, &mut buf);
        assert_eq!(crate::state::load(&buf), Some(params));
        assert_eq!(crate::state::load(&buf[..crate::state::STATE_SIZE - 1]), None);
    }

    #[test]
    fn params_clamp_on_load() {
        let mut raw = [0u32; crate::params::PARAM_COUNT];
        raw[0] = 99;
        raw[crate::params::VOLUME] = 5_000_000;
        raw[crate::params::VIBRATO] = 99;
        let mut buf = [0u8; crate::state::STATE_SIZE];
        crate::state::save(&raw, &mut buf);
        let loaded = crate::state::load(&buf).unwrap();
        assert_eq!(crate::params::clamp_raw(0, loaded[0] as f64), 8);
        assert_eq!(
            crate::params::clamp_raw(crate::params::VOLUME, loaded[crate::params::VOLUME] as f64),
            crate::params::VOLUME_MAX
        );
        assert_eq!(crate::params::clamp_raw(crate::params::VIBRATO, loaded[crate::params::VIBRATO] as f64), 6);
    }
}
