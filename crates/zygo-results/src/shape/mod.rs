pub mod clean;
pub mod command;
pub mod filter;
pub mod kind_view;

/// Raw text above this size gets only the size view (O§7.3).
pub const SHAPE_MAX_BYTES: usize = 4 * 1024 * 1024;

/// A view is used only when it saves at least this many bytes (O§7.8).
pub const MIN_SAVING_BYTES: usize = 256;

use crate::view::{SHAPED_MARKER_ROOM, VIEW_CAP_BYTES};
use crate::Kind;
use command::Parsed;
pub use filter::{Filter, Filtered, Place, PLACED, SHAPING_PLUGIN};

/// What the pipeline needs to know about one output (O§7.3).
#[derive(Debug, Clone)]
pub struct ShapeInput {
    /// The parsed command; `None` when the output has no command.
    pub parsed: Option<Parsed>,
    /// The sniffed kind of the raw text.
    pub kind: Kind,
    /// `trim_threshold_bytes`: text over this size needs a view.
    pub threshold: u64,
}

/// The pipeline result (O§7.3, O§7.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shaped {
    /// The text after steps 1-4.
    pub text: String,
    /// The steps that changed the text, in order.
    pub steps: Vec<Step>,
    /// The last step that changed the text, or `Size` when only the size view applies.
    pub shaper: Option<Shaper>,
    /// Step 5, the size view, must run: the text is still over the threshold.
    pub size_view: bool,
}

/// Runs steps 1-4 of O§7.3 in order with no filter, and tells whether step 5 must run: steps 2 and 3 need the filters
/// of `zygo-shaping` ([`run_with`]), so only the clean and kind steps change the text.
pub fn run(raw: &str, input: &ShapeInput) -> Shaped {
    run_with(raw, input, "", &mut []).0
}

/// Steps 1-4 of O§7.3 with the filters `filters` (PH§6.3 row "Shaping filter") on the output of `command`. A filter of
/// `zygo-shaping` ([`PLACED`]) takes the place of the step it replaces (PH-20): `dedup` is step 2, only when the model
/// may not reuse the text (O§7.5); a runner filter is step 3 (O§7.6), tried in the order of the runners of the command
/// parse, and the first that confirms decides ([`filter::runner_step`]). Each other filter runs after step 3 and
/// before step 4, each on the text of the one before ([`filter::apply`]). A kind view after a filter gets the room of
/// the filter names in the marker.
pub fn run_with(raw: &str, input: &ShapeInput, command: &str, filters: &mut [&mut dyn Filter]) -> (Shaped, Filtered) {
    let over = |t: &str| t.len() as u64 > input.threshold;
    if raw.len() > SHAPE_MAX_BYTES {
        let size_view = over(raw);
        return (Shaped { text: raw.to_string(), steps: vec![], shaper: size_view.then_some(Shaper::Size), size_view }, Filtered::default());
    }
    let reuse = input.parsed.as_ref().is_some_and(|p| p.reuse) || matches!(input.kind, Kind::Diff | Kind::Json | Kind::Jsonl);
    let structured = input.parsed.as_ref().is_some_and(|p| p.structured);
    let places: Vec<Option<(Place, Shaper)>> = filters.iter().map(|f| filter::place(&**f)).collect();
    let at = |want: Place| places.iter().position(|p| p.is_some_and(|(p, _)| p == want));
    let mut text = raw.to_string();
    let mut steps = Vec::new();
    let mut shaper = None;
    // Step 1, clean (O§7.4).
    if let Some((t, s)) = clean::clean(&text, reuse) {
        text = t;
        steps.extend(s);
        shaper = Some(Shaper::Clean);
    }
    // Step 2, dedup (O§7.5), only when the model may not reuse the text.
    if !reuse
        && let Some(i) = at(Place::Dedup)
        && let Some(t) = filter::placed_view(&mut *filters[i], command, &text)
        && t != text
    {
        text = t;
        steps.push(Step::RepeatedLinesCounted);
        shaper = Some(Shaper::Dedup);
    }
    // Step 3, runner view (O§7.6): when a segment names a runner and the text has its summary.
    let runners = input.parsed.as_ref().map_or(&[][..], |p| p.runners.as_slice());
    for &r in runners {
        let Some(i) = at(Place::Runner(r)) else { continue };
        let Some(view) = filter::placed_view(&mut *filters[i], command, &text) else { continue };
        if let Some(s) = filter::runner_step(r, &text, &view) {
            text = view;
            steps.extend(s);
            shaper = places[i].map(|(_, k)| k);
        }
        break;
    }
    // The other filters of the pipeline (PH§6.3): skipped on reusable or structured output (D8).
    let mut filtered = Filtered::default();
    if !reuse
        && !structured
        && let Some((t, names)) = filter::apply_where(command, &text, filters, |i| places[i].is_none())
    {
        text = t;
        filtered = Filtered { names, last: true };
    }
    // Step 4, kind view (O§7.7), only when over the threshold.
    let room = VIEW_CAP_BYTES.saturating_sub(SHAPED_MARKER_ROOM + filtered.marker_bytes());
    if over(&text)
        && let Some((t, s, k)) = kind_view::kind_view(&text, input.kind, room)
    {
        text = t;
        steps.push(s);
        shaper = Some(k);
        filtered.last = false;
    }
    let size_view = over(&text);
    if shaper.is_none() && !filtered.last && size_view {
        shaper = Some(Shaper::Size);
    }
    (Shaped { text, steps, shaper, size_view }, filtered)
}

/// One name in the `<steps>` list of the shaped marker (O§7.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    ColorCodesRemoved,
    ProgressLinesRemoved,
    RepeatedLinesCounted,
    PassedTestsHidden,
    BuildProgressHidden,
    DiffFilesListed,
    JsonOutlined,
    LogErrorsKept,
}

impl Step {
    /// Every step, in declaration order: the order in which `shape::run` can push them (O§7.8).
    pub const ALL: [Step; 8] = [
        Step::ColorCodesRemoved,
        Step::ProgressLinesRemoved,
        Step::RepeatedLinesCounted,
        Step::PassedTestsHidden,
        Step::BuildProgressHidden,
        Step::DiffFilesListed,
        Step::JsonOutlined,
        Step::LogErrorsKept,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Step::ColorCodesRemoved => "color codes removed",
            Step::ProgressLinesRemoved => "progress lines removed",
            Step::RepeatedLinesCounted => "repeated lines counted",
            Step::PassedTestsHidden => "passed tests hidden",
            Step::BuildProgressHidden => "build progress hidden",
            Step::DiffFilesListed => "diff files listed",
            Step::JsonOutlined => "json outlined",
            Step::LogErrorsKept => "log errors kept",
        }
    }
}

/// The last step that changed the text, as the `trims.shaper` column records it (O§7.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shaper {
    Libtest,
    Pytest,
    Gotest,
    JsTest,
    Diff,
    Json,
    Log,
    Dedup,
    Clean,
    Size,
}

impl Shaper {
    /// Every shaper, in declaration order.
    pub const ALL: [Shaper; 10] = [
        Shaper::Libtest,
        Shaper::Pytest,
        Shaper::Gotest,
        Shaper::JsTest,
        Shaper::Diff,
        Shaper::Json,
        Shaper::Log,
        Shaper::Dedup,
        Shaper::Clean,
        Shaper::Size,
    ];

    /// The name of the shaper in `SHAPERS` (O§7.9).
    pub fn as_str(&self) -> &'static str {
        SHAPERS.iter().find(|(s, _)| s == self).map(|&(_, n)| n).expect("each Shaper has one name in SHAPERS")
    }
}

/// The name of each shaper, as the `trims.shaper` column records it (O§7.9): one row per `Shaper`.
pub const SHAPERS: &[(Shaper, &str)] = &[
    (Shaper::Libtest, "libtest"),
    (Shaper::Pytest, "pytest"),
    (Shaper::Gotest, "gotest"),
    (Shaper::JsTest, "js-test"),
    (Shaper::Diff, "diff"),
    (Shaper::Json, "json"),
    (Shaper::Log, "log"),
    (Shaper::Dedup, "dedup"),
    (Shaper::Clean, "clean"),
    (Shaper::Size, "size"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_names_are_the_spec_strings() {
        // O§7.8 `<steps>` fixed set
        let all = [
            (Step::ColorCodesRemoved, "color codes removed"),
            (Step::ProgressLinesRemoved, "progress lines removed"),
            (Step::RepeatedLinesCounted, "repeated lines counted"),
            (Step::PassedTestsHidden, "passed tests hidden"),
            (Step::BuildProgressHidden, "build progress hidden"),
            (Step::DiffFilesListed, "diff files listed"),
            (Step::JsonOutlined, "json outlined"),
            (Step::LogErrorsKept, "log errors kept"),
        ];
        for (s, want) in all {
            assert_eq!(s.as_str(), want, "{s:?}");
        }
        assert_eq!(Step::ALL, all.map(|(s, _)| s));
    }

    #[test]
    fn all_has_every_step() {
        // `SHAPED_MARKER_ROOM` is measured on `Step::ALL`. No wildcard arm: a new variant does not compile until it has
        // an arm here, and its arm `Step::ALL[8]` does not compile (index out of bounds) until `ALL` has it.
        let at = |s: Step| match s {
            Step::ColorCodesRemoved => Step::ALL[0],
            Step::ProgressLinesRemoved => Step::ALL[1],
            Step::RepeatedLinesCounted => Step::ALL[2],
            Step::PassedTestsHidden => Step::ALL[3],
            Step::BuildProgressHidden => Step::ALL[4],
            Step::DiffFilesListed => Step::ALL[5],
            Step::JsonOutlined => Step::ALL[6],
            Step::LogErrorsKept => Step::ALL[7],
        };
        for s in Step::ALL {
            assert_eq!(at(s), s);
        }
    }

    #[test]
    fn shaper_names_are_the_spec_strings() {
        // O§7.9 `shaper` values
        let all = [
            (Shaper::Libtest, "libtest"),
            (Shaper::Pytest, "pytest"),
            (Shaper::Gotest, "gotest"),
            (Shaper::JsTest, "js-test"),
            (Shaper::Diff, "diff"),
            (Shaper::Json, "json"),
            (Shaper::Log, "log"),
            (Shaper::Dedup, "dedup"),
            (Shaper::Clean, "clean"),
            (Shaper::Size, "size"),
        ];
        for (s, want) in all {
            assert_eq!(s.as_str(), want, "{s:?}");
        }
    }

    #[test]
    fn registry_shaper_all_has_every_shaper() {
        // No wildcard arm: a new variant does not compile until it has an arm here, and then the length check fails
        // until `ALL` has it. Each index of `ALL` holds the variant of that index, so a duplicate fails.
        let at = |s: Shaper| match s {
            Shaper::Libtest => 0,
            Shaper::Pytest => 1,
            Shaper::Gotest => 2,
            Shaper::JsTest => 3,
            Shaper::Diff => 4,
            Shaper::Json => 5,
            Shaper::Log => 6,
            Shaper::Dedup => 7,
            Shaper::Clean => 8,
            Shaper::Size => 9,
        };
        assert_eq!(Shaper::ALL.len(), 10);
        for (i, s) in Shaper::ALL.into_iter().enumerate() {
            assert_eq!(at(s), i, "{s:?}");
        }
    }

    #[test]
    fn registry_each_shaper_has_one_name_in_shapers() {
        assert_eq!(SHAPERS.len(), Shaper::ALL.len());
        for s in Shaper::ALL {
            assert_eq!(SHAPERS.iter().filter(|(t, _)| *t == s).count(), 1, "{s:?}");
        }
    }

    #[test]
    fn registry_shaper_names_are_unique() {
        let names: std::collections::HashSet<&str> = SHAPERS.iter().map(|&(_, n)| n).collect();
        assert_eq!(names.len(), SHAPERS.len());
    }

    #[test]
    fn registry_shapers_are_the_names_of_today() {
        // O§7.9 `shaper` values, in `Shaper::ALL` order
        let want = [
            (Shaper::Libtest, "libtest"),
            (Shaper::Pytest, "pytest"),
            (Shaper::Gotest, "gotest"),
            (Shaper::JsTest, "js-test"),
            (Shaper::Diff, "diff"),
            (Shaper::Json, "json"),
            (Shaper::Log, "log"),
            (Shaper::Dedup, "dedup"),
            (Shaper::Clean, "clean"),
            (Shaper::Size, "size"),
        ];
        assert_eq!(SHAPERS, &want[..]);
        assert_eq!(Shaper::ALL, want.map(|(s, _)| s));
    }

    #[test]
    fn registry_shaper_as_str_has_no_match_on_a_variant() {
        // FM§6.11.2, item 27: the name comes from `SHAPERS`, not from a `match` on a variant.
        let src = include_str!("mod.rs");
        let code = &src[..src.find("#[cfg(test)]").expect("a test module")];
        let imp = &code[code.find("impl Shaper {").expect("impl Shaper")..];
        let body = &imp[imp.find("pub fn as_str(").expect("as_str")..];
        let body = &body[..body.find("\n    }\n").expect("the end of as_str")];
        let word = regex::Regex::new(r"\bmatch(es!)?\b").expect("regex");
        assert!(!body.contains("Shaper::") && !word.is_match(body), "{body}");
    }

    #[test]
    fn shape_byte_bounds_are_the_spec_values() {
        // O§7.3 4 MiB; O§7.8 256; O§9 constants, not config
        assert_eq!(SHAPE_MAX_BYTES, 4_194_304);
        assert_eq!(MIN_SAVING_BYTES, 256);
    }
}
