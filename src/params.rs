//! Parameter table.
//!
//! Every parameter is stored as a `u32` in an atomic so the audio thread can
//! read it without a lock. Discrete parameters hold their raw value; a
//! continuous parameter holds millionths, signed (Volume's 700_000 is 0.7,
//! Robbing Depth's (-9_000_000i32) as u32 is -9).

use std::sync::atomic::{AtomicU32, Ordering};

pub const PARAM_COUNT: usize = 28;

pub const DRAWBAR_BASE: usize = 0;
pub const PERC_ENABLE: usize = 9;
pub const PERC_HARMONIC: usize = 10; // 0 = 2nd, 1 = 3rd
pub const PERC_DECAY: usize = 11; // 0 = fast, 1 = slow
pub const PERC_LEVEL: usize = 12; // 0 = soft, 1 = normal
pub const PERC_TRIGGER: usize = 13; // 0 = single, 1 = multi
pub const VIBRATO: usize = 14;
pub const VOLUME: usize = 15;
// Added after the first sixteen: a parameter's id is its index and must not
// move, or host automation and saved states point at the wrong parameter.
pub const PERC_SOURCE: usize = 16; // 0 = the wheel, 1 = a separate oscillator
pub const KEY_CLICK: usize = 17; // 0 = off .. KEY_CLICK_MAX
                                 // The generator type: 0 = tonewheel, 1 = transistor. States saved before it
                                 // existed load as tonewheel.
pub const GENERATOR: usize = 18;
// The transistor generator's voicing: 0 = Vox Continental, 1 = Farfisa Compact.
// States saved before it existed load as the first voicing.
pub const VOICING: usize = 19;
// What the tonewheel generator plays for a key outside the manual (C2-C7):
// 0 = Extend (the Voicing default), 1 = Fold. The default is the Voicing
// default: this base has no tonewheel model parameter for it to come from.
pub const OUT_OF_RANGE: usize = 20;
// How deep the loudness robbing (setBfree's key compression) is: 0 = off,
// -9 dB is the curve as setBfree has it (oscairn/organ#2). States saved
// before it existed load at the default.
pub const ROBBING_DEPTH: usize = 21;
// Whether the percussion cancels the 1' drawbar (oscairn/organ#2): 0 = Off,
// 1 = On. On is the original-organ behavior (Hammond's manuals; the XK-2's
// "Percussion Drawbar Cancel" switch, Hammond XK-2 manual p.31) and the
// default, so the default sound is unchanged. States saved before it existed
// load at the default.
pub const PERC_CANCEL: usize = 22;
// How far the percussion at Normal level drops the drawbars, in dB, 0..-6
// (oscairn/organ#2): the XK-2's "Percussion Drawbar Level" is -3 dB or 0 dB
// (XK-2 manual p.32), so -3 dB is the default. setBfree's own figure is
// percDrawbarNormalGain 0.60512
// (plugins/legacy/setBfree/src/tonegen.c:297), which is
// 20*log10(0.60512) = -4.36 dB; it is not the default here. States saved
// before it existed load at the default.
pub const PERC_DROP: usize = 23;
// Hidden read-only compatibility parameter (oscairn/organ#2 -> RFC 0052):
// voicing selection moved to the host-drawn `oscairn.item-choice/draft-1`
// picker, so this parameter does not drive the engine. Kept at id 24 so 0.1.x
// saved states pass Oscairn's parameter-compatibility promise (RFC 0043).
pub const TONEWHEEL_MODEL: usize = 24;
// Tube amp (AO-28 / 6550) overdrive amount, 0..1 (oscairn/organ#2). Default 0
// so states saved before it existed and Voicing::default() stay clean.
pub const OVERDRIVE: usize = 25;
// Built-in Leslie rotary speaker bypass: 0 = Off, 1 = On (oscairn/organ#2).
// Default 0 so states saved before it existed and Voicing::default() stay dry.
pub const ROTARY_BYPASS: usize = 26;
// Built-in Leslie rotary speaker speed: 0 = Slow (Chorale), 1 = Fast (Tremolo),
// 2 = Brake (Stop) (oscairn/organ#2).
pub const ROTARY_SPEED: usize = 27;

pub const VOLUME_MAX: u32 = 1_000_000;
pub const VIBRATO_MODES: u32 = 7; // V1-V3, C1-C3, 7 = the transistor's pitch vibrato (0 = off)
/// A continuous parameter's scale: the raw word is millionths, signed, so a
/// negative range (Robbing Depth's -12..0 dB) is a `u32` like any other.
const CONTINUOUS_SCALE: f64 = 1_000_000.0;

/// A parameter's value from its raw word: the number itself for a stepped
/// parameter, millionths for a continuous one. The inverse of `clamp_raw`,
/// for reporting a stored value to the host.
#[inline]
pub fn raw_value(id: usize, raw: u32) -> f64 {
    if id >= PARAM_COUNT {
        return 0.0;
    }
    if INFO[id].stepped {
        raw as f64
    } else {
        raw as i32 as f64 / CONTINUOUS_SCALE
    }
}

/// Parameter metadata for the host: id, name, min, max, default, stepped.
pub struct ParamInfo {
    pub id: u32,
    pub name: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: u32,
    pub stepped: bool,
}

pub const fn drawbar_info(i: usize) -> ParamInfo {
    ParamInfo {
        id: i as u32,
        name: match i {
            0 => "Drawbar 16'",
            1 => "Drawbar 5 1/3'",
            2 => "Drawbar 8'",
            3 => "Drawbar 4'",
            4 => "Drawbar 2 2/3'",
            5 => "Drawbar 2'",
            6 => "Drawbar 1 3/5'",
            7 => "Drawbar 1 1/3'",
            _ => "Drawbar 1'",
        },
        min: 0.0,
        max: 8.0,
        default: 8,
        stepped: true,
    }
}

pub const INFO: [ParamInfo; PARAM_COUNT] = [
    drawbar_info(0),
    drawbar_info(1),
    drawbar_info(2),
    drawbar_info(3),
    drawbar_info(4),
    drawbar_info(5),
    drawbar_info(6),
    drawbar_info(7),
    drawbar_info(8),
    ParamInfo {
        id: PERC_ENABLE as u32,
        name: "Percussion",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: PERC_HARMONIC as u32,
        name: "Percussion Harmonic",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: PERC_DECAY as u32,
        name: "Percussion Decay",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: PERC_LEVEL as u32,
        name: "Percussion Level",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: PERC_TRIGGER as u32,
        name: "Percussion Trigger",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: VIBRATO as u32,
        name: "Vibrato/Chorus",
        min: 0.0,
        max: VIBRATO_MODES as f64,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: VOLUME as u32,
        name: "Volume",
        min: 0.0,
        max: 1.0,
        default: 700_000,
        stepped: false,
    },
    ParamInfo {
        id: PERC_SOURCE as u32,
        name: "Percussion Source",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: KEY_CLICK as u32,
        name: "Key Click",
        min: 0.0,
        max: 10.0,
        default: 3,
        stepped: true,
    },
    ParamInfo {
        id: GENERATOR as u32,
        name: "Generator Type",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: VOICING as u32,
        name: "Voicing",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: OUT_OF_RANGE as u32,
        name: "Out of Range",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: ROBBING_DEPTH as u32,
        name: "Robbing Depth",
        min: -12.0,
        max: 0.0,
        default: (-9_000_000i32) as u32,
        stepped: false,
    },
    ParamInfo {
        id: PERC_CANCEL as u32,
        name: "Percussion 1' Cancel",
        min: 0.0,
        max: 1.0,
        default: 1,
        stepped: true,
    },
    ParamInfo {
        id: PERC_DROP as u32,
        name: "Percussion Drawbar Drop",
        min: -6.0,
        max: 0.0,
        default: (-3_000_000i32) as u32,
        stepped: false,
    },
    ParamInfo {
        id: TONEWHEEL_MODEL as u32,
        name: "Tonewheel Model",
        min: 0.0,
        max: (crate::model::MAX_MODELS - 1) as f64,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: OVERDRIVE as u32,
        name: "Overdrive",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: false,
    },
    ParamInfo {
        id: ROTARY_BYPASS as u32,
        name: "Rotary Speaker",
        min: 0.0,
        max: 1.0,
        default: 0,
        stepped: true,
    },
    ParamInfo {
        id: ROTARY_SPEED as u32,
        name: "Rotary Speed",
        min: 0.0,
        max: 2.0,
        default: 0,
        stepped: true,
    },
];

/// The live parameter block. Written by the main thread, read by the audio
/// thread; every access is a relaxed atomic load/store.
pub struct Params {
    raw: [AtomicU32; PARAM_COUNT],
}

impl Default for Params {
    fn default() -> Self {
        Self::new()
    }
}

impl Params {
    pub fn new() -> Self {
        let raw = [const { AtomicU32::new(0) }; PARAM_COUNT];
        for (i, info) in INFO.iter().enumerate() {
            raw[i].store(info.default, Ordering::Relaxed);
        }
        Params { raw }
    }

    #[inline]
    pub fn get(&self, i: usize) -> u32 {
        self.raw[i].load(Ordering::Relaxed)
    }

    #[inline]
    pub fn set(&self, i: usize, v: u32) {
        self.raw[i].store(v, Ordering::Relaxed);
    }

    /// The volume as a linear 0..1 factor.
    #[inline]
    pub fn volume(&self) -> f32 {
        self.get(VOLUME) as f32 / VOLUME_MAX as f32
    }

    /// The drawbar values, in drawbar order.
    #[inline]
    pub fn drawbars(&self) -> [u8; 9] {
        let mut out = [0u8; 9];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = self.get(DRAWBAR_BASE + i).min(8) as u8;
        }
        out
    }
}
/// Convert a host value to the raw parameter word, clamped to the parameter's
/// range and rounded for stepped parameters. Every path that writes a
/// parameter (a live event, a flush, a state load) goes through this, so no
/// value outside the documented range can reach the engine.
pub fn clamp_raw(id: usize, value: f64) -> u32 {
    if id >= PARAM_COUNT {
        return 0;
    }
    let info = &INFO[id];
    let clamped = value.clamp(info.min, info.max);
    if info.stepped {
        clamped.round() as u32
    } else {
        // Continuous parameters hold millionths, signed: -9 dB is
        // (-9_000_000i32) as u32, and a negative value must not clamp at 0.
        (clamped * CONTINUOUS_SCALE).round() as i32 as u32
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // The bound check below is constant by design.
    #[allow(clippy::assertions_on_constants)]
    fn parameter_ids_do_not_move() {
        // The percussion source was inserted at 14, moving vibrato and volume
        // to new ids: host automation and saved states then set the wrong
        // parameter. The first sixteen ids are fixed.
        for (i, info) in INFO.iter().enumerate() {
            assert_eq!(info.id as usize, i);
        }
        assert_eq!(INFO[14].name, "Vibrato/Chorus");
        assert_eq!(INFO[15].name, "Volume");
        assert_eq!(INFO[PERC_SOURCE].name, "Percussion Source");
        assert_eq!(INFO[GENERATOR].name, "Generator Type");
        assert_eq!(INFO[VOICING].name, "Voicing");
        assert_eq!(INFO[OUT_OF_RANGE].name, "Out of Range");
        assert_eq!(INFO[ROBBING_DEPTH].name, "Robbing Depth");
        assert_eq!(INFO[PERC_CANCEL].name, "Percussion 1' Cancel");
        assert_eq!(INFO[PERC_DROP].name, "Percussion Drawbar Drop");
        assert_eq!(INFO[TONEWHEEL_MODEL].name, "Tonewheel Model");
        assert_eq!(INFO[OVERDRIVE].name, "Overdrive");
        assert_eq!(INFO[ROTARY_BYPASS].name, "Rotary Speaker");
        assert_eq!(INFO[ROTARY_SPEED].name, "Rotary Speed");
        // The host-parameter bitmask in src/clap.rs is a u32 (`1u32 << id`),
        // so every id must stay below 32.
        // The bound is constant on purpose: the test keeps it visible with its message.
        assert!(
            PARAM_COUNT <= 32,
            "PARAM_COUNT {PARAM_COUNT} does not fit the u32 host bitmask"
        );
        assert_eq!(PARAM_COUNT, 28);
    }

    #[test]
    fn a_continuous_parameter_keeps_its_sign() {
        // Robbing Depth is negative: a raw word that clamped at zero would
        // turn -9 dB into 0 dB, and the host would read the default as 0.
        let id = ROBBING_DEPTH;
        assert_eq!(clamp_raw(id, -9.0), (-9_000_000i32) as u32);
        assert_eq!(clamp_raw(id, -12.0), (-12_000_000i32) as u32);
        assert_eq!(clamp_raw(id, 0.0), 0);
        // Outside the range clamps to the range, not to zero.
        assert_eq!(clamp_raw(id, -13.0), (-12_000_000i32) as u32);
        assert_eq!(clamp_raw(id, 1.0), 0);
        for value in [INFO[id].min, -9.0, -0.001, 0.0] {
            let back = raw_value(id, clamp_raw(id, value));
            assert!((back - value).abs() < 1e-6, "{value} dB became {back} dB");
        }
        assert_eq!(raw_value(id, INFO[id].default), -9.0);
        assert_eq!(raw_value(id, 0), 0.0);
        assert_eq!(raw_value(usize::MAX, 0), 0.0);
    }
}
