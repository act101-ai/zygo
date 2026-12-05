//! Text helpers: the escape of outside text (`zygo_core::esc`), the ULID of a message and its RFC 3339 time.

/// Displayed text with `\n`, `\r`, `\t` and every other control, bidi or line-separator character escaped, so it
/// cannot forge a line (`zygo_core::text::esc`).
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if c.is_control()
                || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') =>
            {
                o.push_str(&format!("\\u{{{:02x}}}", c as u32));
            }
            c => o.push(c),
        }
    }
    o
}

/// The Crockford base 32 alphabet of a ULID.
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The ULID of the time `ms` (48 bits) and the random bits `random` (80 bits), as the `ulid` crate writes it.
pub fn ulid(ms: u64, random: u128) -> String {
    let v: u128 = (u128::from(ms & ((1 << 48) - 1)) << 80) | (random & ((1u128 << 80) - 1));
    (0..26).map(|i| CROCKFORD[((v >> (125 - 5 * i)) & 0x1f) as usize] as char).collect()
}

/// `secs` since the Unix epoch as RFC 3339 UTC in whole seconds (`2023-11-14T22:13:20Z`, the `sent_at` of M§5).
pub fn rfc3339(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // Civil from days (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_of_known_times() {
        assert_eq!(rfc3339(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_800_000_000), "2027-01-15T08:00:00Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn ulid_is_time_then_random() {
        assert_eq!(ulid(0, 0), "00000000000000000000000000");
        let u = ulid(1_700_000_000_000, 1);
        assert_eq!(u.len(), 26);
        assert!(u.ends_with("0000000000000001"), "{u}");
        // The time part of the `ulid` crate for 1_700_000_000_000 ms.
        assert_eq!(&u[..10], "01HF7YAT00");
        assert!(ulid(1, 0) < ulid(2, 0));
    }

    #[test]
    fn esc_escapes_controls_and_bidi() {
        assert_eq!(esc("a\nb\u{1b}c\u{202e}"), "a\\nb\\u{1b}c\\u{202e}");
    }
}
