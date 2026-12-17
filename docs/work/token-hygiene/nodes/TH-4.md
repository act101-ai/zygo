# TH-4 — zygo-shaping evaluates O-C9 declarative TOML filters (with higher-layer override/disable merging) and shapes vitest/jest via js-test

**Spec:** design.md §4.1, §5, §6, §8 A1; D3, D7, D9, D10
**Files:** `plugins/Cargo.toml`, `plugins/Cargo.lock`, `plugins/zygo-shaping/Cargo.toml`, `plugins/zygo-shaping/src/lib.rs`, `plugins/zygo-shaping/src/runner.rs`, `plugins/zygo-shaping/src/filters.rs`, `plugins/zygo-shaping/src/toml_filter.rs`, `plugins/zygo-shaping/zygo/plugin.toml`
**Consumes:** `Runner::JsTest` (TH-3), `Shaper::JsTest` (TH-3)
**Produces:** `zygo_shaping::toml_filter::TomlFilter`; `zygo_shaping::toml_filter::FilterSet`; `zygo_shaping::toml_filter::FilterSet::parse_toml(text: &str) -> Result<FilterSet, String>`; `zygo_shaping::toml_filter::FilterSet::merge(&mut self, higher: FilterSet)`; `zygo_shaping::toml_filter::FilterSet::shape(&self, name: &str, command: &str, output: &str) -> Option<String>`
**Seams:** `zygo_shaping::filters::matches` and `zygo_shaping::filters::shape`; `zygo_shaping::toml_filter::FilterSet`
**Acceptance:** `cargo test --manifest-path plugins/Cargo.toml -p zygo-shaping` → all tests pass: js-test hides passing suites/tests and retains failed suite diffs and stack traces, and FilterSet enforces confirm_summary, keep_sections precedence over hide_lines, no-growth, CR and repeated-line guards, and higher-layer override/disable merging without shadowing placed runners
**Premises:** —
