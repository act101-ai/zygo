# TH-5 — First-party declarative TOML filter wave in zygo-shaping saves at least 20 percent on noisy fixtures and keeps all diagnostics on failing fixtures

**Spec:** design.md §4.1, §6, §8 A1, A2; D3, D7, D9
**Files:** `plugins/zygo-shaping/build.rs`, `plugins/zygo-shaping/filters/cargo-build.toml`, `plugins/zygo-shaping/filters/js-install.toml`, `plugins/zygo-shaping/filters/py-install.toml`, `plugins/zygo-shaping/filters/tsc.toml`, `plugins/zygo-shaping/filters/eslint.toml`, `plugins/zygo-shaping/filters/biome.toml`, `plugins/zygo-shaping/filters/ruff.toml`, `plugins/zygo-shaping/filters/mypy.toml`, `plugins/zygo-shaping/filters/golangci-lint.toml`, `plugins/zygo-shaping/filters/docker-build.toml`, `plugins/zygo-shaping/filters/terraform-plan.toml`, `plugins/zygo-shaping/filters/gh-checks.toml`, `plugins/zygo-shaping/src/filters.rs`, `plugins/zygo-shaping/zygo/plugin.toml`, `fixtures/shaping/`, `crates/zygo-hooks/tests/shaping.rs`, `crates/zygo-hooks/tests/shaping_fixtures.rs`, `crates/zygo-hooks/tests/common/mod.rs`
**Consumes:** `FilterSet::parse_toml` (TH-4), `FilterSet::shape` (TH-4), `has_structured_output_flag` (TH-3)
**Produces:** `zygo_shaping::filters::BUILTIN_FILTERS_TOML`
**Seams:** `zygo_hooks::trim::trim_in_paths` over real captured fixtures in `fixtures/shaping/` after `sh scripts/build-plugins.sh zygo-shaping`
**Acceptance:** `cargo test -p zygo-hooks --features test-hooks --test shaping` → all tests pass: js-test and all 12 built-in declarative filters save at least 20 percent against today's view on noisy fixtures, retain every must_keep diagnostic line on failing/warning fixtures, skip cargo run, and do not double-count progress after cargo test
**Premises:** —
