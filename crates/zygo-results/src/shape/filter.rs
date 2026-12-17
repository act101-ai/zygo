//! Shaping filters (plugin host design PH§6.3 row "Shaping filter"): an entry that the pipeline runs on a command's
//! output. The pipeline keeps the eligibility rules, the result marker and the store call (PH§6.1); a filter gives
//! only a shorter view, or no change. The filters of the plugin `zygo-shaping` take the places of the core steps they
//! replaced (PH§6.1 row `zygo-shaping`, PH-20): [`PLACED`].

use std::sync::LazyLock;

use regex::Regex;

use super::clean;
use super::command::Runner;
use super::{Shaper, Step};

/// One filter of the pipeline: a core filter or a plugin filter.
pub trait Filter {
    /// The name of the filter in the `<steps>` list of the shaped marker and in the `trims.shaper` column.
    fn name(&self) -> &str;
    /// Whether the filter shapes the output of `command`.
    fn matches(&mut self, command: &str) -> bool;
    /// A shorter view of `output`, or `None` for no change.
    fn shape(&mut self, command: &str, output: &str) -> Option<String>;
    /// The plugin of the filter; empty for a filter of no plugin.
    fn plugin(&self) -> &str {
        ""
    }
}

/// The plugin of the default set whose filters replaced the dedup step and the runner views of the module `results`
/// (PH§6.1 row `zygo-shaping`).
pub const SHAPING_PLUGIN: &str = "zygo-shaping";

/// The place of a filter of [`SHAPING_PLUGIN`] in the pipeline (O§7.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Step 2 (O§7.5).
    Dedup,
    /// Step 3 (O§7.6), for the runner of the command parse.
    Runner(Runner),
}

/// Each filter of [`SHAPING_PLUGIN`] (`plugins/zygo-shaping/zygo/plugin.toml`, in its order): its name, its place and
/// the shaper that `trims.shaper` records when it makes the last change (O§7.9).
pub const PLACED: [(&str, Place, Shaper); 5] = [
    ("cargo-test", Place::Runner(Runner::Libtest), Shaper::Libtest),
    ("pytest", Place::Runner(Runner::Pytest), Shaper::Pytest),
    ("go-test", Place::Runner(Runner::Gotest), Shaper::Gotest),
    ("js-test", Place::Runner(Runner::JsTest), Shaper::JsTest),
    ("dedup", Place::Dedup, Shaper::Dedup),
];

/// The place and shaper of `f` when it is a filter of [`PLACED`] of the plugin [`SHAPING_PLUGIN`]; `None` for any
/// other filter, which runs after step 3 ([`apply`]).
pub fn place(f: &dyn Filter) -> Option<(Place, Shaper)> {
    if f.plugin() != SHAPING_PLUGIN {
        return None;
    }
    PLACED.iter().find(|(n, _, _)| *n == f.name()).map(|&(_, p, s)| (p, s))
}

/// The reply of the placed filter `f` on `text`, after the escape removal of the clean step (the scrub of plugin
/// text, as in [`apply`]). `matches` is not called: the core places the filter by its own command parse.
pub fn placed_view(f: &mut dyn Filter, command: &str, text: &str) -> Option<String> {
    let view = f.shape(command, text)?;
    Some(clean::clean(&view, true).map_or(view, |(t, _)| t))
}

/// The libtest note texts and patterns: the file of the plugin `zygo-shaping` that writes the notes.
#[path = "../../../../plugins/zygo-shaping/src/note.rs"]
#[allow(dead_code)] // the core counts the notes; only the plugin and the tests write them
mod note;

/// The libtest note of hidden test lines (O§7.6), one line of a libtest view.
static TESTS_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(note::TESTS_PATTERN).unwrap());

/// The libtest note of hidden build progress lines (O§7.6), one line of a libtest view.
static BUILD_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(note::BUILD_PATTERN).unwrap());

/// Step 3 with the reply `view` of the runner filter of `r` on `text`, where the runner confirmed (O§7.6): the steps
/// of the marker (O§7.8) when the view is used, or `None` (no change) when it is not shorter than `text`. A runner
/// view keeps each line it does not hide and writes a note line where it hid lines: the libtest view names the
/// passed tests when it wrote a note of hidden test lines, and the build progress when it wrote a note of hidden
/// progress lines; the pytest and go test views hide only passed tests.
pub fn runner_step(r: Runner, text: &str, view: &str) -> Option<Vec<Step>> {
    if view.len() >= text.len() {
        return None;
    }
    if r != Runner::Libtest {
        return Some(vec![Step::PassedTestsHidden]);
    }
    let wrote = |line: &Regex| line.find_iter(view).count() > line.find_iter(text).count();
    let mut steps = Vec::new();
    if wrote(&TESTS_LINE) {
        steps.push(Step::PassedTestsHidden);
    }
    if wrote(&BUILD_LINE) {
        steps.push(Step::BuildProgressHidden);
    }
    Some(steps)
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
    apply_where(command, text, filters, |_| true)
}

/// [`apply`] with only the filters whose index `run` accepts.
pub fn apply_where(command: &str, text: &str, filters: &mut [&mut dyn Filter], run: impl Fn(usize) -> bool) -> Option<(String, Vec<String>)> {
    let mut out: Option<String> = None;
    let mut names = Vec::new();
    for (i, f) in filters.iter_mut().enumerate() {
        if !run(i) || !f.matches(command) {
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
    fn runner_step_counts_the_notes_that_the_shared_module_writes() {
        let text = "running 2 cases\ntest a_long_name_one ... ok\ntest a_long_name_two ... ok\n\ntest result: ok. 2 passed.\n";
        let tests = format!("running 2 cases\n{}\n\ntest result: ok. 2 passed.\n", note::tests_note(2, 0));
        assert_eq!(runner_step(Runner::Libtest, text, &tests), Some(vec![Step::PassedTestsHidden]));
        let build = format!("{}\nrunning 0 cases\n", note::build_note(3));
        let text = "   Compiling a\n   Compiling b\n   Compiling c\nrunning 0 cases\n";
        assert_eq!(runner_step(Runner::Libtest, text, &build), Some(vec![Step::BuildProgressHidden]));
        let both = format!("{}\n{}\n", note::tests_note(1, 1), note::build_note(1));
        let text = "test a ... ok\ntest b ... ignored\n   Compiling a\ntest a_long_name_three ... ok\ntest a_long_name_four ... ok\n";
        assert_eq!(runner_step(Runner::Libtest, text, &both), Some(vec![Step::PassedTestsHidden, Step::BuildProgressHidden]));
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
