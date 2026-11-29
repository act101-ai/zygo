# CC-7 — Argument grammar and session flags (concern 7) read the descriptor

**Spec:** docs/specs/2026-11-25-client-model-design.md K§6.1.2 concern 7, K§6.1.1 (pure-function types), K§9 (P4-6: `args.rs`, `launcher.rs`), K-D3
**Files:** `crates/zygo-core/src/client/mod.rs`, `crates/zygo-core/src/client/claude_code.rs`, `crates/zygo-core/src/client/opencode.rs`, `crates/zygo-workspace/src/args.rs`, `crates/zygo-launch/src/launcher.rs`, `crates/zygo-workspace/tests/args.rs` (from the CC-1 inventory at `b324e1dc`, round 2), `crates/zygo-core/tests/client_args.rs` (new), `crates/zygo-workspace/tests/args_spec.rs` (new), `crates/zygo-workspace/tests/args_parity.rs` (new), `crates/zygo-launch/tests/session_args.rs` (new) (CC-7 plan), `crates/zygo-launch/src/claude_code.rs` (`simple_mode`, `bare_env` read `spec().bare_env`; CC-7 review round 2, F1)
**Consumes:** `Agent::spec` (CC-3), `ClientSpec` (CC-3), `inventory` (CC-1), `check-test-edits.sh` (CC-2)
**Produces:** `ClientSpec` concern 7 fields: the flag table, the subcommand rule, the session-flag names, the insertion point of session arguments, the "bare" rule (names: the builder's, K§10); kept unchanged: the signatures of `zygo_workspace::args::{occurrences, flags, has_session_arg}` at `b324e1dc` (the CC-9 adapter rows call them, so CC-7 makes no edit to those calls; CC-1 round 1, F8). CC-7 edits the Claude Code adapter `crates/zygo-launch/src/claude_code.rs` in one place: the bare-mode variable and its rule come from `spec().bare_env` (review rounds 2 and 3); `simple_mode` keeps its signature. Exact (CC-7 plan): `zygo_core::client::{Arity, ArgClass, ArgFlag, BareEnv}`; `ClientSpec` fields `arg_flags: &'static [ArgFlag]`, `cluster_value: for<'a> fn(Option<Arity>, char, &'a str) -> Option<(&'static str, &'a str)>`, `unlisted_takes_value: fn(&str, Option<&str>) -> bool`, `subcommand: for<'a> fn(&'a [String]) -> Option<(usize, &'a str)>`, `session_args_after: Option<&'static str>`, `session_id_flags: &'static [&'static str]`, `events_off: fn(&[String], &dyn Fn() -> Vec<&'static str>) -> bool` (CC-7 review round 1, F2), `bare_env: Option<BareEnv>` with `pub struct BareEnv { pub name: &'static str, pub is_on: fn(Option<&str>) -> bool }` in `zygo_core::client` (CC-7 review round 2, F1); `zygo_workspace::args::subcommand(agent: Agent, args: &[String]) -> Option<(usize, &str)>`, `zygo_workspace::args::session_args_at(agent: Agent, args: &[String]) -> usize`; removed: `zygo_workspace::args::opencode_subcommand`
**Acceptance:** `test -z "$(for f in crates/zygo-workspace/src/args.rs; do test ! -e "$f" || awk 'FNR==1{t=0;a=0} a && /^(pub(\([^)]*\))? )?mod [A-Za-z_][A-Za-z0-9_]* \{/{t=1} {a=0} /^#\[cfg\((test|all\(test, [^"]*\)|all\([^"]*, test\))\)\]/{a=1} !t && !/^[[:space:]]*\/\// && /Agent::(ClaudeCode|OpenCode)/{print FILENAME":"FNR}' "$f"; done)" && cargo test -p zygo-workspace -p zygo-launch -p zygo-core --locked --no-fail-fast && S=$(git show "$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-7.md):scripts/check-test-edits.sh") && printf '%s\n' "$S" | sh -s -- "$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-7.md)" docs/work/phase4/nodes/CC-7.md` → every command exits 0, and `cargo test --workspace --locked --no-fail-fast` is green on ubuntu, macOS and Windows CI The first command (CC-1 round 3 F3): no production line names `Agent::ClaudeCode` or `Agent::OpenCode` in the files whose last production variant-path row at `b324e1dc` is this node's (9 lines there); a production line is a line before the file's test region (the inline `mod <name> {` that directly follows a column-0 `#[cfg(test)]`, `#[cfg(all(test, …))]` or `#[cfg(all(…, test))]`) and not a `//` comment; a file that no longer exists passes. A file that also holds a later node's variant-path rows is checked by that later node (`crates/zygo-launch/src/launcher.rs` CC-9, `crates/zygo/src/cmd/member.rs` and `ws.rs` CC-10).

## Planning notes

- File list: from the K§1 inventory at `bf3726bd` (`args.rs:356-360`, `:402-406`, `:507`, `:595-611`, `:652-656`; `launcher.rs:733-736`). The concern 7 sites in `crates/zygo/src/cmd/member.rs` (`:189`, `:688-691`) are CC-10, which owns that file. Before the plan is written, confirm the list against the CC-1 rows that name CC-7, and add each file a row names.
- The grammar functions take `&[String]` and give indexes or `Vec<String>` (K§6.1.1: no new `zygo-core` dependency). `zygo_workspace::args::opencode_subcommand` (called at `launcher.rs:735`) becomes a descriptor function.
- Signatures kept (CC-1 round 1, F8): `zygo_workspace::args::occurrences(agent: Agent, args: &[String]) -> Vec<Occurrence>`, `flags(agent: Agent, args: &[String]) -> Vec<&'static str>` and `has_session_arg(agent: Agent, args: &[String]) -> bool` (at `b324e1dc`: `args.rs:701`, `:695`, `:586`) keep their signatures. The CC-9 adapter rows call them (`crates/zygo-launch/src/claude_code.rs:90`, `:95`, `:101`, `:701`; `opencode.rs:512`), so CC-7 makes no edit to those calls (it edits only the bare-mode lines of the Claude Code adapter, review rounds 2 and 3); each body reads the descriptor of the `agent` it is given.
- The argument vectors stay equal for both clients (K-D3); `crates/zygo-workspace/tests/args.rs` and `stub_launch` are the proof.

## Test logic edits

None.

## Plan

Parent: 0c61b46401264327a374e2b83da1a3285be491b6

Written when the node starts. Its first line is `Parent: <40-hex>`, the commit this node's layer starts from. Step 1 writes it; this file has no `Parent:` line until step 1.

Planning base: `phase-4` at `4c189602` (2026-11-28; CC-6 merged; the later planning commits change only `docs/`). `git diff --stat b324e1dc 4c189602 -- crates/zygo-workspace/src/args.rs crates/zygo-workspace/tests/args.rs crates/zygo-launch/src/launcher.rs crates/zygo/src/cmd/member.rs crates/zygo-launch/src/claude_code.rs crates/zygo-launch/src/opencode.rs` is empty, so every CC-1 row of this node keeps its base line. Every line number below is at `4c189602`.

Premise results (live code at `4c189602`):

- File list (planning note 1): holds. The 37 CC-1 rows that name CC-7 are in 3 files, each on the Files line: `crates/zygo-launch/src/launcher.rs:805`, `:809`, `:810`; `crates/zygo-workspace/src/args.rs:58`, `:70`, `:188`, `:358`, `:359`, `:402`, `:406`, `:507`, `:593`, `:597`, `:598`, `:602`, `:613`, `:618`, `:620`, `:629`, `:630`, `:650`, `:651`, `:654`, `:655`, `:662`, `:665`, `:676`; `crates/zygo-workspace/tests/args.rs:3`, `:696`, `:697`, `:703`, `:704`, `:708`, `:709`, `:745`, `:836`, `:843`. The Acceptance variant-path check prints 9 lines now (`args.rs:358`, `:359`, `:402`, `:406`, `:507`, `:597`, `:598`, `:654`, `:655`). The `member.rs` concern 7 rows (`:236` bare mode from `CLAUDE_CODE_SIMPLE`, `:759-760` session-id flags of `own_session`) are CC-10's; CC-7 produces the descriptor fields they will read (`bare_env`, `session_id_flags`) and does not change `member.rs`.
- Pure functions (planning note 2, K§6.1.1): drifted in part. The per-client grammar functions need `char` and the table's `Arity`, and CC-6's `hook_output` already takes `&HookReply`; none adds a dependency. K§6.1.1 rewritten (Change log line of 2026-11-28, author's call). `opencode_subcommand` (`args.rs:665-681`) becomes `opencode.rs` `subcommand`, reached through `ClientSpec::subcommand`.
- Kept signatures (planning note 3): hold. `occurrences` `args.rs:701`, `flags` `:695`, `has_session_arg` `:586`; callers `crates/zygo-launch/src/claude_code.rs:12` (import), `:101`, `:701`, `crates/zygo-launch/src/opencode.rs:512`, `crates/zygo/src/cmd/member.rs:762`.
- Equal vectors (planning note 4, K-D3): holds. `crates/zygo-workspace/tests/args.rs` (35 tests) covers each walk path of both clients. Step 2 adds `args_parity.rs` and `session_args.rs`, whose literals are the parent's output (proved by step 3 against a clean export of the parent).
- K§6.1.2 row 7: drifted. Its Replaces column cites the short-cluster value rule (`args.rs:397-417`) and the value rule of a flag the table does not hold (`:652-656`), which its content column did not name; "session-flag names" stood for two lists (the table's session class, AU30, `session_flags`; the session-id flags of `member.rs:759-760`, AU94); the bare rule has an environment part (`member.rs:236`). Row 7 rewritten as final text (Change log line of 2026-11-28, author's call).
- `args.rs:507` (`attached.is_some() || (agent == Agent::ClaudeCode && flag.arity != Arity::None)`): the Claude Code clause changes no result. It is true only for a table letter with a value; when `rest` is not empty, Claude Code's cluster rule already gave `attached` (`:402-403`); when `rest` is empty the letter is the last of the token, so the loop ends anyway, and `ended` is read only at `:513` through `last_unlisted`, which `:492` set to `None` for this table letter. Author's call: the clause is removed, not moved into the descriptor. Proof: `-cr abc` in `args_parity.rs` (the case the clause decides) and the 35 tests of `tests/args.rs`.
- Other branches: `crates/zygo-launch/src/launcher.rs:592`, `:593`, `:608` are concern 6 (CC-9). No other concern 7 site exists outside `member.rs`.

Interfaces (live at `4c189602`):

- Consumes `Agent::spec` (CC-3): `pub const fn spec(self) -> &'static ClientSpec` at `crates/zygo-core/src/client/mod.rs:143`.
- Consumes `ClientSpec` (CC-3 to CC-6): `#[derive(Debug, Clone)] pub struct ClientSpec` at `crates/zygo-core/src/client/mod.rs:55-111`, 27 fields, the last `pub blocks_prompt_while_stopping: bool` (`:110`); each client's value is `pub(super) static SPEC: ClientSpec` (`claude_code.rs:8`, `opencode.rs:7`).
- Consumes `inventory` (CC-1): the 37 rows above.
- Consumes `check-test-edits.sh` (CC-2): `scripts/check-test-edits.sh <parent> <node file>` at the parent, run in the fail-closed form of step 8.
- Kept (`crates/zygo-workspace/src/args.rs`): `pub fn filter(agent: Agent, args: &[String]) -> Filtered`, `pub fn filter_from(agent: Agent, args: &[String], base: &Path) -> Filtered`, `pub fn removable(agent: Agent, args: &[String]) -> Vec<String>`, `pub fn removed_labels(agent: Agent, args: &[String], base: &Path) -> Vec<String>`, `pub fn has_session_arg(agent: Agent, args: &[String]) -> bool`, `pub fn events_off(agent: Agent, args: &[String]) -> bool`, `pub fn is_flag(agent: Agent, token: &str) -> bool`, `pub fn session_flags(agent: Agent) -> Vec<&'static str>`, `pub fn flags(agent: Agent, args: &[String]) -> Vec<&'static str>`, `pub fn occurrences(agent: Agent, args: &[String]) -> Vec<Occurrence>`, `pub fn bypass_flags`, `pub fn has_user_info`; `pub struct Filtered`, `pub struct Occurrence`. Kept (`crates/zygo-launch/src/launcher.rs:797`): `pub fn resume_argv(adapter: &dyn AgentAdapter, args: &[String], id: &str) -> (Vec<String>, std::ops::Range<usize>)`.
- Produces (exact):
  - In `crates/zygo-core/src/client/mod.rs`, after `ClientSpec` (before `SessionText`):
    ```rust
    /// How many value tokens a flag takes, from the pinned `--help` of the client (K§6.1.2 concern 7).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Arity { None, Required, Optional, Variadic }   // variant docs moved from args.rs:12-19

    /// What AU30 does with a flag and its values (K§6.1.2 concern 7).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ArgClass { Keep, Remove, Session, Path, Content, PathOrInline }   // variant docs moved from args.rs:25-38

    /// One flag of a client's argument table (K§6.1.2 concern 7).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ArgFlag {
        /// All names of the flag; the long name is last.
        pub names: &'static [&'static str],
        pub arity: Arity,
        pub class: ArgClass,
    }

    /// One row of an argument table (moved from args.rs:53-55; private to the module, used by the client files).
    const fn flag(names: &'static [&'static str], arity: Arity, class: ArgClass) -> ArgFlag
    ```
  - Appended to `ClientSpec`, after `blocks_prompt_while_stopping`, each with a doc line that ends in `(concern 7)`:
    ```rust
    /// The argument table: each flag that takes a value or that AU30 removes, from the pinned `--help`.
    pub arg_flags: &'static [ArgFlag],
    /// The value that a letter (2nd argument) of a short-flag cluster takes from the text after it in the same token
    /// (3rd argument), with the separator that a kept token writes before the saved value; `None`: no value
    /// from the token, and always `None` for an empty 3rd argument (CC-7 review round 1, F1). The 1st argument is the arity of the letter's table flag, `None` when the table does not hold it.
    pub cluster_value: for<'a> fn(Option<Arity>, char, &'a str) -> Option<(&'static str, &'a str)>,
    /// Whether a flag token that the table does not hold (1st argument; `-<letter>` for the last letter of a short
    /// cluster) takes the next token (2nd argument) as its value.
    pub unlisted_takes_value: fn(&str, Option<&str>) -> bool,
    /// The subcommand in the arguments and its index; `None` when there is none or zygo reads no subcommand of the client.
    pub subcommand: for<'a> fn(&'a [String]) -> Option<(usize, &'a str)>,
    /// The subcommand right after which the session arguments go when it is the subcommand of the arguments; else, and
    /// when `None`, they go first (W§8.3, AU3).
    pub session_args_after: Option<&'static str>,
    /// The long names of the flags whose one value is the session id of the launch (AU94).
    pub session_id_flags: &'static [&'static str],
    /// Whether the client started with the arguments (1st argument) sends no member events (W§7.2
    /// `member.launch.events_off`, AU26); the 2nd argument is the long name of each table flag in the arguments, in
    /// order, by AU30's walk (the "bare" rule).
    pub events_off: fn(&[String], &dyn Fn() -> Vec<&'static str>) -> bool,   // the 2nd argument runs the walk; a rule calls it only when it reads it (CC-7 review round 1, F2)
    /// The environment variable that can turn on the client's bare mode (no member events); `None`: none.
    pub bare_env: Option<BareEnv>,   // BareEnv { name: &'static str, is_on: fn(Option<&str>) -> bool } (CC-7 review round 2, F1)
    ```
  - Values: Claude Code `arg_flags: ARG_FLAGS`, `cluster_value`, `unlisted_takes_value`, `subcommand`, `session_args_after: None`, `session_id_flags: &["--resume", "--session-id"]`, `events_off`, `bare_env: Some(BareEnv { name: "CLAUDE_CODE_SIMPLE", is_on: simple_mode })` (CC-7 review round 2, F1: `simple_mode` is the rule of `crates/zygo-launch/src/claude_code.rs:43-45` on `Option<&str>`); OpenCode `arg_flags: ARG_FLAGS`, `cluster_value`, `unlisted_takes_value`, `subcommand`, `session_args_after: Some("run")`, `session_id_flags: &["--session"]`, `events_off`, `bare_env: None` (each function is the one of its own file).
  - In `crates/zygo-workspace/src/args.rs`: `pub fn subcommand(agent: Agent, args: &[String]) -> Option<(usize, &str)>` and `pub fn session_args_at(agent: Agent, args: &[String]) -> usize`. `pub fn opencode_subcommand` is removed.

Steps (TMPDIR and CARGO_TARGET_DIR for every cargo run: `TMPDIR=/home/kagemartin/.cache/zygo-phase4-tmp CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-phase4-target/CC-7`; a temp folder outside any git checkout, 2026-11-26 Log):

- [x] 1. **Parent line.** When the node starts, insert as the first line under `## Plan` the line `Parent: <40-hex>` = `git merge-base HEAD <layer base branch>`, where the layer base branch is the branch of the open layer directly below this one, or `origin/phase-4` when the stack below is empty (Workflows (2); CC-2 Definitions "Parent"). CC-12's layer is open but shares no file with this node, so the layer branches from `origin/phase-4`. After every merge into the node branch, recompute the line and rewrite it in the merge commit. Check: `sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-7.md` prints exactly one hash, equal to `git merge-base HEAD <layer base branch>`. Commit `docs(work): CC-7 parent`.
- [x] 2. **Tests**, four new files (K-C7 does not check a file that is new in the node). No new test names an `Agent` variant by path (CC-13, CC-14): a client comes from its id.
  - `crates/zygo-core/tests/client_args.rs` (fails first: the types and fields do not exist; the text below is the committed file after CC-7 review rounds 1 and 2):
    ```rust
    use zygo_core::client::{ArgClass, Arity};
    use zygo_core::{Agent, ClientSpec};

    fn spec(id: &str) -> &'static ClientSpec { id.parse::<Agent>().unwrap().spec() }
    fn s(a: &[&str]) -> Vec<String> { a.iter().map(|t| t.to_string()).collect() }
    fn session_class(c: &ClientSpec) -> Vec<&'static str> {
        c.arg_flags.iter().filter(|f| f.class == ArgClass::Session).flat_map(|f| f.names.iter().copied()).collect()
    }
    fn row(c: &ClientSpec, long: &str) -> (Arity, ArgClass) {
        let f = c.arg_flags.iter().find(|f| f.names.last() == Some(&long)).unwrap();
        (f.arity, f.class)
    }

    #[test]
    fn client_specs_hold_the_concern_7_values() {
        let c = spec("claude-code");
        assert_eq!(c.arg_flags.len(), 116);
        assert_eq!(session_class(c), ["-c", "--continue", "-r", "--resume", "--session-id", "--fork-session", "--from-pr", "--cloud", "--teleport", "--remote"]);
        assert_eq!(row(c, "--bare"), (Arity::None, ArgClass::Keep));
        assert_eq!(row(c, "--settings"), (Arity::Required, ArgClass::PathOrInline));
        assert_eq!(row(c, "--mcp-config"), (Arity::Variadic, ArgClass::Content));
        assert_eq!(c.session_args_after, None);
        assert_eq!(c.session_id_flags, ["--resume", "--session-id"]);
        assert_eq!(c.bare_env.map(|b| b.name), Some("CLAUDE_CODE_SIMPLE"));
        let o = spec("opencode");
        assert_eq!(o.arg_flags.len(), 28);
        assert_eq!(session_class(o), ["-c", "--continue", "-s", "--session", "--fork"]);
        assert_eq!(row(o, "--cors"), (Arity::Variadic, ArgClass::Keep));
        assert_eq!(row(o, "--file"), (Arity::Variadic, ArgClass::Remove));
        assert_eq!(o.session_args_after, Some("run"));
        assert_eq!(o.session_id_flags, ["--session"]);
        assert_eq!(o.bare_env.map(|b| b.name), None);
    }

    #[test]
    fn cluster_value_follows_each_parser() {
        let c = spec("claude-code").cluster_value;
        assert_eq!(c(Some(Arity::Optional), 'r', "abc"), Some(("", "abc")));
        assert_eq!(c(Some(Arity::None), 'c', "r"), None);
        assert_eq!(c(None, 'x', "=1"), Some(("", "=1")));
        assert_eq!(c(None, 'x', "1"), None);
        let o = spec("opencode").cluster_value;
        assert_eq!(o(None, 's', "=ses_1"), Some(("=", "ses_1")));
        assert_eq!(o(Some(Arity::Required), 'm', "5"), Some(("", "5")));
        assert_eq!(o(None, 'x', "-"), Some(("", "-")));
        assert_eq!(o(None, 'a', ".x"), Some(("", ".x")));
        assert_eq!(o(None, 'a', "b"), None);
        assert_eq!(o(None, 'a', "b+"), None);
    }

    #[test] // CC-7 review round 1, F1 (round 2, F3: every client): an empty rest gives no value for every arity
    fn cluster_value_of_an_empty_rest_is_none() {
        for agent in Agent::ALL {
            let f = agent.spec().cluster_value;
            for arity in [None, Some(Arity::None), Some(Arity::Required), Some(Arity::Optional), Some(Arity::Variadic)] {
                assert_eq!(f(arity, 'r', ""), None, "{} {arity:?}", agent.spec().id);
            }
        }
    }

    #[test] // CC-7 review round 2, F1: the bare-mode variable and its value rule are the descriptor's
    fn bare_env_holds_the_name_and_the_value_rule() {
        let b = spec("claude-code").bare_env.unwrap();
        assert_eq!(b.name, "CLAUDE_CODE_SIMPLE");
        // Claude Code 2.1.331's rule: lower case, trim, one of 1, true, yes, on
        for v in ["1", "true", "yes", "on", "TRUE", "True", "YES", "On", " yes ", "\tON\n", " 1", "1 "] {
            assert!((b.is_on)(Some(v)), "{v:?}");
        }
        for v in ["false", "no", "off", "2", " 0", "0", "", " ", "y", "1 1", "t", "yes!"] {
            assert!(!(b.is_on)(Some(v)), "{v:?}");
        }
        assert!(!(b.is_on)(None), "unset");
        assert!(spec("opencode").bare_env.is_none());
    }

    #[test]
    fn unlisted_takes_value_follows_each_parser() {
        let c = spec("claude-code").unlisted_takes_value;
        assert!(!c("--foo", Some("bar")));
        assert!(!c("-x", Some("y")));
        let o = spec("opencode").unlisted_takes_value;
        assert!(o("--foo", Some("bar")));
        assert!(o("-ab", Some("c")));
        assert!(o("--pure", Some("true")));
        assert!(!o("--pure", Some("x")));
        assert!(!o("--foo", Some("-b")));
        assert!(!o("--foo=1", Some("bar")));
        assert!(!o("--no-x", Some("y")));
        assert!(!o("--foo", None));
    }

    #[test]
    fn subcommand_and_events_off_follow_each_client() {
        let c = spec("claude-code");
        assert_eq!((c.subcommand)(&s(&["mcp", "list"])), None);
        assert!((c.events_off)(&s(&[]), &|| vec!["--model", "--bare"]));
        assert!(!(c.events_off)(&s(&["--bare"]), &Vec::new));
        let o = spec("opencode");
        assert_eq!((o.subcommand)(&s(&["--print-logs", "run", "x"])), Some((1, "run")));
        assert_eq!((o.subcommand)(&s(&["--log-level", "X", "attach"])), Some((2, "attach")));
        assert_eq!((o.subcommand)(&s(&["--", "run"])), None);
        // CC-7 review round 1, F2: the OpenCode rule reads only the arguments, so it never runs the AU30 walk
        let no_walk = || -> Vec<&'static str> { panic!("the OpenCode events_off rule ran the walk") };
        assert!((o.events_off)(&s(&["--pure"]), &no_walk));
        assert!((o.events_off)(&s(&["attach", "u"]), &no_walk));
        assert!((o.events_off)(&s(&["run", "--attach", "u"]), &no_walk));
        assert!(!(o.events_off)(&s(&["run"]), &no_walk));
        assert!(!(o.events_off)(&s(&["--", "--pure"]), &no_walk));
        assert!(!(o.events_off)(&s(&[]), &no_walk));
        assert!(!(o.events_off)(&s(&[]), &|| vec!["--bare"]));
    }
    ```
  - `crates/zygo-workspace/tests/args_spec.rs` (fails first: the two functions do not exist):
    ```rust
    use zygo_core::Agent;
    use zygo_workspace::args::{session_args_at, subcommand};

    fn agent(id: &str) -> Agent { id.parse().unwrap() }
    fn s(a: &[&str]) -> Vec<String> { a.iter().map(|t| t.to_string()).collect() }

    #[test]
    fn session_args_at_reads_the_descriptor() {
        let o = agent("opencode");
        assert_eq!(session_args_at(o, &s(&["--print-logs", "run", "hi"])), 2);
        assert_eq!(session_args_at(o, &s(&["attach", "u"])), 0);
        assert_eq!(session_args_at(o, &s(&["--log-level", "run", "run"])), 3);
        assert_eq!(session_args_at(o, &s(&["--", "run"])), 0);
        assert_eq!(session_args_at(o, &s(&[])), 0);
        let c = agent("claude-code");
        assert_eq!(session_args_at(c, &s(&["run"])), 0);
        assert_eq!(session_args_at(c, &s(&["--model", "m"])), 0);
    }

    #[test]
    fn subcommand_reads_the_descriptor() {
        assert_eq!(subcommand(agent("opencode"), &s(&["-m", "x", "run", "hi"])), Some((2, "run")));
        assert_eq!(subcommand(agent("opencode"), &s(&["--pure", "true"])), None);
        assert_eq!(subcommand(agent("claude-code"), &s(&["mcp", "list"])), None);
    }
    ```
  - `crates/zygo-workspace/tests/args_parity.rs` (byte equality, K-D3; passes at the parent and after each step). The file text, exactly:
    ```rust
    //! K-D3 for concern 7: the grammar results of both clients equal the parent's, byte for byte. Each expected line is
    //! the output of `render` at the CC-7 parent (the code of `4c189602`).
    use std::path::Path;

    use zygo_core::Agent;
    use zygo_workspace::args::{events_off, filter, flags, has_session_arg, is_flag, occurrences, removable, removed_labels};

    fn render(id: &str, a: &[&str]) -> String {
        let agent: Agent = id.parse().unwrap();
        let args: Vec<String> = a.iter().map(|t| t.to_string()).collect();
        let f = filter(agent, &args);
        let occ: Vec<String> = occurrences(agent, &args).into_iter().map(|o| format!("{} {:?} {:?}", o.name, o.values, o.tokens)).collect();
        let is: Vec<bool> = args.iter().map(|t| is_flag(agent, t)).collect();
        format!(
            "kept={:?} dropped={:?} removed={:?} labels={:?} flags={:?} occ={:?} session={} events_off={} is_flag={:?}",
            f.kept,
            f.dropped_flags,
            removable(agent, &args),
            removed_labels(agent, &args, Path::new("/b")),
            flags(agent, &args),
            occ,
            has_session_arg(agent, &args),
            events_off(agent, &args),
            is
        )
    }

    #[test]
    fn claude_code_grammar_results_equal_the_parent() {
        let cases: &[(&[&str], &str)] = &[
            (&["-rabc", "--model", "m"], r#"kept=["--model", "m"] dropped=[] removed=["-rabc"] labels=["-r"] flags=["--resume", "--model"] occ=["--resume [\"abc\"] 0..1", "--model [\"m\"] 1..3"] session=true events_off=false is_flag=[false, true, false]"#),
            (&["-x=1", "y"], r#"kept=["-x=1"] dropped=[] removed=["y"] labels=["<positional>"] flags=[] occ=[] session=false events_off=false is_flag=[false, false]"#),
            (&["-cr", "abc"], r#"kept=[] dropped=[] removed=["-cr", "abc"] labels=["-c", "-r"] flags=["--continue", "--resume"] occ=["--continue [] 0..1", "--resume [\"abc\"] 0..2"] session=true events_off=false is_flag=[false, false]"#),
            (&["--foo", "bar"], r#"kept=["--foo"] dropped=[] removed=["bar"] labels=["<positional>"] flags=[] occ=[] session=false events_off=false is_flag=[false, false]"#),
            (&["--bare", "--", "--bare"], r#"kept=["--bare"] dropped=[] removed=["--", "--bare"] labels=["--", "<after -->"] flags=["--bare"] occ=["--bare [] 0..1"] session=false events_off=true is_flag=[true, false, true]"#),
            (&["--model", "--bare"], r#"kept=["--model", "--bare"] dropped=[] removed=[] labels=[] flags=["--model"] occ=["--model [\"--bare\"] 0..2"] session=false events_off=false is_flag=[true, true]"#),
            (&["-pc"], r#"kept=[] dropped=[] removed=["-pc"] labels=["-p", "-c"] flags=["--print", "--continue"] occ=["--print [] 0..1", "--continue [] 0..1"] session=true events_off=false is_flag=[false]"#),
            (&["--bare"], r#"kept=["--bare"] dropped=[] removed=[] labels=[] flags=["--bare"] occ=["--bare [] 0..1"] session=false events_off=true is_flag=[true]"#),
        ];
        for (a, want) in cases {
            assert_eq!(render("claude-code", a), *want, "{a:?}");
        }
    }

    #[test]
    fn opencode_grammar_results_equal_the_parent() {
        let cases: &[(&[&str], &str)] = &[
            (&["-m5", "-s=ses_1"], r#"kept=["-m5"] dropped=[] removed=["-s=ses_1"] labels=["-s"] flags=["--model", "--session"] occ=["--model [\"5\"] 0..1", "--session [\"ses_1\"] 1..2"] session=true events_off=false is_flag=[false, true]"#),
            (&["--foo", "bar", "--pure", "true"], r#"kept=["--foo", "bar", "--pure", "true"] dropped=[] removed=[] labels=[] flags=[] occ=[] session=false events_off=true is_flag=[false, false, false, false]"#),
            (&["--print-logs", "run", "--attach", "http://h"], r#"kept=["--print-logs"] dropped=[] removed=["run", "--attach", "http://h"] labels=["<positional>", "--attach"] flags=["--attach"] occ=["--attach [\"http://h\"] 2..4"] session=false events_off=true is_flag=[false, false, true, false]"#),
            (&["--log-level", "X", "attach"], r#"kept=["--log-level", "X"] dropped=[] removed=["attach"] labels=["<positional>"] flags=["--log-level"] occ=["--log-level [\"X\"] 0..2"] session=false events_off=true is_flag=[true, false, false]"#),
            (&["-x-", "run"], r#"kept=["-x-"] dropped=[] removed=["run"] labels=["<positional>"] flags=[] occ=[] session=false events_off=false is_flag=[false, false]"#),
            (&["-ab", "c"], r#"kept=["-ab", "c"] dropped=[] removed=[] labels=[] flags=[] occ=[] session=false events_off=false is_flag=[false, false]"#),
            (&["--pure"], r#"kept=["--pure"] dropped=[] removed=[] labels=[] flags=[] occ=[] session=false events_off=true is_flag=[false]"#),
            (&["run"], r#"kept=[] dropped=[] removed=["run"] labels=["<positional>"] flags=[] occ=[] session=false events_off=false is_flag=[false]"#),
            (&["--no-x", "y"], r#"kept=["--no-x"] dropped=[] removed=["y"] labels=["<positional>"] flags=[] occ=[] session=false events_off=false is_flag=[false, false]"#),
            (&["run", "--attach=u"], r#"kept=[] dropped=[] removed=["run", "--attach=u"] labels=["<positional>", "--attach"] flags=["--attach"] occ=["--attach [\"u\"] 1..2"] session=false events_off=true is_flag=[false, true]"#),
        ];
        for (a, want) in cases {
            assert_eq!(render("opencode", a), *want, "{a:?}");
        }
    }
    ```
  - `crates/zygo-launch/tests/session_args.rs` (byte equality of the insertion point, K-D3; passes at the parent and after each step). The file text, exactly:
    ```rust
    //! K-D3 for concern 7: the session arguments go where the parent put them. Each expected value is the output of
    //! `resume_argv` at the CC-7 parent (the code of `4c189602`).
    use std::path::PathBuf;

    use zygo_launch::claude_code::ClaudeCode;
    use zygo_launch::launcher::resume_argv;
    use zygo_launch::opencode::OpenCode;

    fn s(a: &[&str]) -> Vec<String> {
        a.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn claude_code_session_args_go_first() {
        let cc = ClaudeCode::for_zygo(PathBuf::new());
        assert_eq!(resume_argv(&cc, &s(&["--model", "m"]), "abc"), (s(&["--resume=abc", "--model", "m"]), 0..1));
        assert_eq!(resume_argv(&cc, &s(&["mcp", "list"]), "abc"), (s(&["--resume=abc", "mcp", "list"]), 0..1));
        assert_eq!(resume_argv(&cc, &[], "abc"), (s(&["--resume=abc"]), 0..1));
    }

    #[test]
    fn opencode_session_args_go_after_run_else_first() {
        let oc = OpenCode::new(PathBuf::new());
        let cases: &[(&[&str], &[&str], std::ops::Range<usize>)] = &[
            (&["--print-logs", "run", "hi"], &["--print-logs", "run", "--session=ses_1", "hi"], 2..3),
            (&["attach", "u"], &["--session=ses_1", "attach", "u"], 0..1),
            (&["--log-level", "run", "run"], &["--log-level", "run", "run", "--session=ses_1"], 3..4),
            (&["--", "run"], &["--session=ses_1", "--", "run"], 0..1),
            (&["run"], &["run", "--session=ses_1"], 1..2),
            (&["-m", "x", "run", "hi"], &["-m", "x", "run", "--session=ses_1", "hi"], 3..4),
            (&[], &["--session=ses_1"], 0..1),
        ];
        for (a, want, at) in cases {
            assert_eq!(resume_argv(&oc, &s(a), "ses_1"), (s(want), at.clone()), "{a:?}");
        }
    }
    ```
- [x] 3. **Run, see fail; prove the parity literals.** (a) `cargo test -p zygo-core --test client_args --locked` → fails to compile (`unresolved imports zygo_core::client::ArgClass, zygo_core::client::Arity`; `no field arg_flags on type &ClientSpec`). `cargo test -p zygo-workspace --test args_spec --locked` → fails to compile (`unresolved imports zygo_workspace::args::session_args_at, zygo_workspace::args::subcommand`). (b) Export the parent: `P=$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-7.md)`, `rm -rf /home/kagemartin/.cache/zygo-phase4-tmp/cc7-parent && mkdir /home/kagemartin/.cache/zygo-phase4-tmp/cc7-parent && git archive "$P" | tar -x -C /home/kagemartin/.cache/zygo-phase4-tmp/cc7-parent`, copy `args_parity.rs` into its `crates/zygo-workspace/tests/` and `session_args.rs` into its `crates/zygo-launch/tests/`, and in that folder run `cargo test --locked -p zygo-workspace --test args_parity` and `cargo test --locked -p zygo-launch --test session_args` → 2 passed each (the literals are the parent's real output; the planner ran this at `4c189602`: 2 + 2 passed). (c) In the node checkout the same two commands → 2 passed each. Commit the four files: `test(core,workspace,launch): CC-7 argument grammar tests`.
- [x] 4. **Descriptor (core).** In `crates/zygo-core/src/client/mod.rs` add `Arity`, `ArgClass`, `ArgFlag` and `flag` as in "Produces (exact)", append the eight fields to `ClientSpec`, and name concern 7 in the `ClientSpec` doc comment (`:50-52`: "… concern 5 (MCP tool naming), concern 7 (argument grammar and session flags) and concern 9 …"). In `crates/zygo-core/src/client/claude_code.rs`: import `flag, ArgClass, ArgFlag, Arity` from `super`; set the eight fields (values above); add `const ARG_FLAGS: &[ArgFlag]` = `args.rs:57-185` moved with its doc comment and every comment, `Class::` → `ArgClass::`; add the private functions
  - `fn cluster_value(arity: Option<Arity>, _letter: char, rest: &str) -> Option<(&'static str, &str)>` — the body of `args.rs:402-405` with `match arity { Some(a) => …, None => … }`; doc = the Commander bullet of `args.rs:389-390`;
  - `fn unlisted_takes_value(_token: &str, _after: Option<&str>) -> bool` → `false`; doc = the Claude Code sentence of `args.rs:649-650`;
  - `fn subcommand(_args: &[String]) -> Option<(usize, &str)>` → `None`; doc: zygo reads no Claude Code subcommand;
  - `fn events_off(_args: &[String], flags: &dyn Fn() -> Vec<&'static str>) -> bool` → `flags().contains(&"--bare")` (CC-7 review round 1, F2); doc: `--bare` among the table flags (a flag value and a token after `--` count as nothing).

  In `crates/zygo-core/src/client/opencode.rs`: import `flag, ArgClass, ArgFlag, Arity` from `super`; set the eight fields; move, with their doc comments: `args.rs:187-221` as `const ARG_FLAGS: &[ArgFlag]` (`Class::` → `ArgClass::`), `:611-613` as `const GLOBAL_BOOLEANS`, `:615-624` as `const COMMAND_BOOLEANS`, `:363-383` `fn yargs_number` unchanged, `:626-646` as `fn takes_value(token: &str, after: Option<&str>, booleans: &[&str]) -> bool` (was `opencode_takes_value`), `:659-681` as `fn subcommand(args: &[String]) -> Option<(usize, &str)>` (was `pub fn opencode_subcommand`; it calls `takes_value(…, GLOBAL_BOOLEANS)`); add
  - `fn cluster_value(_arity: Option<Arity>, letter: char, rest: &str) -> Option<(&'static str, &str)>` — the body of `args.rs:407-414`; doc = the OpenCode bullet of `args.rs:391-396`;
  - `fn unlisted_takes_value(token: &str, after: Option<&str>) -> bool` → `takes_value(token, after, COMMAND_BOOLEANS)`;
  - `fn events_off(args: &[String], _flags: &dyn Fn() -> Vec<&'static str>) -> bool` (CC-7 review round 1, F2) — the body of `args.rs:599-606`, calling `subcommand`; doc = the OpenCode sentences of `args.rs:591-594`.

  Every intra-doc link that named a moved item names its new name (`[`takes_value`]`, `[`subcommand`]`, `[`GLOBAL_BOOLEANS`]`, `[`COMMAND_BOOLEANS`]`). Check: `cargo test -p zygo-core --test client_args --locked` → 4 passed; `cargo test -p zygo-core --locked --no-fail-fast` → 0 failed. `args.rs` still compiles unchanged (its tables are still there until step 5). Commit `feat(core): ClientSpec concern 7 fields`.
- [x] 5. **`args.rs` reads the descriptor.** In `crates/zygo-workspace/src/args.rs`: `use zygo_core::client::{ArgClass, ArgFlag, Arity};`. Delete `Arity` and `Class` (`:9-39`), `Flag` and `flag` (`:46-55`), both tables (`:57-221`), `table` (`:356-361`), `yargs_number` (`:363-383`), `OPENCODE_GLOBAL_BOOLEANS`, `OPENCODE_COMMAND_BOOLEANS`, `opencode_takes_value` (`:611-646`), `unlisted_takes_value` (`:648-657`) and `opencode_subcommand` (`:659-681`). `inline_json` (`:41-44`) stays. Rename `Class` → `ArgClass` and `Flag` → `ArgFlag` in the rest. Then:
  - `attached_value` (`:397-417`) keeps its signature with `flag: Option<&ArgFlag>`, keeps the `rest.is_empty()` guard and returns `(agent.spec().cluster_value)(flag.map(|f| f.arity), letter, rest)`; its doc keeps the general sentences of `:385-388` and says the rest is the client's parser (`ClientSpec::cluster_value`);
  - `walk`: `let table = agent.spec().arg_flags;` (`:420`); `:447` and `:514` call `(agent.spec().unlisted_takes_value)(token, …)` and `(agent.spec().unlisted_takes_value)(&format!("-{letter}"), …)`; `:507` becomes `if attached.is_some() {` (author's call, premise results);
  - `pub fn events_off(agent: Agent, args: &[String]) -> bool` (`:595`) → `(agent.spec().events_off)(args, &|| flags(agent, args))` (CC-7 review round 1, F2); doc: by the client's "bare" rule (`ClientSpec::events_off`) with the table flags of `args` by the walk of [`filter`];
  - `is_flag` (`:686`) and `session_flags` (`:691`) read `agent.spec().arg_flags`;
  - add, after `events_off`, `pub fn subcommand(agent: Agent, args: &[String]) -> Option<(usize, &str)>` → `(agent.spec().subcommand)(args)`, and `pub fn session_args_at(agent: Agent, args: &[String]) -> usize` → the index right after `subcommand(agent, args)` when its name equals `agent.spec().session_args_after`, else `0`.

  In `crates/zygo-workspace/tests/args.rs` (CC-1 rows): the import of `:3` names `subcommand` in place of `opencode_subcommand`; each of the 9 calls `opencode_subcommand(&s(` (`:696`, `:697`, `:703`, `:704`, `:708`, `:709`, `:745`, `:836`, `:843`) becomes `subcommand(Agent::OpenCode, &s(`; the comment of `:631` says "OpenCode by its subcommand rule". No literal, test name or attribute changes, so `## Test logic edits` stays `None.` (an entry that clears nothing fails the K-C7 check). Check: `cargo test -p zygo-workspace --locked --no-fail-fast` → 0 failed, among them `args` (35), `args_spec` (2), `args_parity` (2); the Acceptance's first command (the `awk` loop over `args.rs`) prints nothing. Commit `refactor(workspace): argument grammar reads the descriptor`.
- [x] 6. **Insertion point (`launcher.rs`).** `insert_session_args` (`crates/zygo-launch/src/launcher.rs:807-815`) keeps its signature; `let at = zygo_workspace::args::session_args_at(agent, args);` replaces the `match` of `:808-811`; its doc (`:803-806`) says the tokens go at the client's insertion point (`zygo_workspace::args::session_args_at`: right after the descriptor's subcommand, `run` for OpenCode, by the walk that `events_off` uses; FIX-24 diff review round 3, finding 5). Check: `cargo test -p zygo-launch --test session_args --locked` → 2 passed; `cargo test -p zygo-launch --locked --no-fail-fast` → 0 failed (`stub_launch`, `claude_code`, `opencode` among them); `cargo build --workspace --locked` → no warning. Commit `refactor(launch): session arguments at the descriptor's insertion point`.
- [x] 7. **Run, see pass.** `cargo test -p zygo-core -p zygo-workspace -p zygo-launch --locked --no-fail-fast` → 0 failed (the planner's run of this design on a scratch export of `4c189602`: 855 passed, 0 failed, no warning); `client_args` 4, `args_spec` 2, `args_parity` 2, `session_args` 2 passed. `rg -n 'opencode_subcommand|opencode_takes_value|OPENCODE_(GLOBAL|COMMAND)_BOOLEANS|const (CLAUDE_CODE|OPENCODE):' crates` prints only the test names `opencode_subcommand_follows_the_opencode_1_19_6_parser` and `filter_and_opencode_subcommand_share_one_value_rule` in `crates/zygo-workspace/tests/args.rs` (kept: a renamed test is a K-C7 offence) and comments outside this node's files, if any (read each; a comment in this node's files that names a removed item is fixed).
  - Result (code head `5843f9f9`): `cargo test --locked --no-fail-fast -p zygo-core -p zygo-workspace -p zygo-launch` exit 0, 855 passed, 0 failed, 340 ignored, no warning; `client_args` 4, `args_spec` 2, `args_parity` 2, `session_args` 2 passed. The `rg` search prints only the two kept test names in `crates/zygo-workspace/tests/args.rs` (`:692`, `:831`).
- [x] 8. **Acceptance**, the node's Acceptance line unchanged, run alone as one command with the TMPDIR and CARGO_TARGET_DIR above; read its output. Commit every change first: the K-C7 gate refuses an uncommitted tree. It passes when the variant-path check prints nothing for `args.rs`, the `zygo-workspace`, `zygo-launch` and `zygo-core` tests pass, and the K-C7 gate in its fail-closed form, `S=$(git show "<parent>:scripts/check-test-edits.sh") && printf '%s\n' "$S" | sh -s -- "<parent>" docs/work/phase4/nodes/CC-7.md` with `<parent>` from the `Parent:` line, exits 0 (Verification floor). If the sandbox refuses that form, write the script to a temp file (`git show "<parent>:scripts/check-test-edits.sh" > /home/kagemartin/.cache/zygo-phase4-tmp/cc7-check-test-edits.sh`) and run `sh /home/kagemartin/.cache/zygo-phase4-tmp/cc7-check-test-edits.sh <parent> docs/work/phase4/nodes/CC-7.md`. If the gate prints an offence, the edit differs from this plan: make the edit match the plan; do not add an entry that copies the printed delta.
- [x] 9. **Verification.** With the same TMPDIR and CARGO_TARGET_DIR: `cargo test -p zygo-core -p zygo-workspace -p zygo-launch --locked --no-fail-fast` → 0 failed (no `--ignored`: the ignored tests are the timing tests, K-C6); `cargo build --workspace --locked` → no warning; `git status --porcelain` empty. Push; link the layer into the stack (`gh stack link --base phase-4 …`, Workflows (2)); CI `test` on ubuntu, macOS and Windows green on the layer head (it runs `cargo test --workspace`, which covers the `zygo` crate's users of `events_off`, `occurrences` and `resume_argv`: `workspace_member` and the `member.rs` unit tests); review gate (Workflows (1)).
  - Result (step 8, code head `00c99313`): the Acceptance line, run alone with the TMPDIR and CARGO_TARGET_DIR above, exits 0: the variant-path check prints nothing; `cargo test -p zygo-workspace -p zygo-launch -p zygo-core --locked --no-fail-fast` 855 passed, 0 failed, 340 ignored; `check-test-edits: ok (289 units)`. The temp-file form (`git show 0c61b464…:scripts/check-test-edits.sh` to `/home/kagemartin/.cache/zygo-phase4-tmp/cc7-check-test-edits.sh`, then `sh <file> 0c61b464… docs/work/phase4/nodes/CC-7.md`) also prints `check-test-edits: ok (289 units)`.
  - Result (step 9, code head `00c99313`; later commits change only this file): `cargo test --locked --no-fail-fast -p zygo-core -p zygo-workspace -p zygo-launch` exit 0, 855 passed, 0 failed, 340 ignored; `cargo build --workspace --locked` exit 0, no warning; `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked` 121 passed, then `git diff --exit-code docs/conformance.md docs/conformance.json` exit 0; `sh scripts/check-premises.sh` `check-premises: ok (P1 … PO4)` (`N2_FORBIDDEN_NAMES` not set); `sh scripts/test-check-premises.sh` `test-check-premises: ok (251 cases)`; clippy as in the Log; `git status --porcelain` empty before this note. Branch pushed; pull request into `phase-4` opened. Open: stack link, CI on the three surfaces and the review gate (controller).

Review focus for this node: the moved tables are byte-equal to the parent's (`git diff <parent> -- crates/zygo-core/src/client/` shows each table row of `args.rs:57-221` with only `Class::` → `ArgClass::`); `cluster_value` is never called with an empty `rest`; the OpenCode `events_off` reads only `args`, the Claude Code one only the walk's flags.

## Log

- 2026-11-28 (implementation): Parent `0c61b464` (`git merge-base HEAD origin/phase-4`; the stack below is empty).
- 2026-11-28 (implementation): step 3 (b). The sandbox refuses the `git archive "$P" | tar -x` pipe. The export is the same commit by two commands: `git archive -o /home/kagemartin/.cache/zygo-phase4-tmp/cc7-parent.tar 0c61b464…`, then `tar -xf` into `/home/kagemartin/.cache/zygo-phase4-tmp/cc7-parent`. In that folder, with `args_parity.rs` and `session_args.rs` copied in: `cargo test --locked -p zygo-workspace --test args_parity` 2 passed, `cargo test --locked -p zygo-launch --test session_args` 2 passed. Step 3 (a): `client_args` fails to compile (`unresolved imports zygo_core::client::ArgClass, zygo_core::client::Arity`; `no field arg_flags on type &ClientSpec`, 27 errors); `args_spec` fails to compile (`unresolved imports zygo_workspace::args::session_args_at, zygo_workspace::args::subcommand`). Step 3 (c): 2 + 2 passed in the node checkout.
- 2026-11-28 (implementation, author's call): `cargo clippy --no-deps` flags `ClientSpec::cluster_value` (`clippy::type_complexity`). The field keeps the exact type of the plan; `#[allow(clippy::type_complexity)]` is on the field (precedent: `crates/zygo-workspace/src/down.rs:188`). A `type` alias would add a public name that "Produces (exact)" does not hold.
- 2026-11-28 (implementation): `cargo clippy -p zygo-core -p zygo-workspace -p zygo-launch --no-deps --all-targets --locked --keep-going -- -D warnings` fails at the parent (clean export of `0c61b464`) on lines this node does not change: `zygo-core/tests/conformance.rs:1265` (`manual_is_multiple_of`), `zygo-workspace/tests/up_definition.rs:1123` (`clone_on_copy`), `zygo-launch/src/launcher.rs:950` (`large_enum_variant`, `enum Pinned`; `:947` after this node), and, when those are allowed, `zygo-launch/tests/claude_code.rs:540` (`assertions_on_constants`). With exactly those four lints allowed, clippy on the node head exits 0, so no fault is in a changed line. Not fixed here (outside the node's lines).
- 2026-11-28 review round 1, F1 (fixed, `f0ec25da` test, `aca9db2f` fix): the doc of `ClientSpec::cluster_value` said the 3rd argument is never empty, but nothing enforced it. Claude Code gave `Some(("", ""))` for `(Some(Arity::Required), 'r', "")`; OpenCode gave `None`. Test first: `client_args.rs` `cluster_value_of_an_empty_rest_is_none` (each client, each arity, `rest` empty → `None`) failed on `claude-code Some(Required)` (`left: Some(("", ""))`, `right: None`). Fix: Claude Code `cluster_value` returns `None` for an empty `rest`; the field doc says "always `None` for an empty 3rd argument". `args.rs` `attached_value` keeps its `rest.is_empty()` guard (plan step 5), so the walk calls no client function with an empty `rest`; no walk result changes (`args_parity` 2 passed, `tests/args.rs` 35 passed).
- 2026-11-28 review round 1, F2 (fixed, `e6d56420` test, `6a63e3ef` fix): `args::events_off` ran the AU30 walk (`flags`) for OpenCode, whose rule does not read it; the parent did not run that walk. Fix, the smallest typed form: the field is `events_off: fn(&[String], &dyn Fn() -> Vec<&'static str>) -> bool`; `args::events_off` passes `&|| flags(agent, args)`; Claude Code calls it (`flags().contains(&"--bare")`), OpenCode does not. Plan text (Produces line, the field block, the two `events_off` bullets) changed to the new type (author's call: the review finding changes the interface). Proof that no OpenCode call reaches `flags`: test first, `client_args.rs` `subcommand_and_events_off_follow_each_client` gives the OpenCode rule a closure that panics when called (`no_walk`) for each of its 6 argument cases; before the fix it failed to compile (9 × E0308, the old `&[&str]` type), after the fix it passes, so the OpenCode rule never calls the walk. Results unchanged: `args_parity` 2, `args_spec` 2, `tests/args.rs` 35, `session_args` 2 passed.
- 2026-11-28 review round 1 checks (code head `a3324857`; later commits change only this file): the Acceptance line exits 0 (variant-path check prints nothing; `zygo-workspace`, `zygo-launch`, `zygo-core` tests 856 passed, 0 failed, 340 ignored; `check-test-edits: ok (289 units)`); `cargo test --locked --no-fail-fast -p zygo-core -p zygo-workspace -p zygo-launch` 856 passed, 0 failed, 340 ignored, no warning; `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked` 121 passed, then `git diff --exit-code docs/conformance.md docs/conformance.json` exit 0; K-C7 gate, temp-file form against `0c61b464`, `check-test-edits: ok (289 units)`; `cargo clippy -p zygo-core -p zygo-workspace -p zygo-launch --no-deps --all-targets -- -D warnings` with the four lints of the parent faults allowed exits 0.
- 2026-11-28 review round 2, F1 (fixed, `c95b0052` test, `2b3b292b` fix): `ClientSpec::bare_env` held only the variable name; the value rule and a second copy of the name stayed in the Claude Code adapter (`crates/zygo-launch/src/claude_code.rs:43-45`, `:50`). Now `bare_env: Option<BareEnv>` with `pub struct BareEnv { pub name: &'static str, pub is_on: fn(Option<&str>) -> bool }` (`zygo_core::client`, `Debug, Clone, Copy`); Claude Code's value is `BareEnv { name: "CLAUDE_CODE_SIMPLE", is_on: simple_mode }`, the rule moved from the adapter (lower case, trim, one of `1`, `true`, `yes`, `on`). The adapter reads both from `Agent::ClaudeCode.spec().bare_env` in one helper (`bare_rule`): `simple_mode(Option<&OsStr>)` keeps its signature (called by `member.rs:236` and `tests/claude_code.rs`) and gives `is_on` the UTF-8 value (a value that is not UTF-8 is `None`, not bare mode, as before); `bare_env(ctx)` reads the variable `name` from the child environment. The two user-visible texts that name the variable (`PT_BARE_ENV`, the `degraded: CLAUDE_CODE_SIMPLE` log line) are kept as typed: they are output text, as `PT_BARE` names `--bare` (author's call). Test first: `client_args.rs` `bare_env_holds_the_name_and_the_value_rule` (12 on values with case and whitespace forms, 12 off values, unset, OpenCode none) failed to compile (6 × E0609 on `&str`); it passes after the fix. `member.rs:236` is not changed (CC-10). Behavior: `tests/claude_code.rs` 64 passed (among them `simple_mode_is_claude_codes_rule` and the `CLAUDE_CODE_SIMPLE` log and refusal tests). Files line: `crates/zygo-launch/src/claude_code.rs` added.
- 2026-11-28 review round 2, F2 (fixed): K§6.1.1 (`docs/specs/2026-11-25-client-model-design.md`) now names `Option<&str>`, `Vec<&'static str>`, the `&dyn Fn() -> Vec<&'static str>` callback and `BareEnv`; K§6.1.2 row 7 names the bare-mode value rule and the adapter site `crates/zygo-launch/src/claude_code.rs:43-50`; one Change log line (2026-11-28, last line, date order kept). This file's Produces line, the field block, the values bullet, the `args.rs` `events_off` bullet and the `client_args.rs` block of step 2 now hold the final types and text.
- 2026-11-28 review round 2, F3 (fixed, `c95b0052`): `cluster_value_of_an_empty_rest_is_none` loops over `Agent::ALL` and calls each `agent.spec()`.
- 2026-11-28 review round 2, F4 (routed to CC-10): `own_session` (`crates/zygo/src/cmd/member.rs:759-762`) keeps its own session-id flag lists and `:236` its own bare check. CC-10's contract named neither, so `docs/work/phase4/nodes/CC-10.md` now consumes `session_id_flags` (CC-7) and `bare_env` (CC-7) (the validator form: the produced field names) and has one planning note that says `own_session` reads `spec().session_id_flags` and `:236` reads `spec().bare_env`. `work_graph.py check docs/work/phase4/graph.md`: ok.
- 2026-11-28 review round 2, F5 (rejected): the table lengths (116, 28) in `client_args.rs` state the values; `args_parity.rs` proves the grammar results equal to the parent's output (step 3 (b): 2 passed on a clean `git archive` export of `0c61b464`). Two reviews showed by table diff that both tables equal the parent's rows, one of them after the `Class::` → `ArgClass::` rename; review round 1 compared 130,230 argument vectors per client and round 2 about 49,700, all byte-equal to the parent. No further test is added.
- 2026-11-28 review round 2 checks (code head `79dd28f0`; later commits change only this file): the Acceptance line exits 0 (variant-path check prints nothing; `zygo-workspace`, `zygo-launch`, `zygo-core` tests 857 passed, 0 failed, 340 ignored; `check-test-edits: ok (289 units)`); `cargo test --locked --no-fail-fast -p zygo-core -p zygo-workspace -p zygo-launch` 857 passed, 0 failed, 340 ignored, no warning; `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked` 121 passed, then `git diff --exit-code docs/conformance.md docs/conformance.json` exit 0; `sh scripts/check-premises.sh` `check-premises: ok (P1 … PO4)` (`N2_FORBIDDEN_NAMES` not set); K-C7 gate, temp-file form against `0c61b464`, `check-test-edits: ok (289 units)`; `work_graph.py check docs/work/phase4/graph.md` ok; `cargo clippy -p zygo-core -p zygo-workspace -p zygo-launch --no-deps --all-targets -- -D warnings` with the four lints of the parent faults allowed exits 0. Extra evidence: `cargo test -p zygo --locked --no-fail-fast --test workspace_member` 3 passed, 0 failed, 51 ignored; its two `CLAUDE_CODE_SIMPLE` tests are `#[ignore]` timing tests (tmux e2e, K-C6), so CI and the operator's local run cover them, not this run.
- 2026-11-28 review round 3, F1 (fixed, `83a31da3`): `crates/zygo-launch/src/claude_code.rs` held `CLAUDE_CODE_SIMPLE` as a literal in `PT_BARE_ENV` (`:20`) and in the `degraded: CLAUDE_CODE_SIMPLE` log line (`:659`). Both texts now take the name from the descriptor: `bare_env(ctx)` gives `Option<&'static str>` (the variable name of `spec().bare_env` when bare mode is on), the log line is `format!("degraded: {name}")`, and the refusal is `pt_bare_env(name)` (`format!("--passthrough does not work with {name}: bare mode reads only API keys")`; the `PT_BARE_ENV` constant is removed). The output bytes are the same: existing tests pin both texts and pass unchanged (`tests/claude_code.rs` `bare_mode_from_the_environment_is_refused_with_passthrough_and_logged`: `Some(PT_BARE_ENV)` with its own copy of the text at `:1376`, and `log.contains("degraded: CLAUDE_CODE_SIMPLE")`; 64 passed), so no new test file is needed. Spec row 7 Replaces cites `crates/zygo-launch/src/claude_code.rs:20`, `:43-50`, `:652`, `:680` (at `4c189602`).
- 2026-11-28 review round 3, F2 (fixed): `docs/work/phase4/nodes/CC-9.md` has a planning note for the row `crates/zygo-launch/src/claude_code.rs:41` (`Agent::ClaudeCode.spec().bare_env` in `bare_rule`), and its Acceptance count text says "13 lines there; 12 after CC-7" (measured with the Acceptance `awk` over CC-9's four files: 13 at `0c61b464`, 12 at `83a31da3`: CC-7 removes `launcher.rs:809-810` and adds `claude_code.rs:41`). This file's Produces line and planning note 3 now say that CC-7 edits the Claude Code adapter's bare-mode lines and no call of `occurrences`, `flags` or `has_session_arg`. `work_graph.py check docs/work/phase4/graph.md`: ok.
- 2026-11-28 review round 3, F3 (known limit recorded; no behavior change): `BareEnv::is_on` for Claude Code (`simple_mode` in `crates/zygo-core/src/client/claude_code.rs`) trims Rust Unicode `White_Space`; Claude Code 2.1.331 trims with JavaScript `String.prototype.trim`. They differ only on rare characters (U+FEFF is trimmed only by JavaScript, U+0085 only by Rust). The parent's adapter rule had the same difference, and CC-7 changes no behavior, so the code is kept; the doc comment of `simple_mode` states the difference, spec row 7 has one sentence on it, and the 2026-11-28 Change log line of the CC-7 review rounds records it, so a later node can align it.
- 2026-11-28 review round 3, F4 (rejected): `session_id_flags` has no production reader until CC-10, which replaces the lists at `crates/zygo/src/cmd/member.rs:759-760` (routed there in review round 2, F4; CC-10 consumes `session_id_flags` (CC-7)). The values are pinned by `client_args.rs` (`["--resume", "--session-id"]`, `["--session"]`), the grammar tables by `args_parity.rs` against the parent's output and by the table diffs of three reviews. No reader is added in CC-7, which does not own `member.rs`.
- 2026-11-28 review round 3, F5 (fixed): K§6.1.1 lists `usize` and `bool` among the types the pure functions give, and names `BareEnv` as a descriptor field type (a value paired with one such function), not among the types the functions take and give. Merged into the 2026-11-28 Change log line of the CC-7 review rounds (now R1 F2, R2 F1 and F2, R3 F1, F3 and F5); no new line.
- 2026-11-28 review round 3 checks (code head `d6869d0c`; later commits change only this file): the Acceptance line exits 0 (variant-path check prints nothing; `zygo-workspace`, `zygo-launch`, `zygo-core` tests 857 passed, 0 failed, 340 ignored; `check-test-edits: ok (289 units)`); `cargo test --locked --no-fail-fast -p zygo-core -p zygo-workspace -p zygo-launch` 857 passed, 0 failed, 340 ignored, no warning; `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked` 121 passed, then `git diff --exit-code docs/conformance.md docs/conformance.json` exit 0; `sh scripts/check-premises.sh` `check-premises: ok (P1 … PO4)` (`N2_FORBIDDEN_NAMES` not set); `work_graph.py check docs/work/phase4/graph.md` ok; K-C7 gate, temp-file form against `0c61b464`, `check-test-edits: ok (289 units)`; `cargo clippy -p zygo-core -p zygo-workspace -p zygo-launch --no-deps --all-targets -- -D warnings` with the four lints of the parent faults allowed exits 0.
