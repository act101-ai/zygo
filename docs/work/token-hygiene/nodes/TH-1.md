# TH-1 — Non-UTF-8 subprocess and stored-result bytes decode via Windows OEM/ANSI console code pages while valid UTF-8 borrows unchanged

**Spec:** design.md §4.5, §6, §8 A6; D13
**Files:** `Cargo.toml`, `Cargo.lock`, `crates/zygo-core/Cargo.toml`, `crates/zygo-core/src/console.rs`, `crates/zygo-core/src/lib.rs`, `crates/zygo-results/src/store.rs`, `crates/zygo-work/src/repo.rs`, `crates/zygo-work/src/gate/git.rs`, `crates/zygo-plugins/src/sync.rs`
**Consumes:** —
**Produces:** `zygo_core::console::decode_console_bytes(bytes: &[u8]) -> std::borrow::Cow<'_, str>`; `zygo_core::console::decode_with_codepages(bytes: &[u8], oem_cp: u32, ansi_cp: u32) -> String`
**Seams:** `zygo_core::console::decode_with_codepages` on explicit code-page inputs (437, 850, 852, 858, 866, 1250-1258, 932, 936, 949, 950) across all platforms; `zygo_results::Stored::text` preserving `Stored::data` raw bytes unchanged
**Acceptance:** `cargo test -p zygo-core --lib console` → all tests pass: valid UTF-8 borrows with zero allocation, OEM and Windows ANSI/DBCS byte slices decode accurately, and unmapped code pages fall back to UTF-8 lossy replacement
**Premises:** —
