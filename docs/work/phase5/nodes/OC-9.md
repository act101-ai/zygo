# OC-9 — Minimum version 2.4.3: `refuse_below`, the end of the 2.x refusal, the doctor line

**Spec:** docs/specs/2026-11-30-opencode-2-design.md V§6.5 (bullets 1 to 4; the `version` line of bullet 5; the header of bullet 6), V-D1, V-D15, V-G5, V-C6, V§12 (K§6.1.2: `refuse_below`; `docs/premises.md:3`); acceptance items 17, 18 and 19 (the version in the grade file, the descriptor and the `docs/premises.md` header); roadmap row P5-38
**Files:** `crates/zygo-core/src/client/mod.rs`, `crates/zygo-core/src/client/opencode.rs`, `crates/zygo-core/src/client/claude_code.rs`, `crates/zygo-config/src/builtin.rs`, `crates/zygo-launch/src/launcher.rs`, `crates/zygo/src/cmd/doctor.rs`, `crates/zygo-launch/tests/stub_launch.rs`, `crates/zygo-core/tests/client.rs`, `crates/zygo/tests/usage_doctor.rs`, `docs/conformance/opencode.toml`, `docs/conformance.md`, `docs/conformance.json`, `docs/premises.md`, `docs/specs/2026-11-25-client-model-design.md`
**Consumes:** —
**Produces:** `zygo_core::ClientSpec.refuse_below: Option<&'static str>` (`Some("2.0.0")` for OpenCode, `None` for each other client); for OpenCode `ClientSpec.min_version` = `"2.4.3"` and `ClientSpec.max_version` = `None`; `zygo_config::builtin::below_refusal(spec: &zygo_core::ClientSpec, v: &semver::Version) -> bool`; `zygo_launch::launcher::version_refusal(spec: &zygo_core::ClientSpec, detected: &str) -> Option<String>` (private; reads `refuse_below`; the line `zygo: OpenCode <v> is not supported; zygo supports OpenCode 2.4.3 or later`, exit 1 before any session file); `zygo::cmd::doctor::agent_lines(specs: &[&ClientSpec], probe: &dyn Fn(&str) -> Probe) -> Vec<String>` with the line `agent opencode: <v> (minimum 2.4.3; not supported)` for a version below `refuse_below`
**Acceptance:** `cargo test -p zygo-launch -p zygo-core -p zygo -p zygo-config --locked --no-fail-fast` → zero failures, and the run has at least one test named `oc2_version…` for each of the acceptance items 17 and 18 (`1.19.6` gives exit 1 with the line and no session file; `2.0.0` and `2.4.3` start; the doctor lines for `1.19.6`, `2.1.0` and `2.4.3`); the test `opencode_2_is_refused_before_any_session_file` is gone; the `conformance` target of `zygo-core` passes with `version = "2.4.3"` in the grade file, the descriptor and the `docs/premises.md` header
**Premises:** —

## Plan

Parent: 3904acec677be34c06e5ddf096ebca9b5878163a (`git merge-base HEAD phase-5`; D69 l). Plan: `OC-9-plan.md`, decided in D69.

## Report

- **Parent:** `3904acec677be34c06e5ddf096ebca9b5878163a` (`git merge-base HEAD phase-5`; D69 l; the plan named `86320f6c`).
- **Failing first:** R1 and R2 compile red (E0609 no field `refuse_below`; E0432 no `below_refusal`); R3 `oc2_version_1_x_is_refused` gives `None`; R4 `oc2_version_1_19_6_is_refused_before_any_session_file` exits 0; R5 1.19.6 gives `(minimum 2.4.3; below minimum)`.
- **Premises:** plan P5, P6, P12 fail as the plan says (D69 a, b, g). `docs/live-checks.md:6`, `crates/zygo-config/tests/client_spec.rs`, `crates/zygo-core/tests/conformance.rs` and `README.md:147` join the node (D69 a, b, n).
- **Conformance:** `docs/conformance.json` `"version": "2.4.3"` (one line). `docs/conformance.md` also changes one line: the heading `### OpenCode 2\.4\.3` (the plan expected no diff there; the file is in the Files line).
- **Not run:** `sh scripts/check-premises.sh` (fails on the 14 OpenCode rows at 1.18.16 until OC-10; D69 g, o), the package-wide Acceptance form and `forbidden_content` (D69 j), the ignored tests, no live run (D69 h).

## Test runs

Prefix of each cargo command: `TMPDIR=/home/kagemartin/.cache/zygo-test-tmp CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-test-tmp/target-SL-3` (D69 p). Wall time is the whole command, the build included.

| Id | Command | Result | Wall time | Longest single test |
|---|---|---|---|---|
| Build | `cargo build --tests --locked -p zygo-core -p zygo-config -p zygo-launch -p zygo` (a build) | ok | 3 min 6 s | — |
| R1 | `cargo test -p zygo-core --locked --test client` | compile error E0609 (red) | 1.6 s | — |
| R2 | `cargo test -p zygo-config --locked --test client_spec` | compile error E0432 (red) | 5.0 s | — |
| C1 | `cargo test -p zygo-core --locked --test client` | 10 passed | 1.0 s | whole file < 0.01 s |
| C3 | `cargo test -p zygo-config --locked --test client_spec` | 3 passed | 1.5 s | whole file < 0.01 s |
| R3 | `cargo test -p zygo-launch --locked --lib launcher::tests::` | 7 passed, 1 failed (`oc2_version_1_x_is_refused`, red) | 19.7 s | < 0.01 s |
| R4 | `cargo test -p zygo-launch --locked --test stub_launch oc2_version` | 1 passed, 1 failed (`oc2_version_1_19_6_is_refused_before_any_session_file`: code 0, red) | 10.4 s | whole filter 7.40 s |
| R5 | `cargo test -p zygo --locked --test usage_doctor oc2_version` | 1 failed (`oc2_version_doctor_lines`, red) | 32.2 s | 0.01 s |
| C4 | `cargo test -p zygo-launch --locked --lib launcher::tests::` | 8 passed, 32 filtered out | 4.7 s | < 0.01 s |
| C5 (aborted) | C5 with `-- --report-time -Z unstable-options` | 0 tests: the test harness refuses `-Z` on stable | 1.9 s | — |
| C5 | `cargo test -p zygo-launch --locked --test stub_launch oc2_` | 7 passed, 20 filtered out | 1.4 s | whole filter 1.20 s |
| C6 | `cargo test -p zygo --locked --test usage_doctor doctor_agents` | 6 passed, 54 filtered out | 3.1 s | whole filter 0.04 s |
| C7 | `cargo test -p zygo --locked --test usage_doctor oc2_version` | 1 passed, 59 filtered out | 0.3 s | 0.04 s |
| W | `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --locked --test conformance conformance_tree` | 1 passed; `docs/conformance.json` and `docs/conformance.md` one line each | 6.5 s | 3.82 s |
| C2 | `cargo test -p zygo-core --locked --test conformance` | 135 passed | 3.8 s | whole file 3.66 s |
| C8 | `cargo test -p zygo-config --locked --test builtin minimum_agent_versions_match_premises` | 1 passed, 12 filtered out | 0.8 s | < 0.01 s |
| C9 | `cargo test -p zygo-launch --locked --test toggle_sites togglekeys_view_write_names_no_toggle_key` | 1 passed, 4 filtered out | 1.5 s | < 0.01 s |
| C10 | `cargo test -p zygo --locked --test preview_gate_cli` | 4 passed | 1.4 s | whole file 0.01 s |
| C11 | `cargo test -p zygo --locked --test doctor_table doctortable_report_and_run_hold_no_check_block` | 1 passed, 9 filtered out | 2.2 s | < 0.01 s |
| C12 | `cargo test -p zygo-launch --locked --test premise opencode_inline_config_keys_flags_and_env_are_in_the_pinned_schema` | 1 passed, 10 filtered out | 10.5 s | 6.76 s |
| C13 | `cargo test -p zygo-core --locked --test client_boundary` | 28 passed | 1.9 s | whole file 0.69 s |
| fmt | `cargo fmt --all --check` (a check) | exit 0 | < 5 s | — |
| Gone | `grep -rn opencode_2_is_refused_before_any_session_file crates` (not a test) | no match, exit 1 | < 1 s | — |
| E | `sh scripts/check-test-edits.sh 3904acec677be34c06e5ddf096ebca9b5878163a docs/work/phase5/nodes/OC-9.md` (run 1, on commit `83317351`) | `ok (391 units)`, exit 0; no second run | 8.0 s | — |
| P1 | `version_refusal` without the `below_refusal` branch; `cargo test -p zygo-launch --locked --test stub_launch oc2_version_1_19_6` | FAILED as expected: code 0, not 1; restored, `git diff` empty | 1.9 s | 0.18 s |
| P2 | `doctor.rs`: the `below_refusal` arm after the `v < min` arm; `cargo test -p zygo --locked --test usage_doctor oc2_version_doctor_lines` | FAILED as expected at the 1.19.6 assertion (`usage_doctor.rs:622`); restored, `git diff` empty | 3.5 s | 0.01 s |
| P3 | `below_refusal` with the prerelease dropped; `cargo test -p zygo-config --locked --test client_spec oc2_version_below_refusal` | FAILED as expected: `2.0.0-beta.1` gives `false`; restored, `git diff` empty | 4.2 s | < 0.01 s |

Test time: about 2 minutes in total (builds included, warm-up build excluded). No single test over 10 s.

### Review round 1 (L1, L3, L4)

| Id | Command | Result | Wall time | Longest single test |
|---|---|---|---|---|
| fmt | `cargo fmt --all --check` (a check) | exit 0 | 3.4 s | — |
| RR1 | `cargo test -p zygo-launch --locked --test stub_launch oc2_` | 7 passed, 20 filtered out | 9.9 s | whole filter 4.62 s |
| RR1 proof | the stub reports no version (`""`) in `oc2_version_2_0_0_and_2_4_3_start` only; `cargo test -p zygo-launch --locked --test stub_launch oc2_version_2_0_0_and_2_4_3_start` | FAILED as expected: header `Null`, want `"2.0.0"`; restored with `git checkout`, `git diff` empty | 1.4 s | 0.19 s |
| E run 1 | `sh scripts/check-test-edits.sh 3904acec677be34c06e5ddf096ebca9b5878163a docs/work/phase5/nodes/OC-9.md` (on commit `2a94a6b0`) | one offence: the `stub_launch.rs` literals entry missed 6 new keys; exit status not kept (a pipe hid it) | 4.1 s | — |
| E run 2 | the same, after the entry was copied from the printed line (commit `bbce2139`) | `ok (391 units)`, exit 0 | 4.2 s | — |

## Test logic edits

- renamed crates/zygo-launch/tests/stub_launch.rs::opencode_2_is_refused_before_any_session_file -> oc2_version_1_19_6_is_refused_before_any_session_file — acceptance item 17: OpenCode 1.19.6 is refused before any session file; 2.x is no longer refused (V§6.5)
- renamed crates/zygo/tests/usage_doctor.rs::doctor_agents_opencode_supported_range -> oc2_version_doctor_lines — acceptance item 18: the doctor lines for 1.19.6, 2.1.0 and 2.4.3 (V§6.5 bullet 4)
- renamed crates/zygo-launch/src/launcher.rs::tests::opencode_versions_in_range_start -> oc2_version_2_x_starts — 2.0.0 and later start (V§6.5 bullets 1 and 3)
- renamed crates/zygo-launch/src/launcher.rs::tests::opencode_2_is_refused -> oc2_version_1_x_is_refused — below refuse_below is refused (V§6.5 bullet 2)
- fixture crates/zygo-launch/src/launcher.rs — include_str! in crates/zygo-launch/tests/toggle_sites.rs reads it; OC-9 changes version_refusal and one comment, not the view write
- literals crates/zygo-core/tests/client.rs: +"2.4.3" x1, -"1.18.16" x1 — OpenCode min_version 2.4.3, max_version None, refuse_below for both clients (V§6.5)
- literals crates/zygo-core/tests/conformance.rs: +"2.4.3" x1, -"1.18.16" x1 — check_clients_from_agent_all reads the OpenCode minimum 2.4.3 from Agent::ALL (D69)
- literals crates/zygo-config/tests/client_spec.rs: +"1.19.6" x1, +"2.0.0" x1, +"2.0.0-beta.1" x1, +"2.4.3" x1, +"opencode" x1, +"{v}" x1, +0 x2, +2 x1, +3 x1, +4 x1, -16 x1, -18 x1 — OpenCode minimum 2.4.3; new test oc2_version_below_refusal_reads_refuse_below (D69)
- literals crates/zygo-launch/tests/stub_launch.rs: +"--standalone" x1, +"1.19.6" x1, +"2.0.0" x1, +"OPENCODE_CONFIG_CONTENT" x1, +"X-Zygo-Agent-Version" x1, +"headers" x1, +"providers" x1, +"zygo" x1, +"zygo: OpenCode 1.19.6 is not supported; zygo supports OpenCode 2.4.3 or later" x1, +"{v}" x1, +"{v}: detected version" x1, +"{v}: {}" x1, +0 x1, -"1.18.16" x1, -"zygo: OpenCode 2.4.3 is not supported; zygo supports OpenCode 1.18.16 up to but not including 2.0.0; \\n                OpenCode 2 support is planned" x1 — acceptance item 17: 1.19.6 refused, 2.0.0 and 2.4.3 start with the detected version in the X-Zygo-Agent-Version header (review round 1 L1); the ignored headers test reads OPENCODE_VERSION
- literals crates/zygo-launch/src/launcher.rs: +"1.0.0" x1, +"2.1.0" x1, +"2.9.9" x1, +"3.0.0" x3, +"zygo: Claude Code 3.0.0 is not supported; zygo supports Claude Code {} up to but not including 3.0.0; Claude Code 3 support is planned" x1, +"zygo: OpenCode {v} is not supported; zygo supports OpenCode 2.4.3 or later" x1, +"{v}" x2, -"1.99.99" x1, -"zygo: OpenCode 2.0.0 is not supported; zygo supports OpenCode 1.18.16 up to but not including 2.0.0; OpenCode 2 support is planned" x1, -"zygo: OpenCode 2.4.3 is not supported; zygo supports OpenCode 1.18.16 up to but not \\n                               including 2.0.0; OpenCode 2 support is planned" x1 — version_refusal reads refuse_below; the max_version refusal keeps a test (V§6.5; D69)
- literals crates/zygo/tests/usage_doctor.rs: +"2.0.0-beta.1" x1, +"2.1.0" x1, +"2.4.3" x1, +"3.0.0" x2, +"agent claude-code: 3.0.0 (supported {c} up to but not including 3.0.0; not supported)" x1, +"agent opencode: 1.19.6 (minimum 2.4.3; not supported)" x1, +"agent opencode: 2.0.0-beta.1 (minimum 2.4.3; not supported)" x1, +"agent opencode: 2.1.0 (minimum 2.4.3; below minimum)" x1, +"agent opencode: 2.4.3 (minimum 2.4.3)" x1, -"1.0.0" x1, -"1.18.16" x1, -"2.0.0" x1, -"agent opencode: 1.0.0 (minimum {o}; below minimum)" x1, -"agent opencode: 1.18.16 (minimum {o})" x1, -"agent opencode: 1.19.6 (minimum {o})" x1, -"agent opencode: {v} (supported {o} up to but not including 2.0.0; not supported)" x1 — acceptance item 18; the max_version line keeps a test (V§6.5; D69)
