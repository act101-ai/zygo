# WS-4 — The key `slice` of a loadout, its value rule, and the state field `slice`

**Spec:** docs/specs/2026-12-01-workspace-slice-design.md WS§6.3 ("The key"; "The state": the field only), WS§6.4 (rows 1 and 2), WS§6.5 (hostile input 1: the value rule), WS§9 (rows 5 and 6), WS§10 (first item), WS§12 (rows "W§7", "W§11", "W:598"), WS§3, WS§8 (items 3 and 5), WS-C5, WS-D4, WS-D5, WS-D6, WS-D10 (the field), WS-D11; acceptance items 7, 8, 17; roadmap row P5-43
**Files:** `crates/zygo-config/src/schema.rs`, `crates/zygo-config/src/check.rs`, `crates/zygo-config/src/repo_def/loadout.rs`, `crates/zygo-config/tests/loadout_slice.rs` (new), `crates/zygo-config/tests/config_layers.rs`, `crates/zygo-config/tests/repo_def_shape.rs`, `crates/zygo/src/cmd/loadout.rs`, `crates/zygo/tests/loadout_slice.rs` (new), `crates/zygo-workspace/src/loadout.rs`, `crates/zygo-workspace/src/state.rs`, `crates/zygo-workspace/tests/loadout.rs`, `crates/zygo-workspace/tests/state.rs`, `crates/zygo-workspace/tests/up.rs`, `crates/zygo-workspace/tests/up_definition.rs`, `crates/zygo-workspace/tests/mail_lifecycle.rs`, `docs/specs/2026-11-20-workspaces-design.md`
**Consumes:** —
**Produces:** `zygo_config::schema::Loadout.slice: Option<String>`, `zygo_config::check::valid_slice(value: &str) -> bool`, `zygo_config::check::SLICE_RULE: &str` (= `must be a slice unit name, for example "capped.slice"`), `zygo_workspace::loadout::Plan.slice: Option<String>`, `zygo_workspace::state::Workspace.slice: Option<String>` (not in the file when `None`)
**Acceptance:** `cargo test -p zygo-config -p zygo -p zygo-workspace --locked` → zero failures in the three crates; the target `loadout_slice` of `zygo-config` and of `zygo`, and the tests named `slice_key_…` of `zygo-workspace`, each run one test or more (0 tests is a fail): `valid_slice` for each value of item 7 (two good, six bad) and the limit of 64 characters; the `config check` error with the path `loadout.<name>.slice`, and `config ok`, through the binary; `zygo loadout show` prints the key; a repository workspace file with `slice` is refused with `not allowed in a repository file` (item 8); `Plan.slice` holds the key of the loadout; a state file with `slice` and one without it read and write with no change, and a state with a field that zygo does not know keeps it (WS-C5)
**Premises:** —

## Test logic edits

- literals crates/zygo-config/tests/config_layers.rs: +"capped.slice" x1, +r#"\n[workspace]\ndefault_loadout = "solo"        # built-in\ndrain_block_dispatch = true     # OP6\ndrain_timeout = "10m"           # AU4; <n>s | <n>m | <n>h\n\n[loadout.pair]\nslice = "capped.slice"          # optional; a systemd slice unit (WS§6.3); user config only\n[[loadout.pair.window]]\nname = "agents"\nlayout = "main-vertical"\n[[loadout.pair.window.pane]]\nkind = "claude-code"\nprofile = "cheap"\nargs = ["--model", "lead"]\nyolo = false\npassthrough = false\nserver = "https://zygo.example"\ncompact = "600k"\nconfig_dir = "~/.claude-work"\n[[loadout.pair.window.pane]]\nkind = "shell"\ncwd = "branch:feature-x"\n"# x1, -r#"\n[workspace]\ndefault_loadout = "solo"        # built-in\ndrain_block_dispatch = true     # OP6\ndrain_timeout = "10m"           # AU4; <n>s | <n>m | <n>h\n\n[loadout.pair]\n[[loadout.pair.window]]\nname = "agents"\nlayout = "main-vertical"\n[[loadout.pair.window.pane]]\nkind = "claude-code"\nprofile = "cheap"\nargs = ["--model", "lead"]\nyolo = false\npassthrough = false\nserver = "https://zygo.example"\ncompact = "600k"\nconfig_dir = "~/.claude-work"\n[[loadout.pair.window.pane]]\nkind = "shell"\ncwd = "branch:feature-x"\n"# x1 — WS-4 D-d: the `W11` fixture keeps the W§11 example of the base spec, which now has `slice = "capped.slice"`; the changed existing test `loadout_parses_as_w11_writes_it` expects `Loadout { slice: Some("capped.slice"), .. }`
- literals crates/zygo-workspace/tests/loadout.rs: +"a b" x2, +"capped.slice" x5, +"shell" x4, +"solo" x3, +"team" x9 — the helper `with_slice` and three new tests `slice_key_plan_…` (`Plan.slice` holds the key; none for the built-in `solo` and the repository loadout; the value is copied as written); the existing `Plan` and `Loadout` literals only get `slice: None` (no literal)
- literals crates/zygo-workspace/tests/state.rs: +"a" x2, +"capped.slice" x6, +"down" x1, +"future" x2, +"loadout" x1, +"phase" x1, +"slice" x9, +"workspace.json" x1, +"{after}" x1, +"{key} = {value}: {e}" x1, +1 x2, +3 x2 — four new tests `slice_key_state_…` (a file with and without `slice` reads and writes with no change, an unknown field is kept (WS-C5), a `slice` that is not a string does not parse (WS-4 D-c)); no existing test changes

## Plan

Parent: `a64fae407e8f71484088e26bb717287155b6ac32`.
Checkout: `/home/kagemartin/Work/zygo/.claude/worktrees/phase-5/.worktrees/phase5/WS-4`, branch `phase-5--WS-4`. Every test command runs with `TMPDIR=/home/kagemartin/.cache/zygo-test-tmp`.

### Summary

- `zygo_config::schema::Loadout.slice: Option<String>` (not serialized when `None`). `zygo_config::check::valid_slice` and `SLICE_RULE` (WS§6.3: one or more parts of `[A-Za-z0-9_]` joined by one `-`, then `.slice`; 64 characters at most; ASCII only). `config check` gives the error `loadout.<name>.slice: <SLICE_RULE>`; the line does not show the value.
- A repository workspace file refuses `slice` through the existing R§6.2 allow-list (no code change; tests only). The repository loadout has `slice: None` (WS-D11).
- `zygo_workspace::loadout::Plan.slice` copies the key of the loadout as written; `zygo_workspace::state::Workspace.slice` (strict `Option<String>`, absent in the file when `None`; an unknown field stays in `extra`). No code reads either field in WS-4 (WS-D10: the field only; WS-5 uses it). `up` ignores `slice` until WS-5.
- Every `Loadout` and `loadout::Plan` struct literal gets `slice: None`; all sites are on the Files line (a workspace `cargo build --tests` finds no other).
- Tests: new targets `crates/zygo-config/tests/loadout_slice.rs` (9) and `crates/zygo/tests/loadout_slice.rs` (3); `slice_key_…` tests in `crates/zygo-workspace/tests/loadout.rs` (3) and `tests/state.rs` (4).
- Base spec `docs/specs/2026-11-20-workspaces-design.md`: W§7.2 row `slice`, W§11 example key, rule bullet and `config check` text, two W§14 rows, one change-log row.

### Decisions of the lead

- **D-a** accepted: the item 8 test is in the new `crates/zygo-config/tests/loadout_slice.rs`; `repo_def_shape.rs` does not change.
- **D-b** rejected: `hide_secrets` does not change (backlog line written by the lead).
- **D-c** accepted: strict `Option<String>`; a `slice` that is not a string makes `workspace.json` not parse; no value check at read.
- **D-d** accepted: the `W11` fixture of `config_layers.rs` gets `slice = "capped.slice"` (test-edit entry below).
- **D-e** accepted: two W§14 rows, the adopt verb (WS-D5, operator) and the limit keys (WS-D6, author).
- **D-f** accepted: no README change in WS-4.
- **D-g** accepted: no temporary warning; the pull request body states that `up` ignores `slice` until WS-5.
