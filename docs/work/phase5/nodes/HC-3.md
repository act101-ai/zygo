# HC-3 — Golden files of the embedded plugin files

**Spec:** host-contract-design HC§6.10 (the embedded plugin files row, `ZYGO_BLESS`), HC-C1, HC-G5, HC-D13; acceptance items 2 (`embedded_golden`), 3, 4; roadmap row P5-29 (fixtures)
**Files:** `crates/zygo-plugins/tests/embedded_golden.rs`, `crates/zygo-plugins/tests/golden/embedded/`
**Consumes:** —
**Produces:** `embedded_golden::embedded_files_match_the_goldens()`, `embedded_golden::a_changed_byte_fails_the_compare()`, `embedded_golden::bless_writes_the_golden_again()`
**Acceptance:** `cargo test --locked -p zygo-plugins --test embedded_golden` → the three tests named in Produces run and pass (0 tests run is a fail); `embedded_files_match_the_goldens` compares, byte for byte, each file that `zygo_plugins::embedded::files()` gives (`crates/zygo-plugins/src/embedded.rs:23`) with the stored file of the same relative path under `crates/zygo-plugins/tests/golden/embedded/`, and fails on a stored file that `files()` does not give; the diff of the node holds no path under `crates/*/src`
**Premises:** a file of `files()` holds a value that changes with the version (a version number of the package): no → the stored file holds the raw bytes; yes → a placeholder in its place before the compare (HC§10). A path that `files()` gives is not a safe relative path (absolute, or with a `..` part): not the case → the stored file has that path; the case → the test fails with the path, and the node stores no such file; the executor cannot run `cargo test` → the default is that the node is not done.

## Plan
