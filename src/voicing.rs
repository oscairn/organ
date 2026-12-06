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
    /// Which keys the percussion's 1' cancel applies to.
    pub perc_cancel_scope: PercCancelScope,
    /// The drawbar drop while percussion sounds at Normal, in dB (0 is none).
    ///
    /// setBfree's `percDrawbarNormalGain = 0.60512` (src/tonegen.c:297) is
    /// `20 log10(0.60512)` dB, applied to the output while percussion is on
    /// (src/tonegen.c:3589).
    pub perc_normal_drawbar_drop_db: f32,
    /// Whether the model has loudness robbing (more keys down, less output).
    ///
    /// setBfree's is hard-coded and always on (`KEYCOMPRESSION`,
    /// src/tonegen.h:223; the table is src/tonegen.c:1871-1916).
    pub robbing: bool,
    /// The robbing depth in dB: the gain at the most keys down.
    ///
    /// setBfree's table runs from 0 dB to `v = -9` dB (src/tonegen.c:1888-1890).
    pub robbing_depth_db: f32,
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
            compartment_crosstalk: 0.0,
            perc_cancel_1ft: true,
            perc_cancel_scope: PercCancelScope::Always,
            perc_normal_drawbar_drop_db: 0.0,
            robbing: false,
            robbing_depth_db: 0.0,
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

/// Which keys a model's percussion 1' cancel applies to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PercCancelScope {
    /// Every key the percussion sounds on.
    #[default]
    Always,
    /// Only the B preset, as the XK-5 manual describes its default
    /// (research/clonewheel-research/notes/robbing-and-perc-cancel.md:68).
    PresetBOnly,
}

/// A linear gain in dB: `20 log10(gain)`.
///
/// setBfree's `dBToGain` is the inverse, `pow (10.0, (dB / 20.0))`
/// (src/tonegen.c:338-342).
fn gain_to_db(gain: f64) -> f64 {
    20.0 * gain.log10()
}

impl<'a> Voicing<'a> {
    /// The Hammond B3 voicing.
    ///
    /// The key taper is setBfree's default taper model, cited by file and
    /// line; everything else is the default voicing. The research documents
    /// give no per-wheel level, no per-wheel leakage and no taper of their
    /// own: the XK firmware's leakage is one parameter, not a table
    /// (`DispFuncOrganVoiceLeakageLevel`,
    /// research/clonewheel-research/docs/hammond-parameters-and-model.md:167),
    /// its default is `Leakage Level:Off`
    /// (research/clonewheel-research/docs/hammond-dsp-progress.md:808), and
    /// "Wheel frequencies, foldback and leakage: no table, no xref"
    /// (research/clonewheel-research/docs/hammond-dsp-progress.md:939).
    /// The compartment crosstalk is setBfree's -40 dB (src/tonegen.c:311,
    /// 850-861): the engine mixes the `wheelPairs` partner into the wheel's
    /// terminal. The research documents give no per-wheel level and no
    /// per-wheel quadrature leakage of their own, so those stay the default's.
    pub fn hammond_b3() -> Self {
        Voicing {
            // The 8' bus column of the default taper (src/tonegen.c:565-577),
            // converted from its dB values (src/tonegen.c:132-137). setBfree
            // tapers per key and bus; the engine applies one gain to a key's
            // whole tap set (`key_taper` in src/dsp.rs), so the 8' bus, the
            // reference tap, is the column used.
            key_taper: std::array::from_fn(|k| db_to_gain(b3_taper_db(k)) as f32),
            compartment_crosstalk: 0.01,
            ..Self::default()
        }
    }

    /// The Hammond C3 voicing.
    ///
    /// The sources name no difference between the B3 and the C3 that this
    /// engine can express: the research documents compare the XK-4 and the
    /// XK-7, not the B3 and the C3 (research/clonewheel-research/docs/hammond-parameters-and-model.md:50-57),
    /// and where they name both it is as one behavior, "the 8th harmonic
    /// Drawbar (1') is canceled ... (B-3/C-3/RT-3)"
    /// (research/clonewheel-research/notes/robbing-and-perc-cancel.md:34).
    /// So this is the B3 voicing.
    pub fn hammond_c3() -> Self {
        Self::hammond_b3()
    }

    /// setBfree's default voicing.
    ///
    /// Every value setBfree's defaults state is set, cited by file and line.
    /// What they do not state keeps the `Default` model's value: the key click
    /// level (setBfree's keyclick is a noise burst of a length in
    /// `envAtkClkMinLength`/`envAtkClkMaxLength`, src/tonegen.c:1847-1867, not
    /// a level), the per-wheel level, the per-wheel quadrature leakage, the
    /// waveform and the key taper.
    pub fn setbfree_default() -> Self {
        Voicing {
            // `percTriggerBus = 8` (src/tonegen.c:279) and the cancel in
            // `setPercussionEnabled` (src/tonegen.c:1601-1617); only
            // `osc.perc.bus.trig=-1` turns it off (src/tonegen.c:2163-2167).
            perc_cancel_1ft: true,
            // setBfree has no presets: the cancel applies whenever the
            // percussion is enabled (src/tonegen.c:1601-1617).
            perc_cancel_scope: PercCancelScope::Always,
            // `percDrawbarNormalGain = 0.60512` (src/tonegen.c:297), applied
            // while percussion is on (src/tonegen.c:3589).
            perc_normal_drawbar_drop_db: gain_to_db(0.60512) as f32,
            // `KEYCOMPRESSION` (src/tonegen.h:223); the table runs from 0 dB
            // to `v = -9` dB (src/tonegen.c:1871-1916).
            robbing: true,
            robbing_depth_db: -9.0,
            // `defaultCompartmentCrosstalk = 0.01` (src/tonegen.c:311).
            compartment_crosstalk: 0.01,
            ..Self::default()
        }
    }

    /// The Hammond XK/SK voicing.
    ///
    /// The percussion cancels the 1' drawbar on the B-3/C-3 types
    /// (research/clonewheel-research/notes/robbing-and-perc-cancel.md:34, 48),
    /// the XK-5 sounds percussion on preset B only by default
    /// (research/clonewheel-research/notes/robbing-and-perc-cancel.md:68), and
    /// the Normal percussion drawbar level is "-3db" or "0db"
    /// (research/clonewheel-research/notes/robbing-and-perc-cancel.md:39, 48),
    /// so -3 dB. The same notes state no robbing
    /// (research/clonewheel-research/notes/robbing-and-perc-cancel.md:25) and
    /// no key click default (the parameter exists,
    /// docs/hammond-parameters-and-model.md:166); the leakage level is a
    /// parameter whose default is `Off` (docs/hammond-dsp-progress.md:808).
    /// Those keep the `Default` model's values.
    pub fn hammond_xk_sk() -> Self {
        Voicing {
            perc_cancel_1ft: true,
            perc_cancel_scope: PercCancelScope::PresetBOnly,
            perc_normal_drawbar_drop_db: -3.0,
            ..Self::default()
        }
    }

    /// The Roland VK/VR voicing.
    ///
    /// "When percussion is on, the 1' pitch will not be produced"
    /// (research/clonewheel-research/notes/robbing-and-perc-cancel.md:50, the
    /// VK-8 manual p.28), and no cancel setting was found there, so the scope
    /// is `Always`. The same notes state no Normal-percussion drawbar drop and
    /// no robbing; the leakage knob has no range and the click level no
    /// default (research/clonewheel-research/notes/robbing-and-perc-cancel.md:26).
    /// Those keep the `Default` model's values.
    pub fn roland_vk_vr() -> Self {
        Voicing {
            perc_cancel_1ft: true,
            ..Self::default()
        }
    }

    /// The Nord C2 voicing.
    ///
    /// The C2's "Perc Drawbar 9 Cancel" is optional
    /// (research/clonewheel-research/notes/robbing-and-perc-cancel.md:49) and
    /// the C2D panel names it `Perc DB9 Mut` (docs/nord-c2d-study.md:105). The
    /// same notes state no Normal-percussion drawbar drop and no robbing; the
    /// key click level has no default, and the C2D image has no leakage or
    /// crosstalk name (docs/nord-c2d-study.md:167). Those keep the `Default`
    /// model's values.
    pub fn nord_c2() -> Self {
        Voicing {
            perc_cancel_1ft: true,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod hammond_tests {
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
        // No sourced wheel level or leakage: the default's.
        let d = Voicing::default();
        assert_eq!(v.wheel_level, d.wheel_level);
        assert_eq!(v.leakage, d.leakage);
        // key_taper: the 8' bus column (tonegen.c:565-577), in dB
        // (tonegen.c:132-137).
        assert_eq!(v.key_taper[0], db_to_gain(-7.0) as f32);
        assert_eq!(v.key_taper[16], db_to_gain(-7.0) as f32);
        assert_eq!(v.key_taper[17], db_to_gain(-3.5) as f32);
        assert_eq!(v.key_taper[22], db_to_gain(0.0) as f32);
        assert_eq!(v.key_taper[37], db_to_gain(3.5) as f32);
        assert_eq!(v.key_taper[48], db_to_gain(3.5) as f32);
        assert_eq!(v.key_taper[49], db_to_gain(7.0) as f32);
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
        // MIDI 36 is the manual's low C, key 0, where the 8' taper is -7 dB;
        // key 60 (index 24) sits in the taper's 0 dB span.
        a.note_on(36, 1.0, 0);
        b.note_on(36, 1.0, 0);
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

    #[test]
    fn the_new_models_equal_the_cited_numbers() {
        let d = Voicing::default();
        let s = Voicing::setbfree_default();
        assert!(s.perc_cancel_1ft);
        assert_eq!(s.perc_cancel_scope, PercCancelScope::Always);
        assert_eq!(s.perc_normal_drawbar_drop_db, gain_to_db(0.60512) as f32);
        assert!(s.robbing);
        assert_eq!(s.robbing_depth_db, -9.0);
        assert_eq!(s.compartment_crosstalk, 0.01);
        // Everything setBfree's defaults do not state is the default's.
        assert_eq!(s.noise_click, d.noise_click);
        assert_eq!(s.sample_click, d.sample_click);
        assert_eq!(s.wheel_level, d.wheel_level);
        assert_eq!(s.leakage, d.leakage);
        assert_eq!(s.key_taper, d.key_taper);
        assert_eq!(s.out_of_range, d.out_of_range);

        let x = Voicing::hammond_xk_sk();
        assert!(x.perc_cancel_1ft);
        assert_eq!(x.perc_cancel_scope, PercCancelScope::PresetBOnly);
        assert_eq!(x.perc_normal_drawbar_drop_db, -3.0);
        assert!(!x.robbing);
        assert_eq!(x.robbing_depth_db, d.robbing_depth_db);
        assert_eq!(x.compartment_crosstalk, d.compartment_crosstalk);
        assert_eq!(x.noise_click, d.noise_click);
        assert_eq!(x.wheel_level, d.wheel_level);
        assert_eq!(x.key_taper, d.key_taper);

        for v in [Voicing::roland_vk_vr(), Voicing::nord_c2()] {
            assert!(v.perc_cancel_1ft);
            assert_eq!(v.perc_cancel_scope, PercCancelScope::Always);
            assert_eq!(v.perc_normal_drawbar_drop_db, d.perc_normal_drawbar_drop_db);
            assert!(!v.robbing);
            assert_eq!(v.compartment_crosstalk, d.compartment_crosstalk);
            assert_eq!(v.noise_click, d.noise_click);
        }
    }

    #[test]
    fn the_default_model_keeps_todays_values() {
        let d = Voicing::default();
        assert_eq!(d.compartment_crosstalk, 0.0);
        assert!(d.perc_cancel_1ft);
        assert_eq!(d.perc_cancel_scope, PercCancelScope::Always);
        assert_eq!(d.perc_normal_drawbar_drop_db, 0.0);
        assert!(!d.robbing);
        assert_eq!(d.robbing_depth_db, 0.0);
    }

    #[test]
    fn the_wheel_pairs_are_setbfrees_table() {
        use crate::wheels::WHEEL_PAIR;
        assert_eq!(WHEEL_PAIR.len(), WHEEL_COUNT);
        // The cited rows: 1-12 pair with 49-60, 25-36 with 73-84, 42-48 with
        // 85-91, 49-84 with 1-36, 85-91 with 42-48, and 37-41 have no pair
        // (src/tonegen.c:181-191).
        assert_eq!(&WHEEL_PAIR[0..12], &[49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60]);
        assert_eq!(&WHEEL_PAIR[24..36], &[73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84]);
        assert_eq!(&WHEEL_PAIR[36..41], &[0, 0, 0, 0, 0]);
        assert_eq!(&WHEEL_PAIR[41..48], &[85, 86, 87, 88, 89, 90, 91]);
        assert_eq!(&WHEEL_PAIR[48..60], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        assert_eq!(&WHEEL_PAIR[84..91], &[42, 43, 44, 45, 46, 47, 48]);
        // The pairing is an involution: the partner's partner is the wheel.
        for w in 0..WHEEL_COUNT {
            let p = WHEEL_PAIR[w] as usize;
            if p != 0 {
                assert_eq!(WHEEL_PAIR[p - 1] as usize, w + 1, "wheel {w}");
            }
        }
    }
}
