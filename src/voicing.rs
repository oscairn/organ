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
        Filter { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 }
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
        Filter { b0: b0 as f32, b1: b1 as f32, b2: b0 as f32, a1: a1 as f32, a2: a2 as f32 }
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
        Filter { b0: b0 as f32, b1: b1 as f32, b2: b0 as f32, a1: a1 as f32, a2: a2 as f32 }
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
        Filter { b0: (alpha / a0) as f32, b1: 0.0, b2: (-alpha / a0) as f32, a1: a1 as f32, a2: a2 as f32 }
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

    /// The section's coefficients at `sample_rate`.
    pub fn at(self, sample_rate: f64) -> Filter {
        match self {
            FilterShape::Bypass => Filter::bypass(),
            FilterShape::Lowpass { hz, q } => Filter::lowpass(hz, q, sample_rate),
            FilterShape::Highpass { hz, q } => Filter::highpass(hz, q, sample_rate),
            FilterShape::Bandpass { hz, q } => Filter::bandpass(hz, q, sample_rate),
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
        self.on.get(key as usize).map_or(None, |c| if c.is_empty() { None } else { Some(c) })
    }

    fn key_off(&self, key: u8) -> Option<&[f32]> {
        self.off.get(key as usize).map_or(None, |c| if c.is_empty() { None } else { Some(c) })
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
            combo: [ComboVoicing::vox_continental(), ComboVoicing::farfisa_compact()],
            out_of_range: OutOfRange::Extend,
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
        assert_eq!(Filter::bypass(), Filter { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 });
        assert_eq!(FilterShape::FLUTE.at(48000.0), FilterShape::FLUTE.at(48000.0));
        assert_ne!(FilterShape::FLUTE.at(48000.0), FilterShape::REED.at(48000.0));
    }

    #[test]
    fn a_filter_shape_keeps_its_cutoff_at_every_sample_rate() {
        // A lowpass of quality q has gain q at its cutoff.
        let gain_at = |f: Filter, hz: f64, rate: f64| {
            let w = 2.0 * std::f64::consts::PI * hz / rate;
            let z1 = (w.cos(), -w.sin());
            let z2 = ((2.0 * w).cos(), -(2.0 * w).sin());
            let num = (f.b0 as f64 + f.b1 as f64 * z1.0 + f.b2 as f64 * z2.0, f.b1 as f64 * z1.1 + f.b2 as f64 * z2.1);
            let den = (1.0 + f.a1 as f64 * z1.0 + f.a2 as f64 * z2.0, f.a1 as f64 * z1.1 + f.a2 as f64 * z2.1);
            (num.0.hypot(num.1)) / (den.0.hypot(den.1))
        };
        for rate in [44100.0, 48000.0, 96000.0] {
            let g = gain_at(FilterShape::FLUTE.at(rate), 2200.0, rate);
            assert!((g - 0.7).abs() < 1e-3, "flute gain at its cutoff at {rate}: {g}");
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
        assert!(nyquist(low).abs() < 1e-3, "lowpass Nyquist gain {}", nyquist(low));
        let high = Filter::highpass(180.0, 0.7, 48000.0);
        assert!(dc(high).abs() < 1e-4, "highpass DC gain {}", dc(high));
        assert!((nyquist(high) - 1.0).abs() < 1e-4, "highpass Nyquist gain {}", nyquist(high));
        let band = Filter::bandpass(1400.0, 1.2, 48000.0);
        assert!(dc(band).abs() < 1e-4, "bandpass DC gain {}", dc(band));
        assert!(nyquist(band).abs() < 1e-4, "bandpass Nyquist gain {}", nyquist(band));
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

/// The compartment crosstalk of setBfree's default tonegenerator model, in
/// dB: `defaultCompartmentCrosstalk = 0.01; /* -40 dB */`
/// (src/tonegen.c:311, in
/// /Users/jacob/Projects/OpenSynthProject/plugins/legacy/setBfree). The
/// source gives the dB value; the linear ratio is that value converted with
/// setBfree's own `dBToGain` (src/tonegen.c:338-342),
/// `pow (10.0, (dB / 20.0))`.
const COMPARTMENT_CROSSTALK_DB: f64 = -40.0;

/// setBfree's `dBToGain` (src/tonegen.c:338-342): `pow (10.0, (dB / 20.0))`.
fn db_to_gain(db: f64) -> f64 {
    10.0f64.powf(db / 20.0)
}

/// The 8' bus column of setBfree's default taper model, in dB, by key index
/// (0 = the manual's low C, 60 = its high C): `taperMinusTwo` below key 17,
/// `taperMinusOne` below 22, `taperReference` below 37, `taperPlusOne` below
/// 49 and `taperPlusTwo` above (the `case 2:` arm of `taperingModel`,
/// src/tonegen.c:565-577; the five dB values are src/tonegen.c:132-137).
fn b3_taper_db(key: usize) -> f64 {
    if key < 17 {
        -7.0
    } else if key < 22 {
        -3.5
    } else if key < 37 {
        0.0
    } else if key < 49 {
        3.5
    } else {
        7.0
    }
}

impl<'a> Voicing<'a> {
    /// The Hammond B3 voicing.
    ///
    /// Every value is setBfree's default model, cited by file and line. The
    /// research documents give no per-wheel level, no per-wheel leakage and no
    /// taper of their own: the XK firmware's leakage is one parameter, not a
    /// table (`DispFuncOrganVoiceLeakageLevel`,
    /// research/clonewheel-research/docs/hammond-parameters-and-model.md:167),
    /// its default is `Leakage Level:Off`
    /// (research/clonewheel-research/docs/hammond-dsp-progress.md:808), and
    /// "Wheel frequencies, foldback and leakage: no table, no xref"
    /// (research/clonewheel-research/docs/hammond-dsp-progress.md:939).
    pub fn hammond_b3() -> Self {
        Voicing {
            // The wheel's own terminal: setBfree mixes each wheel at
            // `1.0 - t->defaultCompartmentCrosstalk` (src/tonegen.c:853),
            // with `defaultCompartmentCrosstalk = 0.01` (src/tonegen.c:311).
            wheel_level: std::array::from_fn(|_| (1.0 - db_to_gain(COMPARTMENT_CROSSTALK_DB)) as f32),
            // The rogue signal a wheel picks up in its compartment, the same
            // -40 dB (src/tonegen.c:311; the engine's per-wheel leakage is
            // the only per-wheel leakage field it has).
            leakage: std::array::from_fn(|_| db_to_gain(COMPARTMENT_CROSSTALK_DB) as f32),
            // The 8' bus column of the default taper (src/tonegen.c:565-577),
            // converted from its dB values (src/tonegen.c:132-137). setBfree
            // tapers per key and bus; the engine applies one gain to a key's
            // whole tap set (src/dsp.rs:998), so the 8' bus, the reference
            // tap, is the column used.
            key_taper: std::array::from_fn(|k| db_to_gain(b3_taper_db(k)) as f32),
            // A sine wheel: setBfree's default wheel harmonics are 1.0 for
            // the fundamental and 0 for harmonics 1..11 (src/tonegen.c:318-321).
            wave: std::array::from_fn(|_| Wave::Sine),
            // Today's noise click, unchanged: no source gives a B3 click
            // level (README.md:26-29; the XK default is `Keyclick Level:Off`,
            // research/clonewheel-research/docs/hammond-dsp-progress.md:808).
            noise_click: 1.0,
            // No sampled clicks: the samplepack crate is not in the offline
            // cargo cache (src/voicing.rs:31-33).
            sample_click: 0.0,
            clicks: None,
        }
    }

    /// The Hammond C3 voicing.
    ///
    /// The sources name no difference between the B3 and the C3 that this
    /// engine can express: the research documents compare the XK-4 and the
    /// XK-7, not the B3 and the C3 (research/clonewheel-research/docs/hammond-parameters-and-model.md:50-57),
    /// and where they name both it is as one behavior, "the 8th harmonic
    /// Drawbar (1') is canceled ... (B-3/C-3/RT-3)"
    /// (research/clonewheel-research/notes/robbing-and-perc-cancel.md:13-14).
    /// So this is the B3 voicing.
    pub fn hammond_c3() -> Self {
        Self::hammond_b3()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::Engine;
    use crate::params::Params;

    #[test]
    fn b3_tables_have_the_right_length_and_are_finite() {
        let v = Voicing::hammond_b3();
        assert_eq!(v.wheel_level.len(), WHEEL_COUNT);
        assert_eq!(v.leakage.len(), WHEEL_COUNT);
        assert_eq!(v.key_taper.len(), KEY_COUNT);
        assert!(v.wheel_level.iter().all(|x| x.is_finite()));
        assert!(v.leakage.iter().all(|x| x.is_finite()));
        assert!(v.key_taper.iter().all(|x| x.is_finite()));
    }

    #[test]
    fn b3_spot_values_match_the_sources() {
        let v = Voicing::hammond_b3();
        // wheel_level: 1.0 - the compartment crosstalk (tonegen.c:311, 853).
        assert_eq!(v.wheel_level[0], (1.0 - db_to_gain(-40.0)) as f32);
        assert_eq!(v.wheel_level[40], (1.0 - db_to_gain(-40.0)) as f32);
        assert_eq!(v.wheel_level[WHEEL_COUNT - 1], (1.0 - db_to_gain(-40.0)) as f32);
        // leakage: the compartment crosstalk, -40 dB (tonegen.c:311).
        assert_eq!(v.leakage[0], db_to_gain(-40.0) as f32);
        assert_eq!(v.leakage[40], db_to_gain(-40.0) as f32);
        assert_eq!(v.leakage[WHEEL_COUNT - 1], db_to_gain(-40.0) as f32);
        // key_taper: the 8' bus column (tonegen.c:565-577), in dB
        // (tonegen.c:132-137).
        assert_eq!(v.key_taper[0], db_to_gain(-7.0) as f32);
        assert_eq!(v.key_taper[22], db_to_gain(0.0) as f32);
        assert_eq!(v.key_taper[60], db_to_gain(7.0) as f32);
    }

    #[test]
    fn b3_render_differs_from_the_default_voicing() {
        let mut a = Engine::new();
        a.activate(48000.0, &Voicing::hammond_b3());
        let mut b = Engine::new();
        b.activate(48000.0, &Voicing::default());
        let p = Params::new();
        let (mut al, mut ar) = ([0.0f32; 128], [0.0f32; 128]);
        let (mut bl, mut br) = ([0.0f32; 128], [0.0f32; 128]);
        a.note_on(60, 1.0, 0);
        b.note_on(60, 1.0, 0);
        a.render(&p, &mut al, &mut ar);
        b.render(&p, &mut bl, &mut br);
        assert!(al.iter().zip(bl.iter()).any(|(x, y)| x != y), "the B3 voicing renders the same as the default");
    }

    #[test]
    fn c3_is_the_b3_voicing() {
        let a = Voicing::hammond_b3();
        let b = Voicing::hammond_c3();
        assert_eq!(a.wheel_level, b.wheel_level);
        assert_eq!(a.leakage, b.leakage);
        assert_eq!(a.key_taper, b.key_taper);
        assert_eq!(a.noise_click, b.noise_click);
        assert_eq!(a.sample_click, b.sample_click);
    }
}