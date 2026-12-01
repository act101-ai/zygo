# HC-4 — Golden files of the verb list: `zygo help` and `zygo --help`

**Spec:** host-contract-design HC§6.10 (the verb list row, `ZYGO_BLESS`), HC§10 (the mask), HC-C1, HC-G5, HC-D13; acceptance items 2 (`help_golden`), 3, 4; roadmap row P5-29 (fixtures)
**Files:** `crates/zygo/tests/help_golden.rs`, `crates/zygo/tests/golden/help/verb-help.txt`, `crates/zygo/tests/golden/help/cli-help.txt`
**Consumes:** —
**Produces:** `help_golden::verb_help_matches_the_golden()`, `help_golden::cli_help_matches_the_golden()`, `help_golden::a_changed_byte_fails_the_compare()`, `help_golden::bless_writes_the_golden_again()`
**Acceptance:** `cargo test --locked -p zygo --test help_golden` → the four tests named in Produces run and pass (0 tests run is a fail); the output of `zygo help` equals `verb-help.txt` and the output of `zygo --help` equals `cli-help.txt`, byte for byte; the diff of the node holds no path under `crates/*/src`
**Premises:** the output of `zygo help` or of `zygo --help` holds a value that changes with the machine, the config or the version (a `now:` value, a version number, a path): no → the stored file holds the raw bytes; yes → the test runs the binary with an empty home and a fixed environment, and puts a placeholder in the place of a value that still changes (HC§10). The output differs between the operating systems of the developers (a line end, the name of the binary): no → one stored file; yes → the test makes the output equal before the compare (line ends to `\n`, the binary name to `zygo`) and the stored file holds that form; the executor cannot run `cargo test` → the default is that the node is not done.

## Plan
