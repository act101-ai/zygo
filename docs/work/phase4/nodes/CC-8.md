# CC-8 — Pane kind, resume kind and turn events (concern 8) read the descriptor; `PaneKind` becomes `Agent(Agent) | Shell`

**Spec:** docs/specs/2026-11-25-client-model-design.md K§6.1.2 concern 8 and the `PaneKind` paragraph, K§4 K-C7 (64 `PaneKind::` test uses), K§9 (P4-6: `state.rs`, `up.rs`, `snapshot.rs`, `loadout.rs`, `schema.rs`, `check.rs`), K§11 item 29, K-D3
**Files:** `crates/zygo-core/src/client/mod.rs`, `crates/zygo-core/src/client/claude_code.rs`, `crates/zygo-core/src/client/opencode.rs`, `crates/zygo-workspace/src/state.rs`, `crates/zygo-workspace/src/up.rs`, `crates/zygo-workspace/src/snapshot.rs`, `crates/zygo-workspace/src/loadout.rs`, `crates/zygo-config/src/schema.rs`, `crates/zygo-config/src/check.rs`, `crates/zygo-config/src/repo_def/shape.rs` (at the P4-6 base `b324e1dc`, checked at CC-1 planning), `crates/zygo-workspace/tests/pane_kind.rs` (new), `crates/zygo-workspace/tests/` and `crates/zygo/tests/` (identifier edits only, K-C7), `crates/zygo-config/src/repo_def/loadout.rs`, `crates/zygo/src/cmd/workspace_approve.rs` (both from the CC-1 inventory at `b324e1dc`), `crates/zygo-config/tests/config_layers.rs`, `crates/zygo-config/tests/definition_keys.rs` (from the CC-1 inventory at `b324e1dc`, round 2), `crates/zygo-hooks/src/workspace.rs` (the wake strategy, from the phase-3 merge PR #276)
**Consumes:** `Agent::spec` (CC-3), `ClientSpec` (CC-3), `inventory` (CC-1), `check-test-edits.sh` (CC-2)
**Produces:** `zygo_workspace::state::PaneKind { Agent(Agent), Shell }` (serialized `"claude-code"`, `"opencode"`, `"shell"` as today); `ClientSpec` concern 8 fields: the resume kind (pre-assign or capture), whether a config folder is saved for resume (AU61), the turn events the client gives, the pane-kind id (names: the builder's, K§10)
**Acceptance:** `test -z "$(for f in crates/zygo-workspace/src/snapshot.rs crates/zygo-workspace/src/up.rs; do test ! -e "$f" || awk 'FNR==1{t=0;a=0} a && /^(pub(\([^)]*\))? )?mod [A-Za-z_][A-Za-z0-9_]* \{/{t=1} {a=0} /^#\[cfg\((test|all\(test, [^"]*\)|all\([^"]*, test\))\)\]/{a=1} !t && !/^[[:space:]]*\/\// && /Agent::(ClaudeCode|OpenCode)/{print FILENAME":"FNR}' "$f"; done)" && test "$(cargo test -q -p zygo-workspace --test pane_kind --locked -- --list 2>/dev/null | grep -c ': test$')" -ge 4 && cargo test -p zygo-workspace --test pane_kind --locked && cargo test -p zygo-workspace -p zygo-config -p zygo --locked --no-fail-fast && S=$(git show "$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-8.md):scripts/check-test-edits.sh") && printf '%s\n' "$S" | sh -s -- "$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-8.md)" docs/work/phase4/nodes/CC-8.md` → at least 4 `pane_kind` tests, all pass: a state file with `"kind": "claude-code"` reads into the Claude Code pane kind and writes back the same bytes; the same for `"opencode"` and `"shell"`; an unknown kind is refused as at the base; then every command exits 0, and `cargo test --workspace --locked --no-fail-fast` is green on ubuntu, macOS and Windows CI The first command (CC-1 round 3 F3): no production line names `Agent::ClaudeCode` or `Agent::OpenCode` in the files whose last production variant-path row at `b324e1dc` is this node's (5 lines there); a production line is a line before the file's test region (the inline `mod <name> {` that directly follows a column-0 `#[cfg(test)]`, `#[cfg(all(test, …))]` or `#[cfg(all(…, test))]`) and not a `//` comment; a file that no longer exists passes. A file that also holds a later node's variant-path rows is checked by that later node (`crates/zygo-launch/src/launcher.rs` CC-9, `crates/zygo/src/cmd/member.rs` and `ws.rs` CC-10).

## Planning notes

- File list: from the K§1 inventory at `bf3726bd` (`state.rs:209-218`, `up.rs:677-679`, `snapshot.rs:262-264`, `schema.rs:680`, `check.rs:171`) and at `c21b32e0` (`loadout.rs:99`). The concern 8 sites in `crates/zygo/src/cmd/` (`ws.rs:207-245`, `member.rs:65`, `:76-79`, `loadout.rs:328`) are CC-10. Phase 3 adds 4 lines to `state.rs` (`git diff --stat bf3726bd b7e9d45d`). Before the plan is written, confirm the list against the CC-1 rows that name CC-8, and add each file a row names.
- `LOADOUT_KINDS` (`schema.rs:680` at `c21b32e0`) is built from `Agent::ALL` plus `"shell"`, in the same order.
- `crates/zygo-config/src/repo_def/shape.rs` (phase 3; `:123` the member `kind` list `["claude-code", "opencode"]`, `:139` the pool rule "only a claude-code member", at `origin/phase-3` `b6b4bdac`): the kind list and the pool rule read the descriptor (concern 8). The error texts stay byte-equal (K-D3).
- The `PaneKind::ClaudeCode` and `PaneKind::OpenCode` test uses (64 under `crates/*/tests` at `bf3726bd`) become `PaneKind::Agent(Agent::ClaudeCode)` and `PaneKind::Agent(Agent::OpenCode)`: identifiers only, so the K-C7 check passes them with no listing. CC-13 later sweeps the `Agent::` variant paths.
- K§11 item 29 is the `pane_kind` test file (a new file is not a checked unit, CC-2).
- Wake strategy (phase-3 merge, PR #276): CC-8 moves the wake strategy at `mail_wake_event` and the Stop turn-end `schedule_after_turn` call in `crates/zygo-hooks/src/workspace.rs` from `session_text` (an interim stand-in, K§6.1.2 row 4) to the turn-event descriptor field (row 8: the client has no Stop block), with byte-equal behavior for each client.

## Test logic edits

None.

## Plan

Parent: a46e6dfeb044fb3dbf7bd08634169ead7b183d3b

Written when the node starts. Its first line is `Parent: <40-hex>`, the commit this node's layer starts from. Step 1 writes it; this file has no `Parent:` line until step 1.

Planning base: `phase-4` at `c96f9d15` (2026-11-28; CC-7 merged, phase-3 sync layer 1 merged by PR #276). Every line number below is at `c96f9d15`. `git diff --stat b324e1dc c96f9d15` over this node's Files changes only `crates/zygo-config/src/repo_def/shape.rs` (6 lines), `crates/zygo-config/src/schema.rs` (15), `crates/zygo-config/tests/config_layers.rs` (40), `crates/zygo-hooks/src/workspace.rs` (423), `crates/zygo-workspace/src/state.rs` (2) and `crates/zygo/tests/workspace_definition.rs` (254); each CC-1 row below is given at its live line.

Premise results (live code at `c96f9d15`):

- File list (planning note 1): holds, with three test files added. The 79 CC-1 rows that name CC-8 are in 22 files, each on the Files line (`check.rs:8`, `:222`, `:223`, `:253`-`:263`, `:267`, `:278`, `:279`, `:291`; `repo_def/loadout.rs:19`, `:38`; `repo_def/shape.rs:123`, `:139`, `:140`; `schema.rs:804` (row `:809` at `b324e1dc`), `:862` (row `:867`, a doc line that stays true); `zygo-workspace/src/loadout.rs:12`, `:98`, `:101`, `:113`; `snapshot.rs:263`, `:264`; `state.rs:242`-`:245`; `up.rs:932`, `:933`, `:1014`, `:1015`, `:1039`; `workspace_approve.rs:180`; the test rows of `config_layers.rs`, `definition_keys.rs` and the `zygo-workspace` and `zygo` test files). Not in the CC-1 rows but changed here: `up.rs:1251` (`agent_kind(m.launch.kind)`, the second caller of `agent_kind`, which CC-8 removes); `crates/zygo/tests/workspace_run.rs:143`-`:144`, `workspace_member.rs:168`-`:169` and `definition_hooks.rs:663` hold `PaneKind::ClaudeCode`/`OpenCode` on lines that CC-1 gives to CC-13 (concern 1, for their `Agent::` paths): CC-8 rewrites only their `PaneKind::` identifiers, so they still compile, and leaves their `Agent::` paths to CC-13. In all, 43 `PaneKind::ClaudeCode`/`PaneKind::OpenCode` uses in 11 test files (`rg -c 'PaneKind::(ClaudeCode|OpenCode)' crates`; the spec's 64 is at `bf3726bd`); no `#[cfg(test)]` item under `crates/*/src` names one.
- `LOADOUT_KINDS` (planning note 2): holds. `schema.rs:804` is `[&str; 3]`; `config_layers.rs:1628` compares it with `["claude-code", "opencode", "shell"]`, which still type-checks for `[&str; Agent::COUNT + 1]`. The two destructures `let [claude_code, opencode, shell] = LOADOUT_KINDS;` (`check.rs:256`, `zygo-workspace/src/loadout.rs:98`) name the clients and stop compiling for a third one; both become the joined list (`or_list`).
- `shape.rs` (planning note 3): holds at `:123` and `:139`-`:140`. `Violation` is `(String, &'static str)` (`shape.rs` `one_of` at `:154`), so each generated reason is a `LazyLock<String>` static, read as `&'static str`.
- Test identifiers (planning note 4): holds; see the 43 uses above. Every one of the 11 files already imports `zygo_core::Agent`.
- `pane_kind` (planning note 5, K§11 item 29): holds. Review focus 15 (an `"opencode"`, `"shell"` or unknown kind) is the same file.
- Wake strategy (planning note 6): holds; the lines moved. `mail_wake_event` is `crates/zygo-hooks/src/workspace.rs:410`-`:437`, its match on `session_text` at `:427`-`:436`; the Stop turn-end call is the match at `:633`-`:638` (`PerRequest => schedule_after_turn(&c, turn_wake)`). Both are phase 3 (FX-33, FX-35). `crates/zygo-workspace/src/mail/wake.rs` has no client branch: its one client id, `--agent claude-code` in `deferred_command` (`:211`-`:221`), picks the common hook-input form (Claude Code's `hook_input` is the identity) for the `{"try":<n>}` payload; the hook reads the member's client from the session view (`c.view.agent`), so the text is not a concern 8 site and stays. It is inside a longer literal, which K§6.1.4 does not flag. The Stop block itself (`workspace.rs:621`-`:627`) keys on the payload's `hook_event_name` (hook input, concern 2) and stays.
- Existing proof of K-D3 for the texts: `config_layers.rs` (6 uses of the kind texts), `definition_keys.rs` (3), `repo_def_shape.rs` (2), `zygo-workspace/tests/loadout.rs` (1), `up_definition.rs` (2), `crates/zygo/tests/loadout_secrets.rs` (2); for the wake, `crates/zygo-hooks/tests/workspace.rs` (`opencode_turn_end_*`, `claude_code_mail_wake_wakes_only_with_unread_mail`). None of them asserts that a Claude Code `stop` schedules no wake (`:2324`-`:2325` reads only `taken()`), so step 2 adds `turn_end.rs`.
- Spec: no section drifted. K§6.1.2 row 8 states content, not field names (K§10), and its Replaces lines are at `bf3726bd` by K§6.1's opening sentence; K§9's P4-6 list is "taken again at its base commit" (K§6.9); the wake move is already in the Change log (2026-11-28, row 4). No spec edit.
- Planner's run (the design below, applied to a scratch export of `c96f9d15`): see step 8; the parent literals of `pane_kind.rs` and `turn_end.rs`: see step 3.

Author's calls (K§10 leaves names and form to the builder):

- The pane-kind id is the client id (`ClientSpec::id`), with no separate field: `panes[].kind` and `members.<key>.launch.kind` (W§7.2) must name a client the same way, and `LOADOUT_KINDS`, the state-file names and the definition member kinds are all "each client id, then `shell`".
- "Whether a config folder is saved for resume (AU61)" is `config_dir_env: Option<&'static str>`, the variable name or `None`: the bool is `is_some()`, and CC-10 needs the name (`member.rs:695`-`:696`, CC-1 round 3).
- "The turn events that the client gives" is `turn_end: TurnEnd { StopBlock, Wake }`: the one turn-event fact a site reads.
- The per-kind config rules read descriptor facts: `passthrough` needs a passthrough credential type (concern 9, `passthrough_credential`), `config_dir` needs `config_dir_env`, `pool` needs both (R§9.5: a pool member gets a config folder and runs in passthrough). Each refusal text names the ids that pass, so for the two clients every text is byte-equal (K-D3).
- `PaneKind` keeps the serde enum form by hand: `deserialize_enum` with an identifier seed and `unit_variant`, the code that `#[derive(Deserialize)]` generates, with `LOADOUT_KINDS` as the variant list. The planner's scratch run wrote 3 state files (one per kind) and read 13 other kind values (2 one-key maps that read, 11 that are refused) at `c96f9d15` and with this design: every output was equal. A plain string visitor would refuse the one-key map form (`{"opencode": null}`), which the base reads.

Interfaces (live at `c96f9d15`):

- Consumes `Agent::spec` (CC-3): `pub const fn spec(self) -> &'static ClientSpec` at `crates/zygo-core/src/client/mod.rs:225`.
- Consumes `ClientSpec` (CC-3 to CC-7): `#[derive(Debug, Clone)] pub struct ClientSpec` at `crates/zygo-core/src/client/mod.rs:54`-`:137`, 35 fields, the last `pub bare_env: Option<BareEnv>` (`:136`); each client's value is `pub(super) static SPEC: ClientSpec` (`claude_code.rs:8`, `opencode.rs:7`). Also read: `Agent::DEFAULT` (`:222`), `Agent::ALL`, `Agent::COUNT` (`:27`-`:29`), `passthrough_credential` (`:89`).
- Consumes `inventory` (CC-1): the 79 rows above.
- Consumes `check-test-edits.sh` (CC-2): `scripts/check-test-edits.sh <parent> <node file>` at the parent, run in the fail-closed form of step 8.
- Produces (exact):
  - In `crates/zygo-core/src/client/mod.rs`, appended to `ClientSpec` after `bare_env`:
    ```rust
    /// How zygo learns the session id of a member start (W§8.2, concern 8).
    pub resume: ResumeKind,
    /// The environment variable that names the client's config folder: zygo saves the folder of each member start and
    /// gives it again at a resume (AU61, PW16); `None`: no config folder is saved (concern 8).
    pub config_dir_env: Option<&'static str>,
    /// What the client gives at the end of a main-loop turn, which decides how a member hears of new mail (M§7.1,
    /// M§7.3, concern 8).
    pub turn_end: TurnEnd,
    ```
    and after `ClientSpec`:
    ```rust
    /// How zygo learns the session id of a member start (K§6.1.2 concern 8).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ResumeKind {
        /// zygo gives a new session id at the start when the arguments hold no session argument (W§8.2).
        Preassign,
        /// The client reports its session id after the start, through its member hook (the `session` event).
        Capture,
    }

    /// What a client gives at the end of a main-loop turn (K§6.1.2 concern 8).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TurnEnd {
        /// A Stop hook that can block the stop: the stop blocks once while `new/` holds mail (M§7.1), and a `mail-wake`
        /// job wakes the member only while `new/` holds mail (M§7.3).
        StopBlock,
        /// A turn end with no block (ML-10 D1): the turn end schedules try 1 of the mail wake, which wakes the member
        /// while `new/` holds an id that this launch has not announced (M§7.3).
        Wake,
    }
    ```
  - Values: Claude Code `resume: ResumeKind::Preassign`, `config_dir_env: Some("CLAUDE_CONFIG_DIR")`, `turn_end: TurnEnd::StopBlock`; OpenCode `resume: ResumeKind::Capture`, `config_dir_env: None`, `turn_end: TurnEnd::Wake`.
  - The pane-kind id: `ClientSpec::id` (author's call above).
  - In `crates/zygo-config/src/schema.rs` (re-exported at the crate root by `pub use schema::*`): `pub const LOADOUT_KINDS: [&str; Agent::COUNT + 1]` (each `Agent::ALL[i].spec().id`, then `"shell"`), `pub fn or_list<S: AsRef<str>>(items: &[S]) -> String`, `pub fn kinds_where(f: fn(&ClientSpec) -> bool) -> Vec<&'static str>`, `pub fn takes_passthrough(spec: &ClientSpec) -> bool`, `pub fn takes_config_dir(spec: &ClientSpec) -> bool`, `pub fn takes_pool(spec: &ClientSpec) -> bool`.
  - `zygo_workspace::state::PaneKind { Agent(Agent), Shell }`, `#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]`, `#[default] Shell`, with hand-written `Serialize` and `Deserialize` (serialized `"claude-code"`, `"opencode"`, `"shell"` as today), and `pub fn name(self) -> &'static str`.
  - `zygo_workspace::up::pool_member(pool: bool, agent: Option<zygo_core::Agent>, server: Option<&str>) -> bool` (was `claude_code: bool`; its two callers are `up.rs:1039` and `workspace_approve.rs:180`, both changed here).
  - Removed: `crates/zygo-workspace/src/up.rs` `fn agent_kind` (`:930`-`:935`).

Steps (TMPDIR and CARGO_TARGET_DIR for every cargo run: `TMPDIR=/home/kagemartin/.cache/zygo-phase4-tmp CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-phase4-target/CC-8`; a temp folder outside any git checkout, 2026-11-26 Log):

- [x] 1. **Parent line.** When the node starts, insert as the first line under `## Plan` the line `Parent: <40-hex>` = `git merge-base HEAD <layer base branch>`, where the layer base branch is the branch of the open layer directly below this one, or `origin/phase-4` when the stack below is empty (Workflows (2); CC-2 Definitions "Parent"). CC-12's layer is open but shares no file with this node, so the layer branches from `origin/phase-4`. After every merge into the node branch, recompute the line and rewrite it in the merge commit. Check: `sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-8.md` prints exactly one hash, equal to `git merge-base HEAD <layer base branch>`. Commit `docs(work): CC-8 parent`.
- [x] 2. **Tests**, four new files (K-C7 does not check a file that is new in the node). No new test names an `Agent` variant by path (CC-13, CC-14): a client comes from its id. The file texts, exactly:
  - `crates/zygo-workspace/tests/pane_kind.rs` (fails first: `PaneKind::Agent` does not exist):
    ```rust
    //! K§6.1.2 (`PaneKind`), K§11 item 29, review focus 15: a pane kind of a state file reads into its kind and writes
    //! back the same bytes; an unknown kind is refused as at the base. Each expected text is the output of the CC-8 parent
    //! (the code of `c96f9d15`).
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    use tempfile::TempDir;
    use zygo_core::paths::Paths;
    use zygo_core::Agent;
    use zygo_workspace::state::{PaneKind, StateError, Store};

    const ID: &str = "0123456789abcdef";

    fn paths(p: &Path) -> Paths {
        Paths { config_file: p.join("config.toml"), cache_dir: p.join("cache"), data_dir: p.join("data"),
            sessions_dir: p.join("cache/sessions"), marketplaces_dir: p.join("cache/marketplaces"),
            plugin_store: p.join("data/plugins"), approvals_file: p.join("data/approvals.toml"), usage_db: p.join("data/usage.db") }
    }

    fn agent(id: &str) -> Agent {
        id.parse().unwrap()
    }

    /// A `workspace.json` with one pane whose `kind` is the JSON text `kind`, in the form that `Store::update` writes.
    fn file(kind: &str) -> String {
        format!(
            r#"{{
      "version": 1,
      "id": "0123456789abcdef",
      "name": "app",
      "common_dir": "/srv/app/.git",
      "main_root": "/srv/app",
      "tmux_session": "zygo-app",
      "loadout": "solo",
      "phase": "up",
      "phase_since": 1700000000,
      "down_all": false,
      "windows": [
        {{
          "index": 0,
          "layout": "b25d,200x50,0,0,0",
          "width": 200,
          "height": 50,
          "active": true,
          "zoomed": false
        }}
      ],
      "panes": [
        {{
          "key": "kabcdefgh",
          "window": 0,
          "index": 0,
          "active": true,
          "cwd": "/srv/app",
          "kind": {kind}
        }}
      ],
      "members": {{}}
    }}"#
        )
    }

    /// Writes `file(kind)`, reads it with `Store::read`, writes it back with a `Store::update` that changes nothing, and
    /// gives the pane's kind as read and the file's bytes after the write.
    fn round_trip(kind: &str) -> (PaneKind, String) {
        let t = TempDir::new().unwrap();
        let store = Store::open(&paths(t.path()), ID);
        fs::create_dir_all(store.dir()).unwrap();
        fs::write(store.dir().join("workspace.json"), file(kind)).unwrap();
        let read = store.read().unwrap().unwrap().panes[0].kind;
        store.update(Duration::from_secs(5), &mut |_| Ok(())).unwrap();
        (read, fs::read_to_string(store.dir().join("workspace.json")).unwrap())
    }

    /// The reason with which `Store::read` refuses `file(kind)`.
    fn refusal(kind: &str) -> String {
        let t = TempDir::new().unwrap();
        let store = Store::open(&paths(t.path()), ID);
        fs::create_dir_all(store.dir()).unwrap();
        fs::write(store.dir().join("workspace.json"), file(kind)).unwrap();
        match store.read() {
            Err(StateError::Invalid { reason, .. }) => reason,
            other => panic!("{kind}: {other:?}"),
        }
    }

    #[test] // K§11 item 29
    fn a_claude_code_pane_reads_into_its_kind_and_writes_back_the_same_bytes() {
        let (kind, bytes) = round_trip(r#""claude-code""#);
        assert_eq!(kind, PaneKind::Agent(agent("claude-code")));
        assert_eq!(bytes, file(r#""claude-code""#));
    }

    #[test] // review focus 15
    fn an_opencode_pane_reads_into_its_kind_and_writes_back_the_same_bytes() {
        let (kind, bytes) = round_trip(r#""opencode""#);
        assert_eq!(kind, PaneKind::Agent(agent("opencode")));
        assert_eq!(bytes, file(r#""opencode""#));
    }

    #[test] // review focus 15
    fn a_shell_pane_reads_into_its_kind_and_writes_back_the_same_bytes() {
        let (kind, bytes) = round_trip(r#""shell""#);
        assert_eq!(kind, PaneKind::Shell);
        assert_eq!(bytes, file(r#""shell""#));
        // The one-key map form reads as at the base and is written back as the string.
        let (kind, bytes) = round_trip(r#"{"opencode": null}"#);
        assert_eq!(kind, PaneKind::Agent(agent("opencode")));
        assert_eq!(bytes, file(r#""opencode""#));
    }

    #[test] // review focus 15: refused as at the base, with the base's reason
    fn an_unknown_pane_kind_is_refused_as_at_the_base() {
        let cases = [
            (r#""codex""#, "unknown variant `codex`, expected one of `claude-code`, `opencode`, `shell`"),
            (r#""Claude-Code""#, "unknown variant `Claude-Code`, expected one of `claude-code`, `opencode`, `shell`"),
            (r#""""#, "unknown variant ``, expected one of `claude-code`, `opencode`, `shell`"),
            (r#"{"codex": null}"#, "unknown variant `codex`, expected one of `claude-code`, `opencode`, `shell`"),
            ("5", "invalid type: number, expected string or map"),
            ("null", "invalid type: null, expected string or map"),
            ("true", "invalid type: boolean `true`, expected string or map"),
            (r#"["shell"]"#, "invalid type: sequence, expected string or map"),
            (r#"{"shell": 1}"#, "invalid type: number, expected unit"),
            (r#"{"shell": null, "x": 1}"#, "invalid value: map, expected map with a single key"),
            ("{}", "invalid value: map, expected map with a single key"),
        ];
        for (kind, want) in cases {
            assert_eq!(refusal(kind), want, "{kind}");
        }
    }
    ```
    (In this block the raw-string body of `file` is shown indented by 4 spaces for the list; in the file its lines start at column 0 with the JSON's own 2-space indent, as `Store::update` writes it: `"version"` at 2 spaces, `{` of a window at 4, `"index"` at 6.)
  - `crates/zygo-core/tests/client_resume.rs` (fails first: `ResumeKind`, `TurnEnd` and the fields do not exist):
    ```rust
    //! K§6.1.2 concern 8 (CC-8): the resume kind, the saved config folder and the turn end of each client.
    use zygo_core::client::{ResumeKind, TurnEnd};
    use zygo_core::{Agent, ClientSpec};

    fn spec(id: &str) -> &'static ClientSpec {
        id.parse::<Agent>().unwrap().spec()
    }

    #[test]
    fn client_specs_hold_the_concern_8_values() {
        let c = spec("claude-code");
        assert_eq!(c.resume, ResumeKind::Preassign);
        assert_eq!(c.config_dir_env, Some("CLAUDE_CONFIG_DIR"));
        assert_eq!(c.turn_end, TurnEnd::StopBlock);
        let o = spec("opencode");
        assert_eq!(o.resume, ResumeKind::Capture);
        assert_eq!(o.config_dir_env, None);
        assert_eq!(o.turn_end, TurnEnd::Wake);
    }
    ```
  - `crates/zygo-config/tests/client_kinds.rs` (fails first: the five functions do not exist):
    ```rust
    //! K§6.1.2 concern 8 (CC-8): the kind lists and the per-kind rules of the config read the descriptor.
    use zygo_config::{kinds_where, or_list, takes_config_dir, takes_passthrough, takes_pool, LOADOUT_KINDS};
    use zygo_core::Agent;

    #[test]
    fn loadout_kinds_are_the_client_ids_then_shell() {
        assert_eq!(LOADOUT_KINDS, ["claude-code", "opencode", "shell"]);
        let ids: Vec<&str> = Agent::ALL.iter().map(|a| a.spec().id).collect();
        assert_eq!(LOADOUT_KINDS[..Agent::COUNT], ids[..]);
        assert_eq!(LOADOUT_KINDS[Agent::COUNT], "shell");
    }

    #[test]
    fn or_list_joins_as_the_config_texts_do() {
        assert_eq!(or_list::<&str>(&[]), "");
        assert_eq!(or_list(&["a"]), "a");
        assert_eq!(or_list(&["a", "b"]), "a or b");
        assert_eq!(or_list(&["a", "b", "c"]), "a, b or c");
        let quoted: Vec<String> = LOADOUT_KINDS.iter().map(|k| format!("\"{k}\"")).collect();
        assert_eq!(or_list(&quoted), "\"claude-code\", \"opencode\" or \"shell\"");
    }

    #[test]
    fn per_kind_rules_read_the_descriptor() {
        assert_eq!(kinds_where(takes_passthrough), ["claude-code"]);
        assert_eq!(kinds_where(takes_config_dir), ["claude-code"]);
        assert_eq!(kinds_where(takes_pool), ["claude-code"]);
        assert_eq!(kinds_where(|_| true), ["claude-code", "opencode"]);
        // R§9.2: the default member set takes pool directories, so the default client takes a pool.
        assert!(takes_pool(Agent::DEFAULT.spec()));
    }
    ```
  - `crates/zygo-hooks/tests/turn_end.rs` (byte-equal behavior of the Stop turn end, K-D3; passes at the parent and after each step):
    ```rust
    //! K§6.1.2 concern 8 (CC-8): the main-loop `stop` of a member with unannounced mail schedules try 1 of the mail wake
    //! only for a client whose turn end has no Stop block (M§7.1, M§7.3; FX-35 F4). Each expected value is the behavior of
    //! the CC-8 parent (the code of `c96f9d15`). Unix only, as `workspace.rs`: workspaces need tmux (OP5).
    #![cfg(unix)]

    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::time::{Duration, SystemTime};

    use serde_json::{json, Value};
    use tempfile::TempDir;
    use zygo_core::paths::Paths;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
    use zygo_core::Agent;
    use zygo_hooks::workspace::{self, TurnWake};
    use zygo_workspace::mail::mail_dir;
    use zygo_workspace::mail::wake::Outcome;
    use zygo_workspace::state::{MemberRecord, Phase, Store, Workspace};

    const ID: &str = "0123456789abcdef";
    const KEY: &str = "kaaaaaaaa";
    const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";

    fn paths(p: &Path) -> Paths {
        Paths { config_file: p.join("config.toml"), cache_dir: p.join("cache"), data_dir: p.join("data"),
            sessions_dir: p.join("cache/sessions"), marketplaces_dir: p.join("cache/marketplaces"),
            plugin_store: p.join("data/plugins"), approvals_file: p.join("data/approvals.toml"), usage_db: p.join("data/usage.db") }
    }

    /// The session folders of each wake that a hook scheduled; a wake run here fails the test (a `stop` only schedules).
    #[derive(Default)]
    struct Scheduled(Mutex<Vec<PathBuf>>);

    impl TurnWake for Scheduled {
        fn wake(&self, _: &Paths, _: &Workspace, _: &str, _: &zygo_config::MailConfig, _: SystemTime, _: u8) -> Outcome {
            panic!("a stop ran a wake");
        }
        fn schedule(&self, _: &Workspace, session_dir: &Path) -> anyhow::Result<()> {
            self.0.lock().unwrap().push(session_dir.to_path_buf());
            Ok(())
        }
    }

    /// A live member of client `id` with mail on, in phase `up`, with two unannounced messages in `new/`; gives the temp
    /// folder, the paths and the session folder.
    fn member_with_mail(id: &str) -> (TempDir, Paths, SessionDir) {
        let agent: Agent = id.parse().unwrap();
        let t = TempDir::new().unwrap();
        let paths = paths(t.path());
        let dir = SessionDir::new(paths.sessions_dir.join(SID));
        dir.create().unwrap();
        let marker = ViewWorkspace { member: Member { ws_id: ID.into(), pane: KEY.into(), ..Default::default() }, ..Default::default() };
        SessionView { session: SID.into(), agent, main_role: "lead".into(), workspace: Some(marker), mail: true, ..Default::default() }
            .save(&dir)
            .unwrap();
        let root = t.path().to_path_buf();
        let mut m = MemberRecord::new(agent);
        m.zygo_session = Some(SID.into());
        Store::open(&paths, ID)
            .update(Duration::from_secs(5), &mut |w| {
                w.name = "app".into();
                w.tmux_session = "zygo-app".into();
                w.common_dir = root.join("app/.git");
                w.main_root = root.join("app");
                w.loadout = "solo".into();
                w.phase = Phase::Up;
                w.members = BTreeMap::from([(KEY.to_string(), m.clone())]);
                Ok(())
            })
            .unwrap();
        let new = mail_dir(&paths, ID).join(KEY).join("new");
        fs::create_dir_all(&new).unwrap();
        for i in 0..2 {
            fs::write(new.join(format!("01J{i:023}.json")), "{}").unwrap();
        }
        (t, paths, dir)
    }

    /// The `stop` event with `payload` through the hook, with the recording wake `w`.
    fn stop(paths: &Paths, dir: &SessionDir, payload: Value, w: &Scheduled) -> Option<String> {
        let zygo = PathBuf::from("/dev/null/zygo");
        let env = zygo_mail_sync::env::Env {
            paths: paths.clone(),
            clock: Box::new(zygo_mail_sync::env::SystemClock),
            probe: Box::new(zygo_mail_sync::public::LsRemote),
            seam: Box::new(zygo_mail_sync::env::NoSeam),
            spawner: Box::new(zygo_mail_sync::spawn::ChildSpawner { zygo: zygo.clone() }),
            wake: Box::new(zygo_mail_sync::env::TmuxWake { tmux: "/dev/null/tmux".into() }),
            secret_policy: Default::default(),
        };
        let sd = dir.root.clone().into_os_string();
        let env_of = |k: &str| if k == "ZYGO_SESSION_DIR" { Some(sd.clone()) } else { None };
        workspace::run_with_wake("stop", &serde_json::to_vec(&payload).unwrap(), paths, &env_of, &zygo, None, &env, w).unwrap()
    }

    #[test]
    fn a_stop_with_a_stop_block_schedules_no_wake() {
        let (_t, paths, dir) = member_with_mail("claude-code");
        let w = Scheduled::default();
        // A Claude Code `Stop` that is already a forced continuation: no block, the turn ends.
        let payload = json!({"session_id": "00000000-0000-4000-8000-000000000001", "hook_event_name": "Stop", "stop_hook_active": true});
        assert_eq!(stop(&paths, &dir, payload, &w), None);
        assert!(w.0.lock().unwrap().is_empty());
    }

    #[test]
    fn a_stop_with_no_stop_block_schedules_one_wake_of_the_live_session() {
        let (_t, paths, dir) = member_with_mail("opencode");
        let w = Scheduled::default();
        assert_eq!(stop(&paths, &dir, json!({"sessionID": "ses_A", "cwd": "/repo"}), &w), None);
        assert_eq!(*w.0.lock().unwrap(), vec![dir.root.clone()]);
    }
    ```
- [x] 3. **Run, see fail; prove the parent literals.** (a) `cargo test -p zygo-core --test client_resume --locked` → fails to compile (`unresolved imports zygo_core::client::ResumeKind, zygo_core::client::TurnEnd`); `cargo test -p zygo-config --test client_kinds --locked` → fails to compile (`unresolved imports zygo_config::kinds_where, zygo_config::or_list, …`); `cargo test -p zygo-workspace --test pane_kind --locked` → fails to compile (`no variant or associated item named Agent found for enum PaneKind`). (b) Export the parent: `P=$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-8.md)`, `rm -rf /home/kagemartin/.cache/zygo-phase4-tmp/cc8-parent && mkdir /home/kagemartin/.cache/zygo-phase4-tmp/cc8-parent && git archive "$P" | tar -x -C /home/kagemartin/.cache/zygo-phase4-tmp/cc8-parent`; copy `turn_end.rs` into its `crates/zygo-hooks/tests/`; write its `crates/zygo-workspace/tests/pane_kind.rs` as `sed -e 's/PaneKind::Agent(agent("claude-code"))/PaneKind::ClaudeCode/' -e 's/PaneKind::Agent(agent("opencode"))/PaneKind::OpenCode/g' crates/zygo-workspace/tests/pane_kind.rs` (the parent names; every literal unchanged); in that folder run `cargo test --locked -p zygo-workspace --test pane_kind` → 4 passed (one `dead_code` warning for `agent`) and `cargo test --locked -p zygo-hooks --test turn_end` → 2 passed: the literals are the parent's real output (the planner ran both at `c96f9d15`: 4 + 2 passed). (c) In the node checkout `cargo test --locked -p zygo-hooks --test turn_end` → 2 passed. Commit the four files: `test(core,config,workspace,hooks): CC-8 pane kind and concern 8 tests`.
  - Result (parent `a46e6dfe`; `git diff c96f9d15 a46e6dfe` changes only `docs/`): (a) the three new files fail to compile as stated (`unresolved imports zygo_core::client::ResumeKind, zygo_core::client::TurnEnd` and no field `resume`/`config_dir_env`/`turn_end`; `unresolved imports zygo_config::kinds_where, zygo_config::or_list, zygo_config::takes_config_dir, zygo_config::takes_passthrough, zygo_config::takes_pool`; `no variant, associated function, or constant named Agent found for enum PaneKind`). (b) On a clean `git archive a46e6dfe` export in `/home/kagemartin/.cache/zygo-phase4-tmp/cc8-parent` (target dir `/home/kagemartin/.cache/zygo-phase4-target/CC-8-parent`, kept apart from the node target), with `turn_end.rs` copied and `pane_kind.rs` given the parent names by the stated `sed`: `pane_kind` 4 passed (one `dead_code` warning for `agent`), `turn_end` 2 passed. (c) In the node checkout `turn_end` 2 passed.
- [x] 4. **Descriptor (core).** In `crates/zygo-core/src/client/mod.rs`: append the three fields to `ClientSpec` and add `ResumeKind` and `TurnEnd` after it, as in "Produces (exact)"; the `ClientSpec` doc (`:50`-`:52`) names "concern 8 (workspace resume and turn events)" between concerns 7 and 9. In `claude_code.rs` add `ResumeKind, TurnEnd` to the `super` import (`:5`) and the three Claude Code values after `bare_env` (`:55`); in `opencode.rs` the same (`:5`, after `:51`) with the OpenCode values. Check: `cargo test -p zygo-core --test client_resume --locked` → 1 passed; `cargo test -p zygo-core --locked --no-fail-fast` → 0 failed. Commit `feat(core): ClientSpec concern 8 fields`.
  - Result: `client_resume` 1 passed; `cargo test -p zygo-core --locked --no-fail-fast` exit 0, 183 passed, 0 failed, 4 ignored. The parent's versions of every file this node changes fail `rustfmt --check` (edition 2024, no `rustfmt.toml`), so no file of this node is run through `cargo fmt`.
- [x] 5. **Config kinds read the descriptor.** In `crates/zygo-config/src/schema.rs`: the import (`:9`) becomes `use zygo_core::{Agent, ClientSpec};`; `LOADOUT_KINDS` (`:803`-`:804`) becomes
  ```rust
  /// The values of `loadout.<name>.window.pane.kind` (W§11) and of `panes[].kind` (W§7.2): the id of each client of
  /// `Agent::ALL`, in that order, then `shell`; `config check` refuses any other value.
  pub const LOADOUT_KINDS: [&str; Agent::COUNT + 1] = {
      let mut kinds = ["shell"; Agent::COUNT + 1];
      let mut i = 0;
      while i < Agent::COUNT {
          kinds[i] = Agent::ALL[i].spec().id;
          i += 1;
      }
      kinds
  };
  ```
  and after it the five functions of "Produces (exact)": `or_list` gives `""` for none, the item for one, and `head.join(", ") + " or " + last` for more; `kinds_where` maps `Agent::ALL` to specs, keeps those that pass `f`, and gives their ids; `takes_passthrough` = `spec.passthrough_credential.is_some()`; `takes_config_dir` = `spec.config_dir_env.is_some()`; `takes_pool` = both. Doc lines: `BUILTIN_LOADOUT` (`:796`) "one pane of the default client (`Agent::DEFAULT`)"; `LoadoutPane` `passthrough` (`:874`) "Only with a kind that [`takes_passthrough`]", `config_dir` (`:880`) "… [`takes_config_dir`]", `pool` (`:883`) "… Only with a kind that [`takes_pool`]; not with `config_dir`".
  In `crates/zygo-config/src/check.rs`: the import (`:8`) adds `kinds_where, or_list, takes_config_dir, takes_passthrough, takes_pool`; `CLAUDE_ONLY` and `AGENT_ONLY` (`:222`-`:223`) become four `String`s built once per call by one closure `only_with(f) = format!("only with kind = {}", or_list(&kinds_where(f) each as "\"<id>\""))`: `passthrough_only` (`takes_passthrough`), `config_dir_only` (`takes_config_dir`), `pool_only` (`takes_pool`), `agent_only` (`|_| true`); `:253`-`:254` become `let spec = p.kind.parse::<zygo_core::Agent>().ok().map(zygo_core::Agent::spec); let agent = spec.is_some();`; the kind refusal (`:256`-`:257`) is `format!("must be {}", or_list(&LOADOUT_KINDS each as "\"<kind>\""))`; `:259`, `:262`, `:278` test `!spec.is_some_and(takes_passthrough)`, `!spec.is_some_and(takes_config_dir)`, `!spec.is_some_and(takes_pool)` and push `passthrough_only.clone()`, `config_dir_only.clone()`, `pool_only.clone()`; `:267` pushes `agent_only.clone()`; `:291` is `Some(agent_only.as_str())`; the doc line `:219` says "on an agent pane (a client id)".
  In `crates/zygo-config/src/repo_def/shape.rs`: add `use std::sync::LazyLock;` and `use crate::schema::{kinds_where, or_list, takes_pool};`, and two statics after the imports: `static MEMBER_KIND: LazyLock<String>` = `format!("must be {}", or_list(&kinds_where(|_| true)))` (doc: the refusal of a member `kind` that is not a client id, R§6.2) and `static POOL_KIND: LazyLock<String>` = `format!("only a {} member can take a pool directory", or_list(&kinds_where(takes_pool)))` (doc: R§9.5); `:123` becomes `one_of(v, &kinds_where(|_| true), MEMBER_KIND.as_str())`; `:139`-`:140` become `if def.pool && def.kind.as_deref().is_some_and(|k| !kinds_where(takes_pool).contains(&k)) { return Err((at("pool"), POOL_KIND.as_str())); }`.
  In `crates/zygo-config/src/repo_def/loadout.rs`: add `use zygo_core::Agent;`; `:19` `m.kind.unwrap_or_else(|| Agent::DEFAULT.spec().id.into())`; `:38` `kind: Some(Agent::DEFAULT.spec().id.into())`; doc `:35` "each a member of the default client (`Agent::DEFAULT`) with a pool directory".
  Every refusal text stays byte-equal for the two clients (K-D3; `config_layers.rs`, `definition_keys.rs`, `repo_def_shape.rs` pin them). Check: `cargo test -p zygo-config --test client_kinds --locked` → 3 passed; `cargo test -p zygo-config --locked --no-fail-fast` → 0 failed. Commit `refactor(config): loadout and member kinds read the descriptor`.
  - Result: `client_kinds` 3 passed; `cargo test -p zygo-config --locked --no-fail-fast` exit 0, 341 passed, 0 failed, 21 ignored, no warning.
- [x] 6. **`PaneKind` and the workspace sites.** In `crates/zygo-workspace/src/state.rs` replace `PaneKind` (`:242`-`:251`) by `#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)] pub enum PaneKind { Agent(zygo_core::Agent), #[default] Shell }` (doc: what a pane runs; serialized as the client id or `shell`, the values of `zygo_config::LOADOUT_KINDS`, W§7.2) and add:
  - `pub fn name(self) -> &'static str`: `Agent(a)` → `a.spec().id`, `Shell` → `"shell"`; private `fn index(self) -> u32` = the position of `name()` in `zygo_config::LOADOUT_KINDS`; private `fn from_name(s: &str) -> Option<PaneKind>`: `"shell"` → `Shell`, else the client of `Agent::ALL` whose id is `s`;
  - `impl Serialize`: `s.serialize_unit_variant("PaneKind", self.index(), self.name())`;
  - `impl<'de> Deserialize<'de>`: `d.deserialize_enum("PaneKind", &zygo_config::LOADOUT_KINDS, Kind)`, where the visitor `Kind` (`expecting` "enum PaneKind") implements `visit_enum` as `let (kind, variant) = data.variant_seed(Name)?; variant.unit_variant()?; Ok(kind)`, and the seed `Name` calls `deserialize_identifier` with a visitor (`expecting` "variant identifier") whose `visit_str` gives `PaneKind::from_name(s)` or `E::unknown_variant(s, &zygo_config::LOADOUT_KINDS)` (the derive's form, author's call above).
  In `snapshot.rs` `kind_of` (`:262`-`:265`): the inner match becomes `PaneKind::Agent(m.launch.kind)`. In `up.rs`: `plan_pane` (`:910`) and `:1251` give `PaneKind::Agent(a)` and `PaneKind::Agent(m.launch.kind)`; delete `agent_kind` (`:930`-`:935`); `pool_member` (`:1014`-`:1016`) takes the signature of "Produces (exact)" with body `pool && agent.is_some_and(|a| zygo_config::takes_pool(a.spec())) && !server.is_some_and(has_user_info)`, its doc (`:1012`-`:1013`) says "on a pane whose client takes a pool (`zygo_config::takes_pool`)", and `apply_pool`'s doc (`:1029`) the same; `:1039` passes `match pp.kind { PlanKind::Agent(a) => Some(a), PlanKind::Shell => None }`. In `loadout.rs`: the import (`:12`) adds `or_list`; `LoadoutError::Kind` (`:98`-`:103`) writes `"loadout {}: window[{window}].pane[{pane}].kind must be {}"` with `esc(name)` and `or_list` of `LOADOUT_KINDS` each as `"\"<kind>\""`; `builtin_solo` (`:113`) uses `kind: Agent::DEFAULT.spec().id.into()`, doc (`:111`) "one pane of the default client (`Agent::DEFAULT`)". In `crates/zygo/src/cmd/workspace_approve.rs:180`: `up::pool_member(p.pool, p.kind.parse::<zygo_core::Agent>().ok(), p.server.as_deref())`.
  Test files (identifiers only, K-C7 passes them with no listing): in the 11 files `crates/zygo/tests/{workspace_definition,workspace_run,workspace_member,definition_hooks,update}.rs` and `crates/zygo-workspace/tests/{snapshot,admin,state,up_definition,mail_lifecycle,up}.rs`, each `PaneKind::ClaudeCode` becomes `PaneKind::Agent(Agent::ClaudeCode)` and each `PaneKind::OpenCode` becomes `PaneKind::Agent(Agent::OpenCode)` (43 uses; each file already imports `Agent`). Check: `cargo test -p zygo-workspace --test pane_kind --locked` → 4 passed; `cargo test -p zygo-workspace --locked --no-fail-fast` → 0 failed; `rg -n 'PaneKind::(ClaudeCode|OpenCode)|agent_kind' crates` prints nothing; the Acceptance's first command (the `awk` loop over `snapshot.rs` and `up.rs`) prints nothing. Commit `refactor(workspace): PaneKind is Agent(Agent) or Shell`.
  - Result: `pane_kind` 4 passed; `cargo test -p zygo-workspace --locked --no-fail-fast` exit 0, 463 passed, 0 failed, 207 ignored, no warning; 43 identifier edits in the 11 test files (1+3+3+2+1 in `crates/zygo/tests`, 2+5+5+1+5+15 in `crates/zygo-workspace/tests`). The Acceptance's `awk` loop prints nothing. Difference from the plan: `rg -n 'PaneKind::(ClaudeCode|OpenCode)|agent_kind' crates` prints two lines, not nothing: the test names `check_job_on_a_pane_without_an_agent_kind` (`crates/zygo-config/tests/definition_keys.rs:136`) and `au94_a_resume_of_another_agent_kind_refuses` (`crates/zygo/tests/workspace_member.rs:1201`), which hold `agent_kind` as a substring and do not name the removed function; kept, because a renamed test is a K-C7 offence. No `PaneKind::ClaudeCode`/`OpenCode` and no `fn agent_kind` is left. In `up.rs` the second `agent_kind` caller is at `:1246` of the edited file (`:1251` at `c96f9d15`, before the removal of `agent_kind`).
- [x] 7. **Wake strategy (`zygo-hooks`).** In `crates/zygo-hooks/src/workspace.rs`: the import (`:29`) becomes `use zygo_core::client::{SessionText, TurnEnd};`; in `mail_wake_event` the match (`:429`-`:436`) is on `c.view.agent.spec().turn_end` with `TurnEnd::Wake => wake_after_turn(c, sync, turn_wake, try_no)` and `TurnEnd::StopBlock => { if unread_mail(c) > 0 { own_wake(c, sync, turn_wake, try_no); } }`, and its comment (`:427`-`:428`) says "K§6.1.2 concern 8: the client's turn end decides the wake. A client with no Stop block gets the turn-end wake; a client with a Stop block is woken only while `new/` holds mail."; the `stop` match (`:635`-`:638`) is on `turn_end` with `TurnEnd::Wake => schedule_after_turn(&c, turn_wake)` and `TurnEnd::StopBlock => {}`. The doc of `mail_wake_event` (`:408`-`:409`) says "A member whose client has no Stop block (`TurnEnd::Wake`): … ; one with a Stop block: …". Check: `cargo test -p zygo-hooks --test turn_end --locked` → 2 passed; `cargo test -p zygo-hooks --locked --no-fail-fast` → 0 failed (among them the `opencode_turn_end_*` and `claude_code_mail_wake_wakes_only_with_unread_mail` tests of `workspace.rs`). Commit `refactor(hooks): mail wake reads the turn-end field`.
  - Result: `turn_end` 2 passed; `cargo test -p zygo-hooks --locked --no-fail-fast` exit 0, 458 passed, 0 failed, 67 ignored, no warning.
- [x] 8. **Run, see pass.** `cargo test -p zygo-core -p zygo-config -p zygo-workspace -p zygo-hooks -p zygo --locked --no-fail-fast` → 0 failed; `client_resume` 1, `client_kinds` 3, `pane_kind` 4, `turn_end` 2 passed (the planner's run of this design on a scratch export of `c96f9d15`: 2186 passed, 1 failed, 643 ignored; the one failure, `zygo-hooks` `shaping_fixtures` `gitattributes_keeps_shaping_bytes`, also fails on a clean export of the parent, because `git check-attr` needs a git checkout and an export is none; in the node checkout it passes). `rg -n '"claude-code"|"opencode"' crates/zygo-config/src/check.rs crates/zygo-config/src/repo_def crates/zygo-config/src/schema.rs crates/zygo-workspace/src/loadout.rs crates/zygo-workspace/src/up.rs crates/zygo-workspace/src/snapshot.rs crates/zygo-workspace/src/state.rs crates/zygo/src/cmd/workspace_approve.rs` prints only lines inside a `#[cfg(test)]` module or a doc or `//` comment that names a value (read each). `cargo build --workspace --locked` → no warning.
  - Result (code head after step 7): `cargo test -p zygo-core -p zygo-config -p zygo-workspace -p zygo-hooks -p zygo --locked --no-fail-fast` exit 0, 2187 passed, 0 failed, 643 ignored (the planner's 2186 + 1 export-only failure; `gitattributes_keeps_shaping_bytes` passes in the checkout); `client_resume` 1, `client_kinds` 3, `pane_kind` 4, `turn_end` 2 passed. The `rg` search for `"claude-code"|"opencode"` in the listed files prints nothing. `cargo build --workspace --locked` exit 0, no warning.
- [x] 9. **Acceptance**, the node's Acceptance line unchanged, run alone as one command with the TMPDIR and CARGO_TARGET_DIR above; read its output. Commit every change first: the K-C7 gate refuses an uncommitted tree. It passes when the variant-path check prints nothing for `snapshot.rs` and `up.rs`, `pane_kind` lists at least 4 tests and they pass, the `zygo-workspace`, `zygo-config` and `zygo` tests pass, and the K-C7 gate in its fail-closed form, `S=$(git show "<parent>:scripts/check-test-edits.sh") && printf '%s\n' "$S" | sh -s -- "<parent>" docs/work/phase4/nodes/CC-8.md` with `<parent>` from the `Parent:` line, exits 0 (Verification floor). If the sandbox refuses that form, write the script to a temp file (`git show "<parent>:scripts/check-test-edits.sh" > /home/kagemartin/.cache/zygo-phase4-tmp/cc8-check-test-edits.sh`) and run `sh /home/kagemartin/.cache/zygo-phase4-tmp/cc8-check-test-edits.sh <parent> docs/work/phase4/nodes/CC-8.md`. If the gate prints an offence, the edit differs from this plan: make the edit match the plan; do not add an entry that copies the printed delta.
  - Result (code head = the step 8 commit; later commits change only this file): the Acceptance line, unchanged, run alone as one command with the TMPDIR and CARGO_TARGET_DIR above, exits 0. The sandbox refused the line given inline to the shell tool (it holds `git show` inside `$(…)`), so the line was written unchanged to `/home/kagemartin/.cache/zygo-phase4-tmp/cc8-acceptance.sh` after a `cd` to this checkout and an `export` of the two variables, and run as `sh` of that file. The variant-path check prints nothing; `pane_kind` lists 4 tests, 4 passed; `cargo test -p zygo-workspace -p zygo-config -p zygo --locked --no-fail-fast` 0 failed (1550 passed in the whole log, 572 ignored); `check-test-edits: ok (294 units)`. The temp-file form (`git show origin/phase-4:scripts/check-test-edits.sh` to `/home/kagemartin/.cache/zygo-phase4-tmp/cc8-check-test-edits.sh`, then `sh <file> origin/phase-4 docs/work/phase4/nodes/CC-8.md`; `origin/phase-4` = the parent `a46e6dfe`) also prints `check-test-edits: ok (294 units)`.
- [x] 10. **Verification.** With the same TMPDIR and CARGO_TARGET_DIR: `cargo test -p zygo-core -p zygo-config -p zygo-workspace -p zygo-hooks -p zygo --locked --no-fail-fast` → 0 failed (no `--ignored`: the ignored tests are the timing tests, K-C6); `cargo build --workspace --locked` → no warning; `git status --porcelain` empty. Push; link the layer into the stack (`gh stack link --base phase-4 …`, Workflows (2)); CI `test` on ubuntu, macOS and Windows green on the layer head (it runs `cargo test --workspace`, which covers `zygo-launch` and `zygo-mcp`, which read `state::PaneKind` only through `zygo-workspace`); review gate (Workflows (1)).
  - Result: the step 8 run is this run (no code change after it): `cargo test -p zygo-core -p zygo-config -p zygo-workspace -p zygo-hooks -p zygo --locked --no-fail-fast` exit 0, 2187 passed, 0 failed, 643 ignored; `cargo build --workspace --locked` exit 0, no warning; `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked` 121 passed, then `git status --porcelain` empty (`docs/conformance.md` and `docs/conformance.json` unchanged); `sh scripts/check-premises.sh` `check-premises: ok (P1 … ST4)` (`N2_FORBIDDEN_NAMES` not set); `git status --porcelain` empty before this note. Branch pushed; pull request into `phase-4` opened. Open: stack link, CI on the three surfaces and the review gate (controller).
