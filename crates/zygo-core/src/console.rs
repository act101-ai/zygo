//! Cross-platform console byte decoding (design.md §4.5, D13).
//!
//! Converts raw subprocess or stored-result bytes to UTF-8 text:
//! 1. Valid UTF-8 borrows unchanged with zero allocation on every OS.
//! 2. Invalid UTF-8 on Windows decodes using the active OEM code page (`GetOEMCP`),
//!    falling back to the active ANSI code page (`GetACP`), then UTF-8 lossy replacement.
//! 3. Invalid UTF-8 on non-Windows targets falls back to UTF-8 lossy replacement.

use std::borrow::Cow;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetOEMCP() -> u32;
    fn GetACP() -> u32;
}

#[cfg(windows)]
fn active_codepages() -> (u32, u32) {
    // SAFETY: `GetOEMCP` and `GetACP` take no pointers and return process/system code-page identifiers.
    unsafe { (GetOEMCP(), GetACP()) }
}

/// High-byte (`0x80..=0xFF`) Unicode mappings for IBM OEM CP437.
#[rustfmt::skip]
const CP437_HIGH: [char; 128] = [
    '\u{00C7}', '\u{00FC}', '\u{00E9}', '\u{00E2}', '\u{00E4}', '\u{00E0}', '\u{00E5}', '\u{00E7}',
    '\u{00EA}', '\u{00EB}', '\u{00E8}', '\u{00EF}', '\u{00EE}', '\u{00EC}', '\u{00C4}', '\u{00C5}',
    '\u{00C9}', '\u{00E6}', '\u{00C6}', '\u{00F4}', '\u{00F6}', '\u{00F2}', '\u{00FB}', '\u{00F9}',
    '\u{00FF}', '\u{00D6}', '\u{00DC}', '\u{00A2}', '\u{00A3}', '\u{00A5}', '\u{20A7}', '\u{0192}',
    '\u{00E1}', '\u{00ED}', '\u{00F3}', '\u{00FA}', '\u{00F1}', '\u{00D1}', '\u{00AA}', '\u{00BA}',
    '\u{00BF}', '\u{2310}', '\u{00AC}', '\u{00BD}', '\u{00BC}', '\u{00A1}', '\u{00AB}', '\u{00BB}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{2561}', '\u{2562}', '\u{2556}',
    '\u{2555}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255D}', '\u{255C}', '\u{255B}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252C}', '\u{251C}', '\u{2500}', '\u{253C}', '\u{255E}', '\u{255F}',
    '\u{255A}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256C}', '\u{2567}',
    '\u{2568}', '\u{2564}', '\u{2565}', '\u{2559}', '\u{2558}', '\u{2552}', '\u{2553}', '\u{256B}',
    '\u{256A}', '\u{2518}', '\u{250C}', '\u{2588}', '\u{2584}', '\u{258C}', '\u{2590}', '\u{2580}',
    '\u{03B1}', '\u{00DF}', '\u{0393}', '\u{03C0}', '\u{03A3}', '\u{03C3}', '\u{00B5}', '\u{03C4}',
    '\u{03A6}', '\u{0398}', '\u{03A9}', '\u{03B4}', '\u{221E}', '\u{03C6}', '\u{03B5}', '\u{2229}',
    '\u{2261}', '\u{00B1}', '\u{2265}', '\u{2264}', '\u{2320}', '\u{2321}', '\u{00F7}', '\u{2248}',
    '\u{00B0}', '\u{2219}', '\u{00B7}', '\u{221A}', '\u{207F}', '\u{00B2}', '\u{25A0}', '\u{00A0}',
];

/// High-byte (`0x80..=0xFF`) Unicode mappings for IBM OEM CP850.
#[rustfmt::skip]
const CP850_HIGH: [char; 128] = [
    '\u{00C7}', '\u{00FC}', '\u{00E9}', '\u{00E2}', '\u{00E4}', '\u{00E0}', '\u{00E5}', '\u{00E7}',
    '\u{00EA}', '\u{00EB}', '\u{00E8}', '\u{00EF}', '\u{00EE}', '\u{00EC}', '\u{00C4}', '\u{00C5}',
    '\u{00C9}', '\u{00E6}', '\u{00C6}', '\u{00F4}', '\u{00F6}', '\u{00F2}', '\u{00FB}', '\u{00F9}',
    '\u{00FF}', '\u{00D6}', '\u{00DC}', '\u{00F8}', '\u{00A3}', '\u{00D8}', '\u{00D7}', '\u{0192}',
    '\u{00E1}', '\u{00ED}', '\u{00F3}', '\u{00FA}', '\u{00F1}', '\u{00D1}', '\u{00AA}', '\u{00BA}',
    '\u{00BF}', '\u{00AE}', '\u{00AC}', '\u{00BD}', '\u{00BC}', '\u{00A1}', '\u{00AB}', '\u{00BB}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{00C1}', '\u{00C2}', '\u{00C0}',
    '\u{00A9}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255D}', '\u{00A2}', '\u{00A5}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252C}', '\u{251C}', '\u{2500}', '\u{253C}', '\u{00E3}', '\u{00C3}',
    '\u{255A}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256C}', '\u{00A4}',
    '\u{00F0}', '\u{00D0}', '\u{00CA}', '\u{00CB}', '\u{00C8}', '\u{0131}', '\u{00CD}', '\u{00CE}',
    '\u{00CF}', '\u{2518}', '\u{250C}', '\u{2588}', '\u{2584}', '\u{00A6}', '\u{00CC}', '\u{2580}',
    '\u{00D3}', '\u{00DF}', '\u{00D4}', '\u{00D2}', '\u{00F5}', '\u{00D5}', '\u{00B5}', '\u{00FE}',
    '\u{00DE}', '\u{00DA}', '\u{00DB}', '\u{00D9}', '\u{00FD}', '\u{00DD}', '\u{00AF}', '\u{00B4}',
    '\u{00AD}', '\u{00B1}', '\u{2017}', '\u{00BE}', '\u{00B6}', '\u{00A7}', '\u{00F7}', '\u{00B8}',
    '\u{00B0}', '\u{00A8}', '\u{00B7}', '\u{00B9}', '\u{00B3}', '\u{00B2}', '\u{25A0}', '\u{00A0}',
];

/// High-byte (`0x80..=0xFF`) Unicode mappings for IBM OEM CP852 (Latin 2).
#[rustfmt::skip]
const CP852_HIGH: [char; 128] = [
    '\u{00C7}', '\u{00FC}', '\u{00E9}', '\u{00E2}', '\u{00E4}', '\u{016F}', '\u{0107}', '\u{00E7}',
    '\u{0142}', '\u{00EB}', '\u{0150}', '\u{0151}', '\u{00EE}', '\u{0179}', '\u{00C4}', '\u{0106}',
    '\u{00C9}', '\u{0139}', '\u{013A}', '\u{00F4}', '\u{00F6}', '\u{013D}', '\u{013E}', '\u{015A}',
    '\u{015B}', '\u{00D6}', '\u{00DC}', '\u{0164}', '\u{0165}', '\u{0141}', '\u{00D7}', '\u{010D}',
    '\u{00E1}', '\u{00ED}', '\u{00F3}', '\u{00FA}', '\u{0104}', '\u{0105}', '\u{017D}', '\u{017E}',
    '\u{0118}', '\u{0119}', '\u{00AC}', '\u{017A}', '\u{010C}', '\u{015F}', '\u{00AB}', '\u{00BB}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{00C1}', '\u{00C2}', '\u{011A}',
    '\u{015E}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255D}', '\u{017B}', '\u{017C}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252C}', '\u{251C}', '\u{2500}', '\u{253C}', '\u{0102}', '\u{0103}',
    '\u{255A}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256C}', '\u{00A4}',
    '\u{0111}', '\u{0110}', '\u{010E}', '\u{00CB}', '\u{010F}', '\u{0147}', '\u{00CD}', '\u{00CE}',
    '\u{011B}', '\u{2518}', '\u{250C}', '\u{2588}', '\u{2584}', '\u{0162}', '\u{016E}', '\u{2580}',
    '\u{00D3}', '\u{00DF}', '\u{00D4}', '\u{0143}', '\u{0144}', '\u{0148}', '\u{0160}', '\u{0161}',
    '\u{0154}', '\u{00DA}', '\u{0155}', '\u{0170}', '\u{00FD}', '\u{00DD}', '\u{0163}', '\u{00B4}',
    '\u{00AD}', '\u{02DD}', '\u{02DB}', '\u{02C7}', '\u{02D8}', '\u{00A7}', '\u{00F7}', '\u{00B8}',
    '\u{00B0}', '\u{00A8}', '\u{02D9}', '\u{0171}', '\u{0158}', '\u{0159}', '\u{25A0}', '\u{00A0}',
];

/// High-byte (`0x80..=0xFF`) Unicode mappings for IBM OEM CP858 (CP850 with `€` at `0xD5`).
const CP858_HIGH: [char; 128] = {
    let mut table = CP850_HIGH;
    table[0xD5 - 0x80] = '\u{20AC}';
    table
};

fn decode_single_byte(bytes: &[u8], high: &[char; 128]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b < 0x80 {
            out.push(b as char);
        } else {
            out.push(high[(b - 0x80) as usize]);
        }
    }
    out
}

fn encoding_for_cp(cp: u32) -> Option<&'static encoding_rs::Encoding> {
    Some(match cp {
        866 => encoding_rs::IBM866,
        874 => encoding_rs::WINDOWS_874,
        932 => encoding_rs::SHIFT_JIS,
        936 => encoding_rs::GBK,
        949 => encoding_rs::EUC_KR,
        950 => encoding_rs::BIG5,
        1250 => encoding_rs::WINDOWS_1250,
        1251 => encoding_rs::WINDOWS_1251,
        1252 => encoding_rs::WINDOWS_1252,
        1253 => encoding_rs::WINDOWS_1253,
        1254 => encoding_rs::WINDOWS_1254,
        1255 => encoding_rs::WINDOWS_1255,
        1256 => encoding_rs::WINDOWS_1256,
        1257 => encoding_rs::WINDOWS_1257,
        1258 => encoding_rs::WINDOWS_1258,
        20866 => encoding_rs::KOI8_R,
        21866 => encoding_rs::KOI8_U,
        54936 => encoding_rs::GB18030,
        _ => return None,
    })
}

fn try_decode_clean(bytes: &[u8], cp: u32) -> Option<String> {
    let table = match cp {
        437 => Some(&CP437_HIGH),
        850 => Some(&CP850_HIGH),
        852 => Some(&CP852_HIGH),
        858 => Some(&CP858_HIGH),
        _ => None,
    };
    if let Some(high) = table {
        return Some(decode_single_byte(bytes, high));
    }
    let enc = encoding_for_cp(cp)?;
    let decoded = enc.decode_without_bom_handling_and_without_replacement(bytes)?.into_owned();
    if matches!(cp, 874 | 1250..=1258) && decoded.chars().any(|c| ('\u{0080}'..='\u{009F}').contains(&c)) {
        return None;
    }
    Some(decoded)
}

fn decode_non_utf8_with_codepages(bytes: &[u8], oem_cp: u32, ansi_cp: u32) -> String {
    if let Some(s) = try_decode_clean(bytes, oem_cp) {
        return s;
    }
    if ansi_cp != oem_cp
        && let Some(s) = try_decode_clean(bytes, ansi_cp)
    {
        return s;
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Decodes raw console/subprocess bytes to UTF-8 text, borrowing valid UTF-8 unchanged.
pub fn decode_console_bytes(bytes: &[u8]) -> Cow<'_, str> {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Cow::Borrowed(s);
    }
    #[cfg(windows)]
    {
        let (oem_cp, ansi_cp) = active_codepages();
        Cow::Owned(decode_non_utf8_with_codepages(bytes, oem_cp, ansi_cp))
    }
    #[cfg(not(windows))]
    {
        String::from_utf8_lossy(bytes)
    }
}

/// Decodes `bytes` as UTF-8 if valid, otherwise tries `oem_cp`, then `ansi_cp`,
/// and finally falls back to UTF-8 lossy replacement if neither code page maps cleanly.
pub fn decode_with_codepages(bytes: &[u8], oem_cp: u32, ansi_cp: u32) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_owned();
    }
    decode_non_utf8_with_codepages(bytes, oem_cp, ansi_cp)
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::{decode_console_bytes, decode_with_codepages};

    #[test]
    fn valid_utf8_borrows_with_zero_allocation() {
        let empty: &[u8] = b"";
        let empty_cow = decode_console_bytes(empty);
        assert!(matches!(empty_cow, Cow::Borrowed("")));

        let ascii = b"hello console\nline 2\t";
        let ascii_cow = decode_console_bytes(ascii);
        assert!(matches!(ascii_cow, Cow::Borrowed(_)));
        assert_eq!(ascii_cow.as_ptr(), ascii.as_ptr());

        let utf8 = "café 日本語 🦀".as_bytes();
        let utf8_cow = decode_console_bytes(utf8);
        assert!(matches!(utf8_cow, Cow::Borrowed(_)));
        assert_eq!(utf8_cow.as_ptr(), utf8.as_ptr());
        assert_eq!(&*utf8_cow, "café 日本語 🦀");

        assert_eq!(decode_with_codepages(utf8, 437, 1252), "café 日本語 🦀");
    }

    #[test]
    fn oem_code_pages_decode_accurately() {
        // CP437: box drawing + extended Latin + Greek/math
        let cp437 = b"box: \xda\xc4\xbf \x80\x82\xe1\xe6\xea";
        assert_eq!(decode_with_codepages(cp437, 437, 1252), "box: ┌─┐ ÇéßµΩ");

        // CP850: multilingual Latin 1 (0xD5 = dotless i 'ı')
        let cp850 = b"\x9b\x9d\xcf\xd5\xf5";
        assert_eq!(decode_with_codepages(cp850, 850, 1252), "øØ¤ı§");

        // CP852: Central European Latin 2
        let cp852 = b"\x86\x88\x9d\xa4\xa5\xe3\xe4";
        assert_eq!(decode_with_codepages(cp852, 852, 1250), "ćłŁĄąŃń");

        // CP858: CP850 with Euro sign at 0xD5
        let cp858 = b"\xd5\x9b\x9d";
        assert_eq!(decode_with_codepages(cp858, 858, 1252), "€øØ");

        // CP866: Cyrillic DOS OEM
        let cp866 = b"\x8f\xe0\xa8\xa2\xa5\xe2";
        assert_eq!(decode_with_codepages(cp866, 866, 1251), "Привет");
    }

    #[test]
    fn windows_ansi_code_pages_1250_through_1258_decode_accurately() {
        let cases: &[(u32, &[u8], &str)] = &[
            (1250, b"\xc8\xe6\x9e\x9a\xf0", "Čćžšđ"),
            (1251, b"\xcf\xf0\xe8\xe2\xe5\xf2", "Привет"),
            (1252, b"\x80\xe9\x97\x99", "€é—™"),
            (1253, b"\xc5\xeb\xeb\xdc\xe4\xe1", "Ελλάδα"),
            (1254, b"\xd0\xdd\xde\xf0\xfd\xfe", "ĞİŞğış"),
            (1255, b"\xf9\xec\xe5\xed", "שלום"),
            (1256, b"\xe3\xd1\xcd\xc8\xc7", "مرحبا"),
            (1257, b"\xc2\xe8\xe7\xec\xee\xed\xef\xf2", "Āčēģīķļņ"),
            (1258, b"\xd0\xfe", "Đ₫"),
        ];
        for &(cp, bytes, expected) in cases {
            assert_eq!(decode_with_codepages(bytes, 0, cp), expected, "ansi cp {cp}");
            assert_eq!(decode_with_codepages(bytes, cp, 0), expected, "oem cp {cp}");
        }
    }

    #[test]
    fn windows_dbcs_code_pages_decode_accurately() {
        // CP932: Shift-JIS (full-width kanji + half-width katakana)
        assert_eq!(decode_with_codepages(b"\x93\xfa\x96\x7b\x8c\xea\xb1\xb2", 932, 932), "日本語ｱｲ");
        // CP936: GBK / Windows-936 (including 0x80 Euro)
        assert_eq!(decode_with_codepages(b"\xd6\xd0\xce\xc4\x80", 936, 936), "中文€");
        // CP949: EUC-KR / Unified Hangul Code (including extended syllable '갂')
        assert_eq!(decode_with_codepages(b"\xc7\xd1\xb1\xb9\xbe\xee\x81\x41", 949, 949), "한국어갂");
        // CP950: Big5
        assert_eq!(decode_with_codepages(b"\xc1\x63\xc5\xe9", 950, 950), "繁體");
    }

    #[test]
    fn prefers_oem_and_falls_back_to_ansi_then_utf8_lossy() {
        // Both 437 and 1252 map 0x82 cleanly: OEM 437 ('é') wins over ANSI 1252 ('‚').
        assert_eq!(decode_with_codepages(b"\x82", 437, 1252), "é");

        // Unmapped OEM falls back to ANSI.
        assert_eq!(decode_with_codepages(b"\x80\xe9", 99999, 1252), "€é");

        // Invalid byte sequence under OEM (truncated 932 lead byte 0xE9) falls back to clean ANSI (1252 'é').
        assert_eq!(decode_with_codepages(b"\xe9", 932, 1252), "é");

        // Neither code page maps cleanly (unmapped CPs, UTF-8 CP on invalid UTF-8, or unmapped ANSI bytes).
        assert_eq!(decode_with_codepages(b"ok \xff bad", 0, 0), "ok \u{FFFD} bad");
        assert_eq!(decode_with_codepages(b"ok \xff bad", 99999, 88888), "ok \u{FFFD} bad");
        assert_eq!(decode_with_codepages(b"ok \xff bad", 65001, 65001), "ok \u{FFFD} bad");
        assert_eq!(decode_with_codepages(b"a\xc3\xa9\x81", 1252, 1252), "aé\u{FFFD}");
        assert_eq!(decode_with_codepages(b"x\xff", 1253, 1253), "x\u{FFFD}");
        assert_eq!(decode_with_codepages(b"x\xd9", 1255, 1255), "x\u{FFFD}");
        assert_eq!(decode_with_codepages(b"x\xa1", 1257, 1257), "x\u{FFFD}");

        #[cfg(not(windows))]
        {
            let invalid = b"ok \xff bad";
            let cow = decode_console_bytes(invalid);
            assert!(matches!(cow, Cow::Owned(_)));
            assert_eq!(&*cow, "ok \u{FFFD} bad");
        }
    }
}
