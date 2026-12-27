//! oscairn-organ: a tonewheel organ engine and CLAP instrument plugin.
//!
//! The engine is in `dsp`; the wheel model is in `wheels`; parameters and the
//! versioned state format are in `params` and `state`; the CLAP ABI is in
//! `clap`.

pub mod clap;
pub mod dsp;
pub mod model;
pub mod params;
pub mod realism;
mod simd;
pub mod state;
pub mod voicing;
pub mod wheels;
