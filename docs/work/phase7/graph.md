# Phase7 Work Graph

<!-- work-graph -->

**Goal:** Fix the 11 open high lines of `docs/work/phase7/backlog.md`, deliver the default plugins from the zygo marketplace (D21), and prepare the release v0.6.7.
**Authority:** design.md, with its ledger decisions.md (rows Dn); status line `docs/specs/2026-11-30-status-line-design.md` (SL§n); auth providers `docs/specs/2026-12-03-auth-providers-design.md` (A§n, premises PAn); plugin sources `docs/specs/2026-12-01-plugin-sources-design.md` (PS§n); plugin host `docs/specs/2026-12-03-plugin-host-design.md` (PH§n); host contract `docs/specs/2026-11-30-host-contract-design.md` (HC§n); client model `docs/specs/2026-11-25-client-model-design.md` (K§n); zygo marketplace `docs/specs/2026-12-07-zygo-marketplace-design.md` (MK§n, premises MK-Pn).
**Run:** parallel=3 · worktrees=.worktrees/phase7/ · disk-per-node=—

To continue in any session: "resume the work in `docs/work/phase7/graph.md`".

The 🥟 size of each node is at the end of its Node cell and on the `**Size:**` line of its contract (`docs/sizing.md`). The program is 21 nodes and 57 🥟; HB-3 (1 🥟) is dropped (D21), so 56 🥟 remain in the plan.

## Global constraints

- Size each work item in 🥟 — `CLAUDE.md` "Work graphs"; `docs/sizing.md`.
- When the graph is complete, the delivery pull request deletes `graph.md`, `history.md` and `nodes/`; `decisions.md` and `design.md` stay; `backlog.md` stays only with open lines — `CLAUDE.md` "Work graphs".
- Each Acceptance command is scoped to one crate and one test target or name filter, or is one script of `scripts/accept/`; no workspace-wide run in a node; each test takes at most 10 seconds — operator's standing instructions "Scope tests and CI to blast radius" and "Maximum 10 seconds per test" (2026-12-06).
- Each node checkout builds with its own target dir: no shared `CARGO_TARGET_DIR`, because cargo reuses a build of another checkout — quota-hud graph Log, "Acceptance passes with the node's own target dir; keep without CARGO_TARGET_DIR" (2026-12-06).
- A node that needs a built plugin builds it in its own checkout (`sh scripts/build-plugins.sh <name>`) and deletes `plugins/target/` before `keep`; no `.wasm` file is committed — `CLAUDE.md` "Architecture" (`plugins/`); quota-hud graph Log, "keep without CARGO_TARGET_DIR" (2026-12-06).
- No CI test runs a real `codex` program or reads a real login; the live premise PA7 runs by hand with made-up tokens and a scratch `CODEX_HOME` — `docs/specs/2026-11-25-client-model-design.md` K§4 K-C5; `docs/specs/2026-12-03-auth-providers-design.md` A§7.
- Each premise run has its record in `fixtures/` and a row in `docs/premises.md`; an outcome that changes the design is a new ledger row before the dependent work goes on — `docs/specs/2026-12-03-auth-providers-design.md` A§7.
- A spec change is a dated amendment in the spec section that the node names, with the ledger row id — D2, D3, D4, D5, D6, D9.
- No node makes a tag or a push; the marketplace repository, its deploy key and secret, its rulesets and the prerelease tag are operator actions, an `open` row of MK-6; no node writes to the act101 repository — D10, D17, D21, D22.
- The release version is 0.6.7, an odd patch number for the project's own changes — `CLAUDE.md` "Releases"; D10.

## Verification floor

- Rust tests, each crate that a node changes: `cargo test --locked --no-fail-fast -p <crate>` (CI, one call for each planned crate) — `CLAUDE.md` "Commands"
- Plugin `zygo-work`: `sh scripts/build-plugins.sh zygo-work && cargo test --manifest-path plugins/Cargo.toml --locked --no-fail-fast -p zygo-work` — `.github/workflows/ci.yml`
- Format: `cargo fmt --all --check` — `CLAUDE.md` "Commands"
- Scan of every file: `cargo test -p zygo-scan --test forbidden_content` — `CLAUDE.md` "Architecture"
- Premises: `sh scripts/check-premises.sh` → exit 0 — `CLAUDE.md` "Commands"
- Pin: `sh scripts/pin-builtin-marketplace.sh --check` → exit 0 until MK-2 deletes the script (D17); from MK-2 on, `cargo test --locked -p zygo-config --test pin` — `scripts/pin-builtin-marketplace.sh`; D17
- Marketplace tree (from MK-1 on): `sh scripts/build-marketplace.sh` → exit 0 — D15; `docs/specs/2026-12-07-zygo-marketplace-design.md` MK§6.3
- CI scripts: `python3 -m unittest discover -s scripts/ci -p '*_test.py'` — `CLAUDE.md` "Commands"

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| HB-1 | Item 2 (phase5:99): the `plan_status` secret pass also checks the act-lite store when the session has a repository; a store that cannot be read refuses; SL§6.7 amended (1 🥟) | — | DONE | judgment | a147abf1; acceptance pass |
| HB-2 | Item 3 (phase5:100): `plan_status` refuses a `program` that holds a secret, in the plugin `zygo-work` and its mirror in `crates/zygo-work`; SL§6.7 amended (2 🥟) | HB-1 | DONE | judgment | 0419e3df; acceptance pass |
| HB-3 | The act101 cycle for the changed `zygo-work` plugin: an `open` row for the operator (act101 change and tag), then `scripts/pin-builtin-marketplace.sh <tag>` writes the new digest (1 🥟; waits on the operator) | HB-2 | DROPPED(replaced by MK nodes, D21) | judgment | wt .worktrees/phase7/HB-3; attempts=0 |
| HB-4 | Items 5 and 6 (phase6:52, 68, 77): Codex refresh locks `auth.lock` then `auth.json.lock` with a bounded wait, and promotes or removes `auth.json.zygo-recovery` under the lock; premise PA7; A§5.6 amended (5 🥟; PA7 can reshape the lock call) | — | DONE | judgment | 8fd8eee9; acceptance pass |
| HB-5 | Item 10 (phase6:19): `Auto::set_reporting` reads the key file before the OS write; `zygo auth <p> add` prints the true message with the file path and exits 1 (1 🥟) | — | DONE | implementation | ddc531e8; acceptance pass |
| HB-6 | Item 4 (phase6:18): `zygo auth server add\|list\|rm` for `[server] token`; `zygo auth list` shows a `server` line; A§5.7 amended (2 🥟) | HB-4, HB-5 | DONE | implementation | ba4b49c4; acceptance pass |
| HB-7 | Item 11 (phase5:150): `marketplace update` checks `sha` entries too and shows a source move (old and new source) in each `Change`; PS§6.8 amended (3 🥟) | — | DONE | judgment | 70c39c91; acceptance pass |
| HB-8 | Item 7 (phase6:41): a `long_context` tier on GPT `openai` routes, only where the model's own vendor price page states it (1 🥟; the page check can reduce it to no row) | — | DONE | implementation | e1af4480; acceptance pass |
| HB-9 | Item 8 (phase5:187): `TOOL_CALL_STATS_SQL` counts a NULL or non-text `module`/`tool` under the empty name and an all-NULL `ok` group as 0 failed (1 🥟) | — | DONE | implementation | cd018cfd; acceptance pass |
| HB-10 | Item 9 (phase6:21): the session status of a pinned main role (`m@p`) shows `m` and its window data before the first request (1 🥟) | — | DONE | implementation | 190472dc; acceptance pass |
| HB-11 | Item 12 (phase5:180): when the plugin snapshot fails, an explicit style request also gets its not-applied line after `plugins: partial` (1 🥟) | — | DONE | implementation | 1a2bf620; acceptance pass |
| HB-12 | Release preparation v0.6.7: workspace version 0.6.6 to 0.6.7 in `Cargo.toml` and `Cargo.lock`; no tag, no push (1 🥟) | HB-1, HB-2, HB-4, HB-5, HB-6, HB-7, HB-8, HB-9, HB-10, HB-11, HB-13, MK-1, MK-2, MK-3, MK-4, MK-5, MK-6, MK-7, MK-8 | DONE | mechanical | 7c267c82; acceptance pass |
| HB-13 | D13: a deadline miss at a hot point (stage, guard, segment, filter) gives an absent contribution and does not count toward turning the plugin off; a trap or memory fault still counts; PH§6.5 amended (1 🥟) | — | DONE | implementation | b287814e; acceptance pass |
| MK-1 | MK§6.1 to MK§6.3: the folder `marketplace/` (README, licence, manifest head, the act-lite copy of `scripts/vendor-act-lite.sh`) and `scripts/build-marketplace.sh`, whose tree `target/marketplace/` passes `zygo plugin check`; scope inputs; premise MK-P3 (5 🥟) | — | DONE | judgment | d009b243; acceptance pass |
| MK-2 | MK§6.5: the built-in marketplace is `zygo` (`github:act101-ai/zygo-marketplace`, ref `v<version>`); `zygo-config/build.rs` compiles in the pin file of `ZYGO_MARKETPLACE_PIN`; the act101 pin data, fixture and pin script are deleted; tests take the `zygo:` ids (8 🥟) | MK-1 | DONE | judgment | c4bebe86; acceptance pass |
| MK-3 | MK§6.8: the alias `act101:<moved plugin>` → `zygo:<plugin>` in each config reader, the `config check` warning, and the one-time rewrite `zygo_plugins::migrate` of the user config and the approvals file; MK§11 items 1 to 11 (5 🥟) | MK-2 | DONE | judgment | 7dab33fd; acceptance pass |
| MK-4 | MK§6.6: with act101 installed (a user marketplace plugin `act101`, or a client-own `act101`), `zygo:act-lite` is left out; the installers enable no act101 plugin; premise MK-P2 (5 🥟; MK-P2 can remove the client-own case) | MK-2 | DONE | judgment | 4eaf31ac; acceptance pass |
| MK-5 | MK§6.4: `scripts/publish-marketplace.sh`; `release.yml` jobs `ci` → `marketplace` → `build` (with the pin) → `publish`; no `ACT101_TOKEN`; tested against a local bare repository (5 🥟) | MK-1, MK-2 | DONE | judgment | 308affaa; acceptance pass |
| MK-6 | MK§10: the operator actions of D22 (an `open` row), then one prerelease tag proves the flow on the real repository; record of premise MK-P1 (1 🥟; waits on the operator) | MK-5 | DONE | judgment | 6db205e5; acceptance pass |
| MK-7 | MK§9 slice MK-7: dated spec notes (§15, PS, NP, PH), `CLAUDE.md`, `docs/premises.md` rows MK-P1 to MK-P3, `docs/live-checks.md` (2 🥟) | MK-1, MK-2, MK-3, MK-4, MK-5, MK-6, MK-8 | DONE | implementation | 2a74e432; acceptance pass |
| MK-8 | MK§6.7: the client plugin `zygo` leaves the binary and becomes `zygo:zygo` of the marketplace, written by `scripts/build-marketplace.sh` (5 🥟; the operator can drop it, D20) | MK-2, MK-4 | DONE | implementation | 13ed0b90; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-06 | Graph created from design.md (items 2 to 12 of the triage of 2026-12-06; item 1 refuted, no node); 12 nodes, 20 🥟. D2 to D10 approved by the operator; D1 waits for Gate 1. |
| 2026-12-06 | HB-13 added (D13): hot-point deadline misses no longer turn a plugin off; HB-12 depends on it; 13 nodes, 21 🥟. |
| 2026-12-07 | review: whole-branch review 3c7c5121..5cbfa0e8: 1 medium, 4 low; fix pass 6ea6e0c2 fixed 1-4, item 5 backlogged; scoped floor on 6ea6e0c2: 13 node test targets pass, HB-2 script ok, fmt ok |
| 2026-12-07 | MK-1 to MK-8 added from the zygo marketplace design (D21); HB-3 dropped, replaced by D21; HB-12 depends on each MK node. MK-5 also waits on MK-2 and MK-8 on MK-4 (shared files). 21 nodes, 57 🥟. |
| 2026-12-07 | Gate 1 for MK-1..MK-8: approved 2026-12-07 "yes" |
| 2026-12-07 | MK-1 attempt 1: marketplace tree, vendor script, scope inputs, MK-P3 accepted; keep failed: scope_test test_fixture_folder_changes_the_crates_that_read_it, new premise record folder fixtures/zygo-marketplace is not in the no-reader set (like mail-sync) |
| 2026-12-07 | completion review: d029d462 (2 reviewers: HB 6 findings, MK 6 findings; fix pass d194dbfa, d029d462 fixed 12 items; 8 to backlog, 1 to D29; scoped floor passed on d029d462) |
| 2026-12-07 | CI fix: rc.1 run 47861744333 failed 10 tests + 2 script jobs, all from the branch, none from the version; fixed in c14da821, 35b25052; v0.6.7-rc.2 (0dfdb0e3) run 47871526998 |
| 2026-12-07 | completion floor: 9f8b scoped floor passed on 706fdc61 (fmt, 12 cargo targets, scripts/ci 168, check-premises) |
