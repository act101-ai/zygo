# backlog-remediation-8 Work Graph

<!-- work-graph -->

**Goal:** Close the five Medium backlog items (PH-15 stage instance pool, PH-21 mail core remainder and wake by exec, PH-22 mail scenario walks, phase11 LC_EN/EN1) and release zygo v0.9.7.
**Authority:** design.md; decisions.md; `docs/specs/2026-12-03-plugin-host-design.md`
**Run:** parallel=3 · worktrees=.worktrees/backlog-remediation-8/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target, with a name filter where the target is large; no full-suite or package-wide run — `CLAUDE.md` (user, Testing)
- Each test finishes in 10 s or less — `CLAUDE.md` (user, Testing)
- Format: `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` pass — `CLAUDE.md`
- A test that loads a default-set plugin needs `sh scripts/build-plugins.sh <name>` first — `CLAUDE.md` (Architecture, `plugins/`)
- No mail subject, body, address, host name or member name goes into a log, a usage row, a commit message or a ref name — design.md §3.2 (mail sync design S-C2)
- Only a plugin whose manifest sets `concurrent = true` gets more than one instance per session; the pool holds at most 4 — D4
- No node edits `docs/backlog.md`; the delivery removes the closed lines and adds the line of D7 — `CLAUDE.md` (Work graphs); D7

## Verification floor

- Rust: `cargo fmt --all --check`, `cargo fmt --manifest-path plugins/Cargo.toml --all --check`, then `cargo test --locked --no-fail-fast -p <crate>` for each changed crate: `zygo-plugin-host`, `zygo-plugins`, `zygo-proxy`, `zygo-workspace`, `zygo-mcp`, `zygo-hooks`, `zygo`
- Plugins: `sh scripts/build-plugins.sh zygo-mail`
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| P1 | Opt-in instance pool for stage plugins: manifest key `concurrent`, at most 4 instances per plugin and session, a lock per call instead of per chain (D4) · 5 🥟 | — | DONE | judgment | d6c36614; acceptance pass |
| M1 | Host call `probe.idle` (`zygo:host@1.3.0`) on the core idle rules; the plugin wake uses it; the hidden verb `zygo mail wake` is removed (D6, D8) · 5 🥟 | P1 | DONE | judgment | f86f4ee1; acceptance pass |
| M2 | One source for the mail texts and rules: the MCP mail tools come from the plugin only; one remote-address list and one sync gate; the unused core send is removed · 5 🥟 | — | DONE | implementation | 737eac09; acceptance pass |
| M3 | The plugin `zygo-mail` owns the verb `zygo mail`, `watch` and the sync child; the core parser has no `mail` verb; output and exit codes unchanged (D5) · 5 🥟 | M1, M2 | DONE | judgment | 5d0a5744; acceptance pass |
| W1 | Mail walks back, part 1: the 28 scenarios of mail sync design §19 and the branch scenarios, each with a planted-value failure · 5 🥟 | M3 | DONE | implementation | c113a366; acceptance pass |
| W2 | Mail walks back, part 2: the import and prune scenarios and the hook, wake and text scenarios, each with a planted-value failure · 5 🥟 | W1 | DONE | implementation | 8d6b62df; acceptance pass |
| L1 | Live check seam: `live-mail.sh --en1` installs from the marketplace `zygo-default-set` and refuses a binary without the seam; the release workflow refuses a binary with it (D3) · 2 🥟 | — | DONE | implementation | 5bec3475; acceptance pass |
| L2 | Live check LC_EN/EN1 runs 5 of 5 on a `test-hooks` build; fixture, premise record EN1 and its note rewritten from the run (D9) · 3 🥟 (risk: a live sub-check can fail for a new cause) | L1, M3 | DONE | judgment | 308066b3; acceptance pass |
| V1 | Workspace version 0.9.7 and the lock file · 1 🥟 | W2, L2 | DONE | mechanical | dbbaec8a; acceptance pass |
| F1 | The member hooks start the sync child only through `zygo-mail`; `zygo-workspace` holds no sync gate; the unused import `esc_lines` goes (D18) · 5 🥟 | — | DONE | judgment | 389ea9a2; acceptance pass |
| F2 | The core wake copy goes; only `ready_at` stays; wake tests with no plugin twin move to `zygo-mail` (D18) · 3 🥟 | — | DONE | implementation | b74defe1; acceptance pass |
| F3 | A fault in the background sync child prints nothing and exits 101 (S§8.3, D18) · 2 🥟 | — | DONE | implementation | 5610ae53; acceptance pass |
| F4 | `probe.idle` serves the first-party `zygo-mail` only (D18) · 2 🥟 | — | DONE | implementation | cf1b3213; acceptance pass |
| F5 | `pool_high_water` in test builds only; a fifth call waits for a free instance (D18) · 2 🥟 | — | DONE | implementation | dc480bf1; acceptance pass |
| F6 | `concurrent = true` refused without a proxy stage; non-stage calls run one at a time (D18) · 3 🥟 | F4, F5 | DONE | judgment | c229d37f; acceptance pass |
| F7 | EN1 run again on the final 0.9.7 code; design.md Changes entry: 1.4 and 1.5 are notes (D18) · 2 🥟 (risk: a live sub-check can fail for a new cause) | F1, F2, F3, F4, F5, F6, F12 | DONE | judgment | 6b05058d; acceptance pass |
| F8 | Plugin-side walk with scanner and planted values: #3 push race, #16 lost wakeup (D18) · 5 🥟 | — | DONE | implementation | 27644727; acceptance pass |
| F9 | Plugin-side walk: #5 secret stop, #14 crash seams, #17 push between push and prune, #18 clock (D18) · 5 🥟 | F8 | DONE | implementation | 29a8ef0c; acceptance pass |
| F10 | Plugin-side walk: #22 gap and failed start, #13 at full size or recorded not feasible (D18) · 3 🥟 (risk: #13 can exceed 10 s) | F9 | DONE | implementation | ff47a230; acceptance pass |
| F12 | The own-pane wake runs in `zygo-mail` through the hidden entry `wake-own`; `zygo-workspace` holds no wake copy; three stale comments fixed (D6, D18) · 5 🥟 (risk: the child process start can exceed the hook budget) | F1, F2, F8 | DONE | judgment | 83c7ef70; acceptance pass |
| F11 | The program backlog keeps only its header (D18) · 1 🥟 | F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F12 | DONE | mechanical | 47f10629; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-10 | Graph created from design.md. |
| 2026-12-10 | L1 attempt 1: keep failed: acceptance exit 1 |
| 2026-12-10 | L1 attempt 1: Acceptance changed to exit 0 on refusal (D12); cause: keep passes only exit 0, the contract expected non-zero |
| 2026-12-10 | M1 attempt 1: probe.idle host call done (88af4bf9); plugin wake port and verb removal not done; continues in M1 (no split) |
| 2026-12-10 | M2 attempt 1: MCP tools from plugin, core send removed (b4a56594); remote list and sync gate not moved; sent to triage |
| 2026-12-10 | M2 attempt 1 triage: finish in M2 via plugin verb entries remote and start; hooks and watch call the plugin; restore first-party check (D13) |
| 2026-12-10 | completion review: f3dae8c0 (fix pass 755f6881, 975e2c5b, e63abacb; local floor fmt, build-plugins, check-premises pass; crate tests in CI per D17) |
| 2026-12-10 | completion review: 2ac0df7e (D18 nodes; fix pass 6d11d416, 50681938, 4200a52a, dbdb253d, bf3d55e4, 34181d03, 74dc20d8, 355a62c9; local floor fmt, build-plugins, check-premises pass; crate tests in CI per D17) |
