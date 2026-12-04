# Phase 6 Work Graph

<!-- work-graph -->

**Goal:** Build each item of the Phase 6 design (`docs/specs/2026-12-03-phase-6-design.md` §1); the first item in this graph is P6-7, auth providers.
**Authority:** the phase frame `docs/specs/2026-12-03-phase-6-design.md` (P6§n) and these specs: auth providers `docs/specs/2026-12-03-auth-providers-design.md` (A§n, premises PAn) with its ledger `docs/work/auth-providers/decisions.md` (rows A-Dn; AP nodes: P6-7); base `docs/specs/2026-11-18-zygo-design.md` (§n); client model `docs/specs/2026-11-25-client-model-design.md` (K§n); workspace definition `docs/specs/2026-11-24-workspace-definition-design.md` (R§n); sizing `docs/sizing.md`.
**Run:** parallel=3 · worktrees=.worktrees/phase6/ · disk-per-node=—

To continue in any session: "resume the work in `docs/work/phase6/graph.md`".

How to add a feature to this graph: take a new id prefix, add one row to "Features", one group to "Global constraints", the node rows at the end of "Nodes" and the contracts in `nodes/`. `graph.md` holds at most 25 open rows; more open rows go to `backlog.md`.

## Features

| Prefix | Item | Spec | Nodes | 🥟 | Other items depend on |
|--------|------|------|-------|----|-----------------------|
| AP | P6-7 Auth providers | A§1 to A§9 | AP-1 to AP-18 | 79 | AP-11 (P6-6 quota HUD: login mode in the status line data, A§5.4) |

The 🥟 size of each node is at the end of its Node cell and on the `**Size:**` line of its contract (`docs/sizing.md`).

## Global constraints

Project rules:

- Size each work item in 🥟 — `CLAUDE.md` "Work graphs"; `docs/sizing.md`.
- When the graph is complete, the delivery pull request deletes `graph.md`, `history.md` and `nodes/`; `decisions.md` stays; `backlog.md` stays only with open lines — `CLAUDE.md` "Work graphs".
- No CI test measures wall-clock time or has a deadline; a clock that a test needs is injected — `docs/specs/2026-11-25-client-model-design.md` K§4 K-C6.
- No CI test runs a real `claude`, `opencode` or `codex` program, and no CI test reads a real login — `docs/specs/2026-11-25-client-model-design.md` K§4 K-C5.
- Each Acceptance command is scoped to one crate and one test target or name filter; no workspace-wide run in a node; each test takes at most 10 seconds — operator, "Scope tests and CI to blast radius", "Maximum 10 seconds per test" (in force 2026-12-03).

Auth providers (prefix AP); spec: `docs/specs/2026-12-03-auth-providers-design.md` (A§n):

- The `grok` kind, premise PA6 and the built-in `xai` provider are not built — `docs/specs/2026-12-03-phase-6-design.md` §9; A§ "Changes" (A-D34).
- A token never appears in a log, a result, the usage store, a session file, `config show`, an error body or a fixture — `docs/specs/2026-12-03-auth-providers-design.md` A-G5.
- zygo never reads, stores or renews a Claude login — `docs/specs/2026-12-03-auth-providers-design.md` A§5.5 (A-D20).
- zygo has no OAuth login code and keeps no copy of a vendor token — `docs/specs/2026-12-03-auth-providers-design.md` A§5.6, A§5.7 (A-D25, A-D26).
- No compatibility layer and no converter for the old config form — `docs/specs/2026-12-03-auth-providers-design.md` A§3, A§5.2 (A-D19).
- The built-in roles stay unpinned; each Claude model lists `anthropic` before `claude` — `docs/specs/2026-12-03-auth-providers-design.md` A§5.3 (A-D21).
- No README text and no help line beyond the verb list tells of more than one account — `docs/specs/2026-12-03-auth-providers-design.md` A-G3 (A-D7).
- The tests of the kinds use a temporary `CODEX_HOME`, a local fake Codex backend, a local fake token endpoint and fake `claude` and `codex` programs on `PATH` — `docs/specs/2026-12-03-auth-providers-design.md` A§6.
- Only AP-1, AP-2 and AP-17 use the operator's logins, and no node runs `codex login` — `docs/specs/2026-12-03-auth-providers-design.md` A§7; D4.
- A premise outcome that changes the design is a new ledger row before the node that depends on it starts — `docs/specs/2026-12-03-auth-providers-design.md` A§7.

## Verification floor

- Rust tests, each crate that a node changes: `cargo test --locked --no-fail-fast -p <crate>` (CI, one call for each planned crate) — `CLAUDE.md` "Commands"
- Format: `cargo fmt --all --check` — `CLAUDE.md` "Commands"
- Scan of every file: `cargo test -p zygo-scan --test forbidden_content` — `CLAUDE.md` "Architecture"
- Premises: `sh scripts/check-premises.sh` → exit 0 — `CLAUDE.md` "Commands"
- Conformance: `cargo test -p zygo-core --test conformance` — `CLAUDE.md` "Commands"
- CI scripts: `python3 -m unittest discover -s scripts/ci -p '*_test.py'` — `CLAUDE.md` "Commands"

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| AP-1 | Premise PA5: the record of the role names that Claude Code sends in login mode (2 🥟; a fail changes AP-8) | — | DONE | judgment | f0e6ddf8; acceptance pass |
| AP-2 | Premises PA1, PA2, PA3: the facts of the Codex backend request, of `auth.json` and its refresh, and the model list (3 🥟; can change or cancel AP-13, AP-14) | AP-1 | DONE | judgment | 6bde63a2; acceptance pass |
| AP-3 | Config form: `[provider.<name>]` entries with a kind, `[[model.route]]`, the merge, each refusal, the old form refused; catalog and test configs converted (8 🥟) | — | DONE | judgment | d98c7186; acceptance pass |
| AP-4 | Pins: `<model>@<provider>` at each place that names a model; `resolve()` gives the pinned route only (5 🥟) | AP-3 | DONE | implementation | 7a29fbab; acceptance pass |
| AP-5 | `zygo auth <provider> add, list, status, rm` for `api-key` providers; `zygo keys` is removed (3 🥟) | AP-3 | DONE | implementation | 55487585; acceptance pass |
| AP-6 | The kind seam at stage 5: `ProviderKind` with the `api-key` kind; no change of behaviour (3 🥟) | AP-4 | DONE | judgment | a51a7e4a; acceptance pass |
| AP-7 | The `claude` kind: every session resolves roles; the login header goes only to its host; `PassthroughStage` and the session flag are removed (8 🥟) | AP-6 | DONE | judgment | 99398864; acceptance pass |
| AP-8 | Launch mode from the config: login mode when a role resolves first to a `claude` provider, with the model rows and the profile; the pin refusal for OpenCode (5 🥟; PA5) | AP-7, AP-1 | DONE | judgment | 73fd824e; acceptance pass |
| AP-9 | `--passthrough` ends: the flag exits 2, the loadout key is removed, a pool member pins its Claude roles to `claude` and gets no profile (8 🥟) | AP-8, AP-5 | DONE | judgment | 7e633af4; acceptance pass |
| AP-10 | Claude accounts: the profile field `claude_account` sets `CLAUDE_CONFIG_DIR` at launch (2 🥟) | AP-9 | DONE | implementation | 375c3ebe; acceptance pass |
| AP-11 | Status line: the mode segment shows the main role's provider for a subscription kind; the status line data holds the login mode (3 🥟) | AP-8 | DONE | implementation | a7f7e96a; acceptance pass |
| AP-12 | Serve mode refuses subscription providers at start, at reload and in `config check` (2 🥟) | AP-10 | DONE | implementation | 1d7b1563; acceptance pass |
| AP-13 | The `codex` kind: token from the account's `auth.json`, the headers and forced fields of PA1, the scrub, `zygo_auth_missing`, the GPT routes of PA3 (8 🥟; PA1, PA3) | AP-7, AP-2 | DONE | judgment | 83dbd6bd; acceptance pass |
| AP-14 | The `codex` refresh: one refresh per account under a file lock, atomic write, `zygo_auth_refresh_failed` (5 🥟; PA2) | AP-13 | DONE | judgment | 62bd1faa; acceptance pass |
| AP-15 | `zygo auth` for the `claude` and `codex` kinds: add with the vendor program, list, status, rm (5 🥟) | AP-5, AP-10, AP-14 | DONE | implementation | af9fea8e; acceptance pass |
| AP-16 | Documents and live scripts say the `claude` kind in place of passthrough (3 🥟) | AP-11, AP-12, AP-15 | DONE | implementation | ca88d5ff; acceptance pass |
| AP-17 | Live acceptance: A-G1 in one session, the pass results of PA1 and PA2, the operator's converted config checks clean (3 🥟) | AP-16 | DONE | judgment | de6a1fb3; acceptance pass |
| AP-18 | Launch mode uses the stage 2 resolver; no second copy of the rules (3 🥟; D8) | AP-17 | DONE | implementation | 07a0f773; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-03 | Graph created; P6-7 (prefix AP) planned from the auth providers design. P6-1, P6-3, P6-4 and P6-6 are not planned yet. |
| 2026-12-04 | AP-2: PA1 token usable by a third program; backend requires Authorization, store=false, stream=true; instructions optional and accepted, so AP-13 sends it (no design change). PA2 refresh form found, refresh token rotates. PA3 plan is prolite; model ids recorded. |
| 2026-12-04 | completion review: 9a068fbc |
| 2026-12-04 | AP-18 kept; floor on 1595d778: 4466 tests pass, fmt, premises, CI scripts 155 OK |
