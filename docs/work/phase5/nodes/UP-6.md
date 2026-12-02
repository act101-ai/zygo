# UP-6 — Premise PU2: OpenCode 2.x under a zygo launch announces its own updates; its release source

**Spec:** docs/specs/2026-11-25-client-model-design.md K§6.5.4 ("Fact"; "Release source": OpenCode), K§9 (P4-11: `fixtures/opencode/update/`, PU2; the PU row, LC-OC1), K§10 (the exact npm package name), K-D40; acceptance item 52 of K§11 (the PU row); roadmap row P5-32 ("The OpenCode facts are for OpenCode 2.x (P5-33)")
**Files:** `scripts/premises/run-PU2.sh` (new), `scripts/accept/UP-6.sh` (new), `scripts/premises/run-all.sh`, `fixtures/opencode/update/summary.txt` (new; the run writes it and its capture files in the same folder; absent when the run did not happen), `docs/premises.md`, `docs/live-checks.md` (the section and the row LC-OC1, `not run: owner-run`)
**Consumes:** `min_version` (OC-9) (the OpenCode descriptor value at a 2.x version, with no refusal of OpenCode 2.x in the launcher: the command zygo opencode starts the pinned OpenCode 2.x)
**Produces:** `PU2: record in docs/premises.md` (a Results row with `verified` or `failed`, the OpenCode 2.x version and the evidence `fixtures/opencode/update/summary.txt`; or, when the run did not happen, no row there and one row `PU2` in the Results table of `docs/live-checks.md` with `not run: <reason>` and the default applied), `PU2_FACT: value of announces_own_updates for OpenCode` (one line `announces_own_updates: true|false` in the summary file; with no measurement, the expected value `true` of K§6.5.4), `PU2_SOURCE: release source of OpenCode` (one line `release_source: <url> <field>` or `release_source: none`; with no measurement, `none`)
**Acceptance:** `sh scripts/accept/UP-6.sh` → exit 0. The script (new, of this node) runs in this order, and stops at the first failure: `sh scripts/check-premises.sh`; a count that is 1 of the PU2 records (the lines that start with `| PU2 |` in `docs/premises.md` and in `docs/live-checks.md`: exactly one PU2 record, in one of the two forms of **Produces**)
**Premises:** PU2, measured by `sh scripts/premises/run-PU2.sh` with the pinned OpenCode 2.x under a zygo launch on the mock upstream, with an isolated home, against a control run with `autoupdate` off: OpenCode requests its release source under the zygo launch → Results row `verified`, `announces_own_updates: true`; it does not → Results row `failed`, `announces_own_updates: false`, and UP-7 sets the fact to `false`. The release source of K§6.5.4 (`https://registry.npmjs.org/opencode-ai/latest`, field `version`), read by one GET of the script: the document has a `version` that is semver and that is the package of the pinned client → `release_source:` names it; it does not, or the executor has no network → `release_source: none`. The executor cannot run the measurement (no OpenCode 2.x binary, or zygo refuses that version when the node starts) → no Results row, one row `PU2` in the Results table of `docs/live-checks.md` with `not run: <reason>` and the default applied (fixed rule, lead decision D11, 2026-12-01), UP-7 uses `true` and no release source, and UP-8 grades A-22.2 for OpenCode `not-met` with that reason

## Plan
Parent: b2426f296794a658cb3f5b9e1c796cd329338b78

Plan `UP-6-plan.md`, lead decision D76 and its amendment (v) (one more live run). PU2 result: verified (run 3; the PU2 row of `docs/premises.md`, evidence `fixtures/opencode/update/`); `announces_own_updates: true`, `release_source: none` (npm `opencode-ai` 1.19.6 is below the pin; OpenCode 2.4.3 asks `opencode.ai`). Runs 1 and 2 ended with named defects of `run-PU2.sh` (version text; the "Connect an integration" dialog, now closed with Escape before each typed prompt while no request has come in).

Hand edit (D76 review M2): in `fixtures/opencode/update/zygo-1-screen.txt` and `control-1-screen.txt`, the shortened run path of the TUI status line (`/…/zygo-te…/pu2/PU2/zygo-1/repo:master`, `/…/zygo…/pu2/PU2/control-1/repo:master`) is replaced by `/repo:master`. Reason: `scrub.py` cannot map a shortened path, and with another scratch path it can hold a cut-off user name. `run-PU2.sh` now writes the same (`unshort` after `scrub`); `unshort` applied to the committed run-3 screens gives the edited files byte for byte (`cmp`).

Name scan (D76 review L1): `N2_FORBIDDEN_NAMES` was not set in the T2 runs, so the name scan of `check-premises.sh` was skipped (`check-premises: note: N2_FORBIDDEN_NAMES not set; name scan skipped`). The user name was scanned by grep instead: the privacy grep of the fixtures (`grep -rn -e <user name> -e /home/ -e /tmp/ -e zygo-test-tmp fixtures/opencode/update`) gave no line after run 3, and the reviewer's grep gave the same; after the M2 hand edit no `…` is left in the screens.

## Test logic edits

- fixture fixtures/opencode/update/alone-1-connect.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/alone-1-dns.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/alone-1-log.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/control-1-connect.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/control-1-dns.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/control-1-log.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/control-1-screen.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/control-2-connect.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/control-2-dns.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/control-2-log.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/summary.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/zygo-1-connect.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/zygo-1-dns.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/zygo-1-log.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/zygo-1-screen.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/zygo-2-connect.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/zygo-2-dns.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)
- fixture fixtures/opencode/update/zygo-2-log.txt — new capture of the PU2 run (`scripts/premises/run-PU2.sh`, 2026-12-02; Files line)

## Test runs

| Command | Result | Wall time | Longest single test |
|---|---|---|---|
| Live run L1, attempt 1: `sh scripts/premises/run-PU2.sh` (mock upstream, temporary `HOME`, dummy key, loopback-only namespace) | exit 4, `PU2 not run: no OpenCode 2.x binary (opencode v2.4.3)`: a harness defect (OpenCode 2.x prints `opencode v<version>`; the script read the first word) | 1.9 s | — |
| Live run L1, attempt 2 (named harness failure: version text; fixed) | exit 1: zygo-1 had its request; in zygo-2 the typed prompt went into OpenCode's "Connect an integration" dialog, no request with `tracer-pu2` in 2 tries; control and alone runs did not start. Seen in zygo-1 and zygo-2: `opencode.ai:443`, `github.com:443` `CONNECT`s, log line `update check failed` | 2 min 17 s | — |
| Live run 3 (D76 v; the Escape fix in place), same command, output to a file | exit 0, `PU2 verified (OpenCode 2.4.3): announces_own_updates true; release_source none`. Release host `opencode.ai` in zygo-1, zygo-2, alone-1, in no control run; `github.com` only under zygo; no DNS query; log `update check failed` in zygo-1, zygo-2, alone-1, `update check skipped reason=policy-disabled` in control-1, control-2. 18 fixture files; privacy grep: no line | 1 min 4 s | — |
| T1 `sh scripts/premises/lib_test.sh` | 203 ok, 0 failed (R1, R3, R4 at 15; R6; V1-V7) | 41.7 s | one script; no case waits 10 s (no per-case timer) |
| T2 `sh scripts/accept/UP-6.sh`, before the record | exit 1, `UP-6: expected exactly one PU2 record, found 0` | 1.1 s | — |
| T2 `sh scripts/accept/UP-6.sh`, after the record | exit 0, `UP-6: ok` | 0.8 s | — |
| T3 `cargo test --locked -p zygo-config --test builtin minimum_agent_versions_match_premises` | 1 passed, 12 filtered out | 7.1 s (compile 7.1 s) | 0.00 s |
| T4 `cargo test --locked -p zygo-hooks --test shaping_hook equals_the_premise_row` | 2 passed, 28 filtered out | 21.4 s (compile 20.9 s) | 0.50 s (both) |
| T5 `cargo test --locked -p zygo-workspace --test slice_premise pw18_record_is_in_the_premises_document` | 1 passed, 9 filtered out | 4.6 s (compile 4.5 s) | 0.00 s |
| RP1 `run-all.sh` copies with stubs (`run-PU1.sh` stub exits 4): loop body reverted / fixed | reverted: exit 4, 14 lines (PU2 skipped); fixed: exit 4, 15 lines | 0.03 s each | — |
| RP2 `run-PU2.sh --verdict` on the V3 folder: control branch dropped / restored | reverted: exit 0, `pu2: verified` (wrong); restored: exit 4, `PU2 not run: mixed result: upd.invalid is also in control-1 (the control did not suppress it)` | 0.03 s each | — |
| RP3 `run-PU2.sh --verdict` on the V6 folder: pin comparison dropped / restored | reverted: `release_source: https://registry.npmjs.org/opencode-ai/latest version`; restored: `npm_result: the version is below the pin 2.4.3`, `release_source: none` | 0.03 s each | — |
| Test-edit check, run 1: `sh scripts/check-test-edits.sh b2426f296794a658cb3f5b9e1c796cd329338b78 docs/work/phase5/nodes/UP-6.md` | exit 1: `unreadable entry` (a prose line under `## Test logic edits`; moved to `## Plan`) | 4.1 s | — |
| Test-edit check, run 2 (same command, after the fix) | exit 0, `check-test-edits: ok (394 units)` | 4.0 s | — |
| T2 `sh scripts/accept/UP-6.sh` on the verified record (after run 3) | exit 0, `UP-6: ok` | 0.8 s | — |
| Test-edit check after run 3 (D76 v), with the 18 fixture entries | exit 0, `check-test-edits: ok (394 units)` | 4.1 s | — |
| Review round 1: `sh -n scripts/premises/run-PU2.sh` | exit 0 | 0.002 s | — |
| Review round 1: RP4 `run-PU2.sh --verdict` on a V8 folder: `- launch` dropped / restored | reverted: exit 4, `pu2: not run: mixed result: launch.invalid is also in control-1 control-2 (the control did not suppress it)`; restored: exit 0, `pu2: verified`, `release_request_hosts: upd.invalid` | 0.03 s each | — |
| Review round 1: T1 `sh scripts/premises/lib_test.sh` | 206 ok, 0 failed (V1-V10; new V8, V9, V10; V7 with the 2.4.3 line form) | 41.9 s | one script; no case waits 10 s (no per-case timer) |
| Review round 1: T2 `sh scripts/accept/UP-6.sh` | exit 0, `UP-6: ok` | 0.8 s | — |
| Review round 1: test-edit check | exit 0, `check-test-edits: ok (394 units)` | 4.3 s | — |
