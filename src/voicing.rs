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

/// The voicing model.
///
/// The default is today's placeholders: every wheel a sine, no leakage, a flat
/// taper and a flat wheel level.
pub struct Voicing {
    /// Per-wheel output level.
    pub wheel_level: [f32; WHEEL_COUNT],
    /// Per-wheel leakage: the amount of the wheel's own signal, in quadrature,
    /// that is added to its output.
    pub leakage: [f32; WHEEL_COUNT],
    /// Per-key taper: the gain applied to a key's whole tap set.
    pub key_taper: [f32; KEY_COUNT],
    /// The waveform of each wheel.
    pub wave: [Wave; WHEEL_COUNT],
}

impl Default for Voicing {
    fn default() -> Self {
        Voicing {
            wheel_level: [1.0; WHEEL_COUNT],
            leakage: [0.0; WHEEL_COUNT],
            key_taper: [1.0; KEY_COUNT],
            wave: std::array::from_fn(|_| Wave::Sine),
        }
    }
}