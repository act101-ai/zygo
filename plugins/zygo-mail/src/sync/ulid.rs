//! The ULID of a message (S§8.5): 128 bits, 48 of time in ms then 80 random, written as 26 Crockford base-32
//! characters. The form and the order are those of the crate `ulid` that the core uses.

use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

/// The Crockford base-32 alphabet.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A ULID; the order is the order of the value (time first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ulid(pub u128);

/// Why a text is not a ULID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeError;

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a ULID")
    }
}

impl std::error::Error for DecodeError {}

impl Ulid {
    /// The ULID of `ms` and the low 80 bits of `random`.
    pub fn from_parts(ms: u64, random: u128) -> Ulid {
        Ulid((u128::from(ms & ((1 << 48) - 1)) << 80) | (random & ((1 << 80) - 1)))
    }

    /// A new ULID of the time `t` with 80 random bits.
    pub fn from_datetime(t: SystemTime) -> Ulid {
        let ms = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        Ulid::from_parts(ms, random80())
    }

    /// The 26 characters: case is folded, and `I`, `L` (as 1) and `O` (as 0) are read as the crate `ulid` reads
    /// them; a value past 128 bits is an error.
    pub fn from_string(s: &str) -> Result<Ulid, DecodeError> {
        let b = s.as_bytes();
        if b.len() != 26 {
            return Err(DecodeError);
        }
        let mut v: u128 = 0;
        for (i, c) in b.iter().enumerate() {
            let d = value(*c).ok_or(DecodeError)?;
            if i == 0 && d > 7 {
                return Err(DecodeError);
            }
            v = (v << 5) | u128::from(d);
        }
        Ok(Ulid(v))
    }
}

/// The value of one character of the crate `ulid`'s decoder.
fn value(c: u8) -> Option<u8> {
    let c = c.to_ascii_uppercase();
    match c {
        b'O' => Some(0),
        b'I' | b'L' => Some(1),
        _ => ALPHABET.iter().position(|a| *a == c).map(|p| p as u8),
    }
}

impl fmt::Display for Ulid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = [0u8; 26];
        for (i, o) in out.iter_mut().enumerate() {
            let shift = 5 * (25 - i);
            *o = ALPHABET[((self.0 >> shift) & 0x1f) as usize];
        }
        f.write_str(std::str::from_utf8(&out).expect("ASCII"))
    }
}

impl FromStr for Ulid {
    type Err = DecodeError;
    fn from_str(s: &str) -> Result<Ulid, DecodeError> {
        Ulid::from_string(s)
    }
}

/// 80 random bits (WASI random, through the random keys of `RandomState`).
fn random80() -> u128 {
    use std::hash::{BuildHasher, Hasher};
    let mut a = std::collections::hash_map::RandomState::new().build_hasher();
    a.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    let mut b = std::collections::hash_map::RandomState::new().build_hasher();
    b.write_u64(a.finish());
    ((u128::from(a.finish()) << 64) | u128::from(b.finish())) & ((1 << 80) - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips_and_orders_by_time() {
        let u = Ulid::from_parts(1_700_000_000_000, 0x1234_5678_9abc_def0_1234);
        let s = u.to_string();
        assert_eq!(s.len(), 26);
        assert_eq!(Ulid::from_string(&s), Ok(u));
        assert!(Ulid::from_parts(1, u128::MAX) < Ulid::from_parts(2, 0));
        assert_eq!(Ulid::from_string("01ARZ3NDEKTSV4RRFFQ69G5FAV").map(|u| u.to_string()), Ok("01ARZ3NDEKTSV4RRFFQ69G5FAV".into()));
        assert_eq!(Ulid::from_string("81ARZ3NDEKTSV4RRFFQ69G5FAV"), Err(DecodeError));
        assert_eq!(Ulid::from_string("01ARZ3NDEKTSV4RRFFQ69G5FA"), Err(DecodeError));
        assert_eq!(Ulid::from_string("01ARZ3NDEKTSV4RRFFQ69G5FA!"), Err(DecodeError));
    }
}
