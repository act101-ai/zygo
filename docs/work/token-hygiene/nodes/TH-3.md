# TH-3 — Core shaping pipeline skips non-placed filters on reusable outputs, excludes structured machine-output flags, and classifies vitest/jest as JsTest

**Spec:** design.md §4.1, §6, §8 A2; D8, D9
**Files:** `crates/zygo-results/src/shape/command.rs`, `crates/zygo-results/src/shape/filter.rs`, `crates/zygo-results/src/shape/mod.rs`, `crates/zygo-results/tests/shape_command.rs`, `crates/zygo-results/tests/shape_pipeline.rs`, `crates/zygo-results/tests/shape_filters.rs`, `crates/zygo-results/tests/common/mod.rs`
**Consumes:** —
**Produces:** `zygo_results::shape::command::Runner::JsTest`; `zygo_results::shape::Shaper::JsTest`; `zygo_results::shape::command::Parsed::structured`; `zygo_results::shape::command::has_structured_output_flag(words: &[String]) -> bool`
**Seams:** `zygo_results::shape::command::parse` and `zygo_results::shape::run_with`
**Acceptance:** `cargo test -p zygo-results --test shape_command` → all tests pass: vitest and jest stages (direct and via npx, pnpm, yarn, bunx) classify as JsTest, structured flags (--json, --porcelain, --jq, --template, --message-format, --format json, -o json, --output json) set structured and suppress runner matching, and run_with skips non-placed filters when reuse or structured is true
**Premises:** —
