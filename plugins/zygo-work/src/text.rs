//! Text forms of the verb `plan` and of the line 2 segments: the escape of outside text (`zygo_core::esc`, H-C6), the
//! terminal cells of a text and the cut of AU19, as the frame counts them (`crates/zygo-hooks/src/statusline/render.rs`).

use unicode_width::UnicodeWidthChar;

/// The mark of a cut text (AU19).
pub const TRUNCATION: &str = "…";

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

/// The terminal cells of a character: Unicode East Asian width, and 2 for a private-use character (a Nerd Font
/// glyph), as the frame counts them (H§6.7).
fn char_cells(c: char) -> usize {
    match c as u32 {
        0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD => 2,
        _ => c.width().unwrap_or(0),
    }
}

/// The terminal cells of `s`.
pub fn cells(s: &str) -> usize {
    s.chars().map(char_cells).sum()
}

/// `s` when it has at most `max` cells; else its first cells and `…`, `max` cells at most (AU19).
pub fn truncate(s: &str, max: usize) -> String {
    if cells(s) <= max {
        return s.to_string();
    }
    let (mut out, mut used) = (String::new(), 0);
    for c in s.chars() {
        let w = char_cells(c);
        if used + w + 1 > max {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push_str(TRUNCATION);
    out
}
