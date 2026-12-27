//! The voicing model: the data the engine reads.
//!
//! The generator's per-wheel level, the per-wheel leakage, the per-key taper
//! and the waveform of each wheel are the voicing model: the part of the sound
//! that a different instrument (or a measured set of wheels) would replace
//! without touching the engine. They are kept as data in this module so that
//! the engine reads them as data.
//!
//! TODO(historical): all three tables are uniform placeholders. The real
//! generator's wheels do not all have the same level, each wheel leaks a
//! different amount into its neighbours, and the manual's taper is not flat.
//! Replace the values with measurements (or the service manual's voicing
//! table) when they are available.

use crate::wheels::{OutOfRange, KEY_COUNT, WHEEL_COUNT};

/// The footage tabs of the transistor (combo) generator: 16', 8', 4' and 2'.
///
/// The generator's top oscillator is the 2' footage; every lower footage is
/// that oscillator divided by two, so the footages are phase-locked octaves.
/// A 1' tab is not offered: it would put the top oscillator at eight times the
/// key's pitch (16.7 kHz at the top key), where a PolyBLEP square is no longer
/// a good band-limited square.
pub const FOOTAGES: usize = 4;

/// The built-in drawbar law: a drawbar at position `n` gives `n/8` of its
/// full tap gain (`Derived::new`, src/dsp.rs).
pub const DRAWBAR_LAW_LINEAR: [f32; 9] = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0];

/// A voicing filter: a two-pole (biquad) section in Direct Form I,
/// `y = b0 x + b1 x1 + b2 x2 - a1 y1 - a2 y2`.
///
/// The coefficients are voicing data: the engine reads them at `activate` and
/// applies the section once to the transistor generator's summed output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filter {
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a1: f32,
    pub a2: f32,
}

impl From<Filter> for [f32; 5] {
    fn from(f: Filter) -> [f32; 5] {
        [f.b0, f.b1, f.b2, f.a1, f.a2]
    }
}

impl Filter {
    /// The identity section: `y = x`.
    pub const fn bypass() -> Filter {
        Filter {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }

    /// A two-pole lowpass with cutoff `hz` and quality `q` at `sample_rate`.
    ///
    /// The standard analog prototype (a 2nd-order Butterworth section for
    /// `q = 1/sqrt(2)`) is mapped to the digital domain with
    /// `w0 = 2 pi hz / sample_rate` and `alpha = sin w0 / (2 q)`:
    /// `b = [(1 - cos w0)/2, 1 - cos w0, (1 - cos w0)/2]`,
    /// `a = [1 + alpha, -2 cos w0, 1 - alpha]`, all divided by `a0`.
    pub fn lowpass(hz: f64, q: f64, sample_rate: f64) -> Filter {
        let w0 = 2.0 * std::f64::consts::PI * hz / sample_rate;
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b0 = (1.0 - c) / 2.0 / a0;
        let b1 = (1.0 - c) / a0;
        let a1 = -2.0 * c / a0;
        let a2 = (1.0 - alpha) / a0;
        Filter {
            b0: b0 as f32,
            b1: b1 as f32,
            b2: b0 as f32,
            a1: a1 as f32,
            a2: a2 as f32,
        }
    }

    /// A two-pole highpass with cutoff `hz` and quality `q` at `sample_rate`.
    ///
    /// The same prototype with `b = [(1 + cos w0)/2, -(1 + cos w0), (1 + cos w0)/2]`.
    pub fn highpass(hz: f64, q: f64, sample_rate: f64) -> Filter {
        let w0 = 2.0 * std::f64::consts::PI * hz / sample_rate;
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b0 = (1.0 + c) / 2.0 / a0;
        let b1 = -(1.0 + c) / a0;
        let a1 = -2.0 * c / a0;
        let a2 = (1.0 - alpha) / a0;
        Filter {
            b0: b0 as f32,
            b1: b1 as f32,
            b2: b0 as f32,
            a1: a1 as f32,
            a2: a2 as f32,
        }
    }

    /// A two-pole bandpass with centre `hz` and quality `q` at `sample_rate`
    /// (0 dB at the centre).
    ///
    /// The same prototype with `b = [alpha, 0, -alpha]`.
    pub fn bandpass(hz: f64, q: f64, sample_rate: f64) -> Filter {
        let w0 = 2.0 * std::f64::consts::PI * hz / sample_rate;
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * c / a0;
        let a2 = (1.0 - alpha) / a0;
        Filter {
            b0: (alpha / a0) as f32,
            b1: 0.0,
            b2: (-alpha / a0) as f32,
            a1: a1 as f32,
            a2: a2 as f32,
        }
    }
}

/// A voicing filter's shape: its kind, frequency and quality. The voicing
/// holds the shape; the engine turns it into coefficients for its sample rate
/// at `activate`, so the cutoff is the same at every rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilterShape {
    Bypass,
    Lowpass { hz: f64, q: f64 },
    Highpass { hz: f64, q: f64 },
    Bandpass { hz: f64, q: f64 },
}

impl FilterShape {
    /// A flute-like shape: a gentle lowpass, no resonance.
    pub const FLUTE: FilterShape = FilterShape::Lowpass { hz: 2200.0, q: 0.7 };
    /// A reed-like shape: a mid band, the formant of a reed pipe.
    pub const REED: FilterShape = FilterShape::Bandpass { hz: 1400.0, q: 1.2 };
    /// A strings-like shape: thin and bright, the low end cut away.
    pub const STRINGS: FilterShape = FilterShape::Highpass { hz: 180.0, q: 0.7 };

    /// The section's coefficients at `sample_rate`. A frequency above 0.45
    /// times the rate is taken as 0.45 times it: past Nyquist the section is
    /// unstable, and a model file may name 20 kHz.
    pub fn at(self, sample_rate: f64) -> Filter {
        let top = 0.45 * sample_rate;
        match self {
            FilterShape::Bypass => Filter::bypass(),
            FilterShape::Lowpass { hz, q } => Filter::lowpass(hz.min(top), q, sample_rate),
            FilterShape::Highpass { hz, q } => Filter::highpass(hz.min(top), q, sample_rate),
            FilterShape::Bandpass { hz, q } => Filter::bandpass(hz.min(top), q, sample_rate),
        }
    }
}

/// The transistor (combo) generator's voicing: which footage tabs are out and
/// how loud, the pulse width of each footage's square, and the filter the
/// generator is routed through.
///
/// The two starting voicings are in the style of a Vox Continental (drawbars
/// over sine-ish and square tones) and a Farfisa Compact (tabs, bright
/// filtered squares), from public descriptions of those instruments.
#[derive(Clone, Debug)]
pub struct ComboVoicing {
    /// Per-footage tab level: 0.0 is the tab in (silent), 1.0 full.
    pub level: [f32; FOOTAGES],
    /// Per-footage pulse width: 0.5 is a square, 0.25 a pulse.
    pub pulse: [f32; FOOTAGES],
    /// The filter the generator is routed through.
    pub filter: FilterShape,
    /// The voicing's output gain, so that a ten-note chord with every footage
    /// drawbar out peaks where the tonewheel's full chord does (about -1.7
    /// dBFS), measured by `tests/levels.rs`.
    pub output: f32,
}

impl ComboVoicing {
    /// A Vox Continental-style starting voicing: 16', 8', 4' and 2' drawbars
    /// over a square and a narrow (sine-ish) pulse, rolled off by a flute-like
    /// lowpass.
    pub fn vox_continental() -> ComboVoicing {
        ComboVoicing {
            level: [0.35, 1.0, 0.5, 0.25],
            pulse: [0.5, 0.25, 0.5, 0.25],
            filter: FilterShape::FLUTE,
            output: 0.275,
        }
    }

    /// A Farfisa Compact-style starting voicing: all four tabs out, every
    /// footage a square, bright and thin through a strings-like highpass.
    pub fn farfisa_compact() -> ComboVoicing {
        ComboVoicing {
            level: [0.8, 1.0, 0.9, 0.7],
            pulse: [0.5, 0.5, 0.5, 0.5],
            filter: FilterShape::STRINGS,
            output: 0.132,
        }
    }
}

impl Default for ComboVoicing {
    fn default() -> Self {
        ComboVoicing::vox_continental()
    }
}

/// One wheel's waveform.
#[derive(Clone, Debug)]
pub enum Wave {
    /// The magic-circle sine: today's oscillator, unchanged.
    Sine,
    /// A single cycle given as samples. At `activate` the engine band-limits
    /// it for the wheel's frequency (harmonics at or above 0.45 times the
    /// sample rate are dropped) into a 256-point table.
    Cycle(Vec<f32>),
}

/// A bank of recorded key clicks.
///
/// The clip for a key-on or key-off click of a key, or none. The trait is
/// where the OSP samplepack reader plugs in later; the samplepack crate is not
/// in the offline cargo cache and is not a dependency.
pub trait ClickBank {
    /// The sample rate the clips were recorded at.
    fn sample_rate(&self) -> f64;
    /// The key-on click clip for `key`, or `None`.
    fn key_on(&self, key: u8) -> Option<&[f32]>;
    /// The key-off click clip for `key`, or `None`.
    fn key_off(&self, key: u8) -> Option<&[f32]>;
}

/// A plain in-memory click bank: one clip per key and kind, empty for none.
pub struct MemoryClickBank {
    /// The sample rate the clips were recorded at.
    pub sample_rate: f64,
    /// Key-on clips, indexed by MIDI key.
    pub on: Vec<Vec<f32>>,
    /// Key-off clips, indexed by MIDI key.
    pub off: Vec<Vec<f32>>,
}

impl ClickBank for MemoryClickBank {
    fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    fn key_on(&self, key: u8) -> Option<&[f32]> {
        self.on.get(key as usize).and_then(|c| {
            if c.is_empty() {
                None
            } else {
                Some(c.as_slice())
            }
        })
    }

    fn key_off(&self, key: u8) -> Option<&[f32]> {
        self.off.get(key as usize).and_then(|c| {
            if c.is_empty() {
                None
            } else {
                Some(c.as_slice())
            }
        })
    }
}

/// Per-busbar silver-palladium key-click contact bounce and matching-transformer
/// transient sag model (oscairn/organ#2).
///
/// Real Hammond manuals have 9 independent silver-palladium contacts per key
/// that bounce over ~0.3-1.2 ms at slightly staggered times, exciting the
/// AO-28 matching transformer with a woody harmonic burst and a brief inductive
/// sag. All parameters are data-driven in the voicing model; `contact_bounce == 0.0`
/// (the built-in default) disables this stage for bit-exact backwards compatibility.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyClickModel {
    /// Level of the per-busbar contact bounce burst (0.0 = off, 1.0 = authentic B-3).
    pub contact_bounce: f32,
    /// Staggered contact closure spread across the 9 busbars, in milliseconds (0.1..=3.0).
    pub bounce_spread_ms: f32,
    /// Matching transformer bandpass resonance centre frequency, in Hz (400..=6000).
    pub transformer_hz: f32,
    /// Matching transformer bandpass quality factor Q (0.3..=6.0).
    pub transformer_q: f32,
    /// Inductive transformer transient sag depth when multiple contacts close (0.0..=0.5).
    pub transformer_sag: f32,
}

impl Default for KeyClickModel {
    fn default() -> Self {
        KeyClickModel {
            contact_bounce: 0.0,
            bounce_spread_ms: 0.9,
            transformer_hz: 2400.0,
            transformer_q: 1.2,
            transformer_sag: 0.0,
        }
    }
}

impl KeyClickModel {
    /// Classic 1959 Hammond B-3 silver-palladium 9-busbar contact bounce and AO-28 sag.
    pub const fn vintage_b3() -> Self {
        KeyClickModel {
            contact_bounce: 1.05,
            bounce_spread_ms: 0.95,
            transformer_hz: 2350.0,
            transformer_q: 1.25,
            transformer_sag: 0.12,
        }
    }

    /// Tighter, cleaner contact bounce for a studio A-100 or newer console.
    pub const fn clean_a100() -> Self {
        KeyClickModel {
            contact_bounce: 0.72,
            bounce_spread_ms: 0.55,
            transformer_hz: 2850.0,
            transformer_q: 1.05,
            transformer_sag: 0.05,
        }
    }
}

/// Default 9-point smooth 6550/AO-28 tube saturation curve over input `[0.0, 2.0]`
/// in steps of 0.25. Strictly non-decreasing; gently compresses above 0.5 and
/// saturates smoothly toward 1.0.
pub const DEFAULT_SHAPER_CURVE: [f32; 9] =
    [0.0, 0.246, 0.478, 0.676, 0.825, 0.918, 0.968, 0.991, 1.0];

/// Tube amplifier (AO-28 preamp + 6550 power stage) asymmetric overdrive and
/// bass-driven power-supply sag model (oscairn/organ#2).
///
/// All curves and corner frequencies are numeric data in the voicing model.
/// `drive == 0.0` (the built-in default) bypasses the stage completely.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmpModel {
    /// Default overdrive amount (0.0 = clean bypass, 1.0 = full rock grit).
    /// Sets the default of the `Overdrive` parameter.
    pub drive: f32,
    /// Asymmetric tube bias (0.0 = symmetric odd harmonics, 1.0 = rich 2nd-harmonic warmth).
    pub asymmetry: f32,
    /// Bass-driven power-supply voltage sag depth (0.0 = stiff, 1.0 = deep bloom on big chords).
    pub sag: f32,
    /// Pre-grid highpass/emphasis frequency in Hz (100..=2000) to keep low bass tight.
    pub pre_emphasis_hz: f32,
    /// Post-tube transformer/speaker lowpass roll-off in Hz (1500..=12000).
    pub tone_lpf_hz: f32,
    /// 9-point positive-half transfer curve over `[0.0, 2.0]` in steps of 0.25.
    pub shaper_curve: [f32; 9],
}

impl Default for AmpModel {
    fn default() -> Self {
        AmpModel {
            drive: 0.0,
            asymmetry: 0.35,
            sag: 0.35,
            pre_emphasis_hz: 320.0,
            tone_lpf_hz: 5200.0,
            shaper_curve: DEFAULT_SHAPER_CURVE,
        }
    }
}

impl AmpModel {
    /// Warm 6550 push-pull tube warmth of a Leslie 122 driven by an AO-28 preamp.
    pub const fn leslie_122_tube() -> Self {
        AmpModel {
            drive: 0.28,
            asymmetry: 0.48,
            sag: 0.42,
            pre_emphasis_hz: 280.0,
            tone_lpf_hz: 4600.0,
            shaper_curve: [0.0, 0.248, 0.482, 0.684, 0.835, 0.925, 0.972, 0.992, 1.0],
        }
    }

    /// Punchier, brighter rock overdrive of a hard-driven Leslie 147.
    pub const fn leslie_147_rock() -> Self {
        AmpModel {
            drive: 0.62,
            asymmetry: 0.38,
            sag: 0.55,
            pre_emphasis_hz: 380.0,
            tone_lpf_hz: 6400.0,
            shaper_curve: [0.0, 0.255, 0.505, 0.725, 0.880, 0.955, 0.988, 0.997, 1.0],
        }
    }

    /// Clean, high-headroom studio console preamp.
    pub const fn clean_studio() -> Self {
        AmpModel {
            drive: 0.12,
            asymmetry: 0.22,
            sag: 0.18,
            pre_emphasis_hz: 240.0,
            tone_lpf_hz: 7200.0,
            shaper_curve: DEFAULT_SHAPER_CURVE,
        }
    }
}

/// Default 8-point directional polar gain curve of a Leslie phenolic horn mouth
/// around 0..315 degrees in 45-degree steps: strong forward beam at 0 deg,
/// softer side spill, diffuse rear counterweight bleed at 180 deg.
pub const DEFAULT_HORN_POLAR_CURVE: [f32; 8] = [1.35, 1.12, 0.76, 0.54, 0.46, 0.56, 0.80, 1.16];

/// Acoustic Leslie rotary speaker cabinet & dual-mic model (oscairn/organ#2).
///
/// Models the 800 Hz horn/drum crossover, independent horn & heavy bass-drum
/// spin-up/coast-down inertia, asymmetric Doppler + horn-mouth directional
/// polar pattern, plywood cabinet resonance, wooden early reflections, and
/// adjustable dual-mic stereo spacing. All curves are numeric data in the
/// voicing model; `enabled == false` (the built-in default) bypasses the stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RotaryModel {
    /// Whether the rotary speaker is enabled by default. Sets `Rotary Speaker` parameter default.
    pub enabled: bool,
    /// Horn/drum Linkwitz-Riley acoustic crossover frequency in Hz (200..=2000).
    pub crossover_hz: f32,
    /// Horn Chorale (slow) rotation speed in Hz (0.2..=2.0).
    pub horn_slow_hz: f32,
    /// Horn Tremolo (fast) rotation speed in Hz (3.0..=10.0).
    pub horn_fast_hz: f32,
    /// Bass drum Chorale (slow) rotation speed in Hz (0.2..=2.0).
    pub drum_slow_hz: f32,
    /// Bass drum Tremolo (fast) rotation speed in Hz (3.0..=10.0).
    pub drum_fast_hz: f32,
    /// Horn acceleration time constant in seconds (0.1..=5.0).
    pub horn_accel_s: f32,
    /// Horn deceleration time constant in seconds (0.1..=5.0).
    pub horn_decel_s: f32,
    /// Bass drum acceleration time constant in seconds (0.2..=8.0).
    pub drum_accel_s: f32,
    /// Bass drum deceleration time constant in seconds (0.2..=8.0).
    pub drum_decel_s: f32,
    /// Horn Doppler modulation depth scalar (0.0..=2.0).
    pub horn_doppler: f32,
    /// Bass drum Doppler modulation depth scalar (0.0..=2.0).
    pub drum_doppler: f32,
    /// 8-point horn directional polar gain curve around 0..315 deg in 45-deg steps (0.0..=2.0).
    pub horn_polar_curve: [f32; 8],
    /// Horn on-axis brightness lowpass corner frequency in Hz (1000..=8000).
    pub horn_bright_hz: f32,
    /// Horn band output level relative to unity (0.0..=2.0).
    pub horn_level: f32,
    /// Bass drum band output level relative to unity (0.0..=2.0).
    pub drum_level: f32,
    /// Dual-mic distance from the cabinet louvers (0.1 = close, 2.0 = room).
    pub mic_distance: f32,
    /// Stereo microphone angular separation around the cabinet in degrees (0..=180).
    pub mic_angle_deg: f32,
    /// Plywood cabinet body resonance centre frequency in Hz (80..=400).
    pub cabinet_resonance_hz: f32,
    /// Plywood cabinet body resonance boost in dB (0.0..=9.0).
    pub cabinet_resonance_db: f32,
    /// Wooden cabinet early reflections wet amount (0.0..=1.0).
    pub cabinet_air: f32,
}

impl Default for RotaryModel {
    fn default() -> Self {
        RotaryModel::direct()
    }
}

impl RotaryModel {
    /// Direct / DI output with the rotary speaker bypassed.
    pub const fn direct() -> Self {
        RotaryModel {
            enabled: false,
            crossover_hz: 800.0,
            horn_slow_hz: 0.80,
            horn_fast_hz: 6.70,
            drum_slow_hz: 0.68,
            drum_fast_hz: 5.80,
            horn_accel_s: 0.75,
            horn_decel_s: 1.05,
            drum_accel_s: 2.10,
            drum_decel_s: 2.80,
            horn_doppler: 1.0,
            drum_doppler: 0.55,
            horn_polar_curve: DEFAULT_HORN_POLAR_CURVE,
            horn_bright_hz: 3200.0,
            horn_level: 1.0,
            drum_level: 1.0,
            mic_distance: 0.65,
            mic_angle_deg: 120.0,
            cabinet_resonance_hz: 145.0,
            cabinet_resonance_db: 2.5,
            cabinet_air: 0.30,
        }
    }

    /// Classic warm wood-cabinet Leslie 122 (jazz / gospel standard).
    pub const fn leslie_122() -> Self {
        RotaryModel {
            enabled: true,
            crossover_hz: 800.0,
            horn_slow_hz: 0.78,
            horn_fast_hz: 6.65,
            drum_slow_hz: 0.66,
            drum_fast_hz: 5.75,
            horn_accel_s: 0.78,
            horn_decel_s: 1.15,
            drum_accel_s: 2.25,
            drum_decel_s: 3.00,
            horn_doppler: 1.0,
            drum_doppler: 0.55,
            horn_polar_curve: [1.34, 1.12, 0.78, 0.56, 0.48, 0.58, 0.82, 1.16],
            horn_bright_hz: 3100.0,
            horn_level: 0.98,
            drum_level: 1.06,
            mic_distance: 0.72,
            mic_angle_deg: 120.0,
            cabinet_resonance_hz: 138.0,
            cabinet_resonance_db: 2.8,
            cabinet_air: 0.34,
        }
    }

    /// Brighter, closer-miked rock Leslie 147 (punchier horn presence & faster spin-up).
    pub const fn leslie_147() -> Self {
        RotaryModel {
            enabled: true,
            crossover_hz: 820.0,
            horn_slow_hz: 0.84,
            horn_fast_hz: 6.95,
            drum_slow_hz: 0.72,
            drum_fast_hz: 6.00,
            horn_accel_s: 0.62,
            horn_decel_s: 0.92,
            drum_accel_s: 1.85,
            drum_decel_s: 2.45,
            horn_doppler: 1.15,
            drum_doppler: 0.62,
            horn_polar_curve: [1.42, 1.18, 0.74, 0.50, 0.42, 0.52, 0.78, 1.22],
            horn_bright_hz: 4400.0,
            horn_level: 1.14,
            drum_level: 1.00,
            mic_distance: 0.48,
            mic_angle_deg: 135.0,
            cabinet_resonance_hz: 162.0,
            cabinet_resonance_db: 2.2,
            cabinet_air: 0.24,
        }
    }
}

/// The voicing model.
///
/// The default is today's placeholders: every wheel a sine, no leakage, a flat
/// taper, a flat wheel level, today's noise click and no sampled clicks.
pub struct Voicing<'a> {
    /// Per-wheel output level.
    pub wheel_level: [f32; WHEEL_COUNT],
    /// Per-wheel leakage: the amount of the wheel's own signal, in quadrature,
    /// that is added to its output.
    pub leakage: [f32; WHEEL_COUNT],
    /// Per-key taper: the gain applied to a key's whole tap set.
    pub key_taper: [f32; KEY_COUNT],
    /// The waveform of each wheel.
    pub wave: [Wave; WHEEL_COUNT],
    /// The level of the shared noise click. 1.0 is today's click.
    pub noise_click: f32,
    /// The level of the sampled clicks. 0.0 is no sampled click.
    pub sample_click: f32,
    /// The recorded key clicks, or `None` for none.
    pub clicks: Option<&'a dyn ClickBank>,
    /// The transistor (combo) generator's two voicings: footage tabs, pulse
    /// widths and the voicing filter. The voicing parameter selects one; both
    /// are prepared at `activate` so the switch allocates nothing.
    pub combo: [ComboVoicing; 2],
    /// What the tonewheel generator plays for a key outside the manual
    /// (C2-C7). The transistor generator always plays the nearest octave of
    /// the manual: its footages have no pitches past it.
    pub out_of_range: OutOfRange,
    /// The compartment crosstalk level: the fraction of a wheel's compartment
    /// partner that is mixed into the wheel's terminal (0.01 = -40 dB). 0.0 is
    /// off, the default, and the engine's output is then bit for bit what it
    /// was before this field existed.
    ///
    /// setBfree's `defaultCompartmentCrosstalk` (src/tonegen.c:311) is 0.01
    /// and its `wheelPairs` (src/tonegen.c:181-191) name the partner; the
    /// engine applies the mix to each key's per-wheel gains as they enter
    /// the wheel sums (`pool`, src/dsp.rs).
    pub compartment_crosstalk: f32,
    /// Whether percussion cancels the key's 1' drawbar while it sounds.
    ///
    /// The default is today's engine, which always cancels (`key_taps`,
    /// src/dsp.rs). setBfree's default is on (`percTriggerBus` 8,
    /// src/tonegen.c:279, and the cancel in `setPercussionEnabled`,
    /// src/tonegen.c:1601-1617); only `osc.perc.bus.trig=-1` turns it off
    /// (src/tonegen.c:2163-2167).
    pub perc_cancel_1ft: bool,
    /// The drawbar drop while percussion sounds at Normal, in dB (0 is none).
    ///
    /// The default, -3 dB, is the Hammond XK-2's "Percussion Drawbar Level"
    /// (XK-2 manual p.32). setBfree's `percDrawbarNormalGain =
    /// 0.60512` (src/tonegen.c:297) is `20 log10(0.60512)` dB, applied to the
    /// output while percussion is on (src/tonegen.c:3589).
    pub perc_normal_drawbar_drop_db: f32,
    /// The loudness robbing depth in dB, the gain at the most keys down; 0 is
    /// no robbing.
    ///
    /// setBfree's robbing is hard-coded and always on (`KEYCOMPRESSION`,
    /// src/tonegen.h:223); its table runs from 0 dB to `v = -9` dB
    /// (src/tonegen.c:1871-1916), the default here.
    pub robbing_depth_db: f32,
    /// The drawbar law: the gain at drawbar position 0..8 relative to
    /// position 8.
    ///
    /// The default is the engine's own law, `n/8`: a drawbar at position `n`
    /// gives `n/8` of its full tap gain (`Derived::new`, src/dsp.rs). A model
    /// can set another law (oscairn/organ#2); the Roland VTW's is in
    /// `Voicings/roland-vtw.json`.
    pub drawbar_law: [f32; 9],
    /// The attenuation of the generator's ladder fold, in dB per octave
    /// folded (0 is none).
    ///
    /// A drawbar that asks past the top or the bottom of the wheel ladder is
    /// folded back by whole octaves (`fold_pitch`, src/wheels.rs); each
    /// octave folded plays this many dB quieter, so -3.0103 halves the tap's
    /// power. The default is 0, so every model written before this field
    /// existed sounds as it did. The Roland VTW research gives -3 dB per
    /// octave (`Voicings/roland-vtw.json`).
    ///
    /// This is the generator's ladder fold only. The Out of Range parameter's
    /// Fold (a key outside the manual playing the nearest octave inside,
    /// `OutOfRange::Fold`) is a different thing and is not attenuated.
    pub foldback_db_per_octave: f32,
    /// The lowest wheel the drawbars play, 1 to 13: a tap below it folds up an
    /// octave. 1 is the whole generator; 13 repeats wheels 13-24 for the 16'
    /// bar on the manual's lowest twelve keys.
    pub lowest_wheel: u8,
    /// Per-busbar silver-palladium key-click contact bounce and matching
    /// transformer transient sag model.
    pub key_click_model: KeyClickModel,
    /// Tube amp (AO-28 / 6550) asymmetric overdrive and power-supply sag model.
    pub amp: AmpModel,
    /// Leslie rotary speaker cabinet, crossover, polar pattern and dual-mic model.
    pub rotary: RotaryModel,
}

impl<'a> Default for Voicing<'a> {
    fn default() -> Self {
        Voicing {
            wheel_level: [1.0; WHEEL_COUNT],
            leakage: [0.0; WHEEL_COUNT],
            key_taper: [1.0; KEY_COUNT],
            wave: std::array::from_fn(|_| Wave::Sine),
            noise_click: 1.0,
            sample_click: 0.0,
            clicks: None,
            combo: [
                ComboVoicing::vox_continental(),
                ComboVoicing::farfisa_compact(),
            ],
            out_of_range: OutOfRange::Extend,
            compartment_crosstalk: 0.0,
            perc_cancel_1ft: true,
            perc_normal_drawbar_drop_db: -3.0,
            robbing_depth_db: -9.0,
            drawbar_law: DRAWBAR_LAW_LINEAR,
            foldback_db_per_octave: 0.0,
            lowest_wheel: 1,
            key_click_model: KeyClickModel::default(),
            amp: AmpModel::default(),
            rotary: RotaryModel::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voicing_filter_is_plain_coefficients() {
        // The filter is data: the same coefficients give the same section,
        // and the bypass is the identity.
        assert_eq!(
            Filter::bypass(),
            Filter {
                b0: 1.0,
                b1: 0.0,
                b2: 0.0,
                a1: 0.0,
                a2: 0.0
            }
        );
        assert_eq!(
            FilterShape::FLUTE.at(48000.0),
            FilterShape::FLUTE.at(48000.0)
        );
        assert_ne!(
            FilterShape::FLUTE.at(48000.0),
            FilterShape::REED.at(48000.0)
        );
    }

    #[test]
    fn a_filter_shape_keeps_its_cutoff_at_every_sample_rate() {
        // A lowpass of quality q has gain q at its cutoff.
        let gain_at = |f: Filter, hz: f64, rate: f64| {
            let w = 2.0 * std::f64::consts::PI * hz / rate;
            let z1 = (w.cos(), -w.sin());
            let z2 = ((2.0 * w).cos(), -(2.0 * w).sin());
            let num = (
                f.b0 as f64 + f.b1 as f64 * z1.0 + f.b2 as f64 * z2.0,
                f.b1 as f64 * z1.1 + f.b2 as f64 * z2.1,
            );
            let den = (
                1.0 + f.a1 as f64 * z1.0 + f.a2 as f64 * z2.0,
                f.a1 as f64 * z1.1 + f.a2 as f64 * z2.1,
            );
            (num.0.hypot(num.1)) / (den.0.hypot(den.1))
        };
        for rate in [44100.0, 48000.0, 96000.0] {
            let g = gain_at(FilterShape::FLUTE.at(rate), 2200.0, rate);
            assert!(
                (g - 0.7).abs() < 1e-3,
                "flute gain at its cutoff at {rate}: {g}"
            );
        }
    }

    #[test]
    fn the_filter_shapes_pass_the_band_they_name() {
        // The response at DC and at Nyquist, from the coefficients:
        // H(z) = (b0 + b1 z^-1 + b2 z^-2) / (1 + a1 z^-1 + a2 z^-2).
        let dc = |f: Filter| (f.b0 + f.b1 + f.b2) / (1.0 + f.a1 + f.a2);
        let nyquist = |f: Filter| (f.b0 - f.b1 + f.b2) / (1.0 - f.a1 + f.a2);
        let low = Filter::lowpass(2200.0, 0.7, 48000.0);
        assert!((dc(low) - 1.0).abs() < 1e-4, "lowpass DC gain {}", dc(low));
        assert!(
            nyquist(low).abs() < 1e-3,
            "lowpass Nyquist gain {}",
            nyquist(low)
        );
        let high = Filter::highpass(180.0, 0.7, 48000.0);
        assert!(dc(high).abs() < 1e-4, "highpass DC gain {}", dc(high));
        assert!(
            (nyquist(high) - 1.0).abs() < 1e-4,
            "highpass Nyquist gain {}",
            nyquist(high)
        );
        let band = Filter::bandpass(1400.0, 1.2, 48000.0);
        assert!(dc(band).abs() < 1e-4, "bandpass DC gain {}", dc(band));
        assert!(
            nyquist(band).abs() < 1e-4,
            "bandpass Nyquist gain {}",
            nyquist(band)
        );
    }

    #[test]
    fn the_two_starting_voicings_are_different_instruments() {
        let vox = ComboVoicing::vox_continental();
        let farfisa = ComboVoicing::farfisa_compact();
        assert_ne!(vox.level, farfisa.level, "the same tabs");
        assert_ne!(vox.pulse, farfisa.pulse, "the same pulse widths");
        assert_ne!(vox.filter, farfisa.filter, "the same filter");
        // The Vox voicing is the default combo voicing.
        assert_eq!(ComboVoicing::default().level, vox.level);
        // Every tab level is in 0..=1 and every pulse width in 0..1.
        for v in [vox, farfisa] {
            for i in 0..FOOTAGES {
                assert!(v.level[i] >= 0.0 && v.level[i] <= 1.0, "level {i}");
                assert!(v.pulse[i] > 0.0 && v.pulse[i] < 1.0, "pulse {i}");
            }
        }
    }
}

#[cfg(test)]
mod wheel_pair_tests {
    use crate::wheels::{WHEEL_COUNT, WHEEL_PAIR};

    #[test]
    fn the_wheel_pairs_are_setbfrees_table() {
        assert_eq!(WHEEL_PAIR.len(), WHEEL_COUNT);
        // The cited rows: 1-12 pair with 49-60, 25-36 with 73-84, 42-48 with
        // 85-91, 49-84 with 1-36, 85-91 with 42-48, and 37-41 have no pair
        // (src/tonegen.c:181-191).
        assert_eq!(
            &WHEEL_PAIR[0..12],
            &[49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60]
        );
        assert_eq!(
            &WHEEL_PAIR[24..36],
            &[73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84]
        );
        assert_eq!(&WHEEL_PAIR[36..41], &[0, 0, 0, 0, 0]);
        assert_eq!(&WHEEL_PAIR[41..48], &[85, 86, 87, 88, 89, 90, 91]);
        assert_eq!(
            &WHEEL_PAIR[48..60],
            &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
        );
        assert_eq!(&WHEEL_PAIR[84..91], &[42, 43, 44, 45, 46, 47, 48]);
        // The pairing is an involution: the partner's partner is the wheel.
        for (w, &pair) in WHEEL_PAIR.iter().enumerate() {
            let p = pair as usize;
            if p != 0 {
                assert_eq!(WHEEL_PAIR[p - 1] as usize, w + 1, "wheel {w}");
            }
        }
    }
}
