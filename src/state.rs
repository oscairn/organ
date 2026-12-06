//! Versioned state format.
//!
//! The bytes are `b"ORG1"` followed by a little-endian `u32` version and one
//! little-endian `u32` per parameter. The format is fixed-size and
//! independent of CPU architecture, so a state saved on one machine loads on
//! another. Loading a state with a bad magic or an unknown version fails.
//!
//! Version 1 has the first sixteen parameters (no percussion source), version
//! 2 the first seventeen (no Key Click), version 3 the first eighteen (no
//! generator type or voicing choice), version 4 the first twenty (no
//! out-of-range mode), version 5 the first twenty-one (no loudness robbing
//! depth) and version 6 the first twenty-two (no percussion 1' cancel or
//! drawbar drop); each loads with the parameters it lacks at their defaults
//! (Key Click at 3, Out of Range at Extend, Robbing Depth at -9, Percussion
//! 1' Cancel at On, Percussion Drawbar Drop at -3 dB), so an older state comes
//! up as the tonewheel organ.

use crate::params::{INFO, PARAM_COUNT};

pub const MAGIC: [u8; 4] = *b"ORG1";
pub const VERSION: u32 = 7;
pub const STATE_SIZE: usize = 4 + 4 + 4 * PARAM_COUNT;
/// Parameters in a version 1 state.
const V1_PARAMS: usize = 16;
/// Parameters in a version 2 state (no Key Click).
const V2_PARAMS: usize = 17;
/// Parameters in a version 3 state (no generator type or voicing choice).
const V3_PARAMS: usize = 18;
/// Parameters in a version 4 state (no out-of-range mode).
const V4_PARAMS: usize = 20;
/// Parameters in a version 5 state (no loudness robbing depth).
const V5_PARAMS: usize = 21;
/// Parameters in a version 6 state (no percussion 1' cancel or drawbar drop).
const V6_PARAMS: usize = 22;

/// Serialize parameters into `out`. Returns the number of bytes written.
pub fn save(params: &[u32; PARAM_COUNT], out: &mut [u8; STATE_SIZE]) {
    out[0..4].copy_from_slice(&MAGIC);
    out[4..8].copy_from_slice(&VERSION.to_le_bytes());
    for (i, &v) in params.iter().enumerate() {
        out[8 + 4 * i..12 + 4 * i].copy_from_slice(&v.to_le_bytes());
    }
}

/// Parse parameters from `bytes`. `None` if the magic or version is wrong, or
/// the slice is too short.
pub fn load(bytes: &[u8]) -> Option<[u32; PARAM_COUNT]> {
    if bytes.len() < 8 || bytes[0..4] != MAGIC {
        return None;
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let count = match version {
        1 => V1_PARAMS,
        2 => V2_PARAMS,
        3 => V3_PARAMS,
        4 => V4_PARAMS,
        5 => V5_PARAMS,
        6 => V6_PARAMS,
        VERSION => PARAM_COUNT,
        _ => return None,
    };
    if bytes.len() < 8 + 4 * count {
        return None;
    }
    let mut out = INFO.map(|info| info.default);
    for (i, slot) in out.iter_mut().take(count).enumerate() {
        *slot = u32::from_le_bytes(bytes[8 + 4 * i..12 + 4 * i].try_into().ok()?);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut params = [0u32; PARAM_COUNT];
        for (i, v) in params.iter_mut().enumerate() {
            *v = (i as u32) * 7 + 1;
        }
        let mut buf = [0u8; STATE_SIZE];
        save(&params, &mut buf);
        assert_eq!(load(&buf), Some(params));
    }

    #[test]
    fn a_version_1_state_loads_with_the_percussion_source_at_its_default() {
        // A state saved before the percussion source existed: sixteen values.
        let mut buf = Vec::from(MAGIC);
        buf.extend(1u32.to_le_bytes());
        for i in 0..V1_PARAMS as u32 {
            buf.extend((i + 1).to_le_bytes());
        }
        let got = load(&buf).expect("version 1 state rejected");
        for i in 0..V1_PARAMS {
            assert_eq!(got[i], i as u32 + 1);
        }
        assert_eq!(got[crate::params::PERC_SOURCE], INFO[crate::params::PERC_SOURCE].default);
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn a_version_2_state_loads_with_key_click_at_its_default() {
        let mut buf = Vec::from(MAGIC);
        buf.extend(2u32.to_le_bytes());
        for i in 0..V2_PARAMS as u32 {
            buf.extend((i + 1).to_le_bytes());
        }
        let got = load(&buf).expect("version 2 state rejected");
        for i in 0..V2_PARAMS {
            assert_eq!(got[i], i as u32 + 1);
        }
        assert_eq!(got[crate::params::KEY_CLICK], 3);
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn a_state_round_trips_the_generator_type() {
        let mut params = [0u32; PARAM_COUNT];
        params[crate::params::GENERATOR] = 1;
        let mut buf = [0u8; STATE_SIZE];
        save(&params, &mut buf);
        assert_eq!(load(&buf), Some(params));
        // The version is the one the format writes.
        assert_eq!(u32::from_le_bytes(buf[4..8].try_into().unwrap()), VERSION);
    }

    #[test]
    fn a_version_3_state_loads_with_the_generator_and_voicing_at_their_defaults() {
        // A state saved before the generator type and voicing choice
        // existed: eighteen values.
        let mut buf = Vec::from(MAGIC);
        buf.extend(3u32.to_le_bytes());
        for i in 0..V3_PARAMS as u32 {
            buf.extend((i + 1).to_le_bytes());
        }
        let got = load(&buf).expect("version 3 state rejected");
        for i in 0..V3_PARAMS {
            assert_eq!(got[i], i as u32 + 1);
        }
        assert_eq!(got[crate::params::VOICING], INFO[crate::params::VOICING].default);
        assert_eq!(got[crate::params::VOICING], 0);
        assert_eq!(got[crate::params::GENERATOR], 0);
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn a_version_4_state_loads_with_out_of_range_at_its_default() {
        // A state saved before the out-of-range mode existed: twenty values.
        // The parameter it lacks loads at Extend, the Voicing default.
        let mut buf = Vec::from(MAGIC);
        buf.extend(4u32.to_le_bytes());
        for i in 0..V4_PARAMS as u32 {
            buf.extend((i + 1).to_le_bytes());
        }
        let got = load(&buf).expect("version 4 state rejected");
        for i in 0..V4_PARAMS {
            assert_eq!(got[i], i as u32 + 1);
        }
        assert_eq!(got[crate::params::OUT_OF_RANGE], INFO[crate::params::OUT_OF_RANGE].default);
        assert_eq!(got[crate::params::OUT_OF_RANGE], 0);
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn a_version_5_state_loads_with_robbing_depth_at_its_default() {
        // A state saved before the loudness robbing depth existed: twenty-one
        // values. The parameter it lacks loads at -9 dB, the curve as setBfree
        // has it, not at 0 (off).
        let mut buf = Vec::from(MAGIC);
        buf.extend(5u32.to_le_bytes());
        for i in 0..V5_PARAMS as u32 {
            buf.extend((i + 1).to_le_bytes());
        }
        let got = load(&buf).expect("version 5 state rejected");
        for i in 0..V5_PARAMS {
            assert_eq!(got[i], i as u32 + 1);
        }
        assert_eq!(got[crate::params::ROBBING_DEPTH], INFO[crate::params::ROBBING_DEPTH].default);
        assert_eq!(got[crate::params::ROBBING_DEPTH], (-9_000_000i32) as u32);
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn a_version_6_state_loads_with_the_percussion_settings_at_their_defaults() {
        // A state saved before the percussion 1' cancel and drawbar drop
        // existed: twenty-two values. The two parameters it lacks load at On
        // and -3 dB, today's behavior and the documented default, not at Off
        // and 0 dB.
        let mut buf = Vec::from(MAGIC);
        buf.extend(6u32.to_le_bytes());
        for i in 0..V6_PARAMS as u32 {
            buf.extend((i + 1).to_le_bytes());
        }
        let got = load(&buf).expect("version 6 state rejected");
        for i in 0..V6_PARAMS {
            assert_eq!(got[i], i as u32 + 1);
        }
        assert_eq!(got[crate::params::PERC_CANCEL], INFO[crate::params::PERC_CANCEL].default);
        assert_eq!(got[crate::params::PERC_CANCEL], 1);
        assert_eq!(got[crate::params::PERC_DROP], INFO[crate::params::PERC_DROP].default);
        assert_eq!(got[crate::params::PERC_DROP], (-3_000_000i32) as u32);
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn rejects_bad_magic_and_version() {
        let mut buf = [0u8; STATE_SIZE];
        save(&[0; PARAM_COUNT], &mut buf);
        buf[0] = b'X';
        assert_eq!(load(&buf), None);
        buf[0] = b'O';
        buf[4] = (VERSION + 1) as u8;
        assert_eq!(load(&buf), None);
        assert_eq!(load(&buf[..STATE_SIZE - 1]), None);
    }
}