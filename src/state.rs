//! Versioned state format.
//!
//! The bytes are `b"ORG1"` followed by a little-endian `u32` version and one
//! little-endian `u32` per parameter, then (from version 8) the voicing
//! model's id: a little-endian `u32` byte count and that many bytes of UTF-8,
//! at most `MAX_ID` (oscairn/organ#2), and (from version 9) the model's
//! SHA-256 as the host listed it, in the same form, at most `MAX_SHA` bytes and
//! empty when it was listed without one (oscairn/organ#37). The format is independent of CPU
//! architecture, so a state saved on one machine loads on another. Loading a
//! state with a bad magic, an unknown version or a bad id fails.
//!
//! Version 1 has the first sixteen parameters (no percussion source), version
//! 2 the first seventeen (no Key Click), version 3 the first eighteen (no
//! generator type or voicing choice), version 4 the first twenty (no
//! out-of-range mode), version 5 the first twenty-one (no loudness robbing
//! depth) and version 6 the first twenty-two (no percussion 1' cancel or
//! drawbar drop) and version 7 the first twenty-four, with no voicing model
//! (it loads as the built-in model); each loads with the parameters it lacks at
//! their defaults
//! (Key Click at 3, Out of Range at Extend, Robbing Depth at -9, Percussion
//! 1' Cancel at On, Percussion Drawbar Drop at -3 dB), so an older state comes
//! up as the tonewheel organ.

use crate::params::{INFO, PARAM_COUNT};

pub const MAGIC: [u8; 4] = *b"ORG1";
pub const VERSION: u32 = 10;
/// The longest model id a state holds (`model.rs` allows 128 bytes).
pub const MAX_ID: usize = 128;
/// The longest model hash a state holds: 64 hex digits.
pub const MAX_SHA: usize = 64;
/// The largest state: the parameters (including the retired slot 24 word and
/// overdrive/rotary params in version 10), the longest id and the longest hash.
pub const MAX_STATE_SIZE: usize = 4 + 4 + 4 * V10_PARAMS + 4 + MAX_ID + 4 + MAX_SHA;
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
/// Parameters in a version 7 state (no voicing model).
const V7_PARAMS: usize = 24;
/// Parameter words in a version 8 or 9 state: 25 parameters (including the
/// hidden compatibility parameter 24, `TONEWHEEL_MODEL`).
pub const V8_PARAMS: usize = 25;
/// Parameter words in a version 10 state: all 28 parameters (adds Overdrive,
/// Rotary Speaker, Rotary Speed).
pub const V10_PARAMS: usize = 28;

/// Serialize the parameters and the voicing model's id (at most `MAX_ID`
/// bytes; a longer one is cut at a character boundary) and hash (at most
/// `MAX_SHA`, cut the same way).
pub fn save(params: &[u32; PARAM_COUNT], model: &str, sha256: &str) -> Vec<u8> {
    let cut = |s: &str, max: usize| {
        let mut n = s.len().min(max);
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        s.as_bytes()[..n].to_vec()
    };
    let id = cut(model, MAX_ID);
    let sha = cut(sha256, MAX_SHA);
    let mut out = Vec::with_capacity(MAX_STATE_SIZE);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    for &v in params {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(id.len() as u32).to_le_bytes());
    out.extend_from_slice(&id);
    out.extend_from_slice(&(sha.len() as u32).to_le_bytes());
    out.extend_from_slice(&sha);
    out
}

/// The model a state names: its id and the hash it was saved with (empty
/// from a state older than version 9).
pub type SavedModel = (String, String);

/// Parse the parameters and the voicing model from `bytes`. The model is
/// `None` for a state older than version 8. `None` if the magic or version is
/// wrong, the slice is too short, or the id or hash is too long or not UTF-8.
pub fn load(bytes: &[u8]) -> Option<([u32; PARAM_COUNT], Option<SavedModel>)> {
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
        7 => V7_PARAMS,
        8 | 9 => V8_PARAMS,
        VERSION => V10_PARAMS,
        _ => return None,
    };
    if bytes.len() < 8 + 4 * count {
        return None;
    }
    let mut out = INFO.map(|info| info.default);
    for (i, slot) in out.iter_mut().take(count.min(PARAM_COUNT)).enumerate() {
        *slot = u32::from_le_bytes(bytes[8 + 4 * i..12 + 4 * i].try_into().ok()?);
    }
    if version < 8 {
        return Some((out, None));
    }
    let at = 8 + 4 * count;
    let len = u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
    if len > MAX_ID {
        return None;
    }
    let id = std::str::from_utf8(bytes.get(at + 4..at + 4 + len)?)
        .ok()?
        .to_string();
    if version == 8 {
        return Some((out, Some((id, String::new()))));
    }
    let at = at + 4 + len;
    let len = u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
    if len > MAX_SHA {
        return None;
    }
    let sha = std::str::from_utf8(bytes.get(at + 4..at + 4 + len)?)
        .ok()?
        .to_string();
    Some((out, Some((id, sha))))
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
        let buf = save(&params, "org.oscairn.organ.hammond-b3", "ab12");
        assert_eq!(
            load(&buf),
            Some((
                params,
                Some((
                    "org.oscairn.organ.hammond-b3".to_string(),
                    "ab12".to_string()
                ))
            ))
        );
        assert!(buf.len() <= MAX_STATE_SIZE);
    }

    #[test]
    fn a_version_1_state_loads_with_the_percussion_source_at_its_default() {
        // A state saved before the percussion source existed: sixteen values.
        let mut buf = Vec::from(MAGIC);
        buf.extend(1u32.to_le_bytes());
        for i in 0..V1_PARAMS as u32 {
            buf.extend((i + 1).to_le_bytes());
        }
        let (got, _id) = load(&buf).expect("version 1 state rejected");
        for (i, &g) in got[..V1_PARAMS].iter().enumerate() {
            assert_eq!(g, i as u32 + 1);
        }
        assert_eq!(
            got[crate::params::PERC_SOURCE],
            INFO[crate::params::PERC_SOURCE].default
        );
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn a_version_2_state_loads_with_key_click_at_its_default() {
        let mut buf = Vec::from(MAGIC);
        buf.extend(2u32.to_le_bytes());
        for i in 0..V2_PARAMS as u32 {
            buf.extend((i + 1).to_le_bytes());
        }
        let (got, _id) = load(&buf).expect("version 2 state rejected");
        for (i, &g) in got[..V2_PARAMS].iter().enumerate() {
            assert_eq!(g, i as u32 + 1);
        }
        assert_eq!(got[crate::params::KEY_CLICK], 3);
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn a_state_round_trips_the_generator_type() {
        let mut params = [0u32; PARAM_COUNT];
        params[crate::params::GENERATOR] = 1;
        let buf = save(&params, "", "");
        assert_eq!(
            load(&buf),
            Some((params, Some((String::new(), String::new()))))
        );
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
        let (got, _id) = load(&buf).expect("version 3 state rejected");
        for (i, &g) in got[..V3_PARAMS].iter().enumerate() {
            assert_eq!(g, i as u32 + 1);
        }
        assert_eq!(
            got[crate::params::VOICING],
            INFO[crate::params::VOICING].default
        );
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
        let (got, _id) = load(&buf).expect("version 4 state rejected");
        for (i, &g) in got[..V4_PARAMS].iter().enumerate() {
            assert_eq!(g, i as u32 + 1);
        }
        assert_eq!(
            got[crate::params::OUT_OF_RANGE],
            INFO[crate::params::OUT_OF_RANGE].default
        );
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
        let (got, _id) = load(&buf).expect("version 5 state rejected");
        for (i, &g) in got[..V5_PARAMS].iter().enumerate() {
            assert_eq!(g, i as u32 + 1);
        }
        assert_eq!(
            got[crate::params::ROBBING_DEPTH],
            INFO[crate::params::ROBBING_DEPTH].default
        );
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
        let (got, _id) = load(&buf).expect("version 6 state rejected");
        for (i, &g) in got[..V6_PARAMS].iter().enumerate() {
            assert_eq!(g, i as u32 + 1);
        }
        assert_eq!(
            got[crate::params::PERC_CANCEL],
            INFO[crate::params::PERC_CANCEL].default
        );
        assert_eq!(got[crate::params::PERC_CANCEL], 1);
        assert_eq!(
            got[crate::params::PERC_DROP],
            INFO[crate::params::PERC_DROP].default
        );
        assert_eq!(got[crate::params::PERC_DROP], (-3_000_000i32) as u32);
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn rejects_bad_magic_and_version() {
        let mut buf = save(&[0; PARAM_COUNT], "a", "");
        buf[0] = b'X';
        assert_eq!(load(&buf), None);
        buf[0] = b'O';
        buf[4] = (VERSION + 1) as u8;
        assert_eq!(load(&buf), None);
        buf[4] = VERSION as u8;
        assert!(load(&buf).is_some());
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn a_version_7_state_loads_as_the_built_in_model() {
        // Twenty-four values and no id.
        let mut buf = Vec::from(MAGIC);
        buf.extend(7u32.to_le_bytes());
        for i in 0..V7_PARAMS as u32 {
            buf.extend((i + 1).to_le_bytes());
        }
        let (got, id) = load(&buf).expect("version 7 state rejected");
        assert_eq!(id, None);
        for (i, &g) in got[..V7_PARAMS].iter().enumerate() {
            assert_eq!(g, i as u32 + 1);
        }
        assert_eq!(load(&buf[..buf.len() - 1]), None);
    }

    #[test]
    fn a_bad_model_id_is_refused_and_a_long_one_is_cut() {
        let good = save(&[0; PARAM_COUNT], "abc", "");
        let at = 8 + 4 * V10_PARAMS;
        let mut long = good.clone();
        long[at..at + 4].copy_from_slice(&(MAX_ID as u32 + 1).to_le_bytes());
        long.extend(vec![b'a'; MAX_ID]);
        assert_eq!(load(&long), None, "an id longer than MAX_ID");
        let mut bad = good.clone();
        bad[at + 4] = 0xFF;
        assert_eq!(load(&bad), None, "an id that is not UTF-8");
        let mut short = good;
        short[at..at + 4].copy_from_slice(&4u32.to_le_bytes());
        assert_eq!(load(&short), None, "an id longer than the bytes");
        let cut = save(&[0; PARAM_COUNT], &"é".repeat(MAX_ID), "");
        assert_eq!(load(&cut).unwrap().1.unwrap().0.len(), MAX_ID);
    }

    #[test]
    fn a_version_8_state_loads_with_its_id_and_no_hash() {
        // The 0.1.x layout: 25 parameter words (including hidden compat param 24) and an id, nothing after it.
        let mut buf = Vec::from(MAGIC);
        buf.extend(8u32.to_le_bytes());
        for i in 0..V8_PARAMS {
            let v = if i == crate::params::TONEWHEEL_MODEL {
                3u32
            } else {
                0u32
            };
            buf.extend(v.to_le_bytes());
        }
        let id = b"org.oscairn.organ.setbfree";
        buf.extend((id.len() as u32).to_le_bytes());
        buf.extend_from_slice(id);
        let (got, model) = load(&buf).expect("version 8 state rejected");
        assert_eq!(got[crate::params::TONEWHEEL_MODEL], 3);
        assert_eq!(
            model,
            Some(("org.oscairn.organ.setbfree".to_string(), String::new()))
        );
    }

    #[test]
    fn a_bad_model_hash_is_refused() {
        let good = save(&[0; PARAM_COUNT], "a", "ff");
        let at = good.len() - 4 - 2;
        let mut long = good.clone();
        long[at..at + 4].copy_from_slice(&(MAX_SHA as u32 + 1).to_le_bytes());
        long.extend(vec![b'a'; MAX_SHA]);
        assert_eq!(load(&long), None, "a hash longer than MAX_SHA");
        assert_eq!(
            load(&good[..good.len() - 1]),
            None,
            "a hash longer than the bytes"
        );
    }
}
