//! Shaping filters (plugin host design PH§6.3 row "Shaping filter"): an entry that the pipeline runs on a command's
//! output. The pipeline keeps the eligibility rules, the result marker and the store call (PH§6.1); a filter gives
//! only a shorter view, or no change.

use super::clean;

/// One filter of the pipeline: a core filter or a plugin filter.
pub trait Filter {
    /// The name of the filter in the `<steps>` list of the shaped marker and in the `trims.shaper` column.
    fn name(&self) -> &str;
    /// Whether the filter shapes the output of `command`.
    fn matches(&mut self, command: &str) -> bool;
    /// A shorter view of `output`, or `None` for no change.
    fn shape(&mut self, command: &str, output: &str) -> Option<String>;
}

/// The filters that changed the text, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filtered {
    /// The name of each filter that changed the text.
    pub names: Vec<String>,
    /// A filter made the last change: no kind view came after it.
    pub last: bool,
}

impl Filtered {
    /// The bytes that the names add to the shaped marker: each name with its `, `.
    pub fn marker_bytes(&self) -> usize {
        self.names.iter().map(|n| n.len() + 2).sum()
    }
}

/// Runs each filter that matches `command` on `text`, in order; each sees the text of the one before. A view is used
/// only when it is shorter than the text it replaces, after the escape removal of the clean step (O§7.4): a filter's
/// text gets the scrub of today's shaping output. `None` when no filter changed the text.
pub fn apply(command: &str, text: &str, filters: &mut [&mut dyn Filter]) -> Option<(String, Vec<String>)> {
    let mut out: Option<String> = None;
    let mut names = Vec::new();
    for f in filters.iter_mut() {
        if !f.matches(command) {
            continue;
        }
        let current = out.as_deref().unwrap_or(text);
        let Some(view) = f.shape(command, current) else { continue };
        let view = clean::clean(&view, true).map_or(view, |(t, _)| t);
        if view.len() < current.len() {
            names.push(f.name().to_string());
            out = Some(view);
        }
    }
    out.map(|t| (t, names))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed {
        name: &'static str,
        prefix: &'static str,
        view: Option<&'static str>,
        calls: usize,
    }

    impl Filter for Fixed {
        fn name(&self) -> &str {
            self.name
        }
        fn matches(&mut self, command: &str) -> bool {
            command.starts_with(self.prefix)
        }
        fn shape(&mut self, _: &str, _: &str) -> Option<String> {
            self.calls += 1;
            self.view.map(str::to_string)
        }
    }

    fn fixed(name: &'static str, prefix: &'static str, view: Option<&'static str>) -> Fixed {
        Fixed { name, prefix, view, calls: 0 }
    }

    #[test]
    fn no_filter_is_no_change() {
        assert_eq!(apply("make", "text", &mut []), None);
    }

    #[test]
    fn a_filter_that_does_not_match_is_not_called() {
        let mut f = fixed("f", "cargo", Some("x"));
        assert_eq!(apply("make all", "long text", &mut [&mut f]), None);
        assert_eq!(f.calls, 0);
    }

    #[test]
    fn a_view_that_is_not_shorter_is_no_change() {
        let mut f = fixed("f", "", Some("same text"));
        let mut g = fixed("g", "", Some("longer text here"));
        assert_eq!(apply("make", "same text", &mut [&mut f, &mut g]), None);
    }

    #[test]
    fn filters_run_in_order_and_each_sees_the_text_before() {
        let mut f = fixed("f", "", Some("\x1b[31mshort\x1b[0m"));
        let mut g = fixed("g", "", None);
        let mut h = fixed("h", "", Some("s"));
        let got = apply("make", "a long output", &mut [&mut f, &mut g, &mut h]);
        assert_eq!(got, Some(("s".to_string(), vec!["f".to_string(), "h".to_string()])));
        assert_eq!(g.calls, 1);
    }

    #[test]
    fn a_view_gets_the_escape_removal_of_the_clean_step() {
        let mut f = fixed("f", "", Some("\x1b[31mred\x1b[0m\r\nline"));
        let got = apply("make", "a long output text", &mut [&mut f]).unwrap();
        assert_eq!(got.0, "red\r\nline");
    }
}
