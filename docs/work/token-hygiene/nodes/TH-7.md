# TH-7 — Scoped learn.capture setting resolves across all eight configuration layers, validates in zygo config check, and persists in SessionView and Overrides

**Spec:** design.md §4.4, §5, §6, §8 A3, A5; D5, D12; `CLAUDE.md` configuration scope rule
**Files:** `crates/zygo-core/src/overrides.rs`, `crates/zygo-core/src/session_view.rs`, `crates/zygo-config/src/schema.rs`, `crates/zygo-config/src/layers.rs`, `crates/zygo-config/src/profile.rs`, `crates/zygo-config/src/repo_file.rs`, `crates/zygo-config/src/repo_def/shape.rs`, `crates/zygo-config/src/repo_def/loadout.rs`, `crates/zygo-config/src/check.rs`, `crates/zygo-config/tests/config_layers.rs`, `crates/zygo-launch/src/launcher.rs`
**Consumes:** `Definition::filters` (TH-6), `decode_console_bytes` (TH-1)
**Produces:** `zygo_config::LearnConfig`; `zygo_core::overrides::Overrides::learn_capture`; `zygo_core::session_view::SessionView::learn_capture`; `zygo_config::resolve_learn_capture(merged: &Merged, profile: Option<&str>, pane_capture: Option<bool>, launch_flag: Option<bool>, overrides: &Overrides) -> bool`
**Seams:** `zygo_config::load_with_builtin`, `zygo_config::check`, and `zygo_config::resolve_learn_capture`
**Acceptance:** `cargo test -p zygo-config --test config_layers learn_capture` → all tests pass: session override > launch flag > loadout pane > profile > repository > user > team > false default, team lock keeps capture false, and invalid values fail check and skip to the next lower layer at launch with one warning
**Premises:** —
