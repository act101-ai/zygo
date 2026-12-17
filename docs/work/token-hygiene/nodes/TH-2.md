# TH-2 — Linux musl builds use mimalloc (no_thp) as the global allocator while keeping unwind panic recovery active

**Spec:** design.md §4.3, §6, §8 A7; D13
**Files:** `Cargo.toml`, `Cargo.lock`, `crates/zygo/Cargo.toml`, `crates/zygo/src/main.rs`, `crates/zygo/src/lib.rs`, `crates/zygo/tests/panic_hook.rs`
**Consumes:** `decode_console_bytes` (TH-1)
**Produces:** `zygo::musl_allocator_active() -> bool`
**Seams:** `zygo::install_panic_hook` and `std::panic::catch_unwind` in `crates/zygo/tests/panic_hook.rs`; `cfg(target_env = "musl")` global allocator wiring in `crates/zygo/src/main.rs`
**Acceptance:** `cargo test -p zygo --test panic_hook` → all tests pass: panic hook and unwind recovery behave identically and no release profile sets panic abort on the host binary
**Premises:** —
