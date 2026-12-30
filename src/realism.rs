//! High-realism organ DSP stages: per-busbar silver-palladium key-click contact
//! bounce, AO-28 / 6550 asymmetric tube amp with power-supply sag, and Leslie
//! 122/147 rotary speaker cabinet with crossover, polar beaming, cabinet
//! resonance and wooden early reflections (oscairn/organ#2).
//!
//! All stages are allocation-free on the audio thread, operate in `f32`, and
//! read every curve and corner frequency from the voicing model's data structs.

use std::f32::consts::TAU;

use crate::voicing::{AmpModel, Filter, KeyClickModel, RotaryModel};

/// Maximum concurrent per-busbar key-click contact bursts.
const BUSBAR_VOICES: usize = 12;

/// Ring buffer size for Leslie Doppler delay lines (256 samples = 5.3 ms at 48 kHz).
const DOPPLER_BUF: usize = 256;
const DOPPLER_MASK: usize = DOPPLER_BUF - 1;

/// Ring buffer size for Leslie wooden early reflections (1024 samples = 21.3 ms at 48 kHz).
pub(crate) const ER_BUF: usize = 1024;
const ER_MASK: usize = ER_BUF - 1;

/// Silence threshold for tail cutoff (matches `dsp::SILENCE`).
const SILENCE: f32 = 1e-6;

/// Flush subnormal (denormal) filter state values to zero.
#[inline(always)]
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-20 {
        0.0
    } else {
        x
    }
}

/// One active 9-busbar key-contact bounce burst.
#[derive(Clone, Copy)]
struct BusbarVoice {
    active: bool,
    pos: u16,
    total_len: u16,
    age: u32,
    /// Staggered contact closure sample offset and signed impulse amplitude for each of the 9 busbars.
    contacts: [(u16, f32); 9],
    /// Secondary and tertiary contact bounce delays in samples.
    bounce2: u16,
    bounce3: u16,
}

impl BusbarVoice {
    const fn empty() -> Self {
        BusbarVoice {
            active: false,
            pos: 0,
            total_len: 0,
            age: 0,
            contacts: [(0, 0.0); 9],
            bounce2: 0,
            bounce3: 0,
        }
    }
}

/// Per-busbar key-click contact bounce & matching-transformer transient sag.
pub struct BusbarClickDsp {
    model: KeyClickModel,
    sample_rate: f32,
    voices: [BusbarVoice; BUSBAR_VOICES],
    age: u32,
    active_any: bool,
    /// Matching transformer 2-pole bandpass filter coefficients and state.
    bp: Filter,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
    /// Transformer inductive sag envelope and decay coefficient.
    sag_env: f32,
    sag_decay: f32,
}

impl Default for BusbarClickDsp {
    fn default() -> Self {
        Self::new()
    }
}

impl BusbarClickDsp {
    pub fn new() -> Self {
        BusbarClickDsp {
            model: KeyClickModel::default(),
            sample_rate: 48000.0,
            voices: [BusbarVoice::empty(); BUSBAR_VOICES],
            age: 0,
            active_any: false,
            bp: Filter::bypass(),
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
            sag_env: 0.0,
            sag_decay: 0.998,
        }
    }

    pub fn configure(&mut self, sample_rate: f64, model: KeyClickModel) {
        self.model = model;
        self.sample_rate = sample_rate as f32;
        let hz = (model.transformer_hz as f64).min(0.42 * sample_rate);
        self.bp = Filter::bandpass(hz, model.transformer_q as f64, sample_rate);
        self.sag_decay = (-1.0 / (0.014 * sample_rate)).exp() as f32;
    }

    pub fn take_config(&mut self, other: &Self) {
        self.model = other.model;
        self.sample_rate = other.sample_rate;
        self.bp = other.bp;
        self.sag_decay = other.sag_decay;
    }

    pub fn reset(&mut self) {
        self.voices = [BusbarVoice::empty(); BUSBAR_VOICES];
        self.age = 0;
        self.active_any = false;
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
        self.sag_env = 0.0;
    }

    #[inline]
    pub fn is_enabled(&self) -> bool {
        self.model.contact_bounce > 0.0 || self.model.transformer_sag > 0.0
    }

    #[inline]
    pub fn is_quiet(&self) -> bool {
        !self.active_any && self.sag_env < SILENCE && self.y1.abs() + self.y2.abs() < SILENCE
    }

    /// Trigger a 9-busbar contact bounce burst for `key`.
    /// `drawbars` are linear 0..1 drawbar gains; `level` is the Key Click level (0..1);
    /// `rng` is a mutable xorshift state for subtle per-strike organic contact jitter.
    pub fn trigger(
        &mut self,
        key: usize,
        drawbars: &[f32; 9],
        level: f32,
        is_key_off: bool,
        rng: &mut u32,
    ) {
        if !self.is_enabled() || level <= 0.0 {
            return;
        }
        let mut drawbar_sum = 0.0f32;
        for &g in drawbars {
            drawbar_sum += g;
        }
        if drawbar_sum <= 0.0 {
            return;
        }

        let off_scale = if is_key_off { 0.27 } else { 1.0 };
        // Inductive matching-transformer sag on key-on contact closure.
        if !is_key_off && self.model.transformer_sag > 0.0 {
            let drawbar_frac = (drawbar_sum / 9.0).clamp(0.0, 1.0);
            self.sag_env =
                (self.sag_env + self.model.transformer_sag * drawbar_frac * 0.45).min(0.32);
        }

        if self.model.contact_bounce <= 0.0 {
            return;
        }

        // Steal free or oldest voice.
        let mut slot = 0usize;
        for (i, v) in self.voices.iter().enumerate() {
            if !v.active {
                slot = i;
                break;
            }
            if v.age < self.voices[slot].age {
                slot = i;
            }
        }

        let spread_samples = (self.model.bounce_spread_ms * 0.001 * self.sample_rate).max(2.0);
        // Subtle pitch-dependent key weight: lower keys slightly heavier thump, higher crisper.
        let key_weight = 1.12 - 0.24 * ((key as f32).clamp(36.0, 96.0) - 36.0) / 60.0;
        let base_amp = level * self.model.contact_bounce * off_scale * key_weight * 0.22;

        let mut contacts = [(0u16, 0.0f32); 9];
        let mut max_off = 0u16;
        for (b, &dg) in drawbars.iter().enumerate() {
            if dg <= 0.0 {
                continue;
            }
            // Deterministic per-(key, busbar) stagger in [0, 1] + organic ±12% jitter.
            let h = ((key as u32)
                .wrapping_mul(2654435761)
                .wrapping_add((b as u32).wrapping_mul(2246822519)))
                >> 16;
            let det = (h & 0xFFFF) as f32 / 65535.0;
            *rng ^= *rng << 13;
            *rng ^= *rng >> 7;
            *rng ^= *rng << 17;
            let jit = ((*rng & 0xFF) as f32 / 255.0 - 0.5) * 0.24;
            let t = (det + jit).clamp(0.0, 1.0);
            let off = (t * spread_samples) as u16;
            max_off = max_off.max(off);
            // Alternate polarity deterministically per busbar/strike so bursts don't DC-stack.
            let sign = if ((h ^ *rng) & 1) == 0 { 1.0 } else { -1.0 };
            contacts[b] = (off, sign * dg * base_amp);
        }

        let bounce2 = (0.00028 * self.sample_rate).clamp(2.0, u16::MAX as f32) as u16;
        let bounce3 = (0.00062 * self.sample_rate).clamp(4.0, u16::MAX as f32) as u16;
        let total_len = max_off.saturating_add(bounce3).saturating_add(4);

        self.age = self.age.wrapping_add(1);
        self.voices[slot] = BusbarVoice {
            active: true,
            pos: 0,
            total_len,
            age: self.age,
            contacts,
            bounce2,
            bounce3,
        };
        self.active_any = true;
    }

    /// Process a segment `out`, applying transformer sag and adding the
    /// transformer-filtered 9-busbar contact bounce burst.
    pub fn process(&mut self, out: &mut [f32]) {
        if self.is_quiet() {
            return;
        }
        let mut x1 = self.x1;
        let mut x2 = self.x2;
        let mut y1 = self.y1;
        let mut y2 = self.y2;
        let bp = self.bp;
        let mut sag = self.sag_env;
        let sag_decay = self.sag_decay;

        for sample in out.iter_mut() {
            let mut raw = 0.0f32;
            if self.active_any {
                let mut still_active = false;
                for v in self.voices.iter_mut() {
                    if !v.active {
                        continue;
                    }
                    let p = v.pos;
                    for &(off, amp) in &v.contacts {
                        if amp == 0.0 {
                            continue;
                        }
                        // 2-sample woody contact pulse on primary, secondary and tertiary bounce.
                        if p == off {
                            raw += amp;
                        } else if p == off.saturating_add(1) {
                            raw += amp * 0.45;
                        } else if p == off.saturating_add(v.bounce2) {
                            raw -= amp * 0.48;
                        } else if p == off.saturating_add(v.bounce3) {
                            raw += amp * 0.22;
                        }
                    }
                    v.pos += 1;
                    if v.pos >= v.total_len {
                        v.active = false;
                    } else {
                        still_active = true;
                    }
                }
                self.active_any = still_active;
            }

            let y = bp.b0 * raw + bp.b1 * x1 + bp.b2 * x2 - bp.a1 * y1 - bp.a2 * y2;
            x2 = x1;
            x1 = raw;
            y2 = y1;
            y1 = y;

            if sag > SILENCE {
                *sample *= 1.0 - sag;
                sag *= sag_decay;
            } else {
                sag = 0.0;
            }
            *sample += y;
        }

        if !self.active_any && y1.abs() + y2.abs() < SILENCE {
            x1 = 0.0;
            x2 = 0.0;
            y1 = 0.0;
            y2 = 0.0;
        }
        self.x1 = x1;
        self.x2 = x2;
        self.y1 = y1;
        self.y2 = y2;
        self.sag_env = sag;
    }
}

/// AO-28 preamp / 6550 push-pull tube overdrive with asymmetric 2nd-harmonic
/// warmth and bass-driven power-supply voltage sag.
pub struct TubeAmpDsp {
    model: AmpModel,
    pre_hp_a: f32,
    pre_hp_z: f32,
    bass_lp_a: f32,
    bass_lp_z: f32,
    sag_env: f32,
    sag_atk: f32,
    sag_rel: f32,
    dc_x1: f32,
    dc_y1: f32,
    dc_r: f32,
    tone_lp_a: f32,
    tone_lp_z: f32,
}

impl Default for TubeAmpDsp {
    fn default() -> Self {
        Self::new()
    }
}

impl TubeAmpDsp {
    pub fn new() -> Self {
        TubeAmpDsp {
            model: AmpModel::default(),
            pre_hp_a: 0.04,
            pre_hp_z: 0.0,
            bass_lp_a: 0.015,
            bass_lp_z: 0.0,
            sag_env: 0.0,
            sag_atk: 0.005,
            sag_rel: 0.0002,
            dc_x1: 0.0,
            dc_y1: 0.0,
            dc_r: 0.998,
            tone_lp_a: 0.5,
            tone_lp_z: 0.0,
        }
    }

    pub fn configure(&mut self, sample_rate: f64, model: AmpModel) {
        self.model = model;
        let sr = sample_rate.max(8000.0);
        self.pre_hp_a =
            (1.0 - (-std::f64::consts::TAU * model.pre_emphasis_hz as f64 / sr).exp()) as f32;
        self.bass_lp_a = (1.0 - (-std::f64::consts::TAU * 130.0 / sr).exp()) as f32;
        self.sag_atk = (1.0 - (-1.0 / (0.008 * sr)).exp()) as f32;
        self.sag_rel = (1.0 - (-1.0 / (0.095 * sr)).exp()) as f32;
        self.dc_r = (-std::f64::consts::TAU * 14.0 / sr).exp() as f32;
        let lpf_hz = (model.tone_lpf_hz as f64).min(0.45 * sr);
        self.tone_lp_a = (1.0 - (-std::f64::consts::TAU * lpf_hz / sr).exp()) as f32;
    }

    pub fn take_config(&mut self, other: &Self) {
        self.model = other.model;
        self.pre_hp_a = other.pre_hp_a;
        self.bass_lp_a = other.bass_lp_a;
        self.sag_atk = other.sag_atk;
        self.sag_rel = other.sag_rel;
        self.dc_r = other.dc_r;
        self.tone_lp_a = other.tone_lp_a;
    }

    pub fn reset(&mut self) {
        self.pre_hp_z = 0.0;
        self.bass_lp_z = 0.0;
        self.sag_env = 0.0;
        self.dc_x1 = 0.0;
        self.dc_y1 = 0.0;
        self.tone_lp_z = 0.0;
    }

    /// Flush subnormal filter states once per segment to avoid denormal stalls.
    pub fn flush_denormals(&mut self) {
        self.pre_hp_z = flush_denormal(self.pre_hp_z);
        self.bass_lp_z = flush_denormal(self.bass_lp_z);
        self.sag_env = flush_denormal(self.sag_env);
        self.dc_x1 = flush_denormal(self.dc_x1);
        self.dc_y1 = flush_denormal(self.dc_y1);
        self.tone_lp_z = flush_denormal(self.tone_lp_z);
    }

    /// Evaluate the 9-point data-driven tube transfer curve over `|x|` with
    /// linear interpolation in `[0, 2.0]` and smooth asymptotic saturation above 2.0.
    #[inline(always)]
    fn shape(&self, x: f32) -> f32 {
        let sign = x.signum();
        let ax = x.abs();
        let y = if ax < 2.0 {
            let scaled = ax * 4.0; // 0..8
            let idx = (scaled as usize).min(7);
            let frac = scaled - idx as f32;
            let c0 = self.model.shaper_curve[idx];
            let c1 = self.model.shaper_curve[idx + 1];
            c0 + frac * (c1 - c0)
        } else {
            // Smoothly approach 1.04 beyond the table end without hard-clipping.
            let tail = self.model.shaper_curve[8];
            let excess = ax - 2.0;
            tail + 0.04 * (excess / (1.0 + excess))
        };
        sign * y
    }

    /// Process one mono sample through the AO-28 / 6550 tube amp stage.
    /// Bypassed completely when `drive <= 1e-4`.
    #[inline(always)]
    pub fn process_sample(&mut self, input: f32, drive: f32) -> f32 {
        if drive <= 1e-4 {
            return input;
        }
        // Bass-driven power-supply sag envelope.
        self.bass_lp_z += self.bass_lp_a * (input - self.bass_lp_z);
        let bass_abs = self.bass_lp_z.abs();
        let coef = if bass_abs > self.sag_env {
            self.sag_atk
        } else {
            self.sag_rel
        };
        self.sag_env += coef * (bass_abs - self.sag_env);
        let v_plate = (1.0 - self.model.sag * 0.45 * self.sag_env.min(1.4)).clamp(0.58, 1.0);

        // Pre-emphasis keeps sub-bass tight while pushing midrange harmonics.
        self.pre_hp_z += self.pre_hp_a * (input - self.pre_hp_z);
        let hp = input - self.pre_hp_z;
        let pre = input * (1.0 - 0.30 * drive) + hp * (0.30 * drive);

        // Drive gain + asymmetric bias for warm 2nd-harmonic tube saturation.
        let gain = 1.0 + drive * 4.5;
        let bias = self.model.asymmetry * 0.24 * drive;
        let x = (pre * gain) / v_plate + bias;
        let shaped = self.shape(x) - self.shape(bias);

        // DC blocker removes any residual offset from asymmetric clipping.
        let dc_out = shaped - self.dc_x1 + self.dc_r * self.dc_y1;
        self.dc_x1 = shaped;
        self.dc_y1 = dc_out;

        // Output makeup keeps perceived loudness balanced across drive levels.
        let makeup = v_plate / (1.0 + drive * 1.15);
        let y = dc_out * makeup;

        // Post-tube transformer/speaker tone roll-off.
        self.tone_lp_z += self.tone_lp_a * (y - self.tone_lp_z);
        self.tone_lp_z
    }
}

/// Peaking EQ biquad coefficients for the Leslie plywood cabinet resonance.
fn peaking_eq(hz: f64, db: f64, q: f64, sample_rate: f64) -> Filter {
    if db.abs() < 1e-3 {
        return Filter::bypass();
    }
    let a = 10.0f64.powf(db / 40.0);
    let w0 = std::f64::consts::TAU * hz / sample_rate;
    let (s, c) = w0.sin_cos();
    let alpha = s / (2.0 * q);
    let a0 = 1.0 + alpha / a;
    Filter {
        b0: ((1.0 + alpha * a) / a0) as f32,
        b1: ((-2.0 * c) / a0) as f32,
        b2: ((1.0 - alpha * a) / a0) as f32,
        a1: ((-2.0 * c) / a0) as f32,
        a2: ((1.0 - alpha / a) / a0) as f32,
    }
}

/// Authentic Leslie 122 / 147 rotary speaker cabinet with Linkwitz-Riley
/// crossover, asymmetric Doppler + directional polar pattern, dynamic horn
/// brightness, plywood cabinet resonance, wooden early reflections, and
/// dual-mic stereo spacing.
pub struct LeslieDsp {
    model: RotaryModel,
    sample_rate: f32,
    /// Linkwitz-Riley 2nd-order crossover (LP for bass drum, HP for horn; Q=0.5).
    xover_lp: Filter,
    xover_hp: Filter,
    lp_z: [f32; 4],
    hp_z: [f32; 4],
    /// Rotor speeds (Hz) and phases (0..1).
    horn_hz: f32,
    drum_hz: f32,
    horn_phase: f32,
    drum_phase: f32,
    /// Per-sample acceleration/deceleration smoothing coefficients.
    horn_acc_a: f32,
    horn_dec_a: f32,
    drum_acc_a: f32,
    drum_dec_a: f32,
    /// Doppler fractional delay lines.
    horn_buf: [f32; DOPPLER_BUF],
    drum_buf: [f32; DOPPLER_BUF],
    doppler_pos: usize,
    /// Precomputed Doppler base & modulation depths in samples.
    horn_base_delay: f32,
    horn_mod_delay: f32,
    drum_base_delay: f32,
    drum_mod_delay: f32,
    /// Dual-mic half-angle in turns (0..0.5).
    mic_half_turn: f32,
    /// Proximity factor derived from `mic_distance`.
    proximity: f32,
    /// Horn on-axis/off-axis lowpass smoothing coefficients and L/R states.
    horn_on_a: f32,
    horn_off_a: f32,
    horn_tone_l: f32,
    horn_tone_r: f32,
    /// Plywood cabinet body resonance peaking EQ (L and R).
    cab_eq: Filter,
    cab_l_z: [f32; 4],
    cab_r_z: [f32; 4],
    /// Wooden cabinet early reflections delay lines and tap offsets.
    er_l: [f32; ER_BUF],
    er_r: [f32; ER_BUF],
    er_pos: usize,
    er_taps: [usize; 4],
    er_damp_a: f32,
    er_damp_l: f32,
    er_damp_r: f32,
    /// Consecutive quiet input frames for sleep detection.
    quiet_frames: u32,
}

impl Default for LeslieDsp {
    fn default() -> Self {
        Self::new()
    }
}

impl LeslieDsp {
    pub fn new() -> Self {
        LeslieDsp {
            model: RotaryModel::default(),
            sample_rate: 48000.0,
            xover_lp: Filter::bypass(),
            xover_hp: Filter::bypass(),
            lp_z: [0.0; 4],
            hp_z: [0.0; 4],
            horn_hz: 0.8,
            drum_hz: 0.68,
            horn_phase: 0.0,
            drum_phase: 0.25,
            horn_acc_a: 1e-4,
            horn_dec_a: 1e-4,
            drum_acc_a: 1e-4,
            drum_dec_a: 1e-4,
            horn_buf: [0.0; DOPPLER_BUF],
            drum_buf: [0.0; DOPPLER_BUF],
            doppler_pos: 0,
            horn_base_delay: 48.0,
            horn_mod_delay: 24.0,
            drum_base_delay: 36.0,
            drum_mod_delay: 12.0,
            mic_half_turn: 1.0 / 6.0,
            proximity: 1.0,
            horn_on_a: 0.5,
            horn_off_a: 0.14,
            horn_tone_l: 0.0,
            horn_tone_r: 0.0,
            cab_eq: Filter::bypass(),
            cab_l_z: [0.0; 4],
            cab_r_z: [0.0; 4],
            er_l: [0.0; ER_BUF],
            er_r: [0.0; ER_BUF],
            er_pos: 0,
            er_taps: [149, 274, 446, 662],
            er_damp_a: 0.3,
            er_damp_l: 0.0,
            er_damp_r: 0.0,
            quiet_frames: ER_BUF as u32,
        }
    }

    pub fn configure(&mut self, sample_rate: f64, model: RotaryModel) {
        self.model = model;
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr as f32;

        // Linkwitz-Riley 2nd-order crossover (Q = 0.5).
        let xhz = (model.crossover_hz as f64).min(0.4 * sr);
        self.xover_lp = Filter::lowpass(xhz, 0.5, sr);
        self.xover_hp = Filter::highpass(xhz, 0.5, sr);

        // Independent rotor spin-up / coast-down time constants.
        self.horn_acc_a = (1.0 - (-1.0 / (model.horn_accel_s as f64 * sr)).exp()) as f32;
        self.horn_dec_a = (1.0 - (-1.0 / (model.horn_decel_s as f64 * sr)).exp()) as f32;
        self.drum_acc_a = (1.0 - (-1.0 / (model.drum_accel_s as f64 * sr)).exp()) as f32;
        self.drum_dec_a = (1.0 - (-1.0 / (model.drum_decel_s as f64 * sr)).exp()) as f32;

        // Doppler delay radii in samples (clamped safely inside DOPPLER_BUF).
        let max_mod = (DOPPLER_BUF as f32) * 0.32;
        self.horn_mod_delay = (0.00052 * sr as f32 * model.horn_doppler).min(max_mod);
        self.horn_base_delay = self.horn_mod_delay * 1.25 + 4.0;
        self.drum_mod_delay = (0.00032 * sr as f32 * model.drum_doppler).min(max_mod);
        self.drum_base_delay = self.drum_mod_delay * 1.25 + 4.0;

        // Dual-mic angle & proximity.
        self.mic_half_turn = (model.mic_angle_deg / 360.0) * 0.5;
        self.proximity = (1.0 / (0.45 + 0.85 * model.mic_distance)).clamp(0.45, 1.45);

        // Dynamic horn on-axis vs off-axis brightness.
        let on_hz = (model.horn_bright_hz as f64).min(0.45 * sr);
        let off_hz = (on_hz * 0.30).clamp(650.0, 2200.0);
        self.horn_on_a = (1.0 - (-std::f64::consts::TAU * on_hz / sr).exp()) as f32;
        self.horn_off_a = (1.0 - (-std::f64::consts::TAU * off_hz / sr).exp()) as f32;

        // Plywood cabinet resonance EQ.
        self.cab_eq = peaking_eq(
            (model.cabinet_resonance_hz as f64).min(0.4 * sr),
            model.cabinet_resonance_db as f64,
            1.8,
            sr,
        );

        // Early reflection taps (3.1, 5.7, 9.3, 13.8 ms) scaled to host sample rate.
        let ms_taps = [0.0031, 0.0057, 0.0093, 0.0138];
        for (slot, &sec) in self.er_taps.iter_mut().zip(&ms_taps) {
            *slot = ((sec * sr).round() as usize).clamp(4, ER_BUF - 2);
        }
        self.er_damp_a = (1.0 - (-std::f64::consts::TAU * 2600.0 / sr).exp()) as f32;
    }

    pub fn take_config(&mut self, other: &Self) {
        self.model = other.model;
        self.sample_rate = other.sample_rate;
        self.xover_lp = other.xover_lp;
        self.xover_hp = other.xover_hp;
        self.horn_acc_a = other.horn_acc_a;
        self.horn_dec_a = other.horn_dec_a;
        self.drum_acc_a = other.drum_acc_a;
        self.drum_dec_a = other.drum_dec_a;
        self.horn_base_delay = other.horn_base_delay;
        self.horn_mod_delay = other.horn_mod_delay;
        self.drum_base_delay = other.drum_base_delay;
        self.drum_mod_delay = other.drum_mod_delay;
        self.mic_half_turn = other.mic_half_turn;
        self.proximity = other.proximity;
        self.horn_on_a = other.horn_on_a;
        self.horn_off_a = other.horn_off_a;
        self.cab_eq = other.cab_eq;
        self.er_taps = other.er_taps;
        self.er_damp_a = other.er_damp_a;
    }

    pub fn reset(&mut self) {
        self.horn_hz = self.model.horn_slow_hz;
        self.drum_hz = self.model.drum_slow_hz;
        self.horn_phase = 0.0;
        self.drum_phase = 0.25;
        self.clear_audio();
    }

    /// Clear audio delay lines and filter states while keeping rotor speeds
    /// and phases continuous (used when bypassing the rotary speaker).
    pub fn clear_audio(&mut self) {
        self.lp_z = [0.0; 4];
        self.hp_z = [0.0; 4];
        self.horn_buf.fill(0.0);
        self.drum_buf.fill(0.0);
        self.doppler_pos = 0;
        self.horn_tone_l = 0.0;
        self.horn_tone_r = 0.0;
        self.cab_l_z = [0.0; 4];
        self.cab_r_z = [0.0; 4];
        self.er_l.fill(0.0);
        self.er_r.fill(0.0);
        self.er_pos = 0;
        self.er_damp_l = 0.0;
        self.er_damp_r = 0.0;
        self.quiet_frames = ER_BUF as u32;
    }

    /// Flush subnormal filter states once per segment to avoid denormal stalls.
    pub fn flush_denormals(&mut self) {
        for z in self
            .lp_z
            .iter_mut()
            .chain(&mut self.hp_z)
            .chain(&mut self.cab_l_z)
            .chain(&mut self.cab_r_z)
        {
            *z = flush_denormal(*z);
        }
        self.horn_tone_l = flush_denormal(self.horn_tone_l);
        self.horn_tone_r = flush_denormal(self.horn_tone_r);
        self.er_damp_l = flush_denormal(self.er_damp_l);
        self.er_damp_r = flush_denormal(self.er_damp_r);
    }

    #[inline]
    pub fn is_quiet(&self) -> bool {
        self.quiet_frames >= ER_BUF as u32
    }

    /// Advance rotor phases while silent so rotary motion stays continuous.
    pub fn advance_silent(&mut self, frames: usize, speed_mode: u32) {
        let (h_tgt, d_tgt) = self.target_speeds(speed_mode);
        let n = frames as f32;
        let inv_sr = 1.0 / self.sample_rate;
        let ha = if h_tgt > self.horn_hz {
            self.horn_acc_a
        } else {
            self.horn_dec_a
        };
        let da = if d_tgt > self.drum_hz {
            self.drum_acc_a
        } else {
            self.drum_dec_a
        };
        let steps = frames.min(i32::MAX as usize) as i32;
        self.horn_hz += (h_tgt - self.horn_hz) * (1.0 - (1.0 - ha).powi(steps));
        self.drum_hz += (d_tgt - self.drum_hz) * (1.0 - (1.0 - da).powi(steps));
        self.horn_phase = (self.horn_phase + self.horn_hz * inv_sr * n).fract();
        self.drum_phase = (self.drum_phase + self.drum_hz * inv_sr * n).fract();
    }

    #[inline(always)]
    fn target_speeds(&self, speed_mode: u32) -> (f32, f32) {
        match speed_mode {
            1 => (self.model.horn_fast_hz, self.model.drum_fast_hz),
            2 => (0.0, 0.0),
            _ => (self.model.horn_slow_hz, self.model.drum_slow_hz),
        }
    }

    /// Circular 8-point linear interpolation of `horn_polar_curve` for `phase` in `[0, 1)`.
    #[inline(always)]
    fn polar_gain(&self, phase: f32) -> f32 {
        let p = phase - phase.floor();
        let scaled = p * 8.0;
        let i0 = (scaled as usize) & 7;
        let i1 = (i0 + 1) & 7;
        let frac = scaled - scaled.floor();
        let g0 = self.model.horn_polar_curve[i0];
        let g1 = self.model.horn_polar_curve[i1];
        g0 + frac * (g1 - g0)
    }

    #[inline(always)]
    fn read_delay(buf: &[f32; DOPPLER_BUF], write_pos: usize, delay: f32) -> f32 {
        let read = write_pos as f32 - delay;
        let i0 = read.floor();
        let frac = read - i0;
        let idx0 = (i0 as isize as usize) & DOPPLER_MASK;
        let idx1 = idx0.wrapping_add(1) & DOPPLER_MASK;
        let a = buf[idx0];
        let b = buf[idx1];
        a + frac * (b - a)
    }

    #[inline(always)]
    fn biquad(f: Filter, z: &mut [f32; 4], x: f32) -> f32 {
        let y = f.b0 * x + f.b1 * z[0] + f.b2 * z[1] - f.a1 * z[2] - f.a2 * z[3];
        z[1] = z[0];
        z[0] = x;
        z[3] = z[2];
        z[2] = y;
        y
    }

    /// Process one mono input sample into stereo `(left, right)` through the Leslie cabinet.
    #[inline(always)]
    pub fn process_sample(&mut self, input: f32, speed_mode: u32) -> (f32, f32) {
        if input.abs() < SILENCE {
            self.quiet_frames = self.quiet_frames.saturating_add(1);
        } else {
            self.quiet_frames = 0;
        }

        // 1. Acoustic 800 Hz Linkwitz-Riley crossover (invert HP for flat sum).
        let drum_in = Self::biquad(self.xover_lp, &mut self.lp_z, input);
        let horn_in = -Self::biquad(self.xover_hp, &mut self.hp_z, input);

        // 2. Write to horn and drum Doppler ring buffers.
        let wp = self.doppler_pos;
        self.horn_buf[wp] = horn_in;
        self.drum_buf[wp] = drum_in;

        // 3. Smooth rotor acceleration / deceleration & advance phase.
        let (h_tgt, d_tgt) = self.target_speeds(speed_mode);
        let ha = if h_tgt > self.horn_hz {
            self.horn_acc_a
        } else {
            self.horn_dec_a
        };
        let da = if d_tgt > self.drum_hz {
            self.drum_acc_a
        } else {
            self.drum_dec_a
        };
        self.horn_hz += ha * (h_tgt - self.horn_hz);
        self.drum_hz += da * (d_tgt - self.drum_hz);

        let inv_sr = 1.0 / self.sample_rate;
        self.horn_phase += self.horn_hz * inv_sr;
        if self.horn_phase >= 1.0 {
            self.horn_phase -= 1.0;
        }
        self.drum_phase += self.drum_hz * inv_sr;
        if self.drum_phase >= 1.0 {
            self.drum_phase -= 1.0;
        }

        // 4. Dual-mic stereo angles: L at -mic_half_turn, R at +mic_half_turn.
        let h_ph_l = self.horn_phase - self.mic_half_turn;
        let h_ph_r = self.horn_phase + self.mic_half_turn;
        let d_ph_l = self.drum_phase - self.mic_half_turn * 0.75;
        let d_ph_r = self.drum_phase + self.mic_half_turn * 0.75;

        let th_l = h_ph_l * TAU;
        let th_r = h_ph_r * TAU;
        let td_l = d_ph_l * TAU;
        let td_r = d_ph_r * TAU;

        // Asymmetric Doppler modulation (cos + 0.15*cos(2*theta) for front/back throw).
        let cos_hl = th_l.cos();
        let cos_hr = th_r.cos();
        let dop_hl = self.horn_base_delay
            + self.horn_mod_delay * (cos_hl + 0.15 * (2.0 * cos_hl * cos_hl - 1.0));
        let dop_hr = self.horn_base_delay
            + self.horn_mod_delay * (cos_hr + 0.15 * (2.0 * cos_hr * cos_hr - 1.0));
        let dop_dl = self.drum_base_delay + self.drum_mod_delay * td_l.cos();
        let dop_dr = self.drum_base_delay + self.drum_mod_delay * td_r.cos();

        let h_raw_l = Self::read_delay(&self.horn_buf, wp, dop_hl);
        let h_raw_r = Self::read_delay(&self.horn_buf, wp, dop_hr);
        let d_raw_l = Self::read_delay(&self.drum_buf, wp, dop_dl);
        let d_raw_r = Self::read_delay(&self.drum_buf, wp, dop_dr);

        // 5. Directional polar pattern + dynamic horn-axis brightness per mic.
        let prox = self.proximity;
        let pol_l = 1.0 + (self.polar_gain(h_ph_l) - 1.0) * prox;
        let pol_r = 1.0 + (self.polar_gain(h_ph_r) - 1.0) * prox;

        let bright_l = 0.5 + 0.5 * cos_hl;
        let bright_r = 0.5 + 0.5 * cos_hr;
        let a_l = self.horn_off_a + bright_l * (self.horn_on_a - self.horn_off_a);
        let a_r = self.horn_off_a + bright_r * (self.horn_on_a - self.horn_off_a);
        self.horn_tone_l += a_l * (h_raw_l * pol_l - self.horn_tone_l);
        self.horn_tone_r += a_r * (h_raw_r * pol_r - self.horn_tone_r);

        // Bass drum gentler AM & omnidirectional warmth.
        let d_am_l = 0.80 + 0.22 * prox * td_l.cos();
        let d_am_r = 0.80 + 0.22 * prox * td_r.cos();

        let mut out_l =
            self.horn_tone_l * self.model.horn_level + d_raw_l * d_am_l * self.model.drum_level;
        let mut out_r =
            self.horn_tone_r * self.model.horn_level + d_raw_r * d_am_r * self.model.drum_level;

        // 6. Plywood cabinet body resonance.
        out_l = Self::biquad(self.cab_eq, &mut self.cab_l_z, out_l);
        out_r = Self::biquad(self.cab_eq, &mut self.cab_r_z, out_r);

        // 7. Wooden cabinet early reflections (4 cross-coupled damped taps).
        let ep = self.er_pos;
        if self.model.cabinet_air > 1e-4 {
            self.er_damp_l += self.er_damp_a * (out_l - self.er_damp_l);
            self.er_damp_r += self.er_damp_a * (out_r - self.er_damp_r);
            self.er_l[ep] = self.er_damp_l;
            self.er_r[ep] = self.er_damp_r;

            let t0 = self.er_taps[0];
            let t1 = self.er_taps[1];
            let t2 = self.er_taps[2];
            let t3 = self.er_taps[3];
            let ref_l = 0.42 * self.er_r[ep.wrapping_sub(t0) & ER_MASK]
                - 0.31 * self.er_l[ep.wrapping_sub(t1) & ER_MASK]
                + 0.24 * self.er_r[ep.wrapping_sub(t2) & ER_MASK]
                - 0.18 * self.er_l[ep.wrapping_sub(t3) & ER_MASK];
            let ref_r = 0.42 * self.er_l[ep.wrapping_sub(t0) & ER_MASK]
                - 0.31 * self.er_r[ep.wrapping_sub(t1) & ER_MASK]
                + 0.24 * self.er_l[ep.wrapping_sub(t2) & ER_MASK]
                - 0.18 * self.er_r[ep.wrapping_sub(t3) & ER_MASK];
            let air = self.model.cabinet_air * 0.28;
            out_l += ref_l * air;
            out_r += ref_r * air;
        }

        self.doppler_pos = (wp + 1) & DOPPLER_MASK;
        self.er_pos = (ep + 1) & ER_MASK;

        (out_l, out_r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busbar_click_produces_contact_burst_and_decays_to_quiet() {
        let mut dsp = BusbarClickDsp::new();
        dsp.configure(48000.0, KeyClickModel::vintage_b3());
        assert!(dsp.is_enabled());
        let mut rng = 0x1234_5678u32;
        let drawbars = [1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        dsp.trigger(60, &drawbars, 0.5, false, &mut rng);
        assert!(!dsp.is_quiet());
        let mut buf = [0.0f32; 256];
        dsp.process(&mut buf);
        let peak = buf.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(peak > 0.01, "expected audible contact click, peak={peak}");
        for _ in 0..40 {
            buf.fill(0.0);
            dsp.process(&mut buf);
        }
        assert!(dsp.is_quiet(), "busbar click should decay to quiet");
    }

    #[test]
    fn tube_amp_adds_second_harmonic_and_blocks_dc() {
        let mut amp = TubeAmpDsp::new();
        amp.configure(48000.0, AmpModel::leslie_122_tube());
        let n = 4800;
        let freq = 200.0f32;
        let mut out = vec![0.0f32; n];
        for (i, slot) in out.iter_mut().enumerate() {
            let x = 0.5 * (TAU * freq * i as f32 / 48000.0).sin();
            *slot = amp.process_sample(x, 0.65);
        }
        let steady = &out[2400..];
        let dc: f32 = steady.iter().sum::<f32>() / steady.len() as f32;
        assert!(dc.abs() < 0.01, "DC offset too high: {dc}");
        let mut h2_re = 0.0f32;
        let mut h2_im = 0.0f32;
        for (i, &y) in steady.iter().enumerate() {
            let ph = TAU * 2.0 * freq * i as f32 / 48000.0;
            h2_re += y * ph.cos();
            h2_im += y * ph.sin();
        }
        let h2 = 2.0 * h2_re.hypot(h2_im) / steady.len() as f32;
        assert!(h2 > 0.003, "expected 2nd-harmonic tube warmth, h2={h2}");
    }

    #[test]
    fn leslie_produces_stereo_width_and_speed_ramp() {
        let mut leslie = LeslieDsp::new();
        leslie.configure(48000.0, RotaryModel::leslie_122());
        let mut diff_energy = 0.0f32;
        for i in 0..4800 {
            let x = 0.4 * (TAU * 440.0 * i as f32 / 48000.0).sin()
                + 0.3 * (TAU * 1320.0 * i as f32 / 48000.0).sin();
            let (l, r) = leslie.process_sample(x, 1);
            assert!(l.is_finite() && r.is_finite());
            diff_energy += (l - r) * (l - r);
        }
        assert!(
            diff_energy > 1.0,
            "expected rich stereo separation, diff_energy={diff_energy}"
        );
        // Horn should have accelerated significantly toward fast speed in 0.1 s.
        assert!(
            leslie.horn_hz > 1.4,
            "horn did not accelerate: {}",
            leslie.horn_hz
        );
        // Drum is heavier and accelerates slower than the horn.
        assert!(
            leslie.drum_hz < leslie.horn_hz,
            "drum should lag horn: drum={} horn={}",
            leslie.drum_hz,
            leslie.horn_hz
        );
    }
}
