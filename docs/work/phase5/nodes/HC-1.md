# HC-1 — `tools/list` golden files for each client and each session kind

**Spec:** host-contract-design HC§6.10 (the `tools/list` row, the table of session kinds, `ZYGO_BLESS`), HC§10 (stub session directories, the mask), HC-C1, HC-C5, HC-G5, HC-D13; acceptance items 1, 3, 4; roadmap row P5-29 (fixtures)
**Files:** `crates/zygo-mcp/tests/tools_list_golden.rs`, `crates/zygo-mcp/tests/session_kinds/mod.rs`, `crates/zygo-mcp/tests/golden/tools_list/claude-code/no-session.json`, `crates/zygo-mcp/tests/golden/tools_list/claude-code/plain.json`, `crates/zygo-mcp/tests/golden/tools_list/claude-code/member.json`, `crates/zygo-mcp/tests/golden/tools_list/claude-code/direct.json`, `crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-results.json`, `crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-work_units.json`, `crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-compact_tool.json`, `crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-workspace_tool.json`, `crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-mail.json`, `crates/zygo-mcp/tests/golden/tools_list/opencode/no-session.json`, `crates/zygo-mcp/tests/golden/tools_list/opencode/plain.json`, `crates/zygo-mcp/tests/golden/tools_list/opencode/member.json`, `crates/zygo-mcp/tests/golden/tools_list/opencode/direct.json`, `crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-results.json`, `crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-work_units.json`, `crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-compact_tool.json`, `crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-workspace_tool.json`, `crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-mail.json`
**Consumes:** —
**Produces:** `session_kinds::KINDS: [&str; 9]` (`no-session`, `plain`, `member`, `direct`, `member-no-results`, `member-no-work_units`, `member-no-compact_tool`, `member-no-workspace_tool`, `member-no-mail`), `session_kinds::Session { paths: Paths, features: zygo_config::Features, session_dir: Option<SessionDir> }`, `session_kinds::make(kind: &str, agent: Agent, root: &Path) -> Session` (writes the config file and, for a kind with a session, the session directory with its `view.json`; a key has the same value in the config and in the view), `session_kinds::golden_path(agent: Agent, kind: &str) -> PathBuf`, `session_kinds::golden_names(agent: Agent, kind: &str) -> Vec<String>` (the tool names of the stored golden, in its order), `session_kinds::set_env(root: &Path)` (sets `HOME` and `ZYGO_CONFIG` for the config of `root`; a target calls it one time, from one test, before it builds a kind; added in round 2), `tools_list_golden::tools_list_matches_the_goldens()`, `tools_list_golden::a_changed_byte_fails_the_compare()`, `tools_list_golden::bless_writes_the_golden_again()`
**Acceptance:** `cargo test --locked -p zygo-mcp --test tools_list_golden` → the three tests named in Produces run and pass (0 tests run is a fail); `tools_list_matches_the_goldens` compares, byte for byte, the pretty-printed full `tools/list` result of each client of `Agent::ALL` and each of the 9 kinds with its stored file, and fails on a missing file and on a file under `golden/tools_list/` that no client and kind names; the diff of the node holds no path under `crates/*/src`
**Premises:** a value of a `tools/list` result changes with the machine or the version (a path, a version number): no → the stored file holds the raw bytes; yes → the test puts a placeholder in its place before the compare, in the form of `crates/zygo-launch/tests/claude_code.rs:204-214` (HC§10). A tool reads its config or its paths from the process environment and not from the `McpCtx` (the mail tools, `crates/zygo-mcp/src/tools/mail.rs:52-54`; the read-back writer, `crates/zygo-mcp/src/tools/results.rs:53`): no → each kind passes its own values; yes → the test target sets the environment in one place and builds the kinds one after the other in one test function, so that no two kinds share a process environment at one time. A kind cannot be made without a change under `crates/*/src`: not the case → done; the case → the node makes the kind through the public entries that exist (`McpCtx::resolve_with`, `tools::build`, `server::serve`) and changes no source file (item 4); the executor cannot run `cargo test` → the default is that the node is not done.

## Test logic edits

- fixture crates/zygo-mcp/tests/golden/tools_list/claude-code/direct.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-compact_tool.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-mail.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-results.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-work_units.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-workspace_tool.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/claude-code/member.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/claude-code/no-session.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/claude-code/plain.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/opencode/direct.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-compact_tool.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-mail.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-results.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-work_units.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-workspace_tool.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/opencode/member.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/opencode/no-session.json — new golden of HC§6.10
- fixture crates/zygo-mcp/tests/golden/tools_list/opencode/plain.json — new golden of HC§6.10

## Plan

Parent: c3b32a4a15b0eb990e62d6f0c04c7317b4be3507

### Facts of the live code (read at planning)

- `zygo_mcp::McpCtx::resolve_with(agent: Agent, paths: &Paths, repo: Option<PathBuf>, session_dir: Option<SessionDir>, warn: &mut dyn Write) -> anyhow::Result<McpCtx>` (`crates/zygo-mcp/src/tool.rs:59-89`) loads the config of `paths.config_file`. The view gives `results`, `compact_tool`, `work_units` (`:71-73`). `workspace_tool` and `mail` come from the config only.
- `zygo_mcp::tools::build(ctx: &McpCtx) -> anyhow::Result<Vec<Box<dyn Tool>>>` (`crates/zygo-mcp/src/tools/mod.rs:9`). The order of `build_with` (`:19-30`) is: `compact`; `result_view`, `result_search`, `result_tree`; `work_begin`, `work_verdict`; `workspace_down`; `mail_send`, `mail_read`, `mail_list`.
- The gates: `compact` needs `agent.spec().lists_compact_tool` (true for `claude-code`, false for `opencode`) and `features.compact_tool` (`mod.rs:20`). The result tools and the work tools need a session directory (`results.rs:52`, `work.rs:20`). `workspace_down` needs `features.workspace_tool`, a view with a member marker and `direct == false` (`workspace_down.rs:39-48`). The mail tools need `features.mail`, a view with `mail == true` and a member marker (`mail.rs:97-106`), and a config that loads from `Paths::from_env()` (`mail.rs:51-54`). For a direct member each mail description ends with `mail::NO_WAKE`, else with `mail::NO_POLL` (`mail.rs:247-250`).
- `zygo_mcp::server::serve<R: BufRead, W: Write>(agent: Agent, tools: &[Box<dyn Tool>], input: R, out: W) -> anyhow::Result<()>` (`crates/zygo-mcp/src/server.rs:69`) answers `tools/list` with `{"tools": [...]}` (`:123`).
- `zygo-core` enables the `preserve_order` feature of `serde_json` in each build (`crates/zygo-core/Cargo.toml:11-12`). Thus the key order of the pretty text is the order of the code: `name`, `description`, `inputSchema`.
- `Paths::from_env()` reads `HOME` and `ZYGO_CONFIG` on unix (`crates/zygo-core/src/paths.rs:44-49`).
- No tool definition holds a path or a version: each name, description and schema is a constant (`compact.rs:5-11`, `results.rs:102-157`, `work.rs:54-72`, `:182-187`, `workspace_down.rs:21`, `:92-98`, `mail.rs:257-330`).

### Produces (copied from the contract)

- `session_kinds::KINDS: [&str; 9]` (`no-session`, `plain`, `member`, `direct`, `member-no-results`, `member-no-work_units`, `member-no-compact_tool`, `member-no-workspace_tool`, `member-no-mail`)
- `session_kinds::Session { paths: Paths, features: zygo_config::Features, session_dir: Option<SessionDir> }`
- `session_kinds::make(kind: &str, agent: Agent, root: &Path) -> Session` (writes the config file and, for a kind with a session, the session directory with its `view.json`; a key has the same value in the config and in the view)
- `session_kinds::golden_path(agent: Agent, kind: &str) -> PathBuf`
- `session_kinds::golden_names(agent: Agent, kind: &str) -> Vec<String>` (the tool names of the stored golden, in its order)
- `session_kinds::set_env(root: &Path)` (sets `HOME` and `ZYGO_CONFIG` for the config of `root`; a target calls it one time, from one test, before it builds a kind; added in round 2)
- `tools_list_golden::tools_list_matches_the_goldens()`, `tools_list_golden::a_changed_byte_fails_the_compare()`, `tools_list_golden::bless_writes_the_golden_again()`

### Premises: the check and the steps for each outcome

- **A value changes with the machine or the version.** Check: steps 9 and 10. Expected outcome: no. Then each stored file holds the raw bytes. Outcome yes (step 9 or 10 finds a value): do not commit the golden. Add to `rendered` (step 4) one `.replace(<value>, "<PLACEHOLDER>")` for each value, with the JSON escape of `crates/zygo-launch/tests/claude_code.rs:198-202`, bless again, and report the value to the lead.
- **A tool reads the process environment.** Decided at planning: yes (`mail.rs:51-54`; also `results.rs:53`, `work.rs:23`, `workspace_down.rs:50` for paths that `tools/list` does not show). Thus `set_env` (step 4) is the one place that sets the environment, and only `tools_list_matches_the_goldens` calls it, one time, before it builds the kinds one after the other with one root.
- **A kind cannot be made without a change under `crates/*/src`.** Check: step 8 (the names of each kind against the table of step 5). Expected outcome: not the case. Outcome the case: stop, change no source file, report the kind and the two name lists to the lead.
- **The executor cannot run `cargo test`.** Then the node is not done. Stop and report.

### Steps

- [x] 1. Create `crates/zygo-mcp/tests/session_kinds/mod.rs`. First line: `#![allow(dead_code)]` (a later test target uses a part of the module). Imports: `std::path::{Path, PathBuf}`, `zygo_config::Features`, `zygo_core::paths::Paths`, `zygo_core::session_dir::SessionDir`, `zygo_core::session_view::{Member, SessionView, ViewWorkspace}`, `zygo_core::Agent`. Items:

  ```rust
  pub const KINDS: [&str; 9] = [
      "no-session", "plain", "member", "direct", "member-no-results", "member-no-work_units",
      "member-no-compact_tool", "member-no-workspace_tool", "member-no-mail",
  ];
  pub struct Session {
      pub paths: Paths,
      pub features: Features,
      pub session_dir: Option<SessionDir>,
  }
  pub fn make(kind: &str, agent: Agent, root: &Path) -> Session;
  pub fn golden_path(agent: Agent, kind: &str) -> PathBuf;
  pub fn golden_names(agent: Agent, kind: &str) -> Vec<String>;
  ```

  `make`, exact values:
  - A `kind` that is not in `KINDS`: `panic!("unknown session kind {kind}")`.
  - `features`: `no-session` and `plain`: `Features::default()`. Each other kind: `Features { workspace_tool: true, ..Features::default() }`; for `member-no-<key>`, the field `<key>` is then set to `false` (`results`, `work_units`, `compact_tool`, `workspace_tool`, `mail`).
  - `paths`: the literal of `crates/zygo-mcp/tests/mcp_server.rs:413-425` with `root` (`config_file: root.join("config.toml")`, `cache_dir: root.join("cache")`, `data_dir: root.join("data")`, `sessions_dir: root.join("cache/sessions")`, `marketplaces_dir: root.join("cache/marketplaces")`, `plugin_store: root.join("data/plugins")`, `approvals_file: root.join("data/approvals.toml")`, `usage_db: root.join("data/usage.db")`).
  - The config file `root/config.toml`: the empty text for `no-session` and `plain`. For each other kind: `format!("[features]\nresults = {}\nwork_units = {}\ncompact_tool = {}\nworkspace_tool = {}\nmail = {}\n", ...)` with the five values of `features`.
  - The session directory: first remove `root/session` when it exists (`make` is called many times with one root). `no-session`: `session_dir` is `None`. Each other kind: `SessionDir::new(root.join("session"))`, `.create().unwrap()`, then save this view with `SessionView::save`:

    ```rust
    SessionView {
        session: "s".into(),
        agent,
        main_role: "lead".into(),
        results: features.results,
        work_units: features.work_units,
        compact_tool: features.compact_tool,
        mail: features.mail,
        workspace, // `None` for `plain`
        ..Default::default()
    }
    // each kind but `plain`:
    Some(ViewWorkspace {
        member: Member { ws_id: "0123456789abcdef".into(), pane: "kabcdefgh".into(), direct: kind == "direct", ..Default::default() },
        ..Default::default()
    })
    ```

    The view has no `workspace_tool` field; that key is in the config only.
  - `golden_path`: `Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/tools_list").join(agent.as_str()).join(format!("{kind}.json"))`.
  - `golden_names`: read `golden_path(agent, kind)`, parse it as `serde_json::Value`, return `v["tools"]` as an array, each `["name"]` as a `String`, in the stored order. Each failure is an `unwrap` or `expect` (a missing file is a test failure).

  Result: the file exists. It compiles in step 3.

- [x] 2. Create `crates/zygo-mcp/tests/tools_list_golden.rs` with `mod session_kinds;` and the two tests of the compare logic. `problems` is a stub at this step: its body is `Vec::new()`.

  ```rust
  /// The faults of the stored files under `root` against `got`, one line for each fault. `bless` writes each named
  /// file again; it never deletes a file. A line names the file as `<client id>/<kind>.json`.
  fn problems(root: &Path, got: &[(Agent, &'static str, String)], bless: bool) -> Vec<String>;

  fn sample() -> Vec<(Agent, &'static str, String)> {
      Agent::ALL.into_iter().flat_map(|a| KINDS.into_iter().map(move |k| (a, k, format!("{{\"k\": \"{a}/{k}\"}}\n")))).collect()
  }
  const NONE: Vec<String> = Vec::new();

  #[test]
  fn a_changed_byte_fails_the_compare() {
      let got = sample();
      let d = tempfile::tempdir().unwrap();
      let missing = problems(d.path(), &got, false);
      assert_eq!(missing.len(), got.len());
      assert_eq!(missing[0], "claude-code/no-session.json: missing");
      assert!(!d.path().join("claude-code").exists()); // no write without bless
      assert_eq!(problems(d.path(), &got, true), NONE);
      assert_eq!(problems(d.path(), &got, false), NONE);
      let f = d.path().join("opencode").join("direct.json");
      let good = std::fs::read(&f).unwrap();
      let mut bad = good.clone();
      bad[0] ^= 1;
      std::fs::write(&f, &bad).unwrap();
      assert_eq!(problems(d.path(), &got, false), ["opencode/direct.json: differs from the tools/list result"]);
      assert_eq!(std::fs::read(&f).unwrap(), bad);
      std::fs::remove_file(&f).unwrap();
      assert_eq!(problems(d.path(), &got, false), ["opencode/direct.json: missing"]);
      std::fs::write(&f, &good).unwrap();
      std::fs::write(d.path().join("opencode").join("extra.json"), b"{}").unwrap();
      std::fs::create_dir(d.path().join("other")).unwrap();
      std::fs::write(d.path().join("other").join("plain.json"), b"{}").unwrap();
      assert_eq!(
          problems(d.path(), &got, false),
          ["opencode/extra.json: no client and kind names this file", "other/plain.json: no client and kind names this file"]
      );
  }

  #[test]
  fn bless_writes_the_golden_again() {
      let got = sample();
      let d = tempfile::tempdir().unwrap();
      assert_eq!(problems(d.path(), &got, true), NONE);
      for (a, k, text) in &got {
          assert_eq!(std::fs::read(d.path().join(a.as_str()).join(format!("{k}.json"))).unwrap(), text.as_bytes(), "{a}/{k}");
      }
      let f = d.path().join("claude-code").join("member.json");
      std::fs::write(&f, b"x").unwrap();
      assert_eq!(problems(d.path(), &got, true), NONE);
      assert_eq!(std::fs::read_to_string(&f).unwrap(), "{\"k\": \"claude-code/member\"}\n");
      let extra = d.path().join("claude-code").join("extra.json");
      std::fs::write(&extra, b"{}").unwrap();
      assert_eq!(problems(d.path(), &got, true), ["claude-code/extra.json: no client and kind names this file"]);
      assert!(extra.exists());
  }
  ```

  These two tests read no environment variable and no file of the repository.

- [x] 3. Red step for the compare logic. Run `cargo test --locked -p zygo-mcp --test tools_list_golden`. Pass means: the target compiles, and `a_changed_byte_fails_the_compare` fails at its first `assert_eq!` (left `0`, right `18`). `bless_writes_the_golden_again` fails too (no file).

- [x] 4. Write the body of `problems` and the helpers, in `tools_list_golden.rs`:
  - `problems`: for each `(agent, kind, text)` of `got`, in order, the file is `root.join(agent.as_str()).join(format!("{kind}.json"))` and its name in a line is `format!("{agent}/{kind}.json")`. With `bless`: create the parent directory and write `text` (no line for this file). Without `bless`: the file cannot be read → `"<name>: missing"`; `std::fs::read` bytes differ from `text.as_bytes()` → `"<name>: differs from the tools/list result"`. Then walk `root` to each depth (a `root` that does not exist has no entry). For each file whose path below `root`, with the parts joined by `/`, is not a name of `got`: `"<path>: no client and kind names this file"`. These lines come after the others, sorted.
  - The one place that sets the environment:

    ```rust
    /// The one place of this target that sets the process environment. `mail::tools` loads the config of
    /// `Paths::from_env()` and not that of the `McpCtx` (crates/zygo-mcp/src/tools/mail.rs:51-54).
    fn set_env(root: &Path) {
        // SAFETY: only `tools_list_matches_the_goldens` calls this, one time, before it builds a kind. The other
        // tests of this target read no variable that it sets.
        unsafe {
            std::env::set_var("HOME", root);
            std::env::set_var("ZYGO_CONFIG", root.join("config.toml"));
        }
    }
    ```

  - The render through the public entries:

    ```rust
    /// The full `tools/list` result of the session, pretty-printed, with one newline at the end.
    fn rendered(agent: Agent, s: &Session) -> String {
        let mut warn = Vec::new();
        let ctx = McpCtx::resolve_with(agent, &s.paths, None, s.session_dir.clone(), &mut warn).unwrap();
        assert_eq!(String::from_utf8(warn).unwrap(), "");
        assert_eq!(ctx.features, s.features); // the config and the view hold the same values
        let tools = zygo_mcp::tools::build(&ctx).unwrap();
        let mut out = Vec::new();
        zygo_mcp::server::serve(agent, &tools, &b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n"[..], &mut out).unwrap();
        let reply: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(reply["id"], 1);
        format!("{}\n", serde_json::to_string_pretty(&reply["result"]).unwrap())
    }
    ```

  Run `cargo test --locked -p zygo-mcp --test tools_list_golden`. Pass means: `2 passed; 0 failed`.

- [x] 5. Add the third test and its name table to `tools_list_golden.rs`. The table is the hand check of the gates (see "Facts"); `compact` is removed for a client whose `lists_compact_tool` is false.

  ```rust
  const NAMES: [(&str, &[&str]); 9] = [
      ("no-session", &["compact"]),
      ("plain", &["compact", "result_view", "result_search", "result_tree", "work_begin", "work_verdict"]),
      ("member", &["compact", "result_view", "result_search", "result_tree", "work_begin", "work_verdict", "workspace_down", "mail_send", "mail_read", "mail_list"]),
      // a direct member gets the mail tools and not `workspace_down`
      ("direct", &["compact", "result_view", "result_search", "result_tree", "work_begin", "work_verdict", "mail_send", "mail_read", "mail_list"]),
      ("member-no-results", &["compact", "work_begin", "work_verdict", "workspace_down", "mail_send", "mail_read", "mail_list"]),
      ("member-no-work_units", &["compact", "result_view", "result_search", "result_tree", "workspace_down", "mail_send", "mail_read", "mail_list"]),
      ("member-no-compact_tool", &["result_view", "result_search", "result_tree", "work_begin", "work_verdict", "workspace_down", "mail_send", "mail_read", "mail_list"]),
      ("member-no-workspace_tool", &["compact", "result_view", "result_search", "result_tree", "work_begin", "work_verdict", "mail_send", "mail_read", "mail_list"]),
      ("member-no-mail", &["compact", "result_view", "result_search", "result_tree", "work_begin", "work_verdict", "workspace_down"]),
  ];

  #[test]
  fn tools_list_matches_the_goldens() {
      // HC§6.12: the only test of this target that reads ZYGO_BLESS
      let bless = std::env::var("ZYGO_BLESS").as_deref() == Ok("1");
      let d = tempfile::tempdir().unwrap();
      set_env(d.path());
      let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/tools_list");
      let mut got = Vec::new();
      for agent in Agent::ALL {
          for kind in KINDS {
              let s = make(kind, agent, d.path());
              assert_eq!(s.paths.config_file, d.path().join("config.toml"));
              assert_eq!(golden_path(agent, kind), root.join(agent.as_str()).join(format!("{kind}.json")));
              got.push((agent, kind, rendered(agent, &s)));
          }
      }
      assert_eq!(got.len(), Agent::ALL.len() * 9);
      let p = problems(&root, &got, bless);
      assert!(p.is_empty(), "{}", p.join("\n"));
      for (agent, kind, text) in &got {
          let want: Vec<&str> =
              NAMES.iter().find(|(k, _)| k == kind).unwrap().1.iter().copied().filter(|n| *n != "compact" || agent.spec().lists_compact_tool).collect();
          assert_eq!(golden_names(*agent, kind), want, "{agent}/{kind}");
          // no machine value (HC§10): the root of this run and the version
          assert!(!text.contains(&*d.path().to_string_lossy()), "{agent}/{kind} holds the temp path");
          assert!(!text.contains(env!("CARGO_PKG_VERSION")), "{agent}/{kind} holds the version");
          let wake = if *kind == "direct" { zygo_mcp::tools::mail::NO_WAKE } else { zygo_mcp::tools::mail::NO_POLL };
          assert_eq!(text.matches(wake).count(), text.matches("\"name\": \"mail_").count(), "{agent}/{kind}");
      }
  }
  ```

- [x] 6. Red step for the stored files. Run `cargo test --locked -p zygo-mcp --test tools_list_golden`. Pass means: `tools_list_matches_the_goldens` fails with 18 lines that end in `: missing`, from `claude-code/no-session.json` to `opencode/member-no-mail.json`; the two other tests pass; `crates/zygo-mcp/tests/golden` does not exist.

- [x] 7. Write the stored files one time: `ZYGO_BLESS=1 cargo test --locked -p zygo-mcp --test tools_list_golden`. Pass means: `3 passed`, and `find crates/zygo-mcp/tests/golden/tools_list -type f | sort` prints the 18 paths of the contract's **Files:** line and no other path.

- [x] 8. Check each stored file against the gates before the commit (premise 3). The name table of step 5 already passed in step 7. Then read the files:
  - `claude-code/member.json`: 10 tools in the order of `build_with`; each tool has the keys `name`, `description`, `inputSchema` in that order; each description equals its constant in `crates/zygo-mcp/src/tools/`.
  - `opencode/no-session.json` is exactly `{` newline `  "tools": []` newline `}` newline.
  - `cmp crates/zygo-mcp/tests/golden/tools_list/opencode/member.json crates/zygo-mcp/tests/golden/tools_list/opencode/member-no-compact_tool.json` → exit 0 (OpenCode lists no `compact`).
  - `diff crates/zygo-mcp/tests/golden/tools_list/claude-code/direct.json crates/zygo-mcp/tests/golden/tools_list/claude-code/member-no-workspace_tool.json` → only the three mail description lines differ (`NO_WAKE` against `NO_POLL`).
  - For each client, `diff <client>/member.json <client>/member-no-<key>.json` shows only removed tool objects (and the comma after the object that becomes the last one).

  A file that does not agree: stop and report (premise 3); do not change a source file and do not edit a golden by hand.

- [x] 9. Check for a machine value (premise 1). `grep -rnE '/home/|/tmp/|/Users/|/var/|[0-9]+\.[0-9]+\.[0-9]+' crates/zygo-mcp/tests/golden/tools_list` → no line, exit 1.

- [x] 10. Compare without bless, two times (each run has a new temp root): `cargo test --locked -p zygo-mcp --test tools_list_golden` → `3 passed; 0 failed` each time, and `git status --short crates/zygo-mcp/tests/golden` shows the same 18 files with no change between the runs.

- [x] 11. Red step on a real file. `git add crates/zygo-mcp/tests`. Change one byte of `crates/zygo-mcp/tests/golden/tools_list/claude-code/direct.json` in an editor. Run the command of step 10 → `tools_list_matches_the_goldens` fails with the one line `claude-code/direct.json: differs from the tools/list result`. Copy `plain.json` to `crates/zygo-mcp/tests/golden/tools_list/opencode/extra.json` and run again → a second line `opencode/extra.json: no client and kind names this file`. Then `rm` the extra file and `git restore crates/zygo-mcp/tests/golden`; `git status --short` shows only added files and no unstaged change; the command of step 10 passes.

- [x] 12. `git diff --name-only c3b32a4a15b0eb990e62d6f0c04c7317b4be3507` (after the commit: `git diff --name-only c3b32a4a15b0eb990e62d6f0c04c7317b4be3507 HEAD`) → only `docs/work/phase5/nodes/HC-1.md` and the 20 paths of the contract's **Files:** line; no path under `crates/*/src`; no `Cargo.toml`, no `Cargo.lock`.

- [x] 13. `cargo fmt --all --check` → exit 0.

- [x] 14. Acceptance: `cargo test --locked -p zygo-mcp --test tools_list_golden` → the output names `tools_list_matches_the_goldens`, `a_changed_byte_fails_the_compare` and `bless_writes_the_golden_again`, each `ok`, and `test result: ok. 3 passed; 0 failed`. A result with `0 passed` is a fail.

- [x] 15. `cargo test -p zygo-mcp --locked` → zero failures (the existing targets `mcp_server`, `mail_tools`, `mail_remote`, `readbacks`, `work_verdict`, `client_tools` are not changed).

- [x] 16. `cargo test -p zygo-scan --test forbidden_content` → zero failures.

- [x] 17. `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → `OK`. The new target reads only files under `crates/zygo-mcp/` (its own `tests/golden/tools_list/`, through `CARGO_MANIFEST_DIR` with no `../`), so `scripts/ci/scope.py` gets no entry and is not changed.

- [x] 18. Commit, then `sh scripts/check-test-edits.sh c3b32a4a15b0eb990e62d6f0c04c7317b4be3507 docs/work/phase5/nodes/HC-1.md` → exit 0 (each test file and each golden of the node is new; the parent has none of them). If the check prints an offence, add a `## Test logic edits` section to this file with each entry copied from the output of the check, commit, and run the check again.
