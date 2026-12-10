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
