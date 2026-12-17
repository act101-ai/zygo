# TH-8 — Additive untrimmed table in zygo-usage computes carried missed savings and UTC daily rollups without a schema version bump

**Spec:** design.md §4.2, §6, §8 A4; D11
**Files:** `crates/zygo-usage/src/schema.rs`, `crates/zygo-usage/src/store.rs`, `crates/zygo-usage/src/savings.rs`, `crates/zygo-usage/src/query.rs`, `crates/zygo-usage/src/lib.rs`, `crates/zygo-usage/tests/savings.rs`
**Consumes:** `Parsed::structured` (TH-3)
**Produces:** `zygo_usage::UntrimmedRow`; `zygo_usage::Store::insert_untrimmed(&self, row: &UntrimmedRow) -> anyhow::Result<()>`; `zygo_usage::MissedKey`; `zygo_usage::Savings::missed_by_key`; `zygo_usage::DailyRow`; `zygo_usage::Store::daily_report`
**Seams:** `zygo_usage::Store::open`, `zygo_usage::Store::open_read_only`, `zygo_usage::Store::savings`, and `zygo_usage::Store::daily_report`
**Acceptance:** `cargo test -p zygo-usage --test savings` → all tests pass: untrimmed closed-list observations price under the carry formula across cuts and cache expiries, older databases without untrimmed read as empty, prune removes aged untrimmed rows, and daily_report buckets UTC calendar days
**Premises:** —
