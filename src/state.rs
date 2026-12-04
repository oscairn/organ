//! Versioned state format.
//!
//! The bytes are `b"ORG1"` followed by a little-endian `u32` version and one
//! little-endian `u32` per parameter. The format is fixed-size and
//! independent of CPU architecture, so a state saved on one machine loads on
//! another. Loading a state with a bad magic or an unknown version fails.

use crate::params::PARAM_COUNT;

pub const MAGIC: [u8; 4] = *b"ORG1";
pub const VERSION: u32 = 2;
pub const STATE_SIZE: usize = 4 + 4 + 4 * PARAM_COUNT;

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
    if bytes.len() < STATE_SIZE {
        return None;
    }
    if bytes[0..4] != MAGIC {
        return None;
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    if version != VERSION {
        return None;
    }
    let mut out = [0u32; PARAM_COUNT];
    for (i, slot) in out.iter_mut().enumerate() {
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