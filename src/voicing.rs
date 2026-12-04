//! Voicing data tables.
//!
//! The generator's per-wheel level, the per-wheel leakage and the per-key
//! taper are the voicing model: the part of the sound that a different
//! instrument (or a measured set of wheels) would replace without touching the
//! engine. They are kept as tables in this module so that the engine reads
//! them as data.
//!
//! TODO(historical): all three tables are uniform placeholders. The real
//! generator's wheels do not all have the same level, each wheel leaks a
//! different amount into its neighbours, and the manual's taper is not flat.
//! Replace the values with measurements (or the service manual's voicing
//! table) when they are available.

use crate::wheels::{KEY_COUNT, WHEEL_COUNT};

/// Per-wheel output level.
pub const WHEEL_LEVEL: [f32; WHEEL_COUNT] = [1.0; WHEEL_COUNT];

/// Per-wheel leakage: the amount of the wheel's own signal, in quadrature, that
/// is added to its output.
pub const LEAKAGE: [f32; WHEEL_COUNT] = [0.0; WHEEL_COUNT];

/// Per-key taper: the gain applied to a key's whole tap set.
pub const KEY_TAPER: [f32; KEY_COUNT] = [1.0; KEY_COUNT];