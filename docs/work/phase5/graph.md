# Phase 5 Work Graph

<!-- work-graph -->

**Goal:** Build each row of the Phase 5 roadmap that is open on 2026-12-01 (`docs/roadmap/phase-5.md`), and ship the rows in release 0.5.1.
**Authority:** the roadmap `docs/roadmap/phase-5.md` (rows `P5-n`; "Plan of work" items 3 to 10) and these specs: host contract `docs/specs/2026-11-30-host-contract-design.md` (HC§n; HC nodes: P5-15, P5-25, P5-27, P5-29); OpenCode 2 `docs/specs/2026-11-30-opencode-2-design.md` (V§n; OC nodes: P5-34 to P5-38); status line `docs/specs/2026-11-30-status-line-design.md` (SL§n; SL nodes: P5-1 to P5-9); feature modules `docs/specs/2026-12-01-feature-modules-design.md` (FM§n; FM nodes: P5-10 to P5-14, P5-16 to P5-24, P5-26, P5-28, P5-30); workspace slice `docs/specs/2026-12-01-workspace-slice-design.md` (WS§n; WS nodes: P5-42, P5-43); client model `docs/specs/2026-11-25-client-model-design.md` K§6.5 (UP nodes: P5-31, P5-32); auto-enlistment `docs/specs/2026-11-30-auto-enlistment-design.md` (E§n; EN nodes: P5-40); lead quick edit `docs/specs/2026-11-30-lead-quick-edit-design.md` L§6.11 (LQ nodes: P5-41); navigation plugin choice `docs/specs/2026-12-01-navigation-plugin-choice-design.md` (NP§n; NP nodes: P5-44); plugin sources `docs/specs/2026-12-01-plugin-sources-design.md` (PS§n; PS nodes: P5-45); base spec `docs/specs/2026-11-18-zygo-design.md` (§n). The decisions of the lead and of the operator for this graph, the coverage table and the added edges: `docs/work/phase5/decisions.md`.
**Run:** parallel=3 · worktrees=.worktrees/phase5/ · disk-per-node=—
**Next:** LQ-1, EN-1, WS-1, WS-3, HC-1, HC-2, HC-3, HC-4, HC-5, OC-1, SL-9
**Workflows:** (1) Review gate per node: each node gets its own gate of up to 3 rounds; the P3-8 disposition rule applies at each gate: after round 3 a node passes only when each finding has exactly one disposition (fixed with a commit, rejected with a reason, or recorded with a DDR id) and no finding is of a class that stops for the operator — operator, `docs/roadmap/phase-5.md` "Plan of work" item 3. (2) One pull request for each node: each node is delivered in its own pull request into the rendezvous branch `phase-5`; the exception: REL-1 delivers into `main` (roadmap items 4 and 10); the lead merges it after its gate and green CI; a node is DONE when its pull request is merged into `phase-5` — `docs/roadmap/phase-5.md` "Plan of work" item 4. (3) `phase-5` reaches `main` only on the operator's word — `docs/roadmap/phase-5.md` "Plan of work" item 4. (4) The pull request of each WS node holds `Refs #28` and no closing keyword — `docs/roadmap/phase-5.md` "Plan of work" item 9. (5) The release is 0.5.1 and closes issue #28; `phase-5` merges to `main` before that release — `docs/roadmap/phase-5.md` "Plan of work" items 9 and 10. (6) No timing tests in CI (Global constraints) — operator, 2026-11-24 (release v0.2.1 failure, run 45356193851). (7) Stub agents only; a premise runs against the mock upstream (Global constraints) — operator rule 2026-11-19. (8) No Claude attribution (Global constraints) — operator, 2026-11-19. (9) Run settings `parallel=3`, `worktrees=.worktrees/phase5/` (`.worktrees/` is ignored at `.gitignore:2`) — lead, 2026-12-01. (10) A premise that was not run gets no Results row in `docs/premises.md`; its node writes one row in the Results table of `docs/live-checks.md` (`not run`, the reason, the default applied) — lead, 2026-12-01 (decision D11, `docs/work/phase5/decisions.md`). (11) When each node is DONE or DROPPED, the delivery pull request deletes `graph.md`, `history.md`, `backlog.md` and `nodes/`; `decisions.md` stays — `CLAUDE.md` "Work graphs"; node REL-1.

To continue in any session: "resume the work in `docs/work/phase5/graph.md`".

## Global constraints

Project rules:

- No test that `cargo test --workspace` runs in CI may pass or fail by wall-clock time: deadlines, sleeps, `elapsed` asserts, narrow timeouts, fixed production bounds with no test hook, or a test-side wait under 60 s for a separate process. Use an injected clock. Otherwise the test is `#[ignore]` and is run locally. Never "widen the margin". Never rerun CI without the operator's word — operator, 2026-11-24 (release v0.2.1 failure, run 45356193851); K§4 K-C6
- Premise capture and harness tests use stub or mock programs and a mock upstream (`scripts/premises/mock_upstream.py`). Never use the owner's real Claude Code, OpenCode or Codex login: no `codex login`, and no Codex run against OpenAI or ChatGPT auth or a real `~/.codex`. A Codex premise runs the real `codex` binary with `CODEX_HOME` set to a scratch directory and the provider pointed at the mock upstream — operator rule, 2026-11-19 (the owner's login is never put at risk); K§4 K-C5, K-D14, K-D25, K§6.3.7
- No CI test runs a real `claude`, `opencode` or `codex` binary — K§4 K-C5
- No Claude attribution in commits, pull request bodies or files; each commit ends with the trailer `Zygo-Session: <session>` — operator, 2026-11-19; `docs/specs/2026-11-18-zygo-design.md` §8.5
- Patch number: an odd number (for example 0.4.1, 0.4.3) is a release of the project's own changes. An even number (for example 0.4.2) is only for a release that corrects a defect that a person outside the project reported — `CLAUDE.md` "Releases"
- When a work graph is complete (every node `DONE` or `DROPPED`), the delivery pull request deletes `graph.md`, `history.md` and `nodes/`. `decisions.md` and `design.md` stay. A `backlog.md` stays only when it has open lines — `CLAUDE.md` "Work graphs"
- Each row of the work graph is delivered in its own pull request into the rendezvous branch `phase-5`; the exception is REL-1 (roadmap items 4 and 10), which delivers its pull requests into `main`. The lead merges a row after its gate and green CI. `phase-5` reaches `main` only on the operator's word — `docs/roadmap/phase-5.md` "Plan of work" item 4
- The Codex client is deferred: no node builds a Codex part — `docs/roadmap/phase-5.md` "Deferred" (operator, 2026-11-30)
- The lead edit reset is for Claude Code only; no node builds it for OpenCode — `docs/roadmap/phase-5.md` row P5-41; lead, 2026-12-01 (decision D16)
- The acceptance of each node is one command; a node that needs more than one adds `scripts/accept/<id>.sh` and lists it in its Files — lead, 2026-12-01 (decision D14)
- The marketplace file of `act101-ai/act101` keeps the name `act101-marketplace`; zygo's ids use zygo's own marketplace name `act101`; no node changes `scripts/premises/live-doctor.sh` for a marketplace name — operator, 2026-12-01 (decision D19)

Workspace slice, update notices, enlistment, lead edit reset, release (prefixes WS, UP, EN, LQ, REL); spec: `docs/specs/2026-12-01-workspace-slice-design.md` (WS§n), `docs/specs/2026-11-25-client-model-design.md` (K§6.5), `docs/specs/2026-11-30-auto-enlistment-design.md` (E§n), `docs/specs/2026-11-30-lead-quick-edit-design.md` (L§6.11):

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

Navigation plugin choice (prefix NP); spec: `docs/specs/2026-12-01-navigation-plugin-choice-design.md` (NP§n):

- No test starts the real `act` or `act-lite`; the tests use stub programs (NP-C4).
- No new config key; the launch adds no plugin to the selection; the binary installs no program (NP§3, NP-D11).
- The texts of choice lines A and B and of the sentence are fixed by NP§6.2 and NP§6.3; a node does not change a word.
- Each changed base-spec text gets the mark of NP§12.
- All items of NP§13: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures.

Host contract (prefix HC); spec: `docs/specs/2026-11-30-host-contract-design.md` (HC§n):

- No change for the user: tool names, `tools/list`, replies, hook wiring, session text, HUD bytes, verbs (HC-C1).
- A hook never breaks the agent and always exits 0 (HC-C2, C6).
- The usage store holds metadata only: no body, no prompt, no tool input (HC-C3, §14, O-C2).
- Each new stored field is additive; `SCHEMA_VERSION` (`crates/zygo-usage/src/store.rs:68`) stays 1 (HC-C4, O-C8).
- No CI test measures elapsed time or has a deadline (HC-C5, O-C6).
- A write to a busy usage database from a hook or from the MCP server waits at most `HOOK_DB_BOUND` (`crates/zygo-usage/src/store.rs:72`) (HC-C6, O-C10).
- Provider names and prices never leave the server; nothing leaves the machine (HC-C7).
- The crates form no cycle: `zygo-core` depends on no zygo crate and gets no new dependency; `zygo-launch` does not depend on `zygo-mcp`; `zygo-usage` gets no new dependency (HC-C8, HC§6.1, HC§6.9).
- No module names a client; a module reads a fact of the client descriptor (HC-C9).
- A node that is not a row of the user changes no golden file, no expected value and no test function of the no-change set (HC§6.10, "The rule for a migration row"); a golden is written only with `ZYGO_BLESS=1` (HC§6.12).
- `Agent`, `ClientSpec`, `AgentAdapter`, `ADAPTERS`, `adapter_for`, `SHIMS` and `shim_for` keep their names and their signatures (HC§6.7).
- Each node: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures (HC§11, first paragraph).

OpenCode 2 (prefix OC); spec: `docs/specs/2026-11-30-opencode-2-design.md` (V§n):

- No test runs a real `opencode`; only `scripts/premises/run-opencode-v2.sh` (after OC-10: `run-opencode.sh`) runs it, isolated. V-C1.
- zygo writes no file of the user's own OpenCode config. V-C2.
- The session token is in no argument and no environment row. V-C3.
- A client name literal stays inside the three client folders. V-C4 (K§6.1.4).
- zygo starts no process that outlives the launch. V-C5.
- Each node is delivered into `phase-5`; the refusal of OpenCode 2.0 and later stays until OC-9; `phase-5` does not go to `main` between OC-2 and OC-9. V-C6, V§6.6.
- A node that changes the name of a test that `docs/conformance/opencode.toml` names as evidence, or removes it, changes the evidence line in the same pull request; grades and `version` change only in OC-9 and OC-10. V§6.6.
- A node that writes a test again reads `fixtures/opencode-v2/`; the 1.x fixtures stay until OC-10. V§6.6.
- `cargo test --workspace --locked --no-fail-fast`, `cargo fmt --all --check` and `sh scripts/check-premises.sh` have zero failures after each node. V§13.
- Each base-spec change of V§12 is made in the pull request of the node that builds it. V§12.
- Not built: OpenCode 1.x support, a status line for OpenCode, a subagent identity in the proxy, the `compact` tool for OpenCode, Code Mode for zygo tools. V§3.

Plugin sources and output styles (prefix PS); spec: `docs/specs/2026-12-01-plugin-sources-design.md` (PS§n):

- Each git call for a plugin source goes through the hardened builder; no hook, filter or submodule of a fetched repository runs (PS-C1).
- A launch stays inside the sync bounds for the network; with no network it delivers what the store has. A launch asks a question about a plugin only when it is interactive (stdin and stderr are a terminal; no print mode, no `ZYGO_SESSION`, no `ZYGO_WORKSPACE`); each other launch reads no answer and prints the approval line with the command (PS-C2, PS-C3, PS§6.11; operator, 2026-12-01, decision D22).
- Nothing is written to `~/.claude` or to the user's OpenCode config (PS-C4).
- The store manifest keeps version 1; a new field is optional (PS-C5).
- No CI test uses the network; a test puts a local git repository in the place of GitHub. The one network test has `#[ignore]` (PS-C6; item 24).
- The texts of the lines in PS§6.1, PS§6.6, PS§6.7 and PS§6.8 are fixed by the spec; a node does not change a word.
- zygo never approves a plugin for the user: no pre-approval of `act101:structured-dialog`, and no approval by a sync, by an installer or by a launch that is not interactive. An interactive launch writes an approval only after the answer `y` of a person, and it is the record of `zygo plugins approve`. The built-in marketplace data and the pin script do not change (PS-D14, PS-D15, PS-D17; operator, 2026-12-01, decisions D21 and D22).
- An approval is for one code version. The one exception: an approval of the default style plugin `act101:structured-dialog` that a person gave at a terminal holds for its later versions from the same source URL (the field `source` of the row). `--yes`, a piped answer, a team approval and each other plugin give a version approval. No answer other than yes and no, and no time limit at the question (PS-D17 to PS-D20; operator, 2026-12-01, decision D22).
- The two forms of the style name are written in PS-D10 (decided 2026-12-01). A node that needs them reads PS-D10; only `style_name.rs` parses a style name and makes the client value.
- Each changed base-spec text gets the mark of PS§12.
- All items of PS§13: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures.

Status line (prefix SL); spec: `docs/specs/2026-11-30-status-line-design.md` (SL§n):

- H-C1 to H-C6 hold on both lines: the 3 s deadline of the whole hook run, C6 (the hook never breaks the agent and exits 0), escaping, no window number in what the agent can read (SL-C1).
- A segment's render code is a pure function of the data that the hook collected: no file read, no process, no network (SL-C2, HC§6.5).
- The usage store holds no free text and the workspace state holds no content; the report is in neither (SL-C3; §14 "Never"; W-C7).
- The hook loads no config (SL-C4, H§8).
- A row that changes a file of the no-change set names the file; only the files of the table of SL§9 change, each by the row named (SL-C5, HC-C1, SL§9).
- With no config, line 1 is today's compact row, byte for byte; the four `compact-*.ansi` files and the two `example-*.ansi` files never change (SL-G1; SL§13 item 1).
- The logo and the stripe are fixed and first; no config moves, hides or colors them (SL§3; operator).
- No network call from the status line; no pull request count (SL§3; §3).
- The hook writes nothing to stderr for a bad value (SL-D6).
- No CI test measures elapsed time (HC-C5); each new time rule takes its clock as an argument.
- `zygo-core` gets no new dependency and depends on no zygo crate (HC-C8): `crates/zygo-core/src/statusline.rs` uses `serde_json` only.
- A golden file is written only with `ZYGO_BLESS=1` (HC§6.12).
- Each node: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures (`CLAUDE.md`, "Commands").

Feature modules (prefix FM); spec: `docs/specs/2026-12-01-feature-modules-design.md` (FM§n):

- HC-C1 to HC-C9 hold; the user gets no change from these rows (FM-C1, FM§1).
- The no-change set is that of HC§6.10 with the files of FM§6.13: `crates/zygo-work/tests/guards.rs`, `policy.rs`; `crates/zygo-config/tests/config_layers.rs`, `profile.rs`, `loadout_gate.rs`; `crates/zygo-hooks/tests/shaping.rs`; `crates/zygo-proxy/tests/passthrough.rs` (FM-C1, FM-G5).
- A migration node changes no golden file, no expected value and no test function of the set; in a test file of the set it changes only the code that builds an input when a called signature changes, and in FM-22 only the construction of the multiplexer and the type name; `scripts/check-test-edits.sh` lists no test logic edit in a file of the set (FM§13 first paragraph, FM§6.13, HC§6.10).
- C3, C4 and C5 hold for the proxy stages (FM-C2).
- A migration node is built after the fixtures of P5-29 and after P5-15 (FM-C3).
- No node adds a criterion to a core capability; no capability changes its tier (FM-C4, FM§6.14).
- No node changes or generates the OpenCode plugin text (FM-C5).
- No new `[features]` key, no new name for a key, no changed default, no new verb for `mail` or `workspace_tool`, no config key for the multiplexer backend, no `progress` method, no capability declaration of what a tool touches (FM§3).
- The host gates no hook call; no own check of a handler moves to the host (FM-D7).
- Each node: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures (FM§13 first paragraph).

## Verification floor

- Rust tests, each crate that a node changes: `cargo test --locked --no-fail-fast -p <crate>` (CI, ubuntu-latest, one call for each planned crate); all crates: `cargo test --workspace --locked --no-fail-fast` — `CLAUDE.md` "Commands"; `.github/workflows/ci.yml` (job `test`)
- Format: `cargo fmt --all --check` — `CLAUDE.md` "Commands"; `.github/workflows/ci.yml` (job `fmt`)
- Scan of every file: `cargo test -p zygo-scan --test forbidden_content` — `CLAUDE.md` "Architecture" (`tests/forbidden_content.rs`)
- Install scripts: `sh scripts/test-install.sh` (macOS, Linux); `pwsh scripts/test-install.ps1` (Windows) — `CLAUDE.md` "Commands"; `.github/workflows/ci.yml` (ubuntu-latest, macos-latest, windows-latest)
- Premises: `sh scripts/check-premises.sh` → exit 0 — `CLAUDE.md` "Commands"; `.github/workflows/ci.yml` (job `premises`, ubuntu-latest and macos-latest)
- Conformance: `cargo test -p zygo-core --test conformance`; a node that changes a registry or grade file writes the outputs again with `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance conformance_tree`, and `git diff --exit-code docs/conformance.md docs/conformance.json` is then clean after a second run without the variable — `CLAUDE.md` "Commands"; K§6.2.5 item 10
- CI scripts: `python3 -m unittest discover -s scripts/ci -p '*_test.py'` — `CLAUDE.md` "Commands"; `.github/workflows/ci.yml` (job `scope-test`)
- Test edits, each node: `sh scripts/check-test-edits.sh <parent> <node file>` → exit 0 (the script builds the helper from `<parent>`) — `CLAUDE.md` "Architecture" (`tools/test-edits`); K§4 K-C7; HC§6.10
- Golden files: written only with `ZYGO_BLESS=1`; a migration node has no changed golden file — HC§6.12; HC§6.10
- Live checks against a real newer release (LC-CC1, LC-OC1, LC-CX1): never by an agent and never in CI; the node records `not run` in `docs/live-checks.md` — `docs/live-checks.md` "Method"; K§6.3.7
- The graph: `python3 <work-graph skill>/scripts/work_graph.py check docs/work/phase5/graph.md` → exit 0, at creation and at each resume — work graph format §7

## Review focus

1. A `slice` value goes to `systemd-run` as one argument: the six bad values of WS§13 item 7, the limit of 64 characters, and a bad value in a state file that a person edited (WS§6.5 hostile input 1 and 4). Tests: WS-4 (the rule), WS-5 (item 14).
2. `--expand-environment=no`: a tmux argument with `${NAME}` (the path of the main worktree, the argument list of the pane) must reach tmux with no expansion (WS§6.3 item 6). Test: WS-5 (the recorded argument list of item 9).
3. The checks before a write leave the state file as it was: no rename of a bad file, no `--reset drops` line (WS§6.3 item 3, WS§13 item 11). Test: WS-5.
4. The undo of the step 8 write puts `tmux_socket` and `slice` back, also after a `--reset` from a saved socket to a slice (WS§6.3 item 5, WS§13 item 13). Test: WS-5.
5. The cgroup read: the part `xcapped.slice` is not `capped.slice`; a file above 64 KiB; a process id that is not digits; a read that fails (WS§6.3 item 7, WS§6.5 hostile input 3). Test: WS-6.
6. The live session check kills nothing (WS§6.3 item 8), also after a repair of the phase `building`. Test: WS-6 (item 10a).
7. A workspace with no slice: no tmux argument changes and no cgroup is read (WS§13 item 15). Tests: WS-5, WS-6.
8. The pane line is not printed for `Exit::NotStarted`, a `--shell` pane, a missing state, a missing member record and a hand start; a workspace name with a control character is escaped (WS§6.1). Test: WS-1.
9. The loadout line goes to stderr only; stdout stays `zygo: <name> is up` (WS-C3). Test: WS-2.
10. `update.lock`: no writer holds it during a GET; a writer that does not get it in 500 ms skips; a key that the module does not know survives; an older-form write does not erase `update-clients.json` (K§6.5.3, K§11 items 40 and 41). Test: UP-1.
11. No update test waits on the wall clock: the tick and the clock are injected (K-C6, K§11 "P4-10"). Tests: UP-1, UP-2, UP-7.
12. The background tick never prompts and never installs; a failed GET shows nothing on the HUD (K§6.5.2, K§11 items 43 and 44). Test: UP-2.
13. Hostile `update.json` and `update-clients.json`: 5 KiB, not JSON, a version that is not semver, a control character in `latest` (K§6.7). Tests: UP-1, UP-3.
14. A release source answer is untrusted: 64 KiB bound, semver only, no header but a generic `User-Agent`, and it never selects a download (K§6.7). Test: UP-7.
15. `[update.clients.<id>] announce` in a team layer or a repository layer has no effect (K§11 item 50). Test: UP-7.
16. With all facts `true`, no client GET happens by default (K§6.5.6). Test: UP-7.
17. The lead edit base: a base with a different `head` is not used and not deleted; text that is not JSON is "no base", which is the stricter result; with no file the guard starts no added git process (L§6.11, items 4 and 8). Test: LQ-1.
18. The shell form `zygo lead-edit reset` never resets, with and without `ZYGO_SESSION_DIR` (L§6.11 "Who can reset", item 5). Test: LQ-2.
19. A direct member: `down` sends it no signal; the Stop block works in `draining` and `stopping`; a state that a launch made syncs no mail until a person confirms it (E§5.8, E§5.7, E§7.2). Tests: EN-7, EN-4, EN-6.
20. A launch never fails because of enlistment: each failure is a plain launch with one line (E§8). Test: EN-3.
21. The release: no tag before the merge of the release pull request; no close of issue #28 when the release run failed or a WS node was dropped (roadmap "Plan of work" item 9). Node: REL-1.
22. **The choice is made only between two candidates.** act101 not approved, not in the store or not intact must give act-lite with no choice line (NP§6.1 table; NP§13 item 11). NP-2.
23. **The left-out plugin gets no missing-command line**, and the kept plugin keeps its own (NP§13 items 8, 9, 10). NP-2.
24. **The choice line is not a `partial` detail** (NP-C2; NP§13 item 7 asserts no `plugins: partial`). NP-2.
25. **Both client forms give one plugin set** (NP-C1): the Claude Code snapshot folder and the OpenCode delivered value, and the line once for each launch (NP§13 item 7). NP-2.
26. **The profile cases**: two entries give act-lite; one entry `true` for act-lite over an enabled act101 gives act101 and line A (NP§6.4; NP§13 item 13). NP-2.
27. **A `required` navigation plugin can be left out** (NP-D10; NP§13 item 16). NP-2.
28. **The command name in line B is escaped** (NP§6.6 hostile input 1; NP§13 item 14). NP-2.
29. **A view of an older zygo**: `navigation` true and no `navigation_plugin` reads as act-lite and gives the sentence of today (NP-C3; NP§13 items 2 and 3). NP-1.
30. **The act-lite results of today do not change**: each case of `navigation_reads_the_client_tool_names` and the four tests of `plugin_delivery_store.rs:178-216` (NP§13 items 1 and 5). NP-1.
31. **A server of another plugin with a similar name**: `mcp__plugin_act101_other__skeleton` is no navigation call (NP§13 item 1). NP-1.
32. **The act-lite version check does not run for act101** (NP§6.3; `crates/zygo-launch/src/launcher.rs:692-700`). NP-1.
33. A toggle source that the rules do not reach is read anyway (a config load in a hook process, a view read with `ViewUse::No`). HC-7, HC§6.3 (item 9, the counting closure).
34. `ViewUse::Both` (`mail`): a view value of true with no config value, or with a config value of false, must give off. HC-7, HC§6.3; pinned today by `crates/zygo-mcp/tests/mail_tools.rs:146-148`.
35. `Listed::WhenSupported` (`trim`): listed with `results` off, and not active. A gate that makes `trim` `WhenActive` removes the hook from the wiring and a session override can then not turn it on. HC-7, HC§6.3; HC-2 (`settings.json` holds `trim` in each kind).
36. `Need::PaneMember` against `Need::Member`: a direct member gets the mail tools and not `workspace_down`. HC-1 (kind `direct`), HC-7, HC§6.3.
37. `Need::Lead`: the effective role against the main role of the view, also when `effective_role` is `None`. HC-2 (`not-lead`), HC-7, HC§6.3.
38. A view that exists and cannot be read: `Need::View` is not supported, and the toggle takes the config value. HC-7, HC§6.13.
39. `also` of the module gate and `also` of the declaration gate both count; an `also` that names no module or names its own module is a fault. HC-6 (item 11), HC-7, HC§6.2 rule 5.
40. A golden test that passes on a missing file, on an extra file, or on a filter that matches no test. HC-1 to HC-4, HC§11 items 1 and 3.
41. A golden that holds a machine value (a temp path, the binary path, a version) and fails on another machine. HC-1 to HC-4, HC§10.
42. `table_faults` texts for the adapter table must not change by one byte; the order is declared names first, then rows. HC-5, HC§6.7 rule 3.
43. A `tool_calls` write that delays or changes the reply, or that prints a line, when the database is busy, has no table or is not a database. HC-11, HC§6.9, HC-C6.
44. A `tool_calls` row for an unknown tool, a tool that is not listed, or with no session id; an argument of the call in a column. HC-11, HC§6.9, HC-C3.
45. A stored `module` or `tool` name printed by the report (another zygo version or a person wrote the row); a negative or very large `latency_ms`. HC-13 and HC-10, HC§6.13 hostile input (1).
46. The report makes a file or a table when no database exists (`open_read_only`). HC-13, HC§6.9 (item 24).
47. The two `results` figures differ from `zygo usage` for one filter, most likely with requests that have no price and when the config does not load. HC-12, HC-13, HC§6.9 (item 23).
48. A test that measures elapsed time (the latency, the busy bound). HC-10 to HC-13, HC-C5 (item 26).
49. The scanner: a literal under `#[cfg(test)]` and a literal with other text pass; a raw string and a byte string with a whole name fail; the exception list refuses an absolute path, a `..` part, an unknown key, an empty reason and a reason over 300 characters. HC-9, HC§6.11, HC§6.13 hostile input (2).
50. The move of the scan code changes a result of `client_boundary` with no failed test (a rule that only one scanner had). HC-9, HC§6.11 (item 18).
51. A node of P5-15 that changes a seam (`build_with`, `TABLE`, `VERBS`) or a file of the no-change set. HC-6, HC-7, HC§11 item 13.
52. A directory argument as the first token (`zygo opencode ./proj`) is a TUI launch, not a subcommand; one rule for `--standalone`, the refusals, `--auto`, the pick and the session tokens. OC-7 (rule), OC-8 (users); V§6.1.2.
53. `--server=<v>` and `--service` after a subcommand, and before `--` only; a token after `--` is not a flag. OC-7; V§6.1.3.
54. The session token is in no argument and no environment row, also in the native `providers.zygo.settings.apiKey` form. OC-2, OC-4; V-C3.
55. A user's own `OPENCODE_CONFIG_DIR` reaches the child without change, and zygo writes no file in it. OC-4; V§6.1.4, V-C2.
56. Each preflight rule in the two shapes; the key in the line is the key as the file has it; an allow list without `zygo` gets one result in its two forms. OC-3; V§6.2.3.
57. The built-in agent of `main_role` gets no `edit` rule and no `allow` rule when quick edit is on. OC-2; V§6.2.2, L§6.9 input 1.
58. `execute.after` gives a string for each tool and each `status` (`shell`, an MCP tool, `subagent`, a result with no text), else `normalize` gives no `tool_name`. OC-5; V§6.4.2.
59. A `subagent` call that `guard` refuses does not enter `pending`; a call with `status` `error` leaves it; a K3 kind ends after 10 s. OC-5; V§6.4.3, item 16a.
60. `role-guard` runs for a top session only, before `guard`, and not with an empty `ZYGO_MAIN_ROLE`; a top session first seen while `pending` is not empty is a child for at most 10 s. OC-5; V§6.4.5, V§6.4.3.
61. A child that ends while its parent's turn runs, and a child that ends after its parent: the member stays busy (the hold). OC-6; V§6.4.4.
62. A zygo that is absent, fails or does not return: the plugin's 10 s timer, and the member chain keeps its order. OC-5, OC-6; V§6.4.2.
63. The mail line: one `ctx.session.synthetic` call, then `message-seen`; no call for a child session or for a session that is not a member. OC-6; V§6.4.8.
64. A TUI model pick sets `model` and `agents.<default_agent>.model`; `run` and `mini` keep the tokens. OC-8; V§6.3.2.
65. A flag of the help files that is not in the table is removed from saved arguments. OC-8; V§6.3.1, W-C7.
66. OpenCode `1.19.6` is refused before any session file; `2.0.0` to `2.4.2` and an unknown version start. OC-9; V§6.5.
67. A premise entry with `result` `not-run`: each later node builds the default branch and its test agrees with the entry. OC-1 and each consumer; V§11.
68. **A refused form stops only its plugin**, and the line names the plugin and the reason; a plugin that is not selected gives no line (PS§6.1; items 1 and 11). PS-1.
69. **The pin never moves at a sync or a launch.** After a new commit in the source repository, a second sync makes no git call for the source (PS§6.2; item 4). PS-1.
70. **`sha` wins over the record and over `ref`**, and a `sha` that the repository does not have stores nothing (item 3). PS-1.
71. **An external plugin with no code item of §15.7 still needs approval**, for the Claude Code snapshot and for the OpenCode delivery (PS§6.4; item 6). PS-1.
72. **Hostile tree**: a symbolic link in the git index only, a file over 1 MiB, parts over 4 MiB, a `plugin.json` path that goes out, a name that is not the entry name, the name `zygo` (PS§6.3 item 4; item 7). The relative plugins of the same marketplace must still sync. PS-1.
73. **A `marketplace.json` in the source repository is not read** (PS§6.3 item 4). PS-1.
74. **A failed first fetch and a failed later fetch differ**: `partial` and `(not synced)` for the first, no line and the store copy for the second (item 8). PS-1.
75. **The manifest stays readable for an older zygo**: `origin` is optional and left out when there is none (PS-C5). PS-1.
76. **`zygo marketplace update` with no new marketplace tag** still resolves the external pins, and an entry with `sha` is left (item 5). PS-1.
77. **Each form of the forced style**: the values `yes`, `True`, `"true"`; the keys `force_for_plugin`, `forceForPlugin` and a quoted key; a style file in a subfolder (PS§5; item 14). One missed form lets a plugin select itself. PS-2.
78. **A plugin with the `plugin.json` key `outputStyles` has no styles** (PS§6.5; item 15). PS-2.
79. **The digest of each existing fixture plugin does not change** (PS§6.4): `sh scripts/pin-builtin-marketplace.sh --check` passes with no edit of `crates/zygo-plugins/data/act101-approved.toml`. PS-2.
80. **The default style, and no `outputStyle` key in each other case.** With no config key, `outputStyle` is written only when `act101:structured-dialog` is delivered (approved) with exactly one style that is not forced. Before the approval, in a launch that is not interactive: no `outputStyle`, the one `code needs approval` line, no `output style` line, and no approval that zygo wrote. The default path never stops a launch and never prints an `output style` line, also for OpenCode (PS§6.6, PS§6.7; items 17, 28, 29, 32, 33). PS-3.
81. **The user's `--settings` value wins** over the zygo value (item 19). PS-3.
82. **Each not-applied case prints one line and writes no key** (items 18 and 20); each printed name goes through `esc`. PS-3.
83. **The style name is in one file** (`crates/zygo-config/src/style_name.rs`): no other source file builds or parses the form of PS-D10. PS-3.
84. **The short form needs exactly one style**: one style gives the key; two styles give the line that lists them; no style gives its line; the long form works for one style and for more (PS-D10; items 25, 26, 27). PS-3.
85. **`"none"` is valid at the two keys** and turns the default off; a disabled plugin gives no line and no git call for its source; the plugin is on by default only through the one constant in `select.rs` and only for an `act101` marketplace of the built-in layer, with no change of the built-in data and no pre-approval; a profile that sets only `output_style` is valid (PS-D14, PS-D15; items 16, 30, 31, 35). PS-3.
86. A golden byte of line 1 changes with no config (`compact-*.ansi`, `example-*.ansi`), most likely at the split of `Marker` into `stale` and `marker`, at the move of colors to slot defaults (`172/yellow` must give `33` in 16-color mode), and at the derived drop order. SL-1, SL-5, SL-6; SL§6.1 rule 1, SL§6.4, SL-G1.
87. An order-list test that passes when a name is absent (the optional segments are not in `LINE_1`, so the general test of HC§6.4 does not fit). SL-1; SL§6.1 (item 2).
88. One bad key or one bad JSON type in `overrides.json` makes all overrides the default (today's rule, `crates/zygo-core/src/overrides.rs:38`), or the copy in a member record is parsed with the strict type. SL-3; SL§6.2 (item 6).
89. A bad layout or color reaches the render from an older `view.json` or a hand edit; the hook prints to stderr on each refresh. SL-5, SL-6; SL-D6 rule 4 (items 11, 14).
90. A user color value reaches the terminal as it is: an escape character, a `;`, a third word. SL-6; SL§6.4, H-C6 (item 14).
91. A stale proxy-derived segment keeps a custom color. SL-6; SL§6.1 rule 8 (item 15).
92. `ZYGO_NERD_FONT=0` with `icons = "nerd"`: the variable wins. SL-6; SL-D7 (item 12).
93. A layout with `bar` and no `ctx`; a layout that leaves out a pinned segment; an id in `drop` that the layout does not hold. SL-5; SL§6.3, SL§6.1 rule 6 (items 9, 10).
94. A session `line1` that adds `git` over a config `line1`, with no `drop` in a layer: `git` must be removed at its rank. SL-5; SL§6.5 (item 11a).
95. `reset` against the color `default`; `--save` outside a session; a `reset --save` that leaves an empty table. SL-7; SL§6.5 (item 16).
96. The preview holds an escape character when doctor's output is not a terminal. SL-8; SL§6.5 (item 19).
97. The plan read waits or reads too much: a FIFO, a symbolic link, a file above 1 MiB, 65 program folders, a folder named `..x`, a program name with `/`. SL-9, SL-10; SL§6.6 (items 21, 23a).
98. The plan read starts a git process in the hook, or takes the root from the session checkout and not from the main worktree. SL-10; SL§6.6 (items 22, 23).
99. An id two times across `graph.md` and `history.md`; a dependency on a history row; a `|` in a code span; a dependency that names no row. SL-9; SL§6.6 (items 20, 21).
100. A test that measures elapsed time for the 200 ms budget, the 4 h end or the age. SL-9, SL-10, SL-11; HC-C5 (the clock and `until` are arguments).
101. A report file written by hand (the agent has a shell): 300 bytes of text, `"program": "../x"`, a control character, 5 KiB. SL-11; SL§6.7 "Read" (item 25a).
102. A refused report changes or removes the stored report; the secret check that cannot run stores the text. SL-11, SL-12; SL§6.7 "Secret pass" (item 25).
103. A subagent calls `plan_status`: the hook refuses before it reads `work_units`; the tool is not listed with `work_units` off, and the verb and line 2 still work. SL-12, SL-13; SL§6.7 (items 26, 27, 28).
104. The sentence or the program holds an escape character or the window number is in a line 2 text. SL-14, SL-13, SL-16; H-C4, H-C6 (item 33).
105. The width steps of line 2: the sentence is cut to 20 cells before a segment goes; a sentence of 10 cells is not cut; below 8 cells the sentence and the age go together. SL-14; SL§6.8 (item 30).
106. A report with no graph, a graph with no report, total 0, a report whose program has no graph. SL-14, SL-13; SL-D10, SL-D14 (items 22, 31).
107. `zygo status` with no plan and no report must be byte for byte the output of today. SL-16; SL§6.9 (item 36).
108. The OpenCode step runs for a top session or for another tool, or it stops `guard`. SL-17; SL§6.9, V§6.4.5 (item 37).
109. A table that no test ties to the declarations is a second list again. Each of `TOOLS`, `TABLE`, `WIRING` with `OWN_KEY`, `CALLED` with `NOT_CALLED`, `VERB_SPECS`, `SENTENCES`, `DOCTOR_CHECKS`, `CONFIG_CHECKS`, `GUARDS` needs its `table_faults` test and a planted fault. FM-4, FM-8, FM-9, FM-10, FM-13, FM-14, FM-15, FM-16, FM-17; FM§14 third risk.
110. The two closures of `build_with` keep the toggle rule alone: with `results` on and no session directory the closure is called and its tools are listed; the `Need` values are not applied to these two rows. FM-5; FM§6.4 step 3, item 5.
111. The four tool functions keep their own checks behind the host gate; a change that removes one passes the goldens and fails tests that call the function directly. FM-5; FM-D18.
112. `defs(direct)` against `Tool::def` for a direct member: the end of each mail description differs (`NO_WAKE`, `NO_POLL`). FM-4; FM§6.2, item 2.
113. `toggle` and `set_toggle` with a key that is not known, and `Overrides::toggle` with a field that is not set, give `None` or `false` and do not panic. FM-1; FM§6.16.
114. `Merged::with_overrides` and the `redaction.*` parts stay by hand; the order of its four fields decides which key a team refusal names. FM-2; FM§6.3.
115. The key `mail` has `ViewUse::Both`, is not a profile key and not a session key; `workspace_tool` is in no view. FM-1, FM-2; FM§6.3, item 9.
116. The wiring order inside one event, the entry of a tool-bound call after `guard`, `trim` wired with `results` off (`WhenSupported`), and the two forms of `session-start`. FM-9; FM§6.6 rules 1 and 2.
117. An OpenCode list that is wrong against the plugin in a way that the text test does not find (a call under a condition that never holds). FM-10; FM§14 fifth risk.
118. `VERBS[i].spec` points to `VERB_SPECS[i]` by address; the `Cmd` variants stay; `decision` gets its arguments with no `--save` parse; the timeout reply of `down` and `workspace` names no shell command. FM-11, FM-12, FM-13; FM§6.7.
119. The `now:` text for a session with an override, and with `hide` (C7): no window size and no threshold appears. FM-12; FM§6.7.
120. `nav` needs `view.navigation`, which is not a module toggle; the pre-compact text names `result_view` with `results` off; neither is a sentence gate. FM-14; FM§6.8, FM§6.1.
121. `report` gives the first ten checks only; `[features] mail = false` must not remove the `[mail]` violations or the twin line. FM-15, FM-16, FM-24; FM-D16.
122. The guard chain with no policy runs only `redaction` and `attribution`; the order of the events; `output` needs the view and the override-then-view value of `results`; `navigation` keeps its test of `view.navigation`. FM-17; FM§6.10.
123. A `match` on a variant that stays in non-test code after a table exists (`Shaper::as_str`, the five runner functions, `by_name`, the two translate functions). FM-18, FM-19, FM-21; items 26 to 28.
124. The proxy stage order had no test; C3, C4 and C5 depend on it. FM-20; FM§6.11.3, FM-C2.
125. A construction of `Tmux` in a test or in another crate that the text search does not find (a path through a `use` alias). FM-22; the `compile_fail` doc test, item 29.
126. A move of a declaration to a new module that changes a gate result: `role-guard` with `Need::Lead`, `workspace` with `Need::Member`, `plan_status` with `also: ["work_units"]`. FM-23 to FM-26; FM§6.1, FM-D2.
127. An own check that moves to `Toggles` and reads a source that the handler did not read before (a config load in a hook), or reads at another place in the handler. FM-27, FM-28, FM-29; FM§6.1 item 2, PF3.
128. A grade `met` for a tool that a client does not get; a `Clients::Fact` that changes with no change of the grade. FM-7; FM§6.14, item 31.
129. A migration node that changes a golden, an expected value or a test function of the no-change set. Each node from FM-2 to FM-30; HC§6.10, FM§6.13, FM§13 first paragraph.
130. **A source approval that covers more than the decision gives**: another plugin with a hand-written `source`, a plugin of a team `default_on` list, an `act101` marketplace that is not of the built-in layer, a team approval, a store entry with no `origin`, a source URL that differs by one byte (PS§6.11 gate rule (a) to (c); items 38, 39, 45). PS-4.
131. **A source approval that no person gave**: `--yes`, an answer through a pipe, a sync, an installer, a launch that is not interactive (PS-D19 (d), PS-D20 (d); item 40). PS-4.
132. **A question where no person reads it**: print mode, `ZYGO_SESSION`, `ZYGO_WORKSPACE`, no terminal on stdin or on stderr; the answer reader must not be read, and the line must hold the real id (item 43). PS-4.
133. **The launch and the verb write different bytes**, or the launch asks while it holds the store lock, or it asks for a plugin that the gate refuses for another reason (items 41, 44). PS-4.
134. **A failure at the question stops the launch or writes a row**: the store changes during the wait, an invalid `approvals.toml`, the end of the input, a stop signal (items 42, 46; PS§14 risk 15). PS-4.

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| UP-6 | Premise PU2: OpenCode 2.x under a zygo launch announces its own updates; its release source | OC-10 | DONE | implementation | P5-32; kept d3e691cb; Acceptance live run 3 verified, T1-T5 and review round 1 passed (D76 v) |
| SL-17 | OpenCode: the lead check for `plan_status` in the V2 plugin; the report in `zygo status` | SL-16, OC-10 | DONE | implementation | P5-9; kept e87001fe; Acceptance target-level C1-C8 and review round 1 passed (D77 h) |
| SL-7 | Verb `zygo statusline`: five forms, `reset`, `--save`, the print form; the layers | OC-10, SL-6 | DONE | implementation | P5-5; kept 346de666; Acceptance target-level C1-C10 and review round 1 passed (D78) |
| SL-14 | Line 2 content and width: nine plan segments, `LINE_2`, the sentence and its age, four golden files | FM-25, SL-10 | DONE | judgment | P5-8; kept 4a2576ce; Acceptance target-level C1-C4 and review round 1 passed (D80 u) |
| UP-7 | Client update facts, the flag `[update.clients.<id>] announce`, the release sources, the client check | UP-6, SL-6 | DONE | judgment | P5-32; kept 5c508e43; Acceptance target-level C1-C6 and review round 1 passed (D81 h) |
| SL-8 | Status line preview in `zygo doctor` | SL-7, SL-14 | DONE | implementation | P5-5; kept 5e904ca4; Acceptance C1 6, C2 16, C3 1, C4 81, C5 1 passed; RP1-RP3; merge check module 67 passed (D82) |
| SL-15 | Premise PS1: the four glyphs of line 2 have a width of 1 cell; the probe part; a plain word only on "false" | UP-6, SL-14 | DONE | implementation | P5-8; kept a0be3e5f; Acceptance C1 hud_probe_test ok (25), C2 line2_ 16 passed, C3 check-premises ok; SL-PS1 verified (D83) |
| FM-26 | Module `plan`: tool `plan_status`, verb `plan` and the nine line 2 segments; `Module::ALL` has the ten modules | SL-14 | DONE | judgment | P5-28; kept c1ba70e7; Acceptance C1-C9 target runs passed (113+4+9+6+10+64+6+73+20); RP1, RP2 (D84) |
| PS-1 | External plugin sources: the GitHub object form and each refused form with its line, the recorded pin, the source cache, the check of the tree, approval of each file; `zygo marketplace add` and `update`; base-spec §15.1, §15.3, §15.7, §15.8, A20, item 39a | UP-7 | DONE | judgment | P5-45; kept 71b2f110; Acceptance C1 sync_external 31, C2 check 45, C3 sync 95, C4 4, C5 2, C7 5 passed; RP1-RP3; merge check cmd::marketplace 10 passed (D85) |
| HC-11 | MCP server writes one `tool_calls` row for each call of a declared tool | HC-10, FM-30 | DONE | judgment | P5-27; kept 63a3cf0c; Acceptance C1 tool_call_rows 13, C2 43, C3 8, C4 18, C5 21, C6 4, C7 3, C8 1 passed; RP1-RP3; merge check tool_call_rows 13 + module_metrics 9 passed (D87) |
| HC-12 | Metric contribution: four `MetricDecl` rows, behavior table `METRICS`, `Store::module_report` | HC-10, FM-30 | DONE | implementation | P5-27; kept 180927a6; Acceptance C1 module_metrics 9, C2 module_table 2, C3 module 21, C4 18, C5 1 passed; RP1-RP3 (D88) |
| PS-2 | The `output-styles/` part: store copy, the `output-style` code item, the style list, the Claude Code snapshot with no forced style, the fields `styles:` and `source:` of `zygo plugins list`; base-spec §15.1, §15.3, §15.7 | PS-1, SL-7 | DONE | implementation | P5-45; kept f4b2e427; Acceptance C1 style 13, C2 46, C3 44, C4 31, C5 5, C6 71, C7 2, C8 2 passed; RP1-RP3; review round 1 M1-M3 fixed, RP M3 (D89) |
| FM-30 | Close of the feature migration: the ten modules against the table of FM§6.1; no toggle read by a field | FM-27, FM-29, FM-14, FM-26 | DONE | implementation | P5-28; kept 6b36e931; Acceptance C1 module_table 2 passed; C2a-C2d 4 passed; C3 1 passed; RP1-RP3 (D86) |
| SL-10 | The hook collects the plan: `common_dir` in the git part of the cache, the 200 ms budget, no process | SL-6 | DONE | judgment | P5-6; kept bb706d2d; Acceptance target-level C1-C7 and review round 1 passed (D79 h) |
| SL-16 | The plan lines of `zygo status` | SL-13 | DONE | implementation | P5-9; kept 36df82ff; Acceptance target-level C1-C6 and review rounds 1-2 runs passed (D72 h, n) |
| FM-25 | Module `lead_edit`: `role-guard` hook, guard `lead`, verb and config check leave `base` | FM-17, SL-13 | DONE | implementation | P5-28; kept ac8abcb0; Acceptance target-level C1-C10 passed (D73 h); the review found no code defect |
| OC-9 | Minimum version 2.4.3: `refuse_below`, the end of the 2.x refusal, the doctor line | SL-12, SL-4 | DONE | judgment | P5-38; kept f6f140b2; Acceptance target-level R1-R5, C1-C13, W and review round 1 run passed (D69 j) |
| SL-18 | Conformance: criteria A-9.8 to A-9.10 and their grades; §8.1 and K§6.2.2 text | SL-17, PS-2, SL-14 | DONE | mechanical | P5-9; kept c4be7faa; Acceptance C1 1, C2-C3 write run, C4 conformance 137 passed; RP1-RP4; review round 1 no fix (D90) |
| UP-8 | The client update notice and the ungraded notice on each surface; A-22.2 and A-22.3 graded | SL-8, SL-15, SL-18 | DONE | implementation | P5-32; kept 69cb8f68; Acceptance C1-C16 target runs passed (C11 after the exit_client_notice fix); RP1-RP9; review round 1 no fix (D91) |
| PS-3 | Output style selection: `[plugins] output_style` and the profile key, the default style of `act101:structured-dialog` (on by default by one constant of the selection; one approval), the style name of PS-D10 (short and long form) in one file, premise PP1, `outputStyle` of the session, the not-applied lines for both clients, `zygo doctor`, `zygo config check`, criterion A-11.3; base-spec §11.1, §15.2, §15.3, item 40b; `docs/install.md` | UP-8 | DONE | implementation | P5-45; kept 57588cd9; Acceptance C1-C22 passed; PP1 verified; RP1-RP11; review H1, M1, M2 fixed (D92) |
| HC-13 | Report `zygo usage --modules`; base-spec text for §10.7 and §14 | PS-3, HC-11, HC-12 | DONE | implementation | P5-27; kept fb2ac807; Acceptance C1 usage_modules 9, C2 23, C3 6, C4 10 passed; C5 ok; RP1-RP9; review L1 fixed (D93) |
| FM-22 | Multiplexer factory: `mux::open` and the alias `Mux` are the one construction site | WS-6, PS-3 | DONE | implementation | P5-26; kept 7f62cc40; Acceptance C1-C16 passed; RP1-RP6; review H1 and scope fault fixed, scripts/ci 149 OK; merge check tree test ok (D94) |
| FM-31 | Conformance for each contribution kind: capability A-23, the check of each `capability` and `listed` id, `SegDecl.capability` | PS-3, HC-12 | DONE | implementation | P5-30; kept c3e8fb2f; Acceptance C1-C13 passed; RP1-RP4; merge check conformance 143 + usage_modules 9 passed (D95) |
| FM-32 | Base-spec text follows the code: each change of FM§12 | FM-18, FM-22, FM-31, HC-13 | DONE | mechanical | P5-10 to P5-14, P5-16 to P5-24, P5-26, P5-28, P5-30; kept 5cb67f88; Acceptance scripts/accept/FM-32.sh exit 0 (rows, premises, forbidden_content 6, conformance 143); RP1, RP2 fail as planned |
| PS-4 | Approval at a launch and the source approval: an interactive launch asks and writes the record of `zygo plugins approve`; the field `source` of the approval row for `act101:structured-dialog` (its later versions from the same source need no new answer); the gate, `zygo plugins list`, `zygo doctor`; base-spec §15.3, §15.7, item 40c; `docs/install.md` (D22) | FM-32 | DONE | judgment | P5-45; kept 300a9e5e; Acceptance PS-4.sh docs ok; node targets pass (C1-C15); RP1-RP8, RP-M1, RP-M2 fail as planned; S11 Ctrl-C gives 130, no row; package-wide part at graph completion (D97) |
| OC-12 | The OpenCode subcommand walk reads the word after an unknown or non-root flag as OpenCode 2.4.3 does (OC-11 P7), so the V§6.1.3 refusal holds for `--pure service`, `-x pair`, `--format service` and `-m service` | OC-11, PS-4 | IN-PROGRESS | judgment | P5-34 to P5-38; D98 (1); .worktrees/phase5/OC-12; phase-5--OC-12 |
| SL-19 | Merge PR #391 (HUD OP15: icon and color in place of a fixed label; no tmux state segment for a direct member) from `origin/phase-5-implementation` into `phase-5`, on the status line of the SL nodes | FM-32, PS-4 | IN-PROGRESS | judgment | D98 (2); .worktrees/phase5/SL-19; phase-5--SL-19 |

## Log

| Date | Event |
|------|-------|
| 2026-12-01 | Graph created: 103 nodes from the contracts of seven planners. Cross-prefix ids resolved; one dependency chain for each shared file, in graph order (D8, D17); UP-8 is after SL-15 (D9); REL-1 depends on the nodes that have no dependent (row cap). Detail: `decisions.md`. |
| 2026-12-01 | D22 (operator): node PS-4 added to the backlog, after FM-32: the approval at a launch and the source approval. REL-1 depends on PS-4 in place of FM-32. 104 nodes. Two PS constraints changed, one added; review focus 130 to 134. Detail: `decisions.md`. |
| 2026-12-02 | Completion review: H1 (home path in the kept work files), F1 (release build), F2 (OpenCode print mode) fixed on `phase-5`. D98 (operator) Gate 2: nodes OC-12 and SL-19 added before REL-1; the full floor and one CI run authorized after them. Detail: `decisions.md`. |
