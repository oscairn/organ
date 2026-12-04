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

use crate::wheels::{KEY_COUNT, WHEEL_COUNT};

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
        }
    }
}