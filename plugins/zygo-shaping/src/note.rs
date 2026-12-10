//! The libtest note lines of the runner view (O§7.6): the one definition of their text and of their pattern. The
//! plugin writes the notes (`runner.rs`); the core pipeline counts them (`zygo_results::shape::filter::runner_step`)
//! to name the steps of the marker. The core includes this file with `#[path]`, so a change of the text here reaches
//! both sides. The file uses only `std`.

/// The pattern of one test note line (a line of a libtest view), as a regex with `(?m)` anchors.
pub const TESTS_PATTERN: &str = r"(?m)^\[zygo: [0-9]+ passed and [0-9]+ ignored test lines hidden\]$";

/// The pattern of one build note line (a line of a libtest view), as a regex with `(?m)` anchors.
pub const BUILD_PATTERN: &str = r"(?m)^\[zygo: [0-9]+ build progress lines hidden\]$";

/// The test note line (no line end) for `passed` and `ignored` hidden test lines.
pub fn tests_note(passed: usize, ignored: usize) -> String {
    format!("[zygo: {passed} passed and {ignored} ignored test lines hidden]")
}

/// The build note line (no line end) for `lines` hidden build progress lines.
pub fn build_note(lines: usize) -> String {
    format!("[zygo: {lines} build progress lines hidden]")
}
