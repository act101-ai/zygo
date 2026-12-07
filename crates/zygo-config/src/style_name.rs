//! The style name of the plugin sources design (PS-D10): the one place that parses or builds its form.

/// The form text of the `config check` message (PS§6.8).
pub const FORM: &str = "<marketplace>:<plugin> or <marketplace>:<plugin>:<style>";

/// A style name: `<marketplace>:<plugin>` (short form, `style` is `None`) or `<marketplace>:<plugin>:<style>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleName {
    pub marketplace: String,
    pub plugin: String,
    pub style: Option<String>,
}

/// The plugin-name rule of `zygo_plugins::check::valid_name` (plan R5): 1-64 of `[a-z0-9-]`, no leading,
/// trailing or double `-`. `zygo-plugins` test `choose_name_rule_matches_valid_name` keeps the two equal.
fn name_ok(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
}

impl StyleName {
    /// `<m>:<p>` (short) or `<m>:<p>:<style>` (long); the style part is 1-64 bytes with no control character.
    /// A legacy id (`act101:<moved plugin>`, MK§6.8) reads as the id of the marketplace `zygo` (`legacy::alias`).
    pub fn parse(s: &str) -> Option<StyleName> {
        let s = crate::legacy::alias(s);
        let mut it = s.splitn(3, ':');
        let (m, p) = (it.next()?, it.next()?);
        if !name_ok(m) || !name_ok(p) {
            return None;
        }
        let style = match it.next() {
            None => None,
            Some(t) if (1..=64).contains(&t.len()) && !t.chars().any(char::is_control) => Some(t.to_string()),
            Some(_) => return None,
        };
        Some(StyleName { marketplace: m.into(), plugin: p.into(), style })
    }
}

impl std::fmt::Display for StyleName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.style {
            None => write!(f, "{}:{}", self.marketplace, self.plugin),
            Some(s) => write!(f, "{}:{}:{}", self.marketplace, self.plugin, s),
        }
    }
}

/// The `outputStyle` value of a style (PS-D10, PP1 verified on Claude Code 2.1.332): `<plugin name>:<style>`.
pub fn client_value(plugin: &str, style: &str) -> String {
    format!("{plugin}:{style}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accepted() -> Vec<String> {
        vec!["zygo:structured-dialog".into(), "team:two:a".into(), "m:p:Fancy Style".into(), "m:p:a:b".into(), format!("m:p:{}", "s".repeat(64))]
    }

    #[test]
    fn style_name_parse_accepts_the_two_forms() {
        let n = StyleName::parse("zygo:structured-dialog").unwrap();
        assert_eq!(n, StyleName { marketplace: "zygo".into(), plugin: "structured-dialog".into(), style: None });
        // MK§6.8: a legacy id reads through the alias.
        assert_eq!(StyleName::parse("act101:structured-dialog"), Some(n));
        assert_eq!(StyleName::parse("act101:act101").unwrap().marketplace, "act101");
        assert_eq!(StyleName::parse("team:two:a").unwrap().style.as_deref(), Some("a"));
        assert_eq!(StyleName::parse("m:p:Fancy Style").unwrap().style.as_deref(), Some("Fancy Style"));
        assert_eq!(StyleName::parse("m:p:a:b").unwrap().style.as_deref(), Some("a:b"));
        let long = "s".repeat(64);
        assert_eq!(StyleName::parse(&format!("m:p:{long}")).unwrap().style, Some(long));
    }

    #[test]
    fn style_name_parse_refuses_each_rule() {
        let long_name = format!("m:{}", "p".repeat(65));
        let long_style = format!("m:p:{}", "s".repeat(65));
        for s in [
            "",
            "none",
            "act101",
            ":p",
            "m:",
            "M:p",
            "m:-p",
            "m:p-",
            "m:a--b",
            "m.x:p",
            long_name.as_str(),
            "m:p:",
            long_style.as_str(),
            "m:p:a\u{7}b",
            "m:p:a\nb",
            "m:p\u{1b}:s",
        ] {
            assert_eq!(StyleName::parse(s), None, "{s:?}");
        }
    }

    #[test]
    fn style_name_display_is_the_text_as_written() {
        for s in accepted() {
            assert_eq!(StyleName::parse(&s).unwrap().to_string(), s);
        }
    }

    #[test]
    fn style_name_client_value_is_plugin_colon_style() {
        assert_eq!(client_value("structured-dialog", "structured-dialog"), "structured-dialog:structured-dialog");
        assert_eq!(client_value("acme", "a"), "acme:a");
    }
}
