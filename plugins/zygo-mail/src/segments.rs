//! The line 1 segments `name` and `mail` (M§9a). The reply is the runs `[[slot, text]]` of the frame
//! (`zygo_hooks::statusline::plugins::moved_runs`). The frame keeps the coupled rule of `name`: it hides the name
//! while the `worktree` segment shows the same name (SL§6.1 rule 6, M§13 #11).

use serde_json::Value;
use unicode_width::UnicodeWidthChar;

use crate::text::esc;

/// The cells of the member name (`MEMBER_CELLS`).
const MEMBER_CELLS: usize = 32;
/// The mark of a cut text (AU19).
const TRUNCATION: &str = "…";
/// The mail icon, the same in the Nerd and the plain set.
const MAIL_ICON: &str = "\u{2709}";

fn char_cells(c: char) -> usize {
    match c as u32 {
        0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD => 2,
        _ => c.width().unwrap_or(0),
    }
}

fn cells(s: &str) -> usize {
    s.chars().map(char_cells).sum()
}

/// `s` when it has at most `max` cells; else its first cells and `…`, `max` cells at most (AU19).
fn truncate(s: &str, max: usize) -> String {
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

/// The runs of the segment `name` for the status payload `status` (JSON text), as JSON text; `None` when the segment
/// is absent.
pub fn render(name: &str, status: &str) -> Option<String> {
    let v: Value = serde_json::from_str(status).ok()?;
    let v = v.as_object()?;
    let runs: Vec<(&str, String)> = match name {
        "name" => {
            let n = v.get("member_name")?.as_str().filter(|s| !s.is_empty())?;
            vec![("name", truncate(&esc(n), MEMBER_CELLS))]
        }
        "mail" => {
            let n = v.get("unread")?.as_u64().filter(|&n| n >= 1)?;
            let count = if n > 99 { "99+".to_string() } else { n.to_string() };
            vec![("mail", format!("{MAIL_ICON} {count}"))]
        }
        _ => return None,
    };
    serde_json::to_string(&runs).ok()
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn name_and_mail_runs() {
        assert_eq!(render("name", r#"{"member_name":"elena"}"#).as_deref(), Some(r#"[["name","elena"]]"#));
        assert_eq!(render("name", r#"{"member_name":""}"#), None);
        assert_eq!(render("name", r#"{"member_name":null}"#), None);
        let long = "a".repeat(40);
        let r = render("name", &format!(r#"{{"member_name":"{long}"}}"#)).unwrap();
        assert!(r.contains(&format!("{}…", "a".repeat(31))), "{r}");
        assert_eq!(render("mail", r#"{"unread":0}"#), None);
        assert_eq!(render("mail", r#"{"unread":3}"#).as_deref(), Some("[[\"mail\",\"\u{2709} 3\"]]"));
        assert_eq!(render("mail", r#"{"unread":100}"#).as_deref(), Some("[[\"mail\",\"\u{2709} 99+\"]]"));
        assert_eq!(render("other", "{}"), None);
        assert_eq!(render("mail", "["), None);
    }
}
