# TH-6 — User filters.toml and approved .zygo/filters.toml validate in zygo config check and snapshot at launch into [plugin.zygo-shaping]

**Spec:** design.md §4.1, §5, §6, §8 A3; D6, D10
**Files:** `crates/zygo-config/Cargo.toml`, `crates/zygo-config/src/filters_file.rs`, `crates/zygo-config/src/lib.rs`, `crates/zygo-config/src/check.rs`, `crates/zygo-config/src/repo_def/mod.rs`, `crates/zygo-config/src/repo_def/read.rs`, `crates/zygo-config/src/repo_def/shape.rs`, `crates/zygo-config/src/repo_def/digest.rs`, `crates/zygo-config/src/repo_def/apply.rs`, `crates/zygo-config/tests/repo_def_shape.rs`, `crates/zygo-launch/src/plugin_host.rs`, `crates/zygo/src/cmd/workspace_approve.rs`, `crates/zygo/tests/workspace_approve.rs`
**Consumes:** `FilterSet::parse_toml` (TH-4), `musl_allocator_active` (TH-2)
**Produces:** `zygo_config::filters_file::validate_filters_toml(path: &str, text: &str) -> Result<toml::Table, String>`; `zygo_config::filters_file::merged_shaping_plugin_table(user_filters: Option<&toml::Table>, repo_filters: Option<&toml::Table>, base: Option<&toml::Table>) -> toml::Table`; `zygo_config::repo_def::Files::filters`; `zygo_config::repo_def::Definition::filters`
**Seams:** `zygo_config::repo_def::read_default`, `zygo_config::repo_def::parse`, `zygo_launch::plugin_host::select`, and `zygo workspace approve`
**Acceptance:** `cargo test -p zygo --test workspace_approve` → all tests pass: .zygo/filters.toml from default-branch git objects enters the approval digest and review output, unapproved working-tree edits are ignored, invalid filter schemas or regexes fail check, and user filters.toml overrides approved .zygo/filters.toml in the launched plugin config with zero new plugin rights
**Premises:** —
