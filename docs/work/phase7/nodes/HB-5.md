# HB-5 — `zygo auth <p> add` on a corrupt key file says what happened and keeps the OS store unchanged when the file cannot be read

**Size:** 1 🥟
**Capability:** implementation
**Spec:** design.md §2 item 10; D8
**Files:** `crates/zygo-config/src/keys.rs`, `crates/zygo-config/tests/keys.rs`, `crates/zygo/src/cmd/auth.rs`, `scripts/accept/HB-5.sh` (new)
**Consumes:** —
**Produces:** `Auto::set_reporting(&self, name: &str, value: &Secret) -> Result<(Backend, Option<Fallback>)>` — with an OS store: it reads the key file first; a read error returns `Err` naming the file path and the OS store is not written; then the OS write; a delete of the stale file entry that fails after the OS write returns `Ok` with a stale-file report (a new field or variant that names the file path; the implementer picks the form). `key_add` (`crates/zygo/src/cmd/auth.rs:269`) prints the error with the file path (not `keys::error_kind`, which gives `other`) and exits 1; a stale-file report prints the stored line, a stale-file line with the path, and exits 1.
**Seams:** `Auto::new` with a fake OS store and a `FileStore` on a corrupt file (`crates/zygo-config/tests/keys.rs`); the unit tests of `crates/zygo/src/cmd/auth.rs` (helper `corrupt_file`, line 1021).
**Acceptance:** `sh scripts/accept/HB-5.sh` → exit 0; the script runs `cargo test --locked -p zygo-config --test keys` and `cargo test --locked -p zygo --lib cmd::auth`, each with 1 test or more; the tests show: a corrupt key file gives `Err` and the fake OS store holds no new value; a stale entry whose delete fails gives `Ok` with the report and the OS store holds the value; `zygo auth <p> add` on a corrupt file exits 1 and its stderr names the file path.
**Premises:** —
