# Plugin Host Work Graph

<!-- work-graph -->

**Goal:** Build the plugin host of the plugin host design (PH§6.14 items 1 to 4: host, marketplace support, publish path, the move of each default-set module) so that the `zygo` binary holds only the core of PH§5.1; the four Phase 6 features (P6-1, P6-3, P6-4, P6-6) are not in this graph, because each spec is rewritten as a plugin spec first (D17).
**Authority:** the plugin host design `docs/specs/2026-12-03-plugin-host-design.md` (PH§n, premises PPn) with its ledger `docs/work/plugin-host/decisions.md` (rows Dn); base `docs/specs/2026-11-18-zygo-design.md` (§n); host contract `docs/specs/2026-11-30-host-contract-design.md` (HC§n); feature modules `docs/specs/2026-12-01-feature-modules-design.md` (FM§n); plugin sources `docs/specs/2026-12-01-plugin-sources-design.md` (PS§n); Phase 6 frame `docs/specs/2026-12-03-phase-6-design.md` (P6§n); auth providers `docs/specs/2026-12-03-auth-providers-design.md` (A§n); sizing `docs/sizing.md`.
**Run:** parallel=3 · worktrees=.worktrees/plugin-host/ · disk-per-node=—

To continue in any session: "resume the work in `docs/work/plugin-host/graph.md`".

The 🥟 size of each node is at the end of its Node cell and on the `**Size:**` line of its contract (`docs/sizing.md`). The program is 27 nodes and 203 🥟. `graph.md` holds at most 25 open rows; PH-26 and PH-27 wait in `backlog.md`.

## Global constraints

Project rules:

- Size each work item in 🥟 — `CLAUDE.md` "Work graphs"; `docs/sizing.md`.
- When the graph is complete, the delivery pull request deletes `graph.md`, `history.md` and `nodes/`; `decisions.md` and `design.md` stay; `backlog.md` stays only with open lines — `CLAUDE.md` "Work graphs".
- Each Acceptance command is scoped to one crate and one test target or name filter, or is one script of `scripts/accept/`; no workspace-wide run in a node; each test takes at most 10 seconds — operator, "Scope tests and CI to blast radius", "Maximum 10 seconds per test" (in force 2026-12-04); `scripts/accept/FM-32.sh` is the precedent of an acceptance script.

Plugin host (prefix PH); spec: `docs/specs/2026-12-03-plugin-host-design.md` (PH§n):

- The four Phase 6 features P6-1, P6-3, P6-4 and P6-6 get no node here; their specs are rewritten against `zygo:host@1` first. P6-7 (auth providers) is core and its nodes do not change — `docs/specs/2026-12-03-plugin-host-design.md` PH§3, PH§6.14 (D17).
- The benchmark harness is not built; only attribution is — `docs/specs/2026-12-03-plugin-host-design.md` PH§3 (D7).
- No plugin runs as a separate program or a native library; no client adapter, redaction, auth provider or usage meter becomes a plugin — `docs/specs/2026-12-03-plugin-host-design.md` PH§3 (D3, D6).
- No hot reload: a changed plugin applies at the next launch — `docs/specs/2026-12-03-plugin-host-design.md` PH§3.
- An upgrade changes nothing for the user: a migration node changes no golden file, no expected value and no test function of the no-change set of HC§6.10; it changes only the code that builds a test's input — `docs/specs/2026-12-03-plugin-host-design.md` PH-C1, PH§6.13 (D25); `docs/specs/2026-11-30-host-contract-design.md` HC§6.10 "The rule for a migration row".
- A migration node is done when the no-change set passes with its module removed from `Module::ALL`; `docs/conformance.md` is written again after each such node (`ZYGO_WRITE_CONFORMANCE=1`) — `docs/specs/2026-12-03-plugin-host-design.md` PH§6.13, PH§11 (D25).
- A hook always exits 0; a plugin fault (trap, deadline, memory) is an absent contribution, a guard fault allows, three faults turn the plugin off for the session — `docs/specs/2026-12-03-plugin-host-design.md` PH-C2, PH§6.5 (D16).
- Call limits: 50 ms for proxy stages, guards, HUD segments and shaping filters; 2 s for hooks, MCP tools and verbs; 64 MiB for each instance — `docs/specs/2026-12-03-plugin-host-design.md` PH§6.2 (D13).
- Size limits: `zygo/plugin.wasm` up to 16 MiB, plugin total up to 20 MiB, every other file 1 MiB — `docs/specs/2026-12-03-plugin-host-design.md` PH§6.7 (D19).
- The usage store holds metadata only (plugin names, versions, digests); each new usage field is additive and `SCHEMA_VERSION` does not change — `docs/specs/2026-12-03-plugin-host-design.md` PH-C3, PH-C4.
- No CI test measures elapsed time; speed is a live premise — `docs/specs/2026-12-03-plugin-host-design.md` PH-C5.
- No CI test uses the network; a test uses a local git repository as the marketplace — `docs/specs/2026-12-03-plugin-host-design.md` PH-C6.
- Redaction runs before any plugin proxy stage; a plugin never gets the key store, an auth token, a raw request or the usage database handle — `docs/specs/2026-12-03-plugin-host-design.md` PH-C7, PH§6.6.
- `zygo-plugin-host` depends on no workspace crate other than `zygo-core`, `zygo-config`, `zygo-usage` and `zygo-results`; the crates form no cycle — `docs/specs/2026-12-03-plugin-host-design.md` PH-C8.
- A launch waits for the network at most 20 s in total; nothing is written to `~/.claude` or the user's OpenCode config — `docs/specs/2026-12-03-plugin-host-design.md` PH-C9, PH-C10.
- A plugin from a marketplace gets no right and no file root other than `data` and `session` that it does not declare and a person does not approve; nothing third-party is pre-approved — `docs/specs/2026-12-03-plugin-host-design.md` PH§6.6, PH§6.11, PH§6.16 (D10, D18).
- In `zygo serve` only the team config's proxy-stage plugins run — `docs/specs/2026-12-03-plugin-host-design.md` PH§6.12 (D24).
- Each premise run has its record in `fixtures/` and a row in `docs/premises.md`; an outcome that changes the design is a new ledger row before the node that depends on it starts — `docs/specs/2026-12-03-plugin-host-design.md` PH§8.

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
| PH-1 | Host core: crate `zygo-plugin-host`, WIT `zygo:host@1`, load and call of a component at each extension point, deadlines, memory limit, faults as absent contributions, three faults off, interface mismatch line, duplicate names refused (13 🥟) | — | DONE | judgment | 2caac664; acceptance pass |
| PH-2 | Precompiled cache: `<digest>-<engine>.cwasm`, hit, miss, mismatch and bad file compile again (3 🥟) | PH-1 | DONE | implementation | 42f499ca; acceptance pass |
| PH-3 | Host imports, rights and file roots: `log`, `config`, `state`, `results`, `session`, `clock`; `exec` and `git` only when declared; roots `data`, `session`, `repo`, `workspace`; component inspection (8 🥟) | PH-2 | DONE | judgment | 2004a388; acceptance pass |
| PH-4 | Attribution tables: `plugin_sets`, `plugin_faults`, the session record, column `plugin_set` on `requests`; `SCHEMA_VERSION` unchanged, old rows read (3 🥟; D27) | — | DONE | implementation | 4661c261; acceptance pass |
| PH-5 | Marketplace support: the `zygo/` part, manifest, export, import and size checks, code items, snapshot without `zygo/`, rights and roots in the approval text (8 🥟) | PH-3 | DONE | judgment | 54b734c0; acceptance pass |
| PH-6 | Config: `[plugin.<name>]` tables over the layers, profile key `plugins_exact` (3 🥟) | — | DONE | implementation | ba575583; acceptance pass |
| PH-7 | Launch: selection (default set, profile, `plugins_exact`, toggles), refusal lines, offline missing-plugins line, precompile, the session's active set and its usage record (8 🥟) | PH-4, PH-5, PH-6 | DONE | judgment | 44bc6675; acceptance pass |
| PH-8 | `zygo usage --plugins`: tokens, cost and time by plugin set, each plugin with and without (2 🥟) | PH-4 | DONE | implementation | 0376de56; acceptance pass |
| PH-9 | MCP tool seam: plugin tools in `tools/list` and `tools/call`, instance pool, a fault is an error result that names the plugin (5 🥟) | PH-7 | DONE | judgment | 92c8d97f; acceptance pass |
| PH-10 | Verb, doctor check and config check seams: `zygo <verb>` runs a plugin verb, `zygo doctor` and `zygo config check` run plugin checks (5 🥟) | PH-7 | DONE | implementation | bf0ee604; acceptance pass |
| PH-11 | Hook seam: `zygo hook <name>` runs plugin hooks; the client wiring lists them; a fault exits 0 (8 🥟) | PH-7 | DONE | judgment | d8b6a794; acceptance pass |
| PH-12 | HUD segment and session-text sentence seams; the `plugin <name> off: faults` line (5 🥟) | PH-7 | DONE | implementation | 31af92e6; acceptance pass |
| PH-13 | Shaping filter seam: plugin filters in the shaping pipeline (3 🥟) | PH-12 | DONE | implementation | 69c2f574; acceptance pass |
| PH-14 | Guard and metric seams: plugin guards in the `PreToolUse` chain, a fault allows; plugin metrics in `zygo usage --modules` (5 🥟) | PH-7, PH-8 | DONE | judgment | 675714d6; acceptance pass |
| PH-15 | Proxy stage seam after `redaction`; the plugin set on each request row; `zygo serve` runs the team's stages only (8 🥟) | PH-7 | DONE | judgment | fd025567; acceptance pass |
| PH-16 | `zygo-compact` moves out of the binary, with the publish path it needs: `plugins/`, the plugin build, the CI units, the local test marketplace of the default set, the no-change script (13 🥟) | PH-9, PH-10 | DONE | judgment | 98ef8eb2; acceptance pass |
| PH-17 | Release steps: the release builds each `.wasm`, opens the `act101` change, and the pin writes each plugin digest to the pre-approved list (5 🥟) | PH-16 | DONE | implementation | 1709ff76; acceptance pass |
| PH-18 | `zygo-hud` moves out of the binary: the line 1 segments of `statusline` (8 🥟; D31) | PH-16, PH-12 | DONE | judgment | 2f9c7f84; acceptance pass |
| PH-19 | Premises PP1, PP2, PP5: hook-path cost, binary size, proxy-path cost (3 🥟; a fail of PP1 reshapes PH-20 to PH-24; D26) | PH-18, PH-11, PH-15 | DONE | judgment | 29646341; acceptance pass |
| PH-20 | `zygo-shaping` moves out of the binary: filters `cargo-test`, `pytest`, `go-test`, `dedup` (8 🥟) | PH-19, PH-13 | DONE | judgment | 77c9fae9; acceptance pass |
| PH-21 | `zygo-mail` moves out of the binary: mail tools, verb `mail`, segments `name` and `mail` (13 🥟; D28) | PH-20 | DONE | judgment | 4c9c50cc; acceptance pass |
| PH-22 | Mail sync moves into `zygo-mail`; the crate `zygo-mail-sync` is removed (13 🥟; D28) | PH-21 | DONE | judgment | 8baaef82; acceptance pass |
| PH-23 | `zygo-workspace` moves out of the binary: modules `workspace` and `workspace_tool` (20 🥟; D28) | PH-22 | DONE | judgment | 96f05324; acceptance pass |
| PH-24 | `zygo-work` moves out of the binary: modules `work_units`, `plan`, `lead_edit` (20 🥟; D28, D32) | PH-23, PH-14 | DONE | judgment | c72af04b; acceptance pass |
| PH-25 | Premises PP3, PP4: plugin sizes, reproducible build (3 🥟; a fail of PP4 changes PH-26; D26) | PH-24, PH-17 | DONE | judgment | 61e56d18; acceptance pass |
| PH-26 | The default set ships: the six plugins published to `act101`, the tag pinned, `default_on` and the pre-approved digests set; `cli_surface` and an offline launch pass against the built-in data (5 🥟; D29, D30) | PH-25, PH-17 | IN-PROGRESS | judgment | wt .worktrees/plugin-host/PH-26; attempts=0 |
| PH-27 | Documents: the base-spec changes of PH§12, `CLAUDE.md` crate list, `docs/conformance.md` (5 🥟) | PH-26 | TODO | implementation | — |

## Log

| Date | Event |
|------|-------|
| 2026-12-04 | Graph created from the plugin host design (PH§6.14 items 1 to 4); PH-26 and PH-27 wait in backlog.md. P6-1, P6-3, P6-4 and P6-6 are not planned (D17). Rows D26 to D32 proposed. |
