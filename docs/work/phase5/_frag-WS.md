# Fragment WS: prefixes `WS`, `REL`, `UP`, `EN`, `LQ`

Authority: `docs/specs/2026-12-01-workspace-slice-design.md` (`WS§n`), `docs/specs/2026-11-25-client-model-design.md` K§6.5 (`K§n`), `docs/specs/2026-11-30-auto-enlistment-design.md` (`E§n`), `docs/specs/2026-11-30-lead-quick-edit-design.md` L§6.11 (`L§n`), `docs/roadmap/phase-5.md` "Plan of work" items 4, 9, 10.

Rows that are done on `main`: none of P5-31, P5-32, P5-41, P5-42, P5-43. P5-40 is built in part (pull request #324, merge `7005e382`, commits `13a41fc7`, `e052639e`, `a82ba9a6`); the `EN` nodes cover the rest (see "Not done / doubts").

## Rows

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| EN-1 | Enlistment base: `Store::live_direct`, the sweep as a function, the tests of E§11 steps 1 to 3 | — | TODO | implementation | P5-40 |
| EN-2 | Premise EN1 and the live check of enlistment: measurement and records | WS-3 | TODO | implementation | P5-40 |
| EN-3 | The direct start: the missing rules and lines of E§5.1, E§5.4, E§5.5, E§7.2, E§8; the tests of E§11 steps 4 and 5 | EN-1 | TODO | judgment | P5-40 |
| EN-4 | A direct member in the hooks: Stop block in each phase, item 8 tails for each client, HUD phase | EN-2 | TODO | implementation | P5-40 |
| EN-5 | Mail to a direct member: the tool text, the tests of the wake and the send report (E§11 step 7) | — | TODO | implementation | P5-40 |
| EN-6 | The mail sync guard of an enlisted state: the remote-send line, the tests of E§11 step 9 | — | TODO | implementation | P5-40 |
| EN-7 | The verbs with direct members: `up`, `down`, repair sweep, `ls`, `workspace`, `forget`, `ws name` (E§11 step 8) | EN-1 | TODO | judgment | P5-40 |
| LQ-1 | Lead edit base: `lead-edit-base.json`, and the guard takes the base from the count | — | TODO | implementation | P5-41 |
| LQ-2 | The slash command `/zygo:lead-edit reset`, and the refusal of its shell form | LQ-1 | TODO | implementation | P5-41 |
| WS-1 | Pane line: `zygo ws run` says that the pane is now a shell of a workspace | EN-3 | TODO | implementation | P5-42 |
| WS-2 | Loadout line: `zygo up` names the loadout and its source on stderr | WS-1, EN-7 | TODO | implementation | P5-42 |
| WS-3 | Premises PW18 and PW19: measurement of a tmux server started through `systemd-run`, and its record | — | TODO | implementation | P5-43 |
| WS-4 | The key `slice` of a loadout, its value rule, the state field `slice` | WS-2 | TODO | implementation | P5-43 |
| WS-5 | A workspace with a slice: own socket, checks before a write, server start through `systemd-run` | WS-3, WS-4 | TODO | judgment | P5-43 |
| WS-6 | The cgroup check of a workspace with a slice: after the start, and at each `up` on a live session | WS-5 | TODO | judgment | P5-43 |
| UP-1 | `zygo_core::update_state`: the one owner of `update.json`, `update-clients.json`, `update.lock` | — | TODO | judgment | P5-31 |
| UP-2 | The background check of zygo's own releases: one thread in the launcher process | UP-1, WS-1 | TODO | judgment | P5-31 |
| UP-3 | HUD segment 16 for a zygo update, and the running versions in the session view | UP-1, EN-3 | TODO | implementation | P5-31 |
| UP-4 | The zygo update line of `zygo status`, the launcher exit line, capability A-22 with A-22.1 graded | UP-2, UP-3, LQ-2 | TODO | implementation | P5-31 |
| UP-5 | Premise PU1: Claude Code under a zygo launch announces its own updates; its release source | EN-2 | TODO | implementation | P5-32 |
| UP-6 | Premise PU2: OpenCode 2.x under a zygo launch announces its own updates; its release source | UP-5, ?P5-33, ?P5-38 | TODO | implementation | P5-32 |
| UP-7 | Client update facts, the flag `[update.clients.<id>] announce`, the release sources, the client check | UP-2, UP-4, UP-5, UP-6, WS-4 | TODO | implementation | P5-32 |
| UP-8 | The client update notice and the ungraded notice on each surface; A-22.2 and A-22.3 graded | UP-3, UP-4, UP-7 | TODO | implementation | P5-32 |
| REL-1 | Release 0.5.1: version, tag, release notes that name issue #28, the comment and the close of the issue | ALL | TODO | judgment | P5-42, P5-43; roadmap "Plan of work" items 9, 10 |

Edges that exist only because two nodes change one file (no name is consumed): EN-2 → WS-3 (`docs/premises.md`); WS-1 → EN-3 (`crates/zygo/src/cmd/member.rs`, `crates/zygo/tests/workspace_member.rs`); WS-2 → WS-1 (`docs/specs/2026-11-20-workspaces-design.md`); WS-2 → EN-7 (`crates/zygo-workspace/src/up.rs`, `tests/up.rs`, `tests/down.rs`); WS-4 → WS-2 (`loadout.rs`, the `up` tests, the base spec); UP-2 → WS-1 (`member.rs`); UP-3 → EN-3 (`crates/zygo-launch/src/launcher.rs`; through it `session_view.rs` of EN-1); UP-4 → LQ-2 (`docs/specs/2026-11-18-zygo-design.md`); UP-5 → EN-2 (`docs/premises.md`, `docs/live-checks.md`); UP-7 → UP-4 (the same base spec); UP-7 → WS-4 (`crates/zygo-config/src/schema.rs`, `check.rs`). The integrator can turn such an edge when another order is better.

## Cross-prefix needs

| Name | Signature that is expected | Consumer | Roadmap row that produces it |
|---|---|---|---|
| `min_version` (?OC) | `ClientSpec.min_version` of OpenCode is a 2.x version, and `zygo opencode` starts the pinned OpenCode 2.x with no refusal | UP-6 | P5-38 (the premise data and scripts: P5-33) |

Names that these nodes produce for other prefixes:

- UP-3: HUD segment 16 (`update`), built in `crates/zygo-hooks/src/statusline/`; the registry entry `update` of SL§6.1 rule 2 belongs to row P5-1 (roadmap: P5-1 depends on P5-31).
- UP-3: `SessionView.zygo_version`, `SessionView.agent_version`.
- UP-4: capability A-22 in `docs/conformance/capabilities.toml`.
- LQ-1: `zygo_work::lead_edit::read_base` and the new parameter of `decide`; row P5-35 (the lead rule on OpenCode) uses the same guard (L§6.11 "OpenCode").

## Shared files

Between nodes of this fragment (each pair has a dependency path):

- `crates/zygo/src/cmd/member.rs`: EN-3, WS-1, UP-2, UP-7.
- `crates/zygo-launch/src/launcher.rs`: EN-3, UP-3, UP-4, UP-8.
- `crates/zygo-workspace/src/up.rs`: EN-7, WS-2, WS-5, WS-6. `crates/zygo-workspace/src/down.rs`: EN-7, WS-6. `crates/zygo-workspace/src/state.rs`: EN-1, WS-4. `crates/zygo-workspace/src/loadout.rs`: WS-2, WS-4. `crates/zygo-workspace/src/mux/tmux.rs`: WS-5, WS-6. `crates/zygo-workspace/src/enlist.rs`: EN-1, EN-3.
- `crates/zygo-workspace/tests/up.rs`, `up_definition.rs`, `mail_lifecycle.rs`: EN-7 (only `up.rs`), WS-2, WS-4, WS-5. `tests/down.rs`, `tests/up_all.rs`: EN-7 (only `down.rs`), WS-2, WS-5. `tests/up_slice.rs`: WS-5, WS-6. `tests/enlist.rs`: EN-1, EN-7. `tests/state.rs`: EN-1, WS-4. `tests/loadout.rs`: WS-2, WS-4.
- `crates/zygo-core/src/session_view.rs`: EN-1, UP-3.
- `crates/zygo-config/src/schema.rs`, `check.rs`: WS-4, UP-7.
- `crates/zygo/src/cmd/update.rs`: UP-1, UP-2. `crates/zygo/tests/update.rs`: UP-1, UP-2, UP-4, UP-8. `crates/zygo-launch/src/update_check.rs` and its test: UP-2, UP-7.
- `crates/zygo-hooks/src/statusline/data.rs`, `render.rs`, `width.rs`, `tests/statusline_render.rs`: UP-3, UP-8. `crates/zygo/src/cmd/status.rs`, `doctor.rs`: UP-4, UP-8. `crates/zygo-launch/tests/launcher.rs`: UP-3, UP-4, UP-8.
- `docs/conformance/claude-code.toml`, `opencode.toml`, `docs/conformance.md`, `docs/conformance.json`: UP-4, UP-8.
- `docs/premises.md`: WS-3, EN-2, UP-5, UP-6. `docs/live-checks.md`: EN-2, UP-5, UP-6. `scripts/premises/run-all.sh`: UP-5, UP-6.
- `docs/specs/2026-11-20-workspaces-design.md`: WS-1, WS-2, WS-4, WS-5, WS-6. `docs/specs/2026-11-18-zygo-design.md`: LQ-2, UP-4, UP-7. `docs/specs/2026-11-30-auto-enlistment-design.md`: EN-1, EN-3.
- `crates/zygo/tests/workspace_member.rs`: EN-3, WS-1. `crates/zygo-work/src/lead_edit.rs` (LQ-1 only; LQ-2 calls it).
- `Cargo.toml`, `Cargo.lock`: UP-1 (only `Cargo.lock`, when `zygo-core` gets `semver`), REL-1.

Files that another prefix probably changes too (the integrator adds the edges):

- Status line planner (P5-1 to P5-9): `crates/zygo-hooks/src/statusline/data.rs`, `render.rs`, `width.rs`, `phase.rs` and their tests and golden files (UP-3, UP-8, EN-4); `crates/zygo-core/src/session_view.rs` (EN-1, UP-3); `crates/zygo/src/cmd/status.rs` (UP-4, UP-8); `crates/zygo-core/src/verbs.rs`, `crates/zygo/src/cmd/verbs.rs`, `crates/zygo/src/cmd/mod.rs`, `crates/zygo/tests/slash_parity.rs`, `crates/zygo/tests/cli_surface.rs`, `crates/zygo-plugins/embedded/skills/zygo-cli/SKILL.md` (LQ-2: the verb table gets one entry, and the index of each later entry is its place); `crates/zygo-config/src/schema.rs`, `check.rs` (WS-4, UP-7); `docs/specs/2026-11-21-statusline-hud-design.md` (UP-3); `docs/specs/2026-11-18-zygo-design.md` (LQ-2, UP-4, UP-7); `docs/conformance/*` (UP-4, UP-8).
- OpenCode 2 planner (P5-33 to P5-38): `crates/zygo-core/src/client/opencode.rs`, `crates/zygo-core/src/client/mod.rs` (UP-7); `docs/conformance/opencode.toml` (UP-4, UP-8); `docs/premises.md`, `scripts/premises/run-all.sh` (WS-3, EN-2, UP-5, UP-6); `crates/zygo-hooks/src/role_guard.rs` (LQ-1; row P5-35 carries the lead rule to OpenCode).
- Host contract and feature module planners (P5-10 to P5-30): `crates/zygo-launch/src/launcher.rs`, `crates/zygo/src/cmd/member.rs` (EN-3, WS-1, UP-2, UP-3, UP-4, UP-7, UP-8); `crates/zygo/src/cmd/doctor.rs`, `status.rs` (UP-4, UP-8); `crates/zygo-mcp/src/tools/mail.rs` (EN-5); `crates/zygo-hooks/src/workspace.rs`, `mail.rs`, `prompt.rs`, `role_guard.rs` (EN-4, LQ-1, LQ-2); `crates/zygo-core/src/verbs.rs`, `crates/zygo/src/cmd/verbs.rs`, `crates/zygo/src/cmd/mod.rs` (LQ-2); `crates/zygo-config/src/check.rs` (WS-4, UP-7); `crates/zygo-workspace/src/up.rs`, `down.rs`, `admin.rs`, `repair.rs` (EN-7, WS-2, WS-5, WS-6) if the workspace feature becomes a module.
- Each planner whose node adds a crate dependency: `Cargo.lock` (UP-1, REL-1).

## Review focus

- A `slice` value goes to `systemd-run` as one argument: the six bad values of WS§13 item 7, the limit of 64 characters, and a bad value in a state file that a person edited (WS§6.5 hostile input 1 and 4). Tests: WS-4 (the rule), WS-5 (item 14).
- `--expand-environment=no`: a tmux argument with `${NAME}` (the path of the main worktree, the argument list of the pane) must reach tmux with no expansion (WS§6.3 item 6). Test: WS-5 (the recorded argument list of item 9).
- The checks before a write leave the state file as it was: no rename of a bad file, no `--reset drops` line (WS§6.3 item 3, WS§13 item 11). Test: WS-5.
- The undo of the step 8 write puts `tmux_socket` and `slice` back, also after a `--reset` from a saved socket to a slice (WS§6.3 item 5, WS§13 item 13). Test: WS-5.
- The cgroup read: the part `xcapped.slice` is not `capped.slice`; a file above 64 KiB; a process id that is not digits; a read that fails (WS§6.3 item 7, WS§6.5 hostile input 3). Test: WS-6.
- The live session check kills nothing (WS§6.3 item 8), also after a repair of the phase `building`. Test: WS-6 (item 10a).
- A workspace with no slice: no tmux argument changes and no cgroup is read (WS§13 item 15). Tests: WS-5, WS-6.
- The pane line is not printed for `Exit::NotStarted`, a `--shell` pane, a missing state, a missing member record and a hand start; a workspace name with a control character is escaped (WS§6.1). Test: WS-1.
- The loadout line goes to stderr only; stdout stays `zygo: <name> is up` (WS-C3). Test: WS-2.
- `update.lock`: no writer holds it during a GET; a writer that does not get it in 500 ms skips; a key that the module does not know survives; an older-form write does not erase `update-clients.json` (K§6.5.3, K§11 items 40 and 41). Test: UP-1.
- No update test waits on the wall clock: the tick and the clock are injected (K-C6, K§11 "P4-10"). Tests: UP-1, UP-2, UP-7.
- The background tick never prompts and never installs; a failed GET shows nothing on the HUD (K§6.5.2, K§11 items 43 and 44). Test: UP-2.
- Hostile `update.json` and `update-clients.json`: 5 KiB, not JSON, a version that is not semver, a control character in `latest` (K§6.7). Tests: UP-1, UP-3.
- A release source answer is untrusted: 64 KiB bound, semver only, no header but a generic `User-Agent`, and it never selects a download (K§6.7). Test: UP-7.
- `[update.clients.<id>] announce` in a team layer or a repository layer has no effect (K§11 item 50). Test: UP-7.
- With all facts `true`, no client GET happens by default (K§6.5.6). Test: UP-7.
- The lead edit base: a base with a different `head` is not used and not deleted; text that is not JSON is "no base", which is the stricter result; with no file the guard starts no added git process (L§6.11, items 4 and 8). Test: LQ-1.
- The shell form `zygo lead-edit reset` never resets, with and without `ZYGO_SESSION_DIR` (L§6.11 "Who can reset", item 5). Test: LQ-2.
- A direct member: `down` sends it no signal; the Stop block works in `draining` and `stopping`; a state that a launch made syncs no mail until a person confirms it (E§5.8, E§5.7, E§7.2). Tests: EN-7, EN-4, EN-6.
- A launch never fails because of enlistment: each failure is a plain launch with one line (E§8). Test: EN-3.
- The release: no tag before the merge of the release pull request; no close of issue #28 when the release run failed or a WS node was dropped (roadmap "Plan of work" item 9). Node: REL-1.

## Global constraints

- Each pull request of a `WS` node (rows P5-42 and P5-43) holds `Refs #28` in its body and no closing keyword (`Closes`, `Fixes`, `Resolves`), because a row merges before the release — roadmap "Plan of work" item 9; WS§13 item 17.
- Only the release closes issue #28 — WS§13 item 18; node REL-1.
- No CI test needs a systemd user manager or a tmux server of the machine; the tests of WS§13 items 9 to 14 use a script as `systemd-run` and a script as the tmux program, and not `PrivateServer` — WS-C4, WS§10.
- zygo sets tmux options and hooks only on its own sessions; each tmux call for a workspace passes `-S <tmux_socket>` — WS-C1 (W-C3), WS-C2 (AU62).
- `zygo up` writes only `zygo: <name> is up` and the AU100 line to stdout — WS-C3.
- A new field of the state file is additive, and a field that zygo does not know stays — WS-C5 (AU78).
- No workspace with a slice starts outside its slice, and `up` attaches to none, with no message — WS-G4, WS§11.
- Each WS item: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures — WS§13 (first paragraph). The same holds for the `EN` nodes — E§11 (second paragraph).
- Update notices (`UP`): the tick and the clock are injected in each test — K-C6, K§11 "P4-10". The background check never prompts and never installs — K§6.5.2. The start check of the auto-update design does not change — K§6.5.2 "Start check unchanged", K§12 row "U". zygo sets no update option of a client — K§6.5.4, K-D40, K§11 item 52. The Codex parts are not built — roadmap "Deferred".
- Premise runs use the mock upstream and never the owner's login — the project rule in the Phase 4 graph header (operator, 2026-11-19); K-C5.
- Enlistment (`EN`): no test runs a real `claude`, `opencode` or `tmux`, and none waits on the wall clock — E§11 (first paragraph), S-C9. Each pane member test keeps its expected text, except the `--name` line of E§8 — E§13 item 12.
- Lead edit reset (`LQ`): no text tells the lead that a reset exists; the session text and the refusal texts do not change — L§6.11 "Scope".
- Release (`REL`): a patch number that is odd is a release of the project's own changes — `CLAUDE.md` "Releases". `phase-5` reaches `main` only on the operator's word — roadmap "Plan of work" item 4.

## Coverage

Workspace slice spec:

| Spec item | Node |
|---|---|
| WS§1 (intent, triage) | WS-1, WS-2, WS-3 (table row 3) |
| WS-G1 | WS-1 |
| WS-G2 | WS-2 |
| WS-G3 | WS-4, WS-5 |
| WS-G4 | WS-6 |
| WS§3 non-goals; WS§8 rejected alternatives | WS-4 (the adopt verb in W:598; no slice in a repository file), WS-5, WS-6; no node builds a non-goal |
| WS-C1, WS-C2 | WS-5 |
| WS-C3 | WS-2 |
| WS-C4 | WS-3, WS-5, WS-6 |
| WS-C5 | WS-4 |
| WS§6.1 | WS-1 |
| WS§6.2 | WS-2 (the two lines), WS-5 (the `slice` part) |
| WS§6.3 "The key" | WS-4 |
| WS§6.3 "The state" | WS-4 (the field), WS-5 (the step 8 write) |
| WS§6.3 "The server" items 1 to 6, 9, 10; "Nested slices" | WS-5 |
| WS§6.3 "The server" items 7, 8 | WS-6 |
| WS§6.4 | WS-4, WS-5 |
| WS§6.5 | WS-1 (5), WS-4 (1), WS-5 (1, 2, 4, 5; normal path; failure of `systemd-run`), WS-6 (3; failure of the check; two actors; the repair and the live session) |
| WS-D1, WS-D2 | WS-1 |
| WS-D3 | WS-2 |
| WS-D4, WS-D5, WS-D6, WS-D11 | WS-4 |
| WS-D7, WS-D8 | WS-5 |
| WS-D9 | WS-6 |
| WS-D10 | WS-4 (the field), WS-5 (the restore) |
| WS§9 (files) | each WS node, by its **Files** line |
| WS§10 (left to the builder) | WS-4 (the value function), WS-1 (the exit class), WS-5 and WS-6 (helpers, test doubles, the seam), WS-2 (the list of changed tests) |
| PW18, PW19 | WS-3 (measurement and record), WS-5 and WS-6 (the action for each outcome) |
| WS§12 row "W§8.2 step 8, AU15, AU17" | WS-1 |
| WS§12 row "W§8.1 steps 5 to 9, step 13" | WS-2 (the loadout line), WS-5 (checks, stored `slice`, own socket, wrapper), WS-6 (the two cgroup checks) |
| WS§12 row "AU62" | WS-5 |
| WS§12 rows "W§7", "W§11", "W:598" | WS-4 |
| WS§13 items 1 to 4 | WS-1 |
| WS§13 items 5, 6 | WS-2 |
| WS§13 items 7, 8 | WS-4 |
| WS§13 items 9, 11, 12, 13, 14 | WS-5 |
| WS§13 items 10, 10a | WS-6 |
| WS§13 item 15 | WS-5 (the tmux arguments), WS-6 (no cgroup read) |
| WS§13 item 16 | WS-3 |
| WS§13 item 17 | WS-1 to WS-6 (global constraint) |
| WS§13 item 18 | REL-1 |
| WS§14 risks | WS-5 (1, 2, 4), WS-6 (2, 3), WS-2 (5) |
| Roadmap "Plan of work" item 9 | WS-1 to WS-6 (`Refs #28`), REL-1 |
| Roadmap "Plan of work" item 10; item 4 (the merge of `phase-5`) | REL-1 (the merge itself is a premise, not a step) |

Update notices (K§6.5):

| Spec item | Node |
|---|---|
| K§6.5.1 (what exists) | UP-1 (the start check keeps its behavior) |
| K§6.5.2 | UP-2; "Start check unchanged": UP-1, UP-4 |
| K§6.5.3, K-D36 | UP-1 |
| K§6.5.4 "Fact", K-D40 | UP-5, UP-6 (measurement), UP-7 (descriptor) |
| K§6.5.4 "Flag", K-D38; "Release source"; "Check" | UP-7 |
| K§6.5.4 "Notice"; "Ungraded notice" | UP-8 |
| K§6.5.5, zygo update column | UP-3 (HUD), UP-4 (`zygo status`, exit line) |
| K§6.5.5, client update and ungraded columns | UP-8 |
| K§6.5.5 "Codex" | not built (roadmap "Deferred") |
| K§6.5.6; K§12 row "§3" | UP-7 |
| K§6.6 rows of the update files and the running versions | UP-1, UP-3 |
| K§6.7 bullets of the update files and the release sources | UP-1, UP-3, UP-7 |
| K§6.8 flow 5 | UP-2, UP-3, UP-4 |
| K§6.2.2 A-22, K-D42; K§12 row "§8.1" | UP-4 (A-22, A-22.1), UP-8 (A-22.2, A-22.3) |
| K§12 rows "H§6.2, H§6.7", "U" | UP-3, UP-1 |
| K§10 (call site, field names, npm package names) | UP-2, UP-3, UP-5, UP-6 |
| K§11 items 39, 42, 43, 44 | UP-2 |
| K§11 items 40, 41 | UP-1 |
| K§11 items 45, 46 | UP-3 |
| K§11 item 47 | UP-4 |
| K§11 item 48 | UP-7 (the GET), UP-8 (the notice) |
| K§11 items 49, 51 | UP-8 |
| K§11 item 50 | UP-7 |
| K§11 item 52 | UP-5 (the `grep`, PU1), UP-6 (PU2), UP-8 (A-22.2 cites the rows); the Codex part: not built |
| K-D52 (the split) | UP-1 to UP-4 against UP-5 to UP-8 |
| SL§6.1 rule 2, SL§12 row "K§6.5.5" | the premise of UP-3 and UP-8; the registry entry: row P5-1 (status line planner) |

Enlistment (the parts that pull request #324 did not build) and the lead edit reset:

| Spec item | Node |
|---|---|
| E§11 steps 1, 2, 3 | EN-1 |
| E§11 steps 4, 5 | EN-3 |
| E§11 step 6 | EN-4 |
| E§11 step 7 | EN-5 |
| E§11 step 8 | EN-7 |
| E§11 step 9 | EN-6 |
| E§11 step 10; E§12 EN1 | EN-2 (measurement), EN-4 (the action) |
| E§13 items 1, 2, 9, 11 | EN-3 |
| E§13 items 3, 8 | EN-1 |
| E§13 item 4 | EN-4, EN-5 |
| E§13 item 5 | EN-5 |
| E§13 items 6, 7 | EN-7 |
| E§13 item 10 | EN-6 |
| E§13 item 12 | each EN node |
| L§6.11 "What the guard does with the base"; items 2, 4, 8 | LQ-1 |
| L§6.11 the command, the replies, "Who can reset", "Scope", "OpenCode"; items 1, 3, 5, 6, 7; §17.1 | LQ-2 |
| L-D14 | LQ-1, LQ-2 |

## Author's calls

- WS: six nodes. The measurement of PW18 is its own node (WS-3), because row P5-43 measures it first and its result decides the argument list of WS-5.
- WS: the key and the state field (WS-4) are apart from the server start (WS-5), and the cgroup checks (WS-6) are apart from the start; a reviewer can reject the check and approve the start.
- WS-2 produces `loadout_line(…, slice)` with the `slice` parameter from the start, so WS-5 adds the `slice` part with no change of the signature.
- WS-4: the value check is `zygo_config::check::valid_slice`, with the text in `SLICE_RULE` (WS§10 leaves the name and the crate open; `zygo-workspace` depends on `zygo-config`).
- WS-5: the search for `systemd-run` is `find_systemd_run` in `crates/zygo/src/cmd/up.rs`, not in `cmd/mod.rs` (WS§9 names both files): `mod.rs` is a file that many nodes change.
- WS-5: `UpOpts` gets a third field, `proc_dir`, as the test seam of the cgroup read (WS§10 permits "a path that a test replaces"); WS-5 adds it with the two fields of WS§6.3 item 1, so each `UpOpts` literal changes one time.
- WS-6: the shared read of the server process id is `Tmux::server_pid`.
- WS-3, outcome "PW18 failed": the executor sets WS-5 and WS-6 to `BLOCKED`. WS§11 says "the row stops and reports"; `BLOCKED` is the graph form of that, and REL-1 (which depends on all nodes) then cannot start.
- WS-3, outcome "the executor cannot run the check": WS-5 builds the form of WS§6.3 item 6 as written, because the run-time check of item 7 refuses each start outside the slice.
- Premise records: a premise that was not measured gets a plain line under `## Method` of `docs/premises.md`, not a Results row, because `scripts/check-premises.sh` accepts only `verified` or `failed` with an evidence file in a Results row. The same form for PW18, PW19, EN1, PU1, PU2.
- PW18 and PW19 are not added to the `WIDS` list of `scripts/check-premises.sh`: that list needs a W§17 row in the workspaces spec, and the two premises are in WS§11.
- UP: eight nodes; P5-31 is UP-1 to UP-4, P5-32 is UP-5 to UP-8. The names `Zygo`, `ClientResult`, `read_zygo`, `write_zygo`, `read_client`, `write_client`, `Check`, `tick`, `spawn`, `tick_client`, `ReleaseSource`, `UpdateClient`, `announce_client_updates`, `zygo_version`, `agent_version` are the author's (K§10 leaves them open).
- UP-2: the one call site of the thread is `crates/zygo/src/cmd/member.rs` (the call of `Launcher::run` at `:139`), which `zygo <client>` and `zygo ws run` both pass.
- UP-4 holds A-22 and A-22.1: the criterion needs the status surface or `zygo status` and the exit line, so the last P5-31 node grades it.
- UP-3 and UP-8: the K§6.5.5 verbose forms are built only when the style `verbose` exists at the start of the node; else SL§12 row "K§6.5.5" applies.
- PU1 and PU2: `verified` means "the client announces its own updates under a zygo launch" (fact `true`); `failed` means that it does not (fact `false`). Not measured: the expected value `true` of K§6.5.4, no release source, and A-22.2 and A-22.3 stay `not-met` with the reason.
- UP-6 depends on `?P5-38` also (the roadmap row names P5-33 only): a measurement "under a zygo launch" on OpenCode 2.x needs a zygo that starts OpenCode 2.x.
- EN: seven nodes, by the steps of E§11; steps 1 to 3 are one node, steps 4 and 5 are one node, step 10 is before step 6 because the EN1 result decides the Claude Code tail.
- EN-1 and EN-3: the structure of `main` stays (`enlist::join`, `LaunchOpts.enlist`) where it gives the behavior of the spec; the node records the difference from E§11 (`choose`, `new_state`, `SetMember`, `direct_start`) in the change log of the spec. Only `sweep` must become a function, because E§11 step 8 calls it from the repair step.
- EN-2, outcome "EN1 not measured": the Claude Code tail has no watch sentence (the same as "failed").
- EN tests that start the binary and that the project rule on wall-clock tests forces to `#[ignore]` are run with `--include-ignored` in the acceptance command.
- LQ: two nodes: the base and the guard (LQ-1), the verb (LQ-2). The names `BASE_FILE`, `Base`, `read_base`, `write_base`, `checkout_count` and the parameter `session_dir` of `decide` are the author's.
- REL-1: the steps are from the last release (commit `686b4163`, pull request #326, tag `v0.4.5`, `release.yml`). The release notes come from `--generate-notes`; the node adds one line that names issue #28 with `gh release edit`. `gh issue close 28 --comment …` posts the one comment and closes (WS§13 item 18).
- REL-1 has three more premises than the brief names: the approval of the release pull request into `main` (`CLAUDE.md`), the result of the release run, and a dropped WS node.
- Many edges are file-only edges (listed under the table), with the enlistment nodes first, because the roadmap builds P5-40 directly after P5-39.

## Not done / doubts

- P5-40, evidence. Built on `main`: pull request #324 (merge `7005e382`; commits `13a41fc7`, `e052639e`, `a82ba9a6`): `crates/zygo-workspace/src/enlist.rs` (`join`, `leave`, `member_slug`), the fields `direct`, `name_derived`, `auto_enlisted`, `sync_for_workspace` and its nine callers, the wake `NoPane`, the `down` and repair filters. Not built: of the 94 test names of E§11, one exists (`enlist_sync_for_workspace_is_unconfirmed_for_an_enlisted_state`); 18 `enlist_` tests exist under other names. The gap list of the `EN` nodes is from a read of the code by a sub-agent; I checked six of its findings by `grep` (no `live_direct`, no `SetMember`, no `sessions outside tmux keep running`, no `after you run zygo mail sync`, no `Do not poll in a loop`, no `EN1` in the three files; no `direct` in `statusline/phase.rs`). No test was run. An executor must confirm each gap before it writes code.
- P5-40: the enlistment spec header says "each author's call waits for the operator's approval". I found no record of that approval; the roadmap says that the row "has its spec and is built directly after P5-39".
- P5-40: `workspace_down` (the MCP tool) is not listed for a direct member on `main` (commit `a82ba9a6`, test `enlist_workspace_down_is_not_listed_for_a_direct_member`). E§5.8 and risk 7 of the spec say that a direct member can run `/zygo:down`. No EN node changes this; the slash form is not the MCP tool, but the spec does not say that the tool is hidden.
- P5-40: E§5.8 changes H AU25 (the HUD phase segment), and the HUD spec has no text for it. No EN node lists `docs/specs/2026-11-21-statusline-hud-design.md`, because the enlistment spec has no list of base-spec changes.
- P5-40: the three tests of `crates/zygo/tests/auto_enlist.rs` and one test of `crates/zygo-workspace/tests/down.rs` have `#[ignore = "timing: …"]`, and no workflow runs ignored tests. E§11 says that no enlistment test waits on the wall clock. EN-3 and EN-7 keep the project rule and run them with `--include-ignored`.
- P5-41: not built (no `lead-edit` verb, no `lead-edit-base.json` in `crates/`). The spec status says "proposed and not built" (L§6.11, pull request #331 merged). I found no approval record other than that merge.
- P5-31, P5-32: not built (no `update_state`, no `update_check`, no `announces_own_updates`, no `A-22` in `crates/` and `docs/conformance/`).
- PU1, PU2, LC-CC1, LC-OC1 are named only in the file list K§9; the spec has no premise table for them. The contracts of UP-5 and UP-6 define what `verified` and `failed` mean.
- UP-6: the node file of another planner (`OC-1`) says that P5-33 is done on `main` (commit `222f2218`); I did not verify it. Then `?P5-33` resolves to no node, and `?P5-38` is the edge that matters.
- UP-3, UP-8 and the status line nodes change the same status line files. The order (UP-3 before P5-1) is in the roadmap; UP-8 waits for OpenCode 2 and thus comes after P5-2 in most orders. Its premise covers both cases, but the integrator must add the edge.
- If a feature module node (P5-10 to P5-30) moves `status.rs`, `doctor.rs`, the verb table or the mail tools before UP-4, UP-8, LQ-2 or EN-5 start, the **Files** lines of those nodes name old paths.
- WS-2: the full list of tests whose stderr changes is not known before the line exists (WS§10); the **Files** line lists the `zygo-workspace` test files that make an `UpOpts`, and tests of `crates/zygo/tests/workspace_*.rs` can also fail.
- WS-3: I did not check that this machine has a systemd user manager and tmux 3.2; the contract covers both cases.
- REL-1: `cargo check --workspace` as the command that writes the version into `Cargo.lock` is from the diff of commit `686b4163` (16 package versions), not from a written procedure. The repository has no changelog file.
- REL-1: the delivery rule of `CLAUDE.md` (the delivery pull request deletes `graph.md`, `history.md` and `nodes/` when the graph is complete) is not in a node of this fragment; REL-1 is the last node, so the integrator decides where that deletion goes. No node of this fragment changes the roadmap rows to "done".
- The acceptance commands that join commands with `&&` follow the Phase 4 node `CF-1`; the brief asks for one command.
