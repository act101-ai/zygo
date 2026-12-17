//! The filters of the plugin `zygo-shaping` (plugin host design PH§6.1 row `zygo-shaping`): `cargo-test`, `pytest`,
//! `go-test`, `js-test` and `dedup`, plus the built-in declarative TOML filter definitions (`BUILTIN_FILTERS_TOML`).
//! The core shaping pipeline (`zygo_results::shape`) keeps the eligibility rules: it places `dedup` at step 2
//! (O§7.5) when the model may not reuse the text, and each runner filter at step 3 (O§7.6) in the order of the
//! runners that its command parse names. This file needs only `dedup.rs`, `runner.rs` and the types `Runner`, `Step`
//! and `Shaper` of its parent module, so a test of the core can include it with them.

use super::{dedup, runner, Runner};

/// Embedded built-in declarative TOML filters assembled by `build.rs`.
pub const BUILTIN_FILTERS_TOML: &str = include_str!(concat!(env!("OUT_DIR"), "/builtin_filters.toml"));

/// The name of each placed filter, with its runner (`None` for `dedup`), in the order of `zygo/plugin.toml`.
pub const FILTERS: [(&str, Option<Runner>); 5] = [
    ("cargo-test", Some(Runner::Libtest)),
    ("pytest", Some(Runner::Pytest)),
    ("go-test", Some(Runner::Gotest)),
    ("js-test", Some(Runner::JsTest)),
    ("dedup", None),
];

/// Whether the placed filter `name` shapes the output of a command: true for each placed filter of the plugin,
/// because the core decides by its own command parse where each one runs.
pub fn matches(name: &str, _command: &str) -> bool {
    FILTERS.iter().any(|(n, _)| *n == name)
}

/// The reply of the placed filter `name` on `output`. `dedup`: the counted text, or `None` for no change. A runner
/// filter: [`runner::decide`]. `None` for a name that is not a placed filter of the plugin.
pub fn shape(name: &str, output: &str) -> Option<String> {
    match FILTERS.iter().find(|(n, _)| *n == name)?.1 {
        None => dedup::dedup(output),
        Some(r) => runner::decide(r, output),
    }
}
