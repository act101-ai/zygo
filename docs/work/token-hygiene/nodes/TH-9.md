# TH-9 — Trim hook records untrimmed closed-list observations and zygo usage prints carried missed savings and --daily rollups

**Spec:** design.md §4.2, §5, §6, §8 A2, A4; D11
**Files:** `crates/zygo-hooks/src/trim.rs`, `crates/zygo-hooks/tests/shaping_hook.rs`, `crates/zygo/src/cmd/usage.rs`, `crates/zygo/tests/usage_doctor.rs`
**Consumes:** `UntrimmedRow` (TH-8), `Store::insert_untrimmed` (TH-8), `MissedKey` (TH-8), `Savings::missed_by_key` (TH-8), `DailyRow` (TH-8), `Store::daily_report` (TH-8), `BUILTIN_FILTERS_TOML` (TH-5)
**Produces:** `zygo::cmd::usage::Args::daily`
**Seams:** `zygo_hooks::trim::trim_in_paths` and `zygo::cmd::usage::run`
**Acceptance:** `cargo test -p zygo --test usage_doctor` → all tests pass: unshaped PostToolUse calls record closed-list command names and byte counts only, zygo usage lists unshaped context spend ranked by carried USD, and zygo usage --daily emits text and --json UTC daily breakdowns while rejecting --sync/--modules/--plugins combinations
**Premises:** —
