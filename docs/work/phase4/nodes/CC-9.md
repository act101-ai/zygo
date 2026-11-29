# CC-9 — Launch layer: the `adapter_for` registry, the adapters moved under `client/`, plugin delivery and environment rows (concerns 6 and 11)

**Spec:** docs/specs/2026-11-25-client-model-design.md K§6.1.1 (upper layer), K§6.1.2 concerns 6 and 11, K§6.1.3, K§9 (P4-6: `zygo-launch/src/client/`, `adapter.rs`, `launcher.rs`, `env.rs`, `zygo-plugins/src/snapshot.rs`), K§11 items 27 and 28, K-D2, K-D3, K-D5, K-D27
**Files:** `crates/zygo-core/src/client/mod.rs`, `crates/zygo-core/src/client/claude_code.rs`, `crates/zygo-core/src/client/opencode.rs`, `crates/zygo-launch/src/client/mod.rs` (new), `crates/zygo-launch/src/client/claude_code/` (new; moved from `src/claude_code.rs`), `crates/zygo-launch/src/client/opencode/` (new; moved from `src/opencode.rs` and `assets/opencode-plugin.js`), `crates/zygo-launch/src/claude_code.rs` (deleted), `crates/zygo-launch/src/opencode.rs` (deleted), `crates/zygo-launch/assets/opencode-plugin.js` (deleted), `crates/zygo-launch/src/adapter.rs`, `crates/zygo-launch/src/launcher.rs` (`:396` client dialect at launch: from the CC-4 plan Findings), `crates/zygo-launch/src/env.rs`, `crates/zygo-launch/src/lib.rs`, `crates/zygo-plugins/src/snapshot.rs`, `crates/zygo-workspace/src/env.rs` (at the P4-6 base `b324e1dc`, checked at CC-1 planning), `crates/zygo-launch/tests/` and `crates/zygo/tests/` (identifier edits only, K-C7), `crates/zygo-plugins/src/check.rs`, `crates/zygo/src/cmd/claude.rs`, `crates/zygo/src/cmd/opencode.rs`, `crates/zygo/src/cmd/member.rs`, `crates/zygo/src/cmd/ws.rs` (from the CC-1 inventory at `b324e1dc`, round 1), `crates/zygo-plugins/src/builtin.rs`, `crates/zygo-plugins/src/embedded.rs`, `crates/zygo-plugins/src/marketplace.rs`, `crates/zygo-plugins/src/store.rs`, `crates/zygo-plugins/src/sync.rs`, `crates/zygo/src/cmd/doctor.rs` (from the CC-1 inventory at `b324e1dc`, round 2)
**Consumes:** `Agent::spec` (CC-3), `ClientSpec` (CC-3), `inventory` (CC-1), `check-test-edits.sh` (CC-2)
**Produces:** `zygo_launch::client::adapter_for(agent: Agent, zygo: PathBuf) -> Box<dyn AgentAdapter>`, `AgentAdapter::deliver_plugins(..)`, `AgentAdapter::prepare_resume(..)`, `AgentAdapter::env_rows(..)` (parameters: the builder's, K§10); `ClientSpec` concern 6 field (plugin delivery form name) and concern 11 field (the client's own denylist rows); `zygo_launch::Plugins` removed
**Acceptance:** `test -z "$(for f in crates/zygo-launch/src/claude_code.rs crates/zygo-launch/src/launcher.rs crates/zygo-launch/src/opencode.rs crates/zygo-plugins/src/snapshot.rs $(find crates/zygo-launch/src/client -name '*.rs' 2>/dev/null); do test ! -e "$f" || awk 'FNR==1{t=0;a=0} a && /^(pub(\([^)]*\))? )?mod [A-Za-z_][A-Za-z0-9_]* \{/{t=1} {a=0} /^#\[cfg\((test|all\(test, [^"]*\)|all\([^"]*, test\))\)\]/{a=1} !t && !/^[[:space:]]*\/\// && /Agent::(ClaudeCode|OpenCode)/{print FILENAME":"FNR}' "$f"; done)" && test "$(cargo test -q -p zygo-launch --lib --locked -- client:: --list 2>/dev/null | grep -c ': test$')" -ge 2 && cargo test -p zygo-launch --lib --locked -- client:: && test ! -e crates/zygo-launch/src/claude_code.rs && test ! -e crates/zygo-launch/src/opencode.rs && test ! -e crates/zygo-launch/assets/opencode-plugin.js && ! grep -rnE 'enum Plugins' crates/zygo-launch/src && cargo test -p zygo-launch --test stub_launch --locked && cargo test -p zygo-launch -p zygo-plugins -p zygo --locked --no-fail-fast && S=$(git show "$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-9.md):scripts/check-test-edits.sh") && printf '%s\n' "$S" | sh -s -- "$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-9.md)" docs/work/phase4/nodes/CC-9.md` → at least 2 `client::` table tests (the table check fails on a table with a client of `Agent::ALL` missing, and on a client with two rows), all pass; the old files are gone; `stub_launch` passes with its assertions unchanged (K§11 item 28); every command exits 0, and `cargo test --workspace --locked --no-fail-fast` is green on ubuntu, macOS and Windows CI The first command (CC-1 round 3 F3): no production line names `Agent::ClaudeCode` or `Agent::OpenCode` in the files whose last production variant-path row at `b324e1dc` is this node's (13 lines there; 12 after CC-7, which removes `launcher.rs:809-810` and adds `crates/zygo-launch/src/claude_code.rs:41`, CC-7 review round 3 F2), nor in the new folder `crates/zygo-launch/src/client/`; a production line is a line before the file's test region (the inline `mod <name> {` that directly follows a column-0 `#[cfg(test)]`, `#[cfg(all(test, …))]` or `#[cfg(all(…, test))]`) and not a `//` comment; a file that no longer exists passes. A file that also holds a later node's variant-path rows is checked by that later node (`crates/zygo-launch/src/launcher.rs` CC-9, `crates/zygo/src/cmd/member.rs` and `ws.rs` CC-10).

## Planning notes

- File list: from the K§1 inventory at `bf3726bd` (`launcher.rs:519-547`, `snapshot.rs:264-266`, `adapter.rs:74-77`, `env.rs:22-33`) and the CC-1 rows that name CC-9. CC-9 produces `adapter_for` and `prepare_resume` and makes their calls in `crates/zygo/src/cmd/` (CC-1 round 2 F7, round 3 F4): the adapter selection at `cmd/claude.rs:21` and `cmd/opencode.rs:21`, and the resume match at `ws.rs:405`-`:435` and `member.rs:644`-`:679` with `saved_config_dir` (`ws.rs:648`-`:657`), which become `prepare_resume`. CC-10 moves the CLI shims afterwards and does not change these calls. Phase 3 changes the Claude Code launch and `opencode-plugin.js` (K§6.9). Before the plan is written, confirm the list against the CC-1 rows that name CC-9, and add each file a row names.
- `adapter_for` is a table keyed by client id, because the launch crate cannot match the kind (K§6.1.1). The table test lives in `client/mod.rs` (a new module is not a checked unit, CC-2).
- `crates/zygo-workspace/src/env.rs` (`REMOVE_INSIDE_AGENT`, `:30-43` at `c21b32e0` and `origin/phase-3`): its `CLAUDE_CODE_*` and `OPENCODE_*` rows are client environment rows (concern 11). They come from each descriptor's rows plus the common rows, in the same order, so the list stays equal (K-D3).
- K§11 item 28: `crates/zygo-launch/tests/stub_launch.rs` keeps each assertion and expected value. The `Plugins::` uses (`crates/zygo-launch/tests/opencode.rs:239`, `:853`, `:1003`, `:1048` at `bf3726bd`) change only identifiers; any literal change is listed below.
- K-D27: the denylist rows of each client stay as at the base for its own child; no row is added to or removed from either child's environment.
- Client dialect at launch (CC-4 plan Findings, 2026-11-28): `crates/zygo-launch/src/launcher.rs:396` (at `d4e3fd27`) passes `Dialect::Anthropic` as the client dialect to `validate`. It reads the descriptor's client dialect, `adapter.agent().spec().dialect` (`ClientSpec::dialect`, which CC-4 adds); the value stays `Dialect::Anthropic` for both clients (K-D3).
- Variant-path row added by CC-7 (review round 3, F2): `crates/zygo-launch/src/claude_code.rs:41` (at CC-7's head `83a31da3`), `Agent::ClaudeCode.spec().bare_env` in `bare_rule`, which gives the adapter the descriptor's bare-mode variable and rule (`simple_mode`, `bare_env`, the refusal and log texts). The moved adapter reads the descriptor of its own client without a variant path, as its other rows do.
- K-D5: each new adapter method maps to an existing capability (`deliver_plugins` A-11, `prepare_resume` WA-1, `env_rows` A-10), so no registry change here.

## Test logic edits

- literals crates/zygo-launch/tests/opencode.rs: +"../src/client/opencode/opencode-plugin.js" x1, -"../assets/opencode-plugin.js" x1 — K§6.1.1, K§9: the generated plugin moves with the OpenCode adapter to crates/zygo-launch/src/client/opencode/; TEMPLATE reads the moved file, whose bytes are unchanged
- fixture crates/zygo-launch/assets/opencode-plugin.js — K§6.1.1, K§9: moved with the OpenCode adapter to crates/zygo-launch/src/client/opencode/opencode-plugin.js, bytes unchanged
- fixture crates/zygo-launch/src/client/opencode/opencode-plugin.js — K§6.1.1, K§9: the generated plugin at its new path, bytes equal to crates/zygo-launch/assets/opencode-plugin.js at the parent

## Test logic edits outside the K-C7 checker

The K-C7 checker reports no offence for these two edits (gate `ok (299 units)` at `26a0c695`), so an entry for them in `## Test logic edits` would be `not found`. They change more than names and import paths, and are recorded here (review round 1, F2).

- crates/zygo-launch/tests/launcher.rs:251-257 (`Stub::build`): the `match &ctx.plugins { Plugins::Snapshot(s) => …, Plugins::Delivered(d) => … }` becomes `match ctx.plugins.get::<Snapshot>() { Some(s) => …, None => { let d = ctx.plugins.get::<Delivered>(); … } }`. Behavior is the same: the launcher puts a `Snapshot` value for Claude Code (the old `Plugins::Snapshot` arm), and for OpenCode a `Delivered` value or the empty value (the old `Plugins::Delivered(Some)` and `Plugins::Delivered(None)`). The `None` arm with `d: Option<&Delivered>` gives the same ids (none for the empty value) and `Some(has)` as the old arm with `d: &Option<Delivered>`. Every literal and every assertion is unchanged.
- crates/zygo-launch/tests/claude_code.rs:1288 (`gh_token_reaches_the_child_env`): `child_env(&c.env, &c.cfg, &spec.env)` becomes `child_env(&c.env, &c.cfg, c.agent.spec(), &spec.env)`. `child_env` now takes the client's descriptor (K§6.1.2 concern 11). `c.agent` is the Claude Code context's own client, and its rows are the rows of the base denylist (`client_env.rs` pins this for each client against the parent output), so the child environment and the `GH_TOKEN` assertion are unchanged.

## Plan

Parent: 0d17f499bdeb68d6699c6b1f420314ea96a537ed

Written when the node starts. Its first line is `Parent: <40-hex>`, the commit this node's layer starts from. Step 1 writes it; this file has no `Parent:` line until step 1.

Planning base: `phase-4` at `a06b96b2` (2026-11-29; CC-8 merged). Every line number below is at `a06b96b2` unless another commit is named.

Premise results (live code at `a06b96b2`):

- Variant paths (Acceptance, first command): holds, 12 production lines: `crates/zygo-launch/src/claude_code.rs:41` (`bare_rule`), `:101`, `:106`, `:112` (`occurrences`, `flags`), `:598` (`agent()`), `:712` (`has_session_arg`); `launcher.rs:621`, `:622`, `:637` (the plugin `match`); `opencode.rs:430` (`agent()`), `:512` (`has_session_arg`); `crates/zygo-plugins/src/snapshot.rs:264`. No `#[cfg(test)]` module is in `claude_code.rs`; `opencode.rs` has one at `:685`-`:712` (`token_ref` tests, no variant path).
- File list (planning note 1): holds. The 216 CC-1 rows that name CC-9 are all in files on the Files line. The lines moved: the resume match is `ws.rs:405`-`:439` (`saved_config_dir` `:648`-`:657`, `saved_program` `:659`-`:665`), the `member.rs` resume match `:648`-`:684` (`resume_argv` calls `:666`, `:682`), the adapter selection `cmd/claude.rs:21` and `cmd/opencode.rs:21`. The rows in `zygo-plugins` (`check.rs:139`, `:140`, `:144`, `:166`, `:632`, `:676`; `builtin.rs:15`; `embedded.rs:30`; `marketplace.rs:135`, `:331`; `store.rs:234`; `sync.rs:482`; `snapshot.rs:25`, `:232`) name `.claude-plugin/…`, `opencode/plugin.js` and `${CLAUDE_PLUGIN_ROOT}`: zygo's own plugin package format, which a plugin of any client uses (K§6.9), not a client fact; they stay, unchanged. `doctor.rs:391` and `:459`-`:460` (the Claude Code installed-plugins file and its config folder `.claude`) are client facts: concern 6 (spec row 6, edited here).
- `adapter_for` as a table (planning note 2): holds. The spec figure (K§6.1.1) said "(exhaustive match)"; edited to "(table keyed by client id)".
- `REMOVE_INSIDE_AGENT` (planning note 3): holds; `crates/zygo-workspace/src/env.rs:30`-`:44` (13 names) and `REMOVE_ALWAYS` `:11`-`:26` (its 4 Claude Code markers `:22`-`:25`). `crates/zygo-workspace/tests/env.rs` `name_lists_are_the_au64_lists` pins both lists; `up.rs:741`-`:745` and the tests read them as `&[&str]`, so the type stays.
- `stub_launch` and the `Plugins::` uses (planning note 4): holds; the uses are `crates/zygo-launch/tests/opencode.rs:244`, `:1605`, `:1755`, `:1802`, `claude_code.rs:142`, `:336`, `launcher.rs:250`-`:257`.
- K-D27 (planning note 5): holds. At the base one denylist (`crates/zygo-launch/src/env.rs:22`-`:35` with the provider rows) is applied to each child. The planner's run on a clean `git archive a06b96b2` export (step 3) gives the removed and kept names, which `client_env.rs` pins for each client.
- Client dialect (planning note 6): the line moved to `launcher.rs:425` (`validate(…, Dialect::Anthropic, …)`).
- CC-7 row (planning note 7): holds at `claude_code.rs:41`.
- K-D5 (planning note 8): holds; no registry change.
- Spec drift (edited in this commit, Change log 2026-11-29): (a) K§6.1.3 "Each adapter keeps its own delivered value inside its own state" cannot hold: the OpenCode value (`Delivered`) holds the shared store lock, which the launcher frees by dropping the launch context after preflight (`launcher.rs:756`-`:757`), and one adapter serves the whole launch (`member::launch_hand`, `run_wrapped`); the context carries the adapter's own value type-erased. (b) `env_rows`: the client's set rows already come from `build` (`ChildSpec.env`; OpenCode's from its build products, `opencode.rs:494`-`:497`), so `env_rows` gives the client's child environment. (c) Row 11: the client rows are three lists (own denylist rows; session markers; set-row names), the last two read by `zygo-workspace` env.rs. (d) Row 6: the installed-plugins path of `zygo doctor`. (e) The figure, above.
- Planner's run: see step 3 (the parent literals of `client_env.rs`).

Author's calls (K§10 leaves names and form to the builder):

- Concern 6 field: `plugin_form: PluginForm { Snapshot, Converted }`; plus `installed_plugins: Option<&'static [&'static str]>` (row 6 as edited).
- Concern 11 fields: `env_deny` (the client's own denylist rows, for its own child), `env_markers` (removed from every child, as at the base, and the first list of `REMOVE_ALWAYS` after the zygo rows), `env_set` (the names of the client's set rows; `REMOVE_INSIDE_AGENT` is their join). OpenCode's `env_deny` holds the same 4 credential rows as Claude Code's: the base applied them to every child, and K-D27 keeps each child's rows.
- The delivered value is `PluginValue` (a `Box<dyn Any + Send>`), read by each adapter as its own type; `deliver_plugins` has a default that delivers by the descriptor's `plugin_form`, so the 6 test stubs that implement `AgentAdapter` compile unchanged.
- `prepare_resume` gives `Resumed { Keep, Adapter(Box<dyn AgentAdapter>), ProgramFolder(PathBuf) }`: the caller (`ws.rs`) keeps the workspace cache work (`program_folder_on_path`, `forgotten`), which needs `zygo-workspace` admin and the binary's output.
- `saved_program` moves to `zygo_launch::client` (both adapters read it); `saved_config_dir` moves to the Claude Code adapter and reads `config_dir_env` (CC-8).
- `env_rows` keeps the signature of `child_env` (`parent`, `cfg`, `set`); `child_env` takes the client's descriptor; `child_env_with` (feature `test-hooks`) keeps its signature and uses `Agent::DEFAULT`'s rows (equal to the base list).
- The `member.rs` resume arms (`:649`, `:668`) stay (CC-10: their flags are the CLI shim's); only their adapters come from `adapter_for`. The comments in the moved Claude Code adapter that name `crates/zygo/src/cmd/claude.rs:21` (`:68`, `:73`) are CC-10's row.
- No `cargo fmt`: the parent's versions of the files fail `rustfmt --check` (CC-8 step 4 result).

Interfaces (live at `a06b96b2`):

- Consumes `Agent::spec` (CC-3): `pub const fn spec(self) -> &'static ClientSpec` at `crates/zygo-core/src/client/mod.rs:254`; also `Agent::ALL`, `Agent::COUNT` (`:27`-`:29`), `Agent::DEFAULT` (`:251`), `FromStr for Agent`.
- Consumes `ClientSpec` (CC-3 to CC-8): `#[derive(Debug, Clone)] pub struct ClientSpec` at `crates/zygo-core/src/client/mod.rs:55`-`:146`, 38 fields, the last `pub turn_end: TurnEnd` (`:145`); read here: `id`, `name`, `program`, `config_dir`, `install_hint`, `dialect`, `bare_env`, `config_dir_env`. Values: `pub(super) static SPEC: ClientSpec` (`claude_code.rs:10`, `turn_end` `:60`; `opencode.rs:7`, `turn_end` `:54`).
- Consumes `inventory` (CC-1): the 216 rows above.
- Consumes `check-test-edits.sh` (CC-2): `scripts/check-test-edits.sh <parent> <node file>` at the parent, in the fail-closed form of step 11.
- Produces (exact):
  - `crates/zygo-core/src/client/mod.rs`, appended to `ClientSpec` after `turn_end`:
    ```rust
    /// How the launcher delivers the session's plugins to the client; the delivery itself is the adapter's
    /// `deliver_plugins` (K§6.1.3, concern 6).
    pub plugin_form: PluginForm,
    /// The client's own installed-plugins file, as path parts under its config folder, which `zygo doctor` compares
    /// with the plugin store (§15.3, §17); `None`: the client has none (concern 6).
    pub installed_plugins: Option<&'static [&'static str]>,
    /// The client's own denylist rows: removed from its own child, after the common rows of §8.4 (concern 11).
    pub env_deny: &'static [&'static str],
    /// The client's session markers: removed from every child (§8.4) and always from the environment of tmux and
    /// `ws run` (AU64, concern 11).
    pub env_markers: &'static [&'static str],
    /// The names of the rows that the launcher sets for the client's child: removed from the environment of tmux and
    /// `ws run` inside an agent (AU64, concern 11).
    pub env_set: &'static [&'static str],
    ```
    and after `TurnEnd`:
    ```rust
    /// How the launcher delivers the session's plugins to a client (K§6.1.2 concern 6).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum PluginForm {
        /// The session snapshot (§15.3, D3): `<session>/plugins`, the embedded plugin first, given as a plugin folder.
        Snapshot,
        /// The approved store plugins, read under the shared store lock and converted by the adapter to the client's
        /// own forms (§15.3).
        Converted,
    }
    ```
  - Values. Claude Code: `plugin_form: PluginForm::Snapshot`, `installed_plugins: Some(&["plugins", "installed_plugins.json"])`, `env_deny: &["CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"]`, `env_markers: &["CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_BRIDGE_SESSION_ID"]`, `env_set: &["ANTHROPIC_BASE_URL", "ANTHROPIC_CUSTOM_HEADERS", "ANTHROPIC_MODEL", "ANTHROPIC_DEFAULT_FABLE_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL", "ANTHROPIC_DEFAULT_HAIKU_MODEL", "CLAUDE_CODE_SUBAGENT_MODEL", "CLAUDE_CODE_GATEWAY_HINT_HEADERS", "DISABLE_LOGIN_COMMAND", "DISABLE_LOGOUT_COMMAND"]`. OpenCode: `plugin_form: PluginForm::Converted`, `installed_plugins: None`, `env_deny`: the same 4 rows as Claude Code (with the comment "the base applied these rows to every child; K-D3, K-D27"), `env_markers: &[]`, `env_set: &["OPENCODE_CONFIG_CONTENT", "OPENCODE_CONFIG_DIR"]`.
  - `crates/zygo-launch/src/client/mod.rs` (new):
    ```rust
    pub mod claude_code;
    pub mod opencode;
    /// Makes a client's adapter for one launch; the argument is the zygo binary that the hooks and the plugin run.
    pub type MakeAdapter = fn(PathBuf) -> Box<dyn AgentAdapter>;
    /// The behavior registry (K§6.1.1, upper layer): one row per client of `Agent::ALL`, keyed by client id.
    pub const ADAPTERS: &[(&str, MakeAdapter)] = &[(claude_code::ID, claude_code::adapter), (opencode::ID, opencode::adapter)];
    pub fn adapter_for(agent: Agent, zygo: PathBuf) -> Box<dyn AgentAdapter>;
    pub fn table_faults(rows: &[&str]) -> Vec<String>;
    pub fn saved_program(env: &Env, program: &str, saved: Option<&Path>, cwd: &Path) -> Option<PathBuf>;
    ```
  - `crates/zygo-launch/src/client/claude_code/mod.rs`: `pub const ID: &str = "claude-code";`, `pub fn adapter(zygo: PathBuf) -> Box<dyn AgentAdapter>`, `pub fn saved_config_dir(env: &mut Env, saved: Option<&Path>)`, and the items of `src/claude_code.rs` (`ClaudeCode`, `simple_mode`, `shell_quote`, `has_user_settings`, …) unchanged in name and signature. `crates/zygo-launch/src/client/opencode/mod.rs`: `pub const ID: &str = "opencode";`, `pub fn adapter(zygo: PathBuf) -> Box<dyn AgentAdapter>`, and the items of `src/opencode.rs`; `pub struct OpenCode { pub zygo: PathBuf }` gets no field (tests build it as a struct literal).
  - `crates/zygo-launch/src/adapter.rs`:
    ```rust
    pub trait AgentAdapter {
        // … the 11 methods of `adapter.rs:21`-`:54`, unchanged …
        /// The session's plugins in the client's form (K§6.1.3); by default the delivery of the descriptor's
        /// `plugin_form`.
        fn deliver_plugins(&self, req: &PluginRequest<'_>) -> PluginDelivery {
            match self.agent().spec().plugin_form {
                PluginForm::Snapshot => snapshot_delivery(self.agent(), req),
                PluginForm::Converted => converted_delivery(req),
            }
        }
        /// The client's resume preparation (W§8.3, AU61, D8); by default none.
        fn prepare_resume(&self, _r: &mut ResumeCtx<'_>) -> Resumed {
            Resumed::Keep
        }
        /// The client's child environment (§8.4): the parent rows without the common denylist and the descriptor's
        /// denylist rows and without the names of `set`, then `set`; the second value is the removed names that are not
        /// in `set`.
        fn env_rows(&self, parent: &Env, cfg: &Merged, set: &[(String, String)]) -> (Env, Vec<String>) {
            crate::env::child_env(parent, cfg, self.agent().spec(), set)
        }
    }

    /// The delivered plugins of one launch, as the adapter's own type (`Snapshot`, `Delivered`), carried type-erased in
    /// the launch context; empty when nothing was delivered. The launcher drops the context after preflight, which frees
    /// a store lock that the value holds (K§6.1.3).
    #[derive(Default)]
    pub struct PluginValue(Option<Box<dyn Any + Send>>);

    impl PluginValue {
        pub fn none() -> PluginValue { PluginValue(None) }
        pub fn new<T: Any + Send>(value: T) -> PluginValue { PluginValue(Some(Box::new(value))) }
        /// The value when it is a `T`.
        pub fn get<T: Any>(&self) -> Option<&T> { self.0.as_deref().and_then(|v| v.downcast_ref::<T>()) }
        pub fn is_none(&self) -> bool { self.0.is_none() }
    }

    /// What an adapter reads to deliver the session's plugins (§15.3).
    pub struct PluginRequest<'a> {
        pub paths: &'a Paths,
        pub session_dir: &'a SessionDir,
        pub selection: &'a Selection,
        /// The launch `PATH`, for the commands that a plugin needs.
        pub search: Option<&'a OsStr>,
        pub deadline: Instant,
    }

    /// The delivered plugins: the launch lines, whether the navigation plugin (`act101:act-lite` with its MCP server)
    /// is delivered (§10.5), and the value for `LaunchCtx::plugins`.
    #[derive(Default)]
    pub struct PluginDelivery {
        pub lines: Vec<String>,
        pub navigation: bool,
        pub value: PluginValue,
    }

    pub fn snapshot_delivery(agent: Agent, req: &PluginRequest<'_>) -> PluginDelivery;
    pub fn converted_delivery(req: &PluginRequest<'_>) -> PluginDelivery;

    /// What `prepare_resume` reads and changes at a member resume (W§8.3, AU61, D8).
    pub struct ResumeCtx<'a> {
        /// The launch environment; the adapter may change it.
        pub env: &'a mut Env,
        pub cwd: &'a Path,
        /// The config folder saved at the member start (AU61, PW16).
        pub config_dir: Option<&'a Path>,
        /// The program saved at the member start (AU61).
        pub program: Option<&'a Path>,
    }

    /// The outcome of `prepare_resume`.
    pub enum Resumed {
        /// Launch with this adapter as it is.
        Keep,
        /// Launch with this adapter instead (the saved program).
        Adapter(Box<dyn AgentAdapter>),
        /// Launch with this adapter and the folder of this saved program at the end of `PATH` (D8); the caller makes the
        /// folder in the workspace cache.
        ProgramFolder(PathBuf),
    }
    ```
    `LaunchCtx::plugins` becomes `pub plugins: PluginValue`. Removed: `pub enum Plugins` (`:72`-`:77`).
  - `crates/zygo-launch/src/env.rs`: `pub fn child_env(parent: &Env, cfg: &Merged, spec: &ClientSpec, set: &[(String, String)]) -> (Env, Vec<String>)`; `child_env_with` unchanged in signature.
  - `crates/zygo-launch/src/lib.rs`: `pub mod adapter; pub mod client; pub mod env; pub mod launcher; pub mod serve_client; pub mod session_dir; pub mod signals;` and `pub use adapter::{AgentAdapter, ChildSpec, LaunchCtx, PluginDelivery, PluginRequest, PluginValue, Preflight, ResumeCtx, Resumed};` `pub use launcher::{LaunchOpts, Launcher};`. Removed: `zygo_launch::claude_code`, `zygo_launch::opencode`, `zygo_launch::Plugins`.

Steps (TMPDIR and CARGO_TARGET_DIR for every cargo run: `TMPDIR=/home/kagemartin/.cache/zygo-phase4-tmp CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-phase4-target/CC-9`; a temp folder outside any git checkout, 2026-11-26 Log):

- [x] 1. **Parent line.** When the node starts, insert as the first line under `## Plan` the line `Parent: <40-hex>` = `git merge-base HEAD <layer base branch>`, where the layer base branch is the branch of the open layer directly below this one, or `origin/phase-4` when the stack below is empty (Workflows (2); CC-2 Definitions "Parent"). After every merge into the node branch, recompute the line and rewrite it in the merge commit. Check: `sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-9.md` prints exactly one hash, equal to `git merge-base HEAD <layer base branch>`. Commit `docs(work): CC-9 parent`.
- [x] 2. **Tests**: three new test files and the table tests of the new module (K-C7 does not check a file that is new in the node). No new test names an `Agent` variant by path: a client comes from its id or from `Agent::ALL`. Add `pub mod client;` to `crates/zygo-launch/src/lib.rs` and create `crates/zygo-launch/src/client/mod.rs` with only the test module below (step 6 adds the code above it). The texts, exactly:
  - `crates/zygo-launch/src/client/mod.rs` (fails first: `adapter_for`, `table_faults`, `ADAPTERS` do not exist):
    ```rust
    #[cfg(test)]
    mod tests {
        use super::*;

        fn ids() -> Vec<&'static str> {
            Agent::ALL.iter().map(|a| a.spec().id).collect()
        }

        #[test] // K§6.1.1: one row per client of Agent::ALL
        fn the_adapter_table_has_one_row_per_client() {
            let rows: Vec<&str> = ADAPTERS.iter().map(|(id, _)| *id).collect();
            assert_eq!(table_faults(&rows), Vec::<String>::new());
            for a in Agent::ALL {
                let adapter = adapter_for(a, PathBuf::new());
                assert_eq!(adapter.agent(), a);
                assert_eq!(adapter.program(), a.spec().program);
                assert_eq!(adapter.install_hint(), a.spec().install_hint);
            }
        }

        #[test] // K§6.1.1: the table check fails on a table with a client of Agent::ALL missing
        fn a_table_with_a_client_missing_fails() {
            let ids = ids();
            let (last, head) = ids.split_last().unwrap();
            assert_eq!(table_faults(head), [format!("client {last}: no row in the adapter table")]);
        }

        #[test] // K§6.1.1: the table check fails on a client with two rows
        fn a_client_with_two_rows_fails() {
            let mut rows = ids();
            rows.push(rows[0]);
            assert_eq!(table_faults(&rows), [format!("client {}: 2 rows in the adapter table", rows[0])]);
        }

        #[test]
        fn a_row_that_names_no_client_fails() {
            let mut rows = ids();
            rows.push("no-such-client");
            assert_eq!(table_faults(&rows), ["adapter row no-such-client: no client of Agent::ALL has this id".to_string()]);
        }
    }
    ```
  - `crates/zygo-launch/tests/client_env.rs` (fails first: `child_env` takes 3 arguments, `env_rows` and the concern 11 fields do not exist):
    ```rust
    //! K§6.1.2 concern 11, K§6.1.3 `env_rows`, K-D27 (CC-9): each client's child loses the rows of the base denylist,
    //! and no other. Each expected list is the output of the CC-9 parent (the code of `a06b96b2`), whose one denylist
    //! applied to each child.
    use std::ffi::OsString;
    use std::path::PathBuf;

    use zygo_config::{load_with_builtin, LoadContext, Merged};
    use zygo_core::paths::Paths;
    use zygo_core::{Agent, ClientSpec};
    use zygo_launch::client::adapter_for;
    use zygo_launch::env::{child_env, Env};

    /// The parent rows: each name that the base denylist removes by its exact name or a provider prefix, and five that it
    /// keeps.
    const ROWS: [&str; 19] = [
        "PATH",
        "ANTHROPIC_API_KEY",
        "OPENAI_API_KEY",
        "OPENROUTER_API_KEY",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
        "ZYGO_TEAM_TOKEN",
        "CLAUDECODE",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_CODE_BRIDGE_SESSION_ID",
        "ZYGO_WORKSPACE",
        "ZYGO_PANE",
        "GH_TOKEN",
        "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
        "CLAUDE_CONFIG_DIR",
        "OPENCODE_CONFIG",
    ];

    fn merged(t: &tempfile::TempDir) -> Merged {
        let h = t.path().join("home");
        let paths = Paths {
            config_file: h.join("config.toml"),
            cache_dir: h.join("cache"),
            data_dir: h.join("data"),
            sessions_dir: h.join("cache/sessions"),
            marketplaces_dir: h.join("cache/marketplaces"),
            plugin_store: h.join("data/plugins"),
            approvals_file: h.join("data/approvals.toml"),
            usage_db: h.join("data/usage.db"),
        };
        let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
        builtin.remove("marketplace");
        load_with_builtin(&LoadContext { paths, repo: None, team: None }, builtin).unwrap()
    }

    fn parent() -> Env {
        Env(ROWS.iter().map(|n| (OsString::from(n), OsString::from("v"))).collect())
    }

    fn names(e: &Env) -> Vec<String> {
        let mut v: Vec<String> = e.0.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    fn spec(id: &str) -> &'static ClientSpec {
        id.parse::<Agent>().unwrap().spec()
    }

    #[test] // K-D27
    fn each_client_child_loses_the_base_denylist_rows() {
        let t = tempfile::tempdir().unwrap();
        let m = merged(&t);
        for a in Agent::ALL {
            let (child, removed) = child_env(&parent(), &m, a.spec(), &[]);
            assert_eq!(names(&child), ["CLAUDE_CODE_MAX_OUTPUT_TOKENS", "CLAUDE_CONFIG_DIR", "GH_TOKEN", "OPENCODE_CONFIG", "PATH"], "{a}");
            assert_eq!(
                removed,
                [
                    "ANTHROPIC_API_KEY",
                    "CLAUDECODE",
                    "CLAUDE_CODE_BRIDGE_SESSION_ID",
                    "CLAUDE_CODE_CHILD_SESSION",
                    "CLAUDE_CODE_OAUTH_TOKEN",
                    "CLAUDE_CODE_SESSION_ID",
                    "CLAUDE_CODE_USE_BEDROCK",
                    "CLAUDE_CODE_USE_FOUNDRY",
                    "CLAUDE_CODE_USE_VERTEX",
                    "OPENAI_API_KEY",
                    "OPENROUTER_API_KEY",
                    "ZYGO_PANE",
                    "ZYGO_TEAM_TOKEN",
                    "ZYGO_WORKSPACE",
                ],
                "{a}"
            );
            // K§6.1.3: the adapter's env_rows is the client's child environment.
            assert!(adapter_for(a, PathBuf::new()).env_rows(&parent(), &m, &[]) == (child, removed), "{a}");
        }
    }

    #[test] // K§6.1.2 concern 11
    fn client_specs_hold_the_concern_11_values() {
        let creds = ["CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"];
        let c = spec("claude-code");
        assert_eq!(c.env_deny, creds);
        assert_eq!(c.env_markers, ["CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_BRIDGE_SESSION_ID"]);
        assert_eq!(
            c.env_set,
            [
                "ANTHROPIC_BASE_URL",
                "ANTHROPIC_CUSTOM_HEADERS",
                "ANTHROPIC_MODEL",
                "ANTHROPIC_DEFAULT_FABLE_MODEL",
                "ANTHROPIC_DEFAULT_OPUS_MODEL",
                "ANTHROPIC_DEFAULT_SONNET_MODEL",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                "CLAUDE_CODE_SUBAGENT_MODEL",
                "CLAUDE_CODE_GATEWAY_HINT_HEADERS",
                "DISABLE_LOGIN_COMMAND",
                "DISABLE_LOGOUT_COMMAND",
            ]
        );
        let o = spec("opencode");
        assert_eq!(o.env_deny, creds);
        assert!(o.env_markers.is_empty());
        assert_eq!(o.env_set, ["OPENCODE_CONFIG_CONTENT", "OPENCODE_CONFIG_DIR"]);
    }
    ```
  - `crates/zygo-launch/tests/plugin_delivery.rs` (fails first: `PluginForm`, `PluginRequest`, `deliver_plugins` do not exist):
    ```rust
    //! K§6.1.2 concern 6, K§6.1.3 `deliver_plugins` (CC-9): each adapter delivers the session's plugins as the base
    //! launcher did (`launcher.rs:617`-`:645` at `a06b96b2`): Claude Code the session snapshot, OpenCode the store
    //! plugins under the shared store lock.
    use std::path::Path;
    use std::time::{Duration, Instant};

    use zygo_core::client::PluginForm;
    use zygo_core::paths::Paths;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::{Agent, ClientSpec};
    use zygo_launch::client::adapter_for;
    use zygo_launch::{AgentAdapter, ChildSpec, LaunchCtx, PluginDelivery, PluginRequest, Preflight};
    use zygo_plugins::select::Selection;
    use zygo_plugins::snapshot::{delivered_in, missing_commands, snapshot_in, Delivered, Snapshot};

    fn spec(id: &str) -> &'static ClientSpec {
        id.parse::<Agent>().unwrap().spec()
    }

    fn paths(p: &Path) -> Paths {
        Paths {
            config_file: p.join("config.toml"),
            cache_dir: p.join("cache"),
            data_dir: p.join("data"),
            sessions_dir: p.join("cache/sessions"),
            marketplaces_dir: p.join("cache/marketplaces"),
            plugin_store: p.join("data/plugins"),
            approvals_file: p.join("data/approvals.toml"),
            usage_db: p.join("data/usage.db"),
        }
    }

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(3600)
    }

    fn deliver(a: &dyn AgentAdapter, paths: &Paths, sd: &SessionDir, sel: &Selection) -> PluginDelivery {
        a.deliver_plugins(&PluginRequest { paths, session_dir: sd, selection: sel, search: None, deadline: far() })
    }

    fn ids(d: Option<&Delivered>) -> Vec<String> {
        d.iter().flat_map(|d| &d.plugins).map(|p| p.id.to_string()).collect()
    }

    /// An adapter with only the required methods: its delivery is the trait default.
    struct Plain(Agent);

    impl AgentAdapter for Plain {
        fn agent(&self) -> Agent {
            self.0
        }
        fn program(&self) -> &str {
            ""
        }
        fn install_hint(&self) -> &str {
            ""
        }
        fn picked_model(&self, _: &[String]) -> Option<String> {
            None
        }
        fn build(&self, _: &LaunchCtx) -> anyhow::Result<ChildSpec> {
            anyhow::bail!("not built in this test")
        }
        fn preflight(&self, _: &LaunchCtx) -> Result<(), Preflight> {
            Ok(())
        }
    }

    #[test] // K§6.1.2 concern 6
    fn client_specs_hold_the_concern_6_values() {
        let c = spec("claude-code");
        assert_eq!(c.plugin_form, PluginForm::Snapshot);
        assert_eq!(c.installed_plugins, Some(&["plugins", "installed_plugins.json"][..]));
        let o = spec("opencode");
        assert_eq!(o.plugin_form, PluginForm::Converted);
        assert_eq!(o.installed_plugins, None);
    }

    #[test] // K§6.1.3, K-D3
    fn each_adapter_delivers_as_the_base_launcher_did() {
        for a in Agent::ALL {
            let t = tempfile::tempdir().unwrap();
            let paths = paths(t.path());
            let sd = SessionDir::new(t.path().join("session"));
            sd.create().unwrap();
            let sel = Selection::default();
            let got = deliver(adapter_for(a, t.path().join("zygo")).as_ref(), &paths, &sd, &sel);
            match a.spec().plugin_form {
                PluginForm::Snapshot => {
                    let snap = got.value.get::<Snapshot>().expect("a snapshot");
                    let base = snapshot_in(&paths, &sd.root, a, &sel, None, far()).unwrap();
                    assert_eq!(snap.plugins, base.plugins, "{a}");
                    assert_eq!(got.lines, base.lines, "{a}");
                    let nav = base.plugins.iter().any(|p| p.marketplace == "act101" && p.name == "act-lite" && !p.mcp.is_empty());
                    assert_eq!(got.navigation, nav, "{a}");
                }
                PluginForm::Converted => {
                    let mine = ids(got.value.get::<Delivered>());
                    let none = got.value.is_none();
                    let lines = got.lines.clone();
                    let navigation = got.navigation;
                    drop(got);
                    let base = delivered_in(&paths, &sel, far()).ok();
                    assert_eq!(mine, ids(base.as_ref()), "{a}");
                    assert_eq!(none, base.is_none(), "{a}");
                    assert!(lines.is_empty(), "{a}");
                    let nav = base.iter().flat_map(|d| &d.plugins).any(|p| {
                        p.id.marketplace == "act101"
                            && p.id.plugin == "act-lite"
                            && p.entry.files.contains_key(".mcp.json")
                            && missing_commands(&p.dir, None).is_empty()
                    });
                    assert_eq!(navigation, nav, "{a}");
                }
            }
        }
    }

    #[test] // K§6.1.3: the default delivery reads the descriptor's form
    fn the_default_delivery_follows_the_descriptor_form() {
        for a in Agent::ALL {
            let t = tempfile::tempdir().unwrap();
            let paths = paths(t.path());
            let sd = SessionDir::new(t.path().join("session"));
            sd.create().unwrap();
            let got = deliver(&Plain(a), &paths, &sd, &Selection::default());
            match a.spec().plugin_form {
                PluginForm::Snapshot => assert!(got.value.get::<Snapshot>().is_some(), "{a}"),
                PluginForm::Converted => assert!(got.value.get::<Snapshot>().is_none() && got.lines.is_empty(), "{a}"),
            }
        }
    }
    ```
  - `crates/zygo-launch/tests/client_resume.rs` (fails first: `ResumeCtx`, `Resumed`, `prepare_resume` do not exist; unix only, as the program folder, D11):
    ```rust
    //! K§6.1.3 `prepare_resume` (CC-9): the resume preparation of `ws.rs:405`-`:439` at `a06b96b2` (AU61, PW16, D8).
    #![cfg(unix)]

    use std::ffi::OsString;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use zygo_core::Agent;
    use zygo_launch::client::adapter_for;
    use zygo_launch::env::Env;
    use zygo_launch::{ResumeCtx, Resumed};

    fn agent(id: &str) -> Agent {
        id.parse().unwrap()
    }

    /// An executable file `dir/name`.
    fn program(dir: &Path, name: &str) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn env(path: &Path, more: &[(&str, &str)]) -> Env {
        let mut rows = vec![(OsString::from("PATH"), path.as_os_str().to_os_string())];
        rows.extend(more.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))));
        Env(rows)
    }

    #[test] // AU61, PW16: the saved config folder replaces the variable; the saved program runs when PATH has none
    fn claude_code_resume_sets_the_saved_config_folder_and_runs_the_saved_program() {
        let t = tempfile::tempdir().unwrap();
        let empty = t.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let saved = program(&t.path().join("saved"), "claude");
        let dir = t.path().join("cc");
        let mut e = env(&empty, &[("CLAUDE_CONFIG_DIR", "/elsewhere")]);
        let a = adapter_for(agent("claude-code"), t.path().join("zygo"));
        let r = a.prepare_resume(&mut ResumeCtx { env: &mut e, cwd: t.path(), config_dir: Some(dir.as_path()), program: Some(saved.as_path()) });
        let Resumed::Adapter(b) = r else { panic!("not the saved program's adapter") };
        assert_eq!(b.program(), saved.to_str().unwrap());
        assert_eq!(b.agent(), agent("claude-code"));
        assert_eq!(e.0, env(&empty, &[("CLAUDE_CONFIG_DIR", dir.to_str().unwrap())]).0);
    }

    #[test] // AU61: no saved folder removes the variable; a program on PATH keeps the adapter
    fn claude_code_resume_without_a_saved_folder_removes_the_variable_and_keeps_the_program_on_path() {
        let t = tempfile::tempdir().unwrap();
        let bin = t.path().join("bin");
        program(&bin, "claude");
        let saved = program(&t.path().join("saved"), "claude");
        let mut e = env(&bin, &[("CLAUDE_CONFIG_DIR", "/elsewhere")]);
        let a = adapter_for(agent("claude-code"), t.path().join("zygo"));
        let r = a.prepare_resume(&mut ResumeCtx { env: &mut e, cwd: t.path(), config_dir: None, program: Some(saved.as_path()) });
        assert!(matches!(r, Resumed::Keep));
        assert_eq!(e.0, env(&bin, &[]).0);
    }

    #[test] // D8: OpenCode asks the caller for the program folder of the saved program; no config folder (AU61)
    fn opencode_resume_asks_for_the_program_folder_of_the_saved_program() {
        let t = tempfile::tempdir().unwrap();
        let empty = t.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let saved = program(&t.path().join("saved"), "opencode");
        let mut e = env(&empty, &[]);
        let a = adapter_for(agent("opencode"), t.path().join("zygo"));
        let r = a.prepare_resume(&mut ResumeCtx { env: &mut e, cwd: t.path(), config_dir: None, program: Some(saved.as_path()) });
        let Resumed::ProgramFolder(p) = r else { panic!("no program folder") };
        assert_eq!(p, saved);
        assert_eq!(e.0, env(&empty, &[]).0);
        // A program on PATH: no program folder.
        let bin = t.path().join("bin");
        program(&bin, "opencode");
        let mut e = env(&bin, &[]);
        let r = a.prepare_resume(&mut ResumeCtx { env: &mut e, cwd: t.path(), config_dir: None, program: Some(saved.as_path()) });
        assert!(matches!(r, Resumed::Keep));
    }
    ```
- [x] 3. **Run, see fail; prove the parent literals.** (a) `cargo test -p zygo-launch --lib --locked -- client::` → fails to compile (`cannot find value ADAPTERS`, `cannot find function table_faults`, `adapter_for`); `cargo test -p zygo-launch --test client_env --locked`, `--test plugin_delivery`, `--test client_resume` → each fails to compile (`unresolved import zygo_launch::client::adapter_for`; `this function takes 3 arguments but 4 arguments were supplied`; `unresolved imports zygo_core::client::PluginForm`, `zygo_launch::PluginRequest`; `unresolved imports zygo_launch::ResumeCtx, zygo_launch::Resumed`). (b) Export the parent: `P=$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-9.md)`, `rm -rf /home/kagemartin/.cache/zygo-phase4-tmp/cc9-parent && mkdir /home/kagemartin/.cache/zygo-phase4-tmp/cc9-parent && git archive "$P" | tar -x -C /home/kagemartin/.cache/zygo-phase4-tmp/cc9-parent`; in it write `crates/zygo-launch/tests/client_env.rs` as the file of step 2 with only the parent forms: test `each_client_child_loses_the_base_denylist_rows` with the call `child_env(&parent(), &m, &[])` and without the `env_rows` assertion and its comment, no test `client_specs_hold_the_concern_11_values`, and without the imports `PathBuf`, `ClientSpec`, `adapter_for` and the fn `spec`; every list literal unchanged. In that folder run `cargo test --locked -q -p zygo-launch --test client_env` with `CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-phase4-target/CC-9-parent` → 1 passed: the two lists are the parent's real output (the planner ran this file on a clean `git archive a06b96b2` export: 1 passed). The concern 11 and concern 6 values are the base rows (`crates/zygo-launch/src/env.rs:23`-`:33`, `crates/zygo-workspace/src/env.rs:22`-`:25`, `:31`-`:43`, `doctor.rs:391`); the delivery and resume tests compare with the base code, called directly. Commit the four files and `lib.rs`: `test(launch): CC-9 adapter table, delivery, environment and resume tests`. The library builds after this commit (the new module holds only a `#[cfg(test)]` module); its tests and the three new files compile from steps 6, 7, 8 and 9 on, as each check below states.
- [x] 4. **Descriptor (core).** In `crates/zygo-core/src/client/mod.rs`: append the five fields to `ClientSpec` and add `PluginForm` after `TurnEnd`, as in "Produces (exact)"; the `ClientSpec` doc (`:50`-`:53`) names "concern 6 (plugin delivery form)" between concerns 5 and 7 and "concern 11 (environment rows)" after concern 9. In `claude_code.rs` add `PluginForm` to the `super` import (`:5`-`:7`) and the Claude Code values after `turn_end` (`:60`); in `opencode.rs` the same (`:5`, after `:54`) with the OpenCode values. Check: `cargo test -p zygo-core --locked --no-fail-fast` → 0 failed (the boundary test `client_boundary.rs` passes: the new literals are in `zygo-core/src/client/`). Commit `feat(core): ClientSpec concern 6 and 11 fields`.
- [x] 5. **Move the adapters.** `git mv crates/zygo-launch/src/claude_code.rs crates/zygo-launch/src/client/claude_code/mod.rs`; `git mv crates/zygo-launch/src/opencode.rs crates/zygo-launch/src/client/opencode/mod.rs`; `git mv crates/zygo-launch/assets/opencode-plugin.js crates/zygo-launch/src/client/opencode/opencode-plugin.js` (the `assets` folder is then empty and gone). In the moved OpenCode file `PLUGIN` (`:23`) becomes `include_str!("opencode-plugin.js")`. In `lib.rs` remove `pub mod claude_code;` and `pub mod opencode;`; in `client/mod.rs` add, above the test module, `pub mod claude_code; pub mod opencode;` and `use std::path::{Path, PathBuf}; use zygo_core::Agent; use crate::adapter::AgentAdapter; use crate::env::Env;`. Import paths (identifiers only):
  - `crates/zygo-launch/tests/session_args.rs:5`, `:7`, `tests/stub_agent/harness.rs:16`, `:19`, `tests/serve_client.rs:20`, `tests/claude_code.rs:17`, `:1881`, `tests/launcher.rs:16`, `tests/opencode.rs:17`: `zygo_launch::claude_code::` → `zygo_launch::client::claude_code::`, `zygo_launch::opencode::` → `zygo_launch::client::opencode::`.
  - `crates/zygo-launch/tests/opencode.rs:730`: `const TEMPLATE: &str = include_str!("../src/client/opencode/opencode-plugin.js");` (a literal edit, listed below).
  - `crates/zygo/src/cmd/claude.rs:4`, `opencode.rs:5`, `member.rs:17`, `:19`, `ws.rs:15`, `:18`: the same path change (step 9 removes the ones that are then unused); the comments `member.rs:239` and `:474` name `zygo_launch::client::claude_code::simple_mode`.
  In `## Test logic edits` of this file, replace `None.` with these three lines, exactly:
  ```
  - literals crates/zygo-launch/tests/opencode.rs: +"../src/client/opencode/opencode-plugin.js" x1, -"../assets/opencode-plugin.js" x1 — K§6.1.1, K§9: the generated plugin moves with the OpenCode adapter to crates/zygo-launch/src/client/opencode/; TEMPLATE reads the moved file, whose bytes are unchanged
  - fixture crates/zygo-launch/assets/opencode-plugin.js — K§6.1.1, K§9: moved with the OpenCode adapter to crates/zygo-launch/src/client/opencode/opencode-plugin.js, bytes unchanged
  - fixture crates/zygo-launch/src/client/opencode/opencode-plugin.js — K§6.1.1, K§9: the generated plugin at its new path, bytes equal to crates/zygo-launch/assets/opencode-plugin.js at the parent
  ```
  The doc and `//` comments in test files that name `claude_code.rs` or `opencode-plugin.js` (`crates/zygo/tests/definition_hooks.rs:752`, `:844`, `:863`; `crates/zygo-launch/tests/opencode.rs:369`; `premise.rs:132`) stay: they name the file by its short name and its old lines, which are records. Check (the code of step 6 is not yet there, so the new test module and the three new test files do not compile; build only): `cargo build -p zygo-launch -p zygo --locked` → exit 0; `git diff --stat --find-renames HEAD` shows the three files as renames (the moved `.rs` files as `R` with their edited lines only, the `.js` file as `R100`). Commit `refactor(launch): adapters move under client/`.
- [x] 6. **Registry and variant paths.** In `crates/zygo-launch/src/client/mod.rs`, above the test module, the items of "Produces (exact)":
  - `adapter_for`: `let id = agent.spec().id;` the `MakeAdapter` of the row of `ADAPTERS` whose id is `id`, called with `zygo`; when there is none, `panic!("client {id}: no row in the adapter table (test the_adapter_table_has_one_row_per_client)")`.
  - `table_faults(rows)`: for each client of `Agent::ALL` in that order, the count of rows equal to its id: 0 gives `client {id}: no row in the adapter table`, 2 or more give `client {id}: {n} rows in the adapter table`; then, in row order, each row whose id is not the id of a client of `Agent::ALL` gives `adapter row {row}: no client of Agent::ALL has this id`.
  - `saved_program`: the body and doc of `crates/zygo/src/cmd/ws.rs:658`-`:665`, unchanged.
  In each moved adapter: `pub const ID: &str = "<id>";` (doc: "The client id of this adapter's row in `client::ADAPTERS` (K§6.1.1); the descriptor's `id`."), `pub fn adapter(zygo: PathBuf) -> Box<dyn AgentAdapter>` (`Box::new(ClaudeCode::for_zygo(zygo))`, `Box::new(OpenCode::new(zygo))`) and a private `fn this_client() -> Agent { ID.parse().expect("the adapter's ID is the id of a client of Agent::ALL") }`. Every production `Agent::ClaudeCode` in the Claude Code adapter (`:41`, `:101`, `:106`, `:112`, `:598`, `:712` of the moved file) and `Agent::OpenCode` in the OpenCode adapter (`:430`, `:512`) becomes `this_client()`; the `use zygo_core::Agent;` stays. The identity literals read the descriptor: Claude Code `install_hint` returns `this_client().spec().install_hint` and `HINT` (`:16`) is removed; `for_zygo` uses `this_client().spec().program`; the MCP config args (`:630`) `["mcp", "--agent", this_client().spec().id]`; OpenCode `program()` and `install_hint()` (`:433`, `:436`) return `this_client().spec().program` and `.install_hint`, and the MCP `--agent` value in `inline_config` the descriptor's `id` (the values are equal, `crates/zygo-core/src/client/claude_code.rs:13`, `:16`, `opencode.rs:10`, `:13`). Check: `cargo test -p zygo-launch --lib --locked -- client::` → 4 passed; the Acceptance's first command (the `awk` loop) prints only `crates/zygo-launch/src/launcher.rs:621`, `:622`, `:637` and `crates/zygo-plugins/src/snapshot.rs:264` (step 7 removes them). Commit `feat(launch): adapter_for table; adapters read their descriptor`.
- [x] 7. **Plugin delivery.** In `crates/zygo-launch/src/adapter.rs`: the imports gain `std::any::Any`, `std::ffi::OsStr`, `std::path::Path`, `std::time::Instant`, `zygo_core::client::PluginForm`, `zygo_plugins::select::Selection`, `zygo_plugins::snapshot::{delivered_in, missing_commands, snapshot_in, Snapshot}` (the `Delivered` import goes); remove `Plugins` (`:72`-`:77`); add `PluginValue`, `PluginRequest`, `PluginDelivery`, `snapshot_delivery`, `converted_delivery` and the trait method `deliver_plugins` as in "Produces (exact)" (step 8 adds `env_rows`, step 9 `prepare_resume`); `lib.rs` re-exports `PluginDelivery, PluginRequest, PluginValue` in place of `Plugins`; `LaunchCtx.plugins` is `PluginValue` with the doc "The delivered plugins (`AgentAdapter::deliver_plugins`); the OpenCode value holds the shared store lock until the context is dropped." The two functions:
  - `snapshot_delivery(agent, req)`: `snapshot_in(req.paths, &req.session_dir.root, agent, req.selection, req.search, req.deadline)`; `Ok(s)` gives `lines = s.lines.clone()` and the value `s`; `Err(_)` gives `lines = vec!["plugins: partial"]` and `Snapshot::default()`; `navigation` = any plugin with `marketplace == "act101" && name == "act-lite" && !mcp.is_empty()` (`launcher.rs:621`-`:634`); `value: PluginValue::new(snap)`.
  - `converted_delivery(req)`: `let d = delivered_in(req.paths, req.selection, req.deadline).ok();` `navigation` as `launcher.rs:638`-`:643` with `req.search`; `lines: vec![]`; `value: d.map_or_else(PluginValue::none, PluginValue::new)`.
  In `launcher.rs`: `:619`-`:646` become
  ```rust
  let delivery = adapter.deliver_plugins(&PluginRequest { paths, session_dir: &sd, selection: &sel, search, deadline });
  for l in &delivery.lines {
      out.line(l);
  }
  let navigation = delivery.navigation;
  ```
  and the context takes `plugins: delivery.value` (`:731`); `:425` passes `adapter.agent().spec().dialect`; the imports drop `Dialect` (`:15`), the line `use zygo_plugins::snapshot::{…};` (`:21`) and `Plugins` (`:34`), and add `PluginRequest`; `Agent` (`:19`) stays (`insert_session_args`, `:836`). In the Claude Code adapter `build` (`:641`): `if let Some(s) = ctx.plugins.get::<Snapshot>() && !s.plugin_dirs().is_empty()` with `use zygo_plugins::snapshot::Snapshot;`. In the OpenCode adapter: `agent_names` (`:77`) and `deliver` (`:285`-`:288`) read `ctx.plugins.get::<Delivered>()` (`use zygo_plugins::snapshot::{command_found, Delivered};`); the refusal (`:470`-`:472`) is `if !ctx.plugins.is_none() && ctx.plugins.get::<Delivered>().is_none() { bail!("OpenCode takes delivered plugins, not a snapshot"); }`. In `crates/zygo-plugins/src/snapshot.rs:264`-`:266`:
  ```rust
  if agent.spec().plugin_form != PluginForm::Snapshot {
      let name = agent.spec().name;
      bail!("{name} delivery is made by the {name} adapter; use delivered_in");
  }
  ```
  with `use zygo_core::client::PluginForm;` (the text is byte-equal for OpenCode; `opencode_is_not_built_here` checks it). Test files (identifiers only): `crates/zygo-launch/tests/claude_code.rs:19` and `tests/opencode.rs:18` import `PluginValue` for `Plugins`; `claude_code.rs:142` `plugins: PluginValue::new(Snapshot { plugins: vec![zygo], lines: vec![], details: vec![] }),`; `:336` `c.plugins = PluginValue::new(Snapshot::default());`; `opencode.rs:244` `plugins: PluginValue::none(),`; `:1605` and `:1802` `c.plugins = PluginValue::new(d)`; `:1755` `c.plugins = PluginValue::new(zygo_plugins::snapshot::Snapshot::default())`; `tests/launcher.rs:18` imports `PluginValue` for `Plugins` (and `use zygo_plugins::snapshot::{Delivered, Snapshot};`), and the stub's `match` (`:250`-`:257`) becomes
  ```rust
  let (plugin_ids, delivered) = match ctx.plugins.get::<Snapshot>() {
      Some(s) => (s.plugins.iter().map(|p| format!("{}:{}", p.marketplace, p.name)).collect(), None),
      None => {
          let d = ctx.plugins.get::<Delivered>();
          let ids: Vec<String> = d.iter().flat_map(|d| &d.plugins).map(|p| p.id.to_string()).collect();
          let has = ids.iter().any(|i| i == "act101:act-lite");
          (ids, Some(has))
      }
  };
  ```
  (every literal unchanged). Check: `cargo test -p zygo-launch --test plugin_delivery --locked` → 3 passed; `cargo test -p zygo-plugins --locked --no-fail-fast` → 0 failed; `rg -n 'enum Plugins|Plugins::' crates` prints nothing; the `awk` loop prints nothing. Commit `feat(launch): deliver_plugins replaces the Plugins enum`.
- [x] 8. **Environment rows.** In `crates/zygo-launch/src/env.rs`: `EXACT` (`:23`-`:33`) becomes `const EXACT: [&str; 1] = ["ZYGO_TEAM_TOKEN"];` (doc: "The team token's variable; the client rows are in the descriptors (K§6.1.2 concern 11)."); `child_env` takes `spec: &ClientSpec` after `cfg` and passes it to `filter`; `child_env_with` calls `filter(parent, cfg, Agent::DEFAULT.spec(), set, fold_case)` (doc: "with the default client's rows, which hold every row of the base list"); in `filter` the deny test is `PREFIXES.iter().any(|p| up.starts_with(p)) || EXACT.iter().chain(&MEMBER).chain(&providers).chain(spec.env_deny).chain(Agent::ALL.iter().flat_map(|a| a.spec().env_markers)).any(|e| same(k, e, fold))`; the doc of `child_env` says "the common rows, the client's own rows (`ClientSpec::env_deny`) and every client's session markers (`env_markers`)". Imports: `use zygo_core::{Agent, ClientSpec};`. In `adapter.rs` add the trait method `env_rows` as in "Produces (exact)". In `launcher.rs` `:340`, `:649` and `:780` call `adapter.env_rows(…)` with the same three arguments; the import `child_env` (`:35`) goes. In the Claude Code adapter `bare_env` (`:55`): `crate::env::child_env(&ctx.env, &ctx.cfg, this_client().spec(), &[])`; its private `fn env_rows(ctx)` (`:140`) is renamed `set_rows` (one caller, `build` `:618`) so that it is not read as the trait method. In `crates/zygo-workspace/src/env.rs` `:9`-`:44` become
  ```rust
  /// The per-session zygo values (AU39) and the relaunch mark (W§8.2 step 1a).
  const ZYGO_ROWS: [&str; 10] = [
      "ZYGO_SESSION", "ZYGO_SESSION_DIR", "ZYGO_AGENT", "ZYGO_URL", "ZYGO_REPO", "ZYGO_WORK", "ZYGO_MAIN_ROLE", "ZYGO_PANE",
      "ZYGO_WORKSPACE", RELAUNCHED,
  ];

  /// A list of client rows (K§6.1.2 concern 11).
  #[derive(Clone, Copy)]
  enum Rows {
      Markers,
      Set,
  }

  const fn rows(a: Agent, r: Rows) -> &'static [&'static str] {
      match r {
          Rows::Markers => a.spec().env_markers,
          Rows::Set => a.spec().env_set,
      }
  }

  /// The length of `head` and then the rows `r` of each client of `Agent::ALL`.
  const fn joined_len(head: &[&str], r: Rows) -> usize {
      let mut n = head.len();
      let mut i = 0;
      while i < Agent::COUNT {
          n += rows(Agent::ALL[i], r).len();
          i += 1;
      }
      n
  }

  /// `head`, then the rows `r` of each client of `Agent::ALL`, in that order.
  const fn joined<const N: usize>(head: &[&'static str], r: Rows) -> [&'static str; N] {
      let mut out = [""; N];
      let mut k = 0;
      while k < head.len() {
          out[k] = head[k];
          k += 1;
      }
      let mut i = 0;
      while i < Agent::COUNT {
          let part = rows(Agent::ALL[i], r);
          let mut j = 0;
          while j < part.len() {
              out[k] = part[j];
              k += 1;
              j += 1;
          }
          i += 1;
      }
      out
  }

  const ALWAYS: [&str; joined_len(&ZYGO_ROWS, Rows::Markers)] = joined(&ZYGO_ROWS, Rows::Markers);
  const INSIDE: [&str; joined_len(&[], Rows::Set)] = joined(&[], Rows::Set);

  /// Removed in every case: the per-session zygo values (AU39), the relaunch mark (W§8.2 step 1a) and each client's
  /// session markers (`ClientSpec::env_markers`, AU64).
  pub const REMOVE_ALWAYS: &[&str] = &ALWAYS;

  /// Removed only when `ZYGO_SESSION` is set (the caller runs inside a zygo agent): the values that the launcher
  /// sets for its agent child (`ClientSpec::env_set`, AU64).
  pub const REMOVE_INSIDE_AGENT: &[&str] = &INSIDE;
  ```
  with `use zygo_core::Agent;`. Test file (identifiers only): `crates/zygo-launch/tests/claude_code.rs:1288` `child_env(&c.env, &c.cfg, c.agent.spec(), &spec.env)`. Check: `cargo test -p zygo-launch --test client_env --locked` → 2 passed; `cargo test -p zygo-workspace --test env --locked` → 0 failed (`name_lists_are_the_au64_lists` pins both lists unchanged); `cargo test -p zygo-launch --locked --no-fail-fast` → 0 failed. Commit `feat(launch): env_rows; client environment rows read the descriptor`.
- [x] 9. **Resume and the binary sites.** In `adapter.rs` add `ResumeCtx`, `Resumed` and the trait method `prepare_resume` as in "Produces (exact)"; `lib.rs` re-exports `ResumeCtx, Resumed` (the re-export line is then the one of "Produces (exact)"). In the Claude Code adapter: `pub fn saved_config_dir(env: &mut Env, saved: Option<&Path>)` with the body of `ws.rs:650`-`:656`, where `VAR` is `this_client().spec().config_dir_env` (return when `None`) and the doc "AU61, PW16 (D8, at a resume): removes the descriptor's config-folder variable (`ClientSpec::config_dir_env`) from `env`, then sets it to `saved` when there is one."; `prepare_resume`:
  ```rust
  fn prepare_resume(&self, r: &mut ResumeCtx<'_>) -> Resumed {
      saved_config_dir(r.env, r.config_dir);
      match saved_program(r.env, &self.program, r.program, r.cwd).as_deref().and_then(Path::to_str) {
          Some(p) => Resumed::Adapter(Box::new(ClaudeCode::new(p, self.managed_settings.clone(), self.zygo.clone()))),
          None => Resumed::Keep,
      }
  }
  ```
  In the OpenCode adapter: `fn prepare_resume(&self, r: &mut ResumeCtx<'_>) -> Resumed { saved_program(r.env, self.program(), r.program, r.cwd).map_or(Resumed::Keep, Resumed::ProgramFolder) }`. (Both import `crate::client::saved_program` and `crate::adapter::{ResumeCtx, Resumed}`.) In `crates/zygo/src/cmd/ws.rs`: `:405`-`:439` become
  ```rust
  let mut adapter = adapter_for(kind, zygo.to_path_buf());
  if resumed.is_some() {
      let mut r = ResumeCtx { env: &mut opts.env, cwd, config_dir: rec.config_dir.as_deref(), program: rec.program.as_deref() };
      match adapter.prepare_resume(&mut r) {
          Resumed::Keep => {}
          Resumed::Adapter(a) => adapter = a,
          Resumed::ProgramFolder(saved) => {
              member::gate("program");
              // … the `match program_folder_on_path(…)` of `:421`-`:435`, unchanged, with its comment …
          }
      }
  }
  ```
  remove `saved_config_dir` and `saved_program` (`:646`-`:665`); the imports `:15`, `:18`, `:19` become `use zygo_launch::client::adapter_for;` and `use zygo_launch::{LaunchOpts, ResumeCtx, Resumed};` (`Agent` `:14` stays, `:612`); the test module gets `use zygo_launch::client::{claude_code::saved_config_dir, saved_program};` after `use super::*;` (`:685`). In `member.rs`: `:666` and `:682` become `resume_argv(adapter_for(rec.launch.kind, PathBuf::new()).as_ref(), &l.rest, id)`; the imports `:17`, `:19` become `use zygo_launch::client::{adapter_for, claude_code::simple_mode};`. In `cmd/claude.rs:21` and `cmd/opencode.rs:21`: `Ok(opts) => { let launch = saved_launch(l); let kind = launch.kind; member::launch_hand(&|z| adapter_for(kind, z), opts, launch, l.name.clone()) }` (`a` for `l` in `opencode.rs`); the imports become `use zygo_launch::client::adapter_for;` and `use zygo_launch::LaunchOpts;`. In `doctor.rs`: add `use zygo_core::ClientSpec;` and
  ```rust
  /// The client whose config folder holds its own installed-plugins file (`ClientSpec::installed_plugins`, K§6.1.2
  /// concern 6).
  fn own_plugins_client() -> Option<&'static ClientSpec> {
      Agent::ALL.iter().map(|a| a.spec()).find(|s| s.installed_plugins.is_some())
  }
  ```
  `:391` `let own = env.claude_config_dir.as_ref().zip(own_plugins_client().and_then(|s| s.installed_plugins)).map(|(d, parts)| parts.iter().fold(d.clone(), |p, part| p.join(part)));`; `:459`-`:460` `let claude_config_dir = own_plugins_client().and_then(|s| s.config_dir_env.and_then(std::env::var_os).filter(|d| !d.is_empty()).map(PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(s.config_dir))));`; the doc `:384` says "the same plugins in the client's own config (`ClientSpec::installed_plugins`)". Check: `cargo test -p zygo-launch --test client_resume --locked` → 3 passed; `cargo test -p zygo --locked --no-fail-fast` → 0 failed (among them `workspace_run.rs` `w18_28_a_saved_config_dir_and_the_agent_on_path_are_used_at_resume`, `au61_the_saved_program_runs_when_path_has_none`, the `opencode_saved_program` tests, the `ws.rs` unit tests `saved_config_dir_replaces_or_removes_the_variable` and `saved_program_only_when_path_has_none`, and `usage_doctor.rs`). Commit `feat(launch): prepare_resume; the binary takes adapters from adapter_for`.
- [x] 10. **Run, see pass.** `cargo test -p zygo-core -p zygo-plugins -p zygo-workspace -p zygo-launch -p zygo --locked --no-fail-fast` → 0 failed; the `client::` table tests 4, `client_env` 2, `plugin_delivery` 3, `client_resume` 3 passed (`client_resume` 0 on Windows); `cargo build --workspace --locked` → no warning; the Acceptance's `awk` loop prints nothing; `rg -n 'zygo_launch::(claude_code|opencode)::|zygo_launch::Plugins|Plugins::' crates` prints nothing.
- [x] 11. **Acceptance**, the node's Acceptance line unchanged, run alone as one command with the TMPDIR and CARGO_TARGET_DIR above; read its output. Commit every change first: the K-C7 gate refuses an uncommitted tree. It passes when the variant-path check prints nothing, `client::` lists at least 2 tests and they pass, the old files are gone, no `enum Plugins` is left, `stub_launch` passes with its assertions unchanged (K§11 item 28), the `zygo-launch`, `zygo-plugins` and `zygo` tests pass, and the K-C7 gate in its fail-closed form, `S=$(git show "<parent>:scripts/check-test-edits.sh") && printf '%s\n' "$S" | sh -s -- "<parent>" docs/work/phase4/nodes/CC-9.md` with `<parent>` from the `Parent:` line, exits 0 (Verification floor). If the sandbox refuses that form, write the line unchanged to `/home/kagemartin/.cache/zygo-phase4-tmp/cc9-acceptance.sh` (after a `cd` to this checkout and an `export` of the two variables) and run it with `sh`. If the gate prints an offence, the edit differs from this plan: make the edit match the plan; do not add an entry that copies the printed delta.
- [ ] 12. **Verification.** With the same TMPDIR and CARGO_TARGET_DIR: the step 10 run (no `--ignored`: the ignored tests are the timing tests, K-C6); `cargo build --workspace --locked` → no warning; `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked`, then `git status --porcelain` empty; `sh scripts/check-premises.sh` → ok; `git status --porcelain` empty. Push; link the layer into the stack (`gh stack link --base phase-4 …`, Workflows (2)); CI `test` on ubuntu, macOS and Windows green on the layer head; review gate (Workflows (1)).

Author's checks:

- Spec coverage: K§6.1.1 upper layer (steps 5, 6: `client/mod.rs` table, `client/<client>/` with the OpenCode plugin), concern 6 (steps 4, 7, 9: form, delivery, doctor path), concern 11 (steps 4, 8), K§6.1.3 (steps 7, 8, 9), K§9 P4-6 files (all on the Files line), K§11 item 27 (the table test, step 2) and item 28 (`stub_launch` unchanged, step 11), K-D2 (no client branch outside the registries), K-D3 (texts and rows byte-equal: `client_env`, `plugin_delivery`, `opencode_is_not_built_here`, `name_lists_are_the_au64_lists`), K-D5 (no registry change), K-D27 (`client_env`).
- Interfaces for CC-10: `adapter_for(agent: Agent, zygo: PathBuf) -> Box<dyn AgentAdapter>` and `AgentAdapter::prepare_resume(&self, r: &mut ResumeCtx<'_>) -> Resumed` at the paths above; CC-10 moves `cmd/claude.rs` and `cmd/opencode.rs` and the `member.rs` resume arms and does not change these calls.
- Review focus: the delivered value's lifetime (the OpenCode store lock is freed by `drop(ctx)` after preflight, as at the base); `env_rows` gives each child the base rows (K-D27); `REMOVE_ALWAYS` and `REMOVE_INSIDE_AGENT` equal to the base lists; the resume order of the base (config folder, then saved program).
- Test edits: identifiers only, except the `TEMPLATE` include path, listed in `## Test logic edits` (step 5).

Differences from the plan (implementation, 2026-11-28; Parent `2881a85e`):

- Parent: `2881a85e` (`origin/phase-4` at the node start), not the planning base `a06b96b2`. The commits between them (`6fec71b7`, `2881a85e`) change only `docs/work/phase4/`; the code is the same, so the `client_env.rs` doc line "the code of `a06b96b2`" holds. Step 3 (b) ran on a clean `git archive 2881a85e` export: `cargo test --locked -q -p zygo-launch --test client_env` → 1 passed.
- Step 4 check: no `client_boundary.rs` exists at the parent (no file of that name in any crate; only the spec names it). The check ran as `cargo test -p zygo-core --locked --no-fail-fast` → 0 failed.
- Step 5: the intermediate commit builds with 4 unused-import warnings in `client/mod.rs` (the imports that step 6 uses); exit 0 as the check states. From step 6 on, no warning.
- Step 6 and step 10 check: `cargo test -p zygo-launch --lib -- client::` gives 5 passed, not 4. The 5th is `client::opencode::tests::a_unix_token_path_is_kept_and_a_backslash_is_refused`, the moved OpenCode unit test, whose path is now under `client::`. The Acceptance needs at least 2.
- Step 7: `tests/launcher.rs` does not import `PluginValue` (the plan said "imports `PluginValue` for `Plugins`"): the file does not use it, and the import gives an unused-import warning. The edit removes `Plugins` from the import line only. The `std::path::Path` import of `adapter.rs` comes in step 9 (where `ResumeCtx` uses it), not step 7, for the same reason.
- Step 7 check: `rg -n 'enum Plugins|Plugins::' crates` prints `crates/zygo/src/cmd/mod.rs:473:enum PluginsCmd {` (the CLI subcommand enum, not the removed type; its name starts with `Plugins`). The Acceptance grep (`crates/zygo-launch/src`) prints nothing.
- Step 8 check: `cargo test -p zygo-launch --locked --no-fail-fast` cannot compile at step 8, because `tests/client_resume.rs` needs step 9. The check ran every other `zygo-launch` target (`--lib` and the 11 other test files) → 0 failed; the full run is in step 10.
- Step 8: `ZYGO_ROWS` is written one name per line (same names, same order as the plan).
- Step 9 check: `workspace_run.rs` `w18_28_a_saved_config_dir_and_the_agent_on_path_are_used_at_resume` and `au61_the_saved_program_runs_when_path_has_none` are `#[ignore]` timing tests (K-C6) and did not run; no test named `opencode_saved_program` exists. The `ws.rs` unit tests `saved_config_dir_replaces_or_removes_the_variable` and `saved_program_only_when_path_has_none` ran on the moved functions and passed; `client_resume.rs` (3 passed) covers the resume preparation.
- Step 12 conformance: no `docs/conformance/*.toml` evidence cites a moved file (the evidence cites test files, which did not move); `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked` → 121 passed, `git status --porcelain` empty.
- Step 11: the Acceptance line, unchanged, ran from `/home/kagemartin/.cache/zygo-phase4-tmp/cc9-acceptance.sh` (the sandbox refuses the inline `$(...)` form) on the committed tree at `70f03796` → exit 0; tests 1258 passed, 0 failed; K-C7 gate `ok (299 units)`.
- Step 12: the PR goes to base `phase-4` with `gh pr create` (operator brief); no `gh stack link`. CI and the review gate are open at the PR.

Review round 1 (PR #282 at `26a0c695`):

- F1: new test file `crates/zygo-launch/tests/plugin_delivery_store.rs`, 5 tests and none ignored. The fixture syncs a local `act101` marketplace with `sync_with` and a 3600 s budget, so the test does not depend on time. `act-lite` has an MCP server, a command and an agent, and its code is approved; `demo` has a skill and a command. An `act-lite` program is in `bin`, and the folder `empty` has no program. The tests are: Claude Code and OpenCode delivery with and without act-lite on the launch `PATH` (plugin set, lines, navigation), and the OpenCode value holds the store lock until it is dropped. The lock test uses `zygo_plugins::store::lock_until(store, true, Instant::now())`, one try with no wait: the lock is refused while the value is alive and taken after the drop. The Claude Code snapshot holds no lock. Parent proof: the same file, with only `deliver` replaced by the parent launcher's delivery code (`launcher.rs:620`-`:645` at `2881a85e`), ran on a clean `git archive 2881a85e` export → 5 passed, so every literal is the parent's real output. The embedded plugin is named only, because its command list is the verb table. Mutation proofs: each mutation was applied to `crates/zygo-launch/src/adapter.rs`, then `cargo test -p zygo-launch --test plugin_delivery_store --test plugin_delivery` was run, then the mutation was reverted:
  - M1 `navigation && false` in `snapshot_delivery`: `claude_code_delivers_the_base_snapshot_and_turns_navigation_on` FAILED.
  - M1 in `converted_delivery`: `opencode_delivers_the_base_store_plugins_and_turns_navigation_on` FAILED.
  - M2 `.map(|mut d| { d.plugins.clear(); d })` after `delivered_in(…).ok()`: 3 OpenCode tests FAILED.
  - M3, a `Delivered` value whose lock is a shared lock of another folder, so the store lock goes at once: `the_opencode_value_holds_the_store_lock_until_it_is_dropped` FAILED.
  - Under each mutation the 3 tests of `plugin_delivery.rs` pass (an empty store), which is the defect that F1 names.
- F2: see `## Test logic edits outside the K-C7 checker`.
- F3: these old-path references now name the new paths: `crates/zygo-hooks/tests/session_text.rs:777` (a doc comment only; the K-C7 gate reports no offence), `scripts/premises/run-opencode-oc1.sh:11`-`:12` (a comment) and `docs/premises.md:65` (POC2 evidence, `user_disabled` in `crates/zygo-launch/src/client/opencode/mod.rs`). `sh scripts/check-premises.sh` → ok; `sh scripts/test-check-premises.sh` → `ok (251 cases)`. These stay unchanged because they are dated records or pinned to their base: the `docs/live-checks.md` rows, `docs/roadmap/*.md` and `docs/work/phase4/cc1_check.py`.

Review round 2 (PR #282 at `2ee383ef`):

- Gap: no test covered the launcher's printing of the delivery lines (`crates/zygo-launch/src/launcher.rs`, `for l in &delivery.lines { out.line(l); }`). Mutation E deletes those 3 lines, and `cargo test -p zygo-launch -p zygo` stayed green.
- The fix is a new test file, `crates/zygo-launch/tests/launch_plugin_lines.rs`, with 1 test (not ignored, no sleeps): `the_launcher_prints_the_delivery_lines_in_order_once_each`.
  - It launches through the stub harness (`stub_agent/harness.rs`, `launch`, as in `stub_launch.rs`), with output captured by `LaunchOpts.stderr`.
  - The adapter is `WithLines`. It passes every call to the Claude Code adapter, except `deliver_plugins`, which returns an empty snapshot and the lines `plugin act101:act-lite: act-lite not found` and `plugins: partial`. The first line is the one that the populated store gives in `plugin_delivery_store.rs`.
  - The test asserts exit 0, and that each line is in the launch output once, in that order.
- Proof (`cargo test -p zygo-launch --locked --test launch_plugin_lines`):
  - Before the mutation: 1 passed.
  - With mutation E applied: FAILED.
  - After the revert (file equal to the original): 1 passed.
