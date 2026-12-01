# HC-2 — Claude Code hook wiring golden files: member, work units off, not lead

**Spec:** host-contract-design HC§6.10 (the Claude Code hook wiring row, `ZYGO_BLESS`), HC§10 (the mask), HC-C1, HC-G5, HC-D13; acceptance items 2 (the three settings files), 3, 4; roadmap row P5-29 (fixtures)
**Files:** `crates/zygo-launch/tests/claude_code.rs`, `crates/zygo-launch/tests/wiring_kinds/mod.rs`, `crates/zygo-launch/tests/fixtures/claude_code/settings-member.json`, `crates/zygo-launch/tests/fixtures/claude_code/settings-units-off.json`, `crates/zygo-launch/tests/fixtures/claude_code/settings-not-lead.json`
**Consumes:** —
**Produces:** `wiring_kinds::Launch { kind: &'static str, file: &'static str }`, `wiring_kinds::KINDS: [Launch; 4]` (the launch kind and its stored file: `lead` and `settings.json`, `member` and `settings-member.json`, `units-off` and `settings-units-off.json`, `not-lead` and `settings-not-lead.json`), `wiring_kinds::view(kind: &str) -> SessionView` (the view of the launch of that kind; `effective_role` of the view equals `LaunchCtx.effective_role` of that launch), `wiring_kinds::hook_names(file: &str) -> BTreeSet<String>` (the hook names of the `<ZYGO> hook <name>` commands of a stored file), `claude_code::wiring_goldens_match()`, `claude_code::a_changed_byte_fails_the_wiring_compare()`, `claude_code::bless_writes_the_wiring_golden_again()`
**Acceptance:** `cargo test --locked -p zygo-launch --test claude_code` → all tests pass, the three tests named in Produces among them; `wiring_goldens_match` compares the settings file of the launches `member`, `units-off` and `not-lead` with the three new stored files, which have the form and the placeholders of `settings.json` (`fixture`, `crates/zygo-launch/tests/claude_code.rs:204-214`); no test that exists and no stored file that exists changes; the diff of the node holds no path under `crates/*/src`
**Premises:** the launch of a kind writes a value that changes with the machine (the path of the zygo binary, the token, the mechanics text): yes → the placeholders `<ZYGO>`, `<ZYGO_PATH>`, `@TOKEN@` and `@MECH@` that `fixture` has; a new value of that sort → one more placeholder in the same form (HC§10). The one-byte proof of item 3 needs a byte compare, and `fixture` compares JSON values: the node renders the settings of the launch as text in the form of the stored file (pretty-printed, with the placeholders put back) and compares the bytes; when the text of one launch is not stable between two runs (key order) → the node sorts the keys in the render and stores the sorted form; the executor cannot run `cargo test` → the default is that the node is not done.

## Plan

Parent: da4261849b11874b3fc14eaff9f86e3e0564ae45

All paths are relative to the checkout. `T` is `crates/zygo-launch/tests/claude_code.rs`. `F` is `crates/zygo-launch/tests/fixtures/claude_code`. `SRC` is `crates/zygo-launch/src/client/claude_code/mod.rs`. The node adds test code and three stored files. It changes no file under `crates/*/src`, no test function that exists and no stored file that exists.

### Facts of the live code

- `ClaudeCode::hooks` (`SRC:504-568`) writes the hook wiring. Its gates: `role-guard` only when `ctx.effective_role` equals `ctx.config.main_role` (`SRC:514`); the `work` entries only when `ctx.view.work_units` (`SRC:524`); the `workspace` entries only when `ctx.view.workspace.is_some()` (`SRC:521`, `:533`); `guard`, `trim`, `session-start`, `prompt`, `pre-compact` in each launch.
- `build` writes the settings file as compact JSON (`SRC:659`). `T` reads it with `settings(&fx)` (`T:237`).
- `fixture` (`T:204-214`) puts the machine values into a stored file: `@MECH@`, `@TOKEN@`, `<ZYGO>` (the value `shell_quote(&cc.zygo)`), `<ZYGO_PATH>`. The node does the reverse.
- The stored `settings.json` holds no `env` key: `settings_env_agents_and_mcp_match_fixtures` removes `env` before the compare (`T:295`). The three new files hold no `env` key too.
- `serde_json` keeps the key order of insertion in each build of `zygo-launch`: `zygo-core` turns on `preserve_order` (`crates/zygo-core/Cargo.toml:12`). `Map::remove` moves the last key into the free place; `Map::retain` keeps the order.
- `ZYGO_BLESS` is read as `std::env::var("ZYGO_BLESS").as_deref() == Ok("1")` (`crates/zygo-hooks/tests/shaping.rs:678`).

### Produces (copied from the contract)

`wiring_kinds::Launch { kind: &'static str, file: &'static str }`, `wiring_kinds::KINDS: [Launch; 4]` (the launch kind and its stored file: `lead` and `settings.json`, `member` and `settings-member.json`, `units-off` and `settings-units-off.json`, `not-lead` and `settings-not-lead.json`), `wiring_kinds::view(kind: &str) -> SessionView` (the view of the launch of that kind; `effective_role` of the view equals `LaunchCtx.effective_role` of that launch), `wiring_kinds::hook_names(file: &str) -> BTreeSet<String>` (the hook names of the `<ZYGO> hook <name>` commands of a stored file), `claude_code::wiring_goldens_match()`, `claude_code::a_changed_byte_fails_the_wiring_compare()`, `claude_code::bless_writes_the_wiring_golden_again()`

### Steps

- [x] 1. Create `crates/zygo-launch/tests/wiring_kinds/mod.rs`. A later test target (`module_hooks.rs`, HC-7) includes it too, so it uses nothing of `T`. First line: `#![allow(dead_code)] // each test binary uses a part of this module`. Content:

  ```rust
  use std::collections::BTreeSet;
  use std::path::Path;

  use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
  use zygo_core::Agent;

  /// A launch kind of the Claude Code hook wiring and its stored settings file (HC§6.10).
  pub struct Launch {
      pub kind: &'static str,
      pub file: &'static str,
  }

  pub const KINDS: [Launch; 4] = [
      Launch { kind: "lead", file: "settings.json" },
      Launch { kind: "member", file: "settings-member.json" },
      Launch { kind: "units-off", file: "settings-units-off.json" },
      Launch { kind: "not-lead", file: "settings-not-lead.json" },
  ];

  /// The view of the launch of `kind`; `effective_role` is also the `LaunchCtx.effective_role` of that launch.
  pub fn view(kind: &str) -> SessionView;

  /// The hook names of the `<ZYGO> hook <name>` commands of the stored file `file` of `tests/fixtures/claude_code`.
  pub fn hook_names(file: &str) -> BTreeSet<String>;
  ```

  `view`: the base value is the view literal of `ctx` (`T:88-108`), field for field: `session: "s-n32"`, `agent: "claude-code".parse::<Agent>().unwrap()`, `main_role: "lead"`, `effective_role: Some("lead")`, `work_units: true`, `results: true`, `compact_tool: true`, `navigation: false`, `trim_threshold_bytes: 0`, `head_lines: 0`, `tail_lines: 0`, each `Option` `None`, each `Vec` empty, `..Default::default()`. Then by kind: `"lead"` no change; `"member"` sets `workspace` to the value of `member_ctx` (`T:1718-1722`: `Member { ws_id: "0123456789abcdef", pane: "p1", ..Default::default() }`, `resume_note: None`, `..Default::default()`); `"units-off"` sets `work_units = false`; `"not-lead"` sets `effective_role = None`; each other kind: `panic!("unknown launch kind {kind}")`.
  `hook_names`: read `Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude_code").join(file)` as text (panic with the path when it cannot be read); `text.split("<ZYGO> hook ").skip(1)`, and of each part the text before the first `' '` or `'"'`. The names of `apiKeyHelper` (`token`) and of `statusLine` (`statusline`) are in the set.
  Check: the file exists; step 6 compiles it.

- [x] 2. In `T`, after the `use` block (after `T:23`), add `mod wiring_kinds;`. Change no other line that exists. Add each new item of steps 3 to 5 at the end of the file.

- [x] 3. In `T`, add three helpers.

  ```rust
  /// The launch of a kind of `wiring_kinds::KINDS`.
  fn kind_ctx(fx: &Fx, kind: &str) -> LaunchCtx {
      let mut c = ctx(fx, "");
      c.view = wiring_kinds::view(kind);
      c.effective_role = c.view.effective_role.clone();
      c
  }

  /// The settings file that the last `build` wrote, without `env`, as the text of a stored wiring file (HC§6.10): pretty-printed, one line feed at the end, each machine value as the placeholder of `fixture` (HC§10).
  fn wiring_text(fx: &Fx, c: &LaunchCtx, cc: &ClaudeCode) -> String {
      let mut s = settings(fx);
      s.as_object_mut().unwrap().retain(|key, _| key != "env");
      let mut text = serde_json::to_string_pretty(&s).unwrap() + "\n";
      for (value, mark) in [
          (mechanics(&c.view), "@MECH@"),
          (c.token.clone(), "@TOKEN@"),
          (shell_quote(&cc.zygo), "<ZYGO>"),
          (cc.zygo.to_string_lossy().into_owned(), "<ZYGO_PATH>"),
      ] {
          assert!(!value.is_empty(), "{mark}");
          text = text.replace(&escaped(&value), mark);
      }
      text
  }

  /// Compares `text` with the file `p` byte for byte; with `bless`, writes the file and compares nothing.
  fn settle_wiring(p: &Path, text: &str, bless: bool) -> Result<(), String>;
  ```

  `settle_wiring`: `bless` → `std::fs::write(p, text).unwrap()`, `Ok(())`. Else `std::fs::read(p)`: an error → `Err(format!("{}: missing; write it with ZYGO_BLESS=1 cargo test -p zygo-launch --test claude_code wiring_goldens_match", p.display()))`; bytes not equal to `text.as_bytes()` → `Err(format!("{}: differs from the settings of the launch", p.display()))`; equal → `Ok(())`. `<ZYGO>` comes before `<ZYGO_PATH>` in `wiring_text` because the quoted value holds the path.

- [x] 4. In `T`, add the test `wiring_goldens_match`. It is the only test that reads `ZYGO_BLESS`. It never writes `settings.json`.

  ```rust
  #[test] // HC§6.10, HC§11 item 2: the only test that reads ZYGO_BLESS
  fn wiring_goldens_match() {
      let bless = std::env::var("ZYGO_BLESS").as_deref() == Ok("1");
      let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude_code");
      assert_eq!(
          wiring_kinds::KINDS.map(|k| (k.kind, k.file)),
          [("lead", "settings.json"), ("member", "settings-member.json"), ("units-off", "settings-units-off.json"), ("not-lead", "settings-not-lead.json")]
      );
      let mut problems = vec![];
      for k in &wiring_kinds::KINDS {
          let fx = fx();
          let cc = cc(&fx);
          let c = kind_ctx(&fx, k.kind);
          cc.build(&c).unwrap();
          if k.kind == "lead" {
              assert_eq!(c.view, ctx(&fx, "").view);
              let mut s = settings(&fx);
              s.as_object_mut().unwrap().retain(|key, _| key != "env");
              assert_eq!(s, fixture(k.file, &c, &cc));
              continue;
          }
          let text = wiring_text(&fx, &c, &cc);
          assert!(!text.contains(&escaped(&fx.root.to_string_lossy())), "{}: holds a path of this machine", k.file);
          assert!(!text.contains(['/', '\\']), "{}: holds a path", k.file);
          if k.kind == "not-lead" {
              // `Need::Lead` (review focus 37): no effective role and another role give the same wiring.
              let mut other = kind_ctx(&fx, k.kind);
              other.effective_role = Some("code".into());
              other.view.effective_role = Some("code".into());
              cc.build(&other).unwrap();
              assert_eq!(wiring_text(&fx, &other, &cc), text);
          }
          problems.extend(settle_wiring(&dir.join(k.file), &text, bless).err());
      }
      assert!(problems.is_empty(), "{}", problems.join("\n"));
      // No extra and no missing settings file.
      let stored: BTreeSet<String> =
          std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("settings")).collect();
      let named: BTreeSet<String> = wiring_kinds::KINDS.iter().map(|k| k.file).chain(["settings-passthrough.json"]).map(str::to_string).collect();
      assert_eq!(stored, named);
      // The gates of `ClaudeCode::hooks`; `trim` is in each kind (review focus 35).
      let base = ["token", "statusline", "guard", "trim", "session-start", "prompt", "pre-compact"];
      let gated: [(&str, &[&str]); 4] =
          [("lead", &["role-guard", "work"]), ("member", &["role-guard", "work", "workspace"]), ("units-off", &["role-guard"]), ("not-lead", &["work"])];
      for (kind, more) in gated {
          let file = wiring_kinds::KINDS.iter().find(|k| k.kind == kind).unwrap().file;
          let want: BTreeSet<String> = base.iter().chain(more).map(|s| s.to_string()).collect();
          assert_eq!(wiring_kinds::hook_names(file), want, "{kind}");
      }
  }
  ```

- [x] 5. In `T`, add the two tests of HC§11 item 3. They use a file in the temporary folder of `fx()`. They read no environment variable and change no stored file.

  ```rust
  #[test] // HC§11 item 3: a missing file and each changed byte fail the compare
  fn a_changed_byte_fails_the_wiring_compare() {
      let fx = fx();
      let cc = cc(&fx);
      let c = kind_ctx(&fx, "member");
      cc.build(&c).unwrap();
      let text = wiring_text(&fx, &c, &cc);
      let p = fx.root.join("settings-member.json");
      assert_eq!(
          settle_wiring(&p, &text, false),
          Err(format!("{}: missing; write it with ZYGO_BLESS=1 cargo test -p zygo-launch --test claude_code wiring_goldens_match", p.display()))
      );
      assert!(!p.exists());
      std::fs::write(&p, &text).unwrap();
      assert_eq!(settle_wiring(&p, &text, false), Ok(()));
      let differs = Err(format!("{}: differs from the settings of the launch", p.display()));
      for at in [0, text.len() / 2, text.len() - 1] {
          let mut b = text.clone().into_bytes();
          b[at] ^= 1;
          std::fs::write(&p, &b).unwrap();
          assert_eq!(settle_wiring(&p, &text, false), differs, "{at}");
      }
      std::fs::write(&p, format!("{text}\n")).unwrap();
      assert_eq!(settle_wiring(&p, &text, false), differs);
  }

  #[test] // HC§11 item 3, HC§6.12: the bless mode writes the file again
  fn bless_writes_the_wiring_golden_again() {
      let fx = fx();
      let cc = cc(&fx);
      let c = kind_ctx(&fx, "units-off");
      cc.build(&c).unwrap();
      let text = wiring_text(&fx, &c, &cc);
      let p = fx.root.join("settings-units-off.json");
      std::fs::write(&p, b"x").unwrap();
      assert!(settle_wiring(&p, &text, false).is_err());
      assert_eq!(settle_wiring(&p, &text, true), Ok(()));
      assert_eq!(std::fs::read(&p).unwrap(), text.as_bytes());
      assert_eq!(settle_wiring(&p, &text, false), Ok(()));
      std::fs::remove_file(&p).unwrap();
      assert_eq!(settle_wiring(&p, &text, true), Ok(()));
      assert_eq!(std::fs::read(&p).unwrap(), text.as_bytes());
  }
  ```

- [x] 6. Red, a missing file. Run `cargo test --locked -p zygo-launch --test claude_code wiring`. Pass of this step: `a_changed_byte_fails_the_wiring_compare` and `bless_writes_the_wiring_golden_again` are `ok`; `wiring_goldens_match` is `FAILED`, and its message has three lines, one for each of `settings-member.json`, `settings-units-off.json`, `settings-not-lead.json`, each with `: missing; write it with ZYGO_BLESS=1`. A failure in an earlier `assert` of the test (the `lead` compare, the path asserts, the `not-lead` compare) is a defect of step 1, 3 or 4: correct the test code, not `SRC`.

- [x] 7. Write the three stored files one time: `ZYGO_BLESS=1 cargo test --locked -p zygo-launch --test claude_code wiring_goldens_match`. Pass: `1 passed`; `git status --short` lists as new only `F/settings-member.json`, `F/settings-units-off.json`, `F/settings-not-lead.json` and `crates/zygo-launch/tests/wiring_kinds/`, and as changed only `T`.

- [x] 8. Premise 1 (a machine value). Check: `grep -n '[/\\]'` on the three new files gives no line, and `grep -c '<ZYGO> hook '` on each file gives a count above 0. Outcome "only the values that `fixture` has" (expected: the files hold `<ZYGO>` and no other placeholder, because `env` is not in them): go on. Outcome "a new machine value" (a path, a version, a user name, a temporary folder name in a file): add one row `(value, "<NAME>")` to the array of `wiring_text`, with a placeholder in the form of the four that exist, run step 7 again, and name the placeholder in the pull request. Do not edit a stored file by hand.

- [x] 9. Check each stored file against the gates of `SRC:504-568` before the commit. Read each file. Each of the three must have: `"apiKeyHelper": "<ZYGO> hook token"`; `"model": "lead"`; `availableModels` and `modelPicker` with the values of `F/settings.json`; `"disableAllHooks": false`; the `attribution`, `includeCoAuthoredBy`, `autoMemoryEnabled` and `permissions` values of `F/settings.json`; `statusLine` with `<ZYGO> hook statusline` and `"refreshInterval": 30`; no `env` key; `PostToolUse` first entry with matcher `Bash|Read|Grep|Glob|WebFetch` and command `<ZYGO> hook trim`; no `trim` under `PostToolUseFailure`; `PreCompact` with one entry `<ZYGO> hook pre-compact` and no matcher. Then by file. Each cell gives the entries in their order; each command has the prefix `<ZYGO> hook `; "no matcher" means the entry has no `matcher` key.

  | Event | `settings-member.json` | `settings-units-off.json` | `settings-not-lead.json` |
  |---|---|---|---|
  | `PreToolUse` | `Edit\|Write\|NotebookEdit` `role-guard`; `Edit\|Write\|NotebookEdit\|Read\|Bash` `guard`; `mcp__zygo__work_begin` `work --event begin`; `mcp__zygo__work_verdict` `work --event verdict`; `*` `workspace --event pre-tool` | `role-guard`; `guard` (the same two matchers) | `guard`; `work --event begin`; `work --event verdict` (the same matchers) |
  | `PostToolUse` | `trim`; `*` `work`; `*` `workspace --event tool-end` | `trim` only | `trim`; `*` `work` |
  | `PostToolUseFailure` | `*` `work`; `*` `workspace --event tool-end` | no key | `*` `work` |
  | `SubagentStop` | `work`; `workspace --event subagent-stop`; no matcher | no key | `work`; no matcher |
  | `Stop`, `StopFailure` | `workspace --event stop`; no matcher | no key | no key |
  | `SessionEnd` | `workspace --event session-end`; no matcher | no key | no key |
  | `SessionStart` | `session-start --event member` | `session-start` | `session-start` |
  | `UserPromptSubmit` | `prompt`; `workspace --event prompt` | `prompt` | `prompt` |
  | `SubagentStart` | `session-start`; `workspace --event subagent-start` | `session-start` | `session-start` |

  Must not have: in `settings-units-off.json` the text `hook work`; in `settings-not-lead.json` the text `role-guard` and the text `hook workspace`; in `settings-member.json` a matcher `Agent`. `settings-not-lead.json` read as JSON equals `F/settings.json` read as JSON with the `role-guard` entry removed. A file that differs from this table: stop, do not commit it, and report the difference with the line of `SRC`. The code of today is the authority (HC-C1): the table or the launch of the kind is wrong, not `SRC`.

- [x] 10. Green, and premise 2 (stable text). Copy the three files to a scratch folder outside the checkout. Run the Acceptance command two times: `cargo test --locked -p zygo-launch --test claude_code`. Then run step 7 again and compare each file with its copy (`cmp`). Outcome "stable" (expected: both runs pass and `cmp` gives no output; the key order is the insertion order of `SRC`, with no hash map): go on. Outcome "not stable" (a run fails with `differs`, or `cmp` shows a difference in key order only): in `wiring_text`, pass `s` through a new helper `fn sorted_keys(v: Value) -> Value` (each object built again with its keys in byte order, at each depth; arrays keep their order) before `to_string_pretty`, run step 7 again, do steps 8 to 10 again, and say in the pull request that the stored form is the sorted form.

- [x] 11. Red, one changed byte in a stored file. In `F/settings-not-lead.json` change `"refreshInterval": 30` to `"refreshInterval": 31`. Run `cargo test --locked -p zygo-launch --test claude_code wiring_goldens_match`. Pass of this step: `FAILED` with the one line that ends with `settings-not-lead.json: differs from the settings of the launch`. Then run step 7 again; `cmp` with the copy of step 10 gives no output. Next, move `F/settings-member.json` out of the folder and run the same command: `FAILED` with the `missing` line of that file; put the file back. Next, add an empty file `F/settings-extra.json` and run the same command: `FAILED` at `assert_eq!(stored, named)`; delete the file.

- [x] 12. Check the scope. `git diff --name-only da4261849b11874b3fc14eaff9f86e3e0564ae45` and `git status --short` together list only: `T`, `crates/zygo-launch/tests/wiring_kinds/mod.rs`, the three new files of `F`, `docs/work/phase5/nodes/HC-2.md`. No path under `crates/*/src` (HC§11 item 4). `git diff da4261849b11874b3fc14eaff9f86e3e0564ae45 -- crates/zygo-launch/tests/claude_code.rs` has no removed line. `git diff --stat da4261849b11874b3fc14eaff9f86e3e0564ae45` names no file of `F` that existed at the parent (`settings.json`, `settings-passthrough.json`, `env.json`, `env-passthrough.json`, `agents.json`, `agents-passthrough.json`, `mcp.json`).

- [x] 13. Premise 3 (the executor cannot run `cargo test`). Check: step 6 gave a test result. Outcome "it runs": go on. Outcome "it cannot run" (no toolchain, or the build fails for a cause outside the node): the node is not done; write no stored file by hand, commit nothing of steps 7 to 11, and report the cause.

- [x] 14. `cargo fmt --all --check` → exit 0, no output.

- [x] 15. Acceptance: `cargo test --locked -p zygo-launch --test claude_code` → `test result: ok`, 0 failed; the output has the lines `test wiring_goldens_match ... ok`, `test a_changed_byte_fails_the_wiring_compare ... ok`, `test bless_writes_the_wiring_golden_again ... ok`. Guard against a filter that matches no test: `cargo test --locked -p zygo-launch --test claude_code -- --exact wiring_goldens_match a_changed_byte_fails_the_wiring_compare bless_writes_the_wiring_golden_again` → `3 passed`. `ZYGO_BLESS` is not set in these runs.

- [x] 16. `cargo test -p zygo-launch --locked` → 0 failed in each target.

- [x] 17. `cargo test -p zygo-scan --test forbidden_content` → 0 failed.

- [x] 18. `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → `OK`.

- [x] 19. Commit the work (the check needs a clean tree). Then `sh scripts/check-test-edits.sh da4261849b11874b3fc14eaff9f86e3e0564ae45 docs/work/phase5/nodes/HC-2.md` → exit 0. On exit 1: add a section `## Test logic edits` at the end of this file, with one entry for each line of the output, copied from the output, each with its cause (a new stored file of HC§6.10, or the new module line of `T`); commit; run the check again → exit 0. An output line that names a test function or a stored file that existed at the parent is a defect of the node: undo that change, do not list it.

## Test logic edits

- literals crates/zygo-launch/tests/claude_code.rs: +" hook role-guard" x1, +"" x3, +"1" x1, +"<ZYGO>" x1, +"<ZYGO_PATH>" x1, +"@MECH@" x1, +"@TOKEN@" x1, +"Bash|Read|Grep|Glob|WebFetch" x1, +"CARGO_MANIFEST_DIR" x2, +"Edit|Write|NotebookEdit" x1, +"PostToolUse" x1, +"PreToolUse" x1, +"ZYGO_BLESS" x1, +"\n" x2, +"code" x2, +"cut to {len}" x1, +"env" x2, +"guard" x1, +"lead" x8, +"member" x5, +"not-lead" x3, +"plan" x12, +"pre-compact" x1, +"prompt" x1, +"role-guard" x3, +"session-start" x1, +"settings" x1, +"settings-member.json" x2, +"settings-not-lead.json" x1, +"settings-passthrough.json" x1, +"settings-units-off.json" x2, +"settings.json" x1, +"statusline" x1, +"tests/fixtures/claude_code" x1, +"tests/fixtures/claude_code/settings-member.json" x1, +"token" x1, +"trim" x1, +"units-off" x3, +"work" x3, +"workspace" x1, +"{at}" x1, +"{kind}" x1, +"{mark}" x1, +"{pre:?}" x2, +"{text}\n" x1, +"{} hook trim" x1, +"{}" x1, +"{}: differs from the settings of the launch" x2, +"{}: holds a path of this machine" x1, +"{}: holds a path" x1, +"{}: missing; write it with ZYGO_BLESS=1 and the test wiring_goldens_match of this target" x2, +'/' x1, +'\\' x1, +-1 x2, +0 x3, +1 x2, +2 x2, +4 x1, +b"x" x1 — the new helpers `kind_ctx`, `wiring_text`, `settle_wiring` and the new tests `wiring_goldens_match`, `a_changed_byte_fails_the_wiring_compare`, `bless_writes_the_wiring_golden_again` (HC§11 items 2 and 3), `results_off_keeps_trim_and_the_member_wiring_bytes` (HC§6.3) and `role_guard_is_wired_when_the_effective_role_is_the_main_role_of_the_config`, added at the end of the file; no test that exists changes
- fixture crates/zygo-launch/tests/fixtures/claude_code/settings-member.json — a new stored file of HC§6.10, written with `ZYGO_BLESS=1`
- fixture crates/zygo-launch/tests/fixtures/claude_code/settings-not-lead.json — a new stored file of HC§6.10, written with `ZYGO_BLESS=1`
- fixture crates/zygo-launch/tests/fixtures/claude_code/settings-units-off.json — a new stored file of HC§6.10, written with `ZYGO_BLESS=1`
