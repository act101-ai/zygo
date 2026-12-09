# zygo: feature modules — design

**Status:** proposed 2026-12-01; corrected the same day after the one audit (change log); approved by the operator 2026-12-01 (pull request merged)
**Date:** 2026-12-01
**Release:** roadmap rows P5-10 to P5-14, P5-16 to P5-24, P5-26, P5-28 and P5-30 (`docs/roadmap/phase-5.md`). The rows go to the rendezvous branch `phase-5` (roadmap, "Plan of work" item 4).
**Base specs:** `docs/specs/2026-11-30-host-contract-design.md` (`HC§n`), `docs/specs/2026-11-30-status-line-design.md` (`SL§n`), `docs/specs/2026-11-30-opencode-2-design.md` (`V§n`), `docs/specs/2026-11-25-client-model-design.md` (`K§n`; K-D5, K§6.1.4, K§6.2), `docs/specs/2026-11-18-zygo-design.md` (`§n`; C3 to C5, §7.3, §13.2, §15.4, §17.1), `docs/specs/2026-11-24-output-shaping-design.md` (`O§n`; O§7.6), `docs/specs/2026-11-20-workspaces-design.md` (`W§n`; OP5). `FM§n` is a section of this document.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are `file:line` at commit `9cacdc69` (`main`, 2026-12-01).

This is the last of the four Phase 5 specs (roadmap, "Plan of work" item 1). It decides the questions of "Open questions for the feature module spec" that have no decision mark (questions 3, 4, 5, 6 and 9). It builds on the host contract: HC gives the registry, the gate, the order lists, the deadlines and the no-change proof; this document gives the form of each contribution kind and of each closed registry, and the division of the features into modules.

---

## 1. Intent

The host contract gives one registry (`zygo_core::module`) and one gate. When its row (P5-15) is done, the registry is a second list: the seams still read their own lists and their own gates. This document makes each seam read the registry, so that the descriptor file of a module is the one place that says what a feature owns (HC-G1), and so that a new tool, hook, verb, sentence, check or guard is one declaration and one row (HC-G4).

The user gets no change from these rows (HC-C1). The gain is for the person who adds or changes a feature.

## 2. Goals

- **FM-G1** Each seam of the nine contribution kinds reads the registry. No seam keeps a second hand-written list of names or a gate of its own, but for the cases that HC-D20 and this document name (FM§6.4, FM§6.7).
- **FM-G2** Each internal feature is one module. The division is in FM§6.1.
- **FM-G3** Each closed registry of HC§6.8 is one table with one construction site.
- **FM-G4** The client support of each contribution is in the capability registry (K§6.2), and a test ties a tool declaration to its grade.
- **FM-G5** No row of this document changes a file of the no-change set (HC§6.10), but for the edits that HC§6.10 and FM§6.13 permit.

## 3. Non-goals

- All non-goals of HC§3: third-party modules, a manifest, an approval step, a change to §15 **(operator, 2026-11-27)**.
- A new `[features]` key, a new name for a key, a change of a default, a new verb for `mail` or `workspace_tool`.
- A capability declaration of what a tool touches (FM-D3).
- A `progress` method in the work-item source contract (FM-D12).
- A registry for the ten sites that branch on the dialect outside the two translate functions (FM§6.11.4).
- A move of a hook handler's own checks to the host (FM-D7).
- User-defined output filter files **(operator, phase 3)**.
- A config key that names the multiplexer backend.

## 4. Constraints

- **FM-C1** HC-C1 to HC-C9 hold. The no-change set of HC§6.10 holds, with the files that FM§6.13 adds.
- **FM-C2** C3, C4 and C5 hold for the proxy stages (`docs/specs/2026-11-18-zygo-design.md:54-56`).
- **FM-C3** A migration row is built after the fixtures of P5-29 exist, and after P5-15.
- **FM-C4** A new core criterion that a shipped client does not meet puts the client below the bar (K§6.2, `docs/specs/2026-11-25-client-model-design.md:259`). This document adds no criterion to a core capability.
- **FM-C5** The OpenCode plugin text of P5-35 is in the no-change set when P5-16 starts (HC§6.10). P5-16 does not change it.

## 5. Terms

The terms of HC§5 apply. Added:

- **Group row**: a row of the tool table that makes more than one tool, because the tools share state.
- **Tool-bound hook call**: a hook call that a client runs before a call of one tool (today the `work` hook before `work_begin` and `work_verdict`).
- **Own check**: a check that a hook handler makes itself (HC-D20).

## 6. Decided approach

### 6.1 The modules (P5-28) **(author)**

HC§6.2 rule 2 gives six modules and lets this document divide `base`. P5-28 divides it into five `Always` modules. `Module::ALL` after P5-28, in this order:

`base`, `results`, `work_units`, `compact_tool`, `workspace_tool`, `mail`, `statusline`, `plan`, `workspace`, `lead_edit`.

The first six keep the order of HC§6.2. The four new modules have `Toggle::Always`; thus no key, no default and no gate value changes.

| Module | Tools | Hooks | Verbs | Sentences | Guards | Doctor checks | Config checks | Segments |
|---|---|---|---|---|---|---|---|---|
| `base` | | `token`, `session-start`, `prompt`, `pre-compact`, `guard` | `help`, `status`, `usage`, `compact`, `redaction`, `guards`, `work`, `plugins`, `marketplace`, `profile`, `decision` | `redact`, `attribution`, `nav` | `redaction`, `attribution`, `navigation` | `agents`, `act-lite`, `secret-store`, `providers`, `server`, `plugins`, `repo-policy` | `catalog`, `server-token`, `roles`, `schema-rules`, `provider-flags`, `redaction`, `update-clients` | |
| `results` | `result_view`, `result_search`, `result_tree` | `trim` | `results` | `store` | `output` | | | `trimmed` (SL§6.1) |
| `work_units` | `work_begin`, `work_verdict` | `work` | `units` | `trailer` | `scope`, `trailers`, `claims`, `repeat`, `dispositions` | | | |
| `compact_tool` | `compact` | | `compact-tool` | | | | | |
| `workspace_tool` | `workspace_down` | | | | | | | |
| `mail` | `mail_send`, `mail_read`, `mail_list` | | `mail` | | | | | `name`, `mail` (SL§6.1) |
| `statusline` | | `statusline` | `statusline` | | | `icons`, `preview` (P5-5) | `statusline` | each line 1 segment of SL§6.1 that is not of `results` or `mail` |
| `plan` | `plan_status` (P5-7) | | `plan` (P5-7) | | | | | the nine line 2 segments of SL§6.8 |
| `workspace` | | `workspace` | `down`, `ls`, `workspace` | | | `tmux`, `workspace-files`, `mail-twin` | `limits-members`, `mail`, `loadouts` | |
| `lead_edit` | | `role-guard` | `lead-edit` (P5-41) | | `lead` | | `limits-lead-edit` | |

**Change 2026-12-05 (plugin host design PH§12, PH§6.1, PH§6.13, D2, D5; node PH-27).** The table above is the history text. The module table is now the plugin table of PH§6.1, as built. `Module::ALL` holds three core modules, in this order: `base`, `results`, `statusline` (`crates/zygo-core/src/module/mod.rs:202`).

| Core module | Tools | Hooks | Verbs | Sentences | Guards | Doctor checks | Config checks | Segments |
|---|---|---|---|---|---|---|---|---|
| `base` | | `token`, `session-start`, `prompt`, `pre-compact`, `guard` | `help`, `status`, `usage`, `compact`, `redaction`, `guards`, `units`, `work`, `plugins`, `marketplace`, `profile`, `compact-tool`, `decision`, `mail` | `redact`, `attribution`, `nav` | `redaction`, `attribution`, `navigation` | `agents`, `act-lite`, `secret-store`, `providers`, `server`, `plugins`, `repo-policy` | `catalog`, `server-token`, `roles`, `schema-rules`, `provider-flags`, `redaction`, `update-clients`, `output-style` | |
| `results` | `result_view`, `result_search`, `result_tree` | `trim` | `results` | `store` | `output` | | | `trimmed` |
| `statusline` | | `statusline` | `statusline` | | | `icons`, `preview` | `statusline` | the frame: it places, colors and drops the segments of the plugins |

The default set, in the order of PH§6.1 (each manifest is `plugins/<name>/zygo/plugin.toml`; the built-in data lists each one in `default_on`, §15.9):

| Plugin | Toggle (§15.4) | Contributions | Rights | Replaces module |
|---|---|---|---|---|
| `zygo-shaping` | `results` | filters `cargo-test`, `pytest`, `go-test`, `dedup` | none | the filters of `results` |
| `zygo-hud` | none | the 19 line 1 segments `phase`, `work`, `worktree`, `model`, `profile`, `ctx`, `bar`, `threshold`, `tokens`, `spend`, `cache`, `runtime`, `stale`, `marker`, `update`, `git`, `effort`, `mode`, `percent` (D31) | none | the line 1 segments of `statusline` |
| `zygo-work` | `work_units`; the plan and lead-edit contributions are `ungated` (D56) | tools `work_begin`, `plan_status`; hooks `work`, `role-guard`; guards `scope`, `trailers`, `claims`, `repeat`, `dispositions`, `lead`; verbs `plan`, `lead-edit`; config check `limits-lead-edit`; sentence `trailer`; metrics `units`, `guard_events`; the nine line 2 segments `plan.*` | git, probe, `work_units` (D32, D54); config `limits`; `[limits]` for its two hooks | `work_units`, `plan`, `lead_edit` |
| `zygo-compact` | `compact_tool` | tool `compact` | none | `compact_tool` |
| `zygo-workspace` | none; its tool `workspace_down` checks `workspace_tool` | tool `workspace_down`; hook `workspace`; verbs `up`, `down`, `ls`, `workspace`; doctor check `mail-twin`; config checks `limits-members`, `mail`, `loadouts` (D52) | exec with the full environment `tmux`, `zygo`, `systemd-run`; zygo verbs `down`, `ws`, `mail`; git; probe; fs `workspace`, `repo:read`; nine environment names; config `profile`, `server`, `limits`, `mail`, `workspace`, `loadout`; `[limits]` | `workspace`, `workspace_tool` |
| `zygo-mail` | `mail` | tools `mail_send`, `mail_read`, `mail_list`; verb `mail` (with `watch` and `sync`); segments `name`, `mail` | exec with the full environment `zygo`, `tmux`; zygo verb `mail`; git; probe; fs `workspace`; environment names `ZYGO_WORKSPACE`, `ZYGO_PANE`, `ZYGO_SESSION`, `TMUX`; config `mail`; `[limits]` for its tools | `mail`, and the crate `zygo-mail-sync` (removed) |

These parts of the moved modules stay in the core:

- The verbs `compact-tool` and `units` stay verbs of `base`: each writes a `[features]` key, which is core state (D37, D57).
- The tool `work_verdict` stays a core tool (`crates/zygo-mcp/src/tools/work.rs`, D55).
- The verb `mail` stays declared in `base`: the core keeps its command line, the workspace lookup and the poll of `watch`; the plugin gives the mail and the mail sync (`crates/zygo/src/cmd/mail.rs`).
- `zygo workspace approve`, the doctor checks `tmux` and `workspace-files`, and the front parts of the `workspace` hook and of `zygo up` stay core (D51).
- `zygo lead-edit` outside a session is refused by the core before any plugin loads (D58).

The core keeps the declarations of the moved contributions, so the gates, the order lists and the no-change set still apply: `PLUGIN_DECLS` (the declarations of `work_units`, `plan`, `zygo-workspace` and `lead_edit`), `PLUGIN_SEGMENTS`, `PLUGIN_TOGGLES` and `PLUGIN_TOOLS` (`crates/zygo-core/src/module/mod.rs`). A `tool_calls` row of a moved tool keeps the id of the former module (HC§6.9). The on-request plugins of PH§6.1 (`zygo-loop`, `zygo-continue`, `zygo-quota`, `zygo-cargo-build`) are not built yet (D17).

Notes:

- The metrics are those of HC§6.9: two of `results`, two of `work_units`.
- **`plan`.** SL-D11 put the tool `plan_status` in `work_units` and the verb and the line 2 segments in `base`. P5-28 names the plan report as one feature, so it is one module. The gate of the tool is `needs: [SessionDir]`, `also: ["work_units"]`, `listed: WhenActive`. `active` is then true exactly when it was true with SL-D11: a session directory and `work_units` on. The verb and the segments are of an `Always` module, as they were. The only difference is the module id that a `tool_calls` row holds (`plan`, not `work_units`); no row was written yet.
- **`mail` and the `[mail]` table.** `features.mail` switches the mail tools and the session mail item only (`crates/zygo-config/src/features.rs:15`). The `[mail]` config table and the mail sync twin line belong to the mail store and the sync of a workspace, which do not read `features.mail`. Their config check (`crates/zygo-config/src/check.rs:193-222`) and their doctor line (`twin_line`, `crates/zygo/src/cmd/doctor.rs:445-449`) are thus of `workspace`. In the module `mail` they would get the gate of `mail`, and a config with `mail = false` would lose its `[mail]` errors (HC-C1).
- **The `guard` hook and the verb `guards`** are of `base`: the hook runs the redaction guard and the attribution guard with work units off (`run_with`, `crates/zygo-work/src/guards.rs:42-52`).
- **The pre-compact text** is of `base` and is not a sentence contribution (roadmap row P5-28 lists it with Results; FM§12 changes the row): it names `result_view` with `results` off too (`text`, `crates/zygo-hooks/src/pre_compact.rs:305-319`), and that must stay (HC-C1).
- A row that is not built when P5-28 starts (P5-5, P5-7, P5-41) adds its contributions to the module of this table when it is built.
- **The report of HC§6.9.** A module with no tool, no sentence and no metric is not printed by `zygo usage --modules` (a change to HC§6.9, FM§12). Without this, `statusline`, `workspace` and `lead_edit` each print a `no data` block.

What P5-28 does, after the rows of the kinds:

1. It adds the four descriptor files and moves the declarations to the modules of the table.
2. It closes each site that still reads a toggle of a module by a field. The sites, from a search of `crates/*/src` at the commit of this document, and the result for each:

   | Site | Reads today | After P5-28 |
   |---|---|---|
   | `crates/zygo-hooks/src/trim.rs:333` | `ov.results.unwrap_or(sv.results)` | `Toggles` with the sources overrides and view, at the same place (after the view loads) |
   | `crates/zygo-hooks/src/trim.rs:369`; `crates/zygo-work/src/hooks.rs:547-555` (`units_on`) | overrides, view, config, on | `Toggles` with the three sources; `units_on` keeps its name and its callers |
   | `crates/zygo-work/src/guards.rs:191-193` (`store_on`) | view and overrides | removed: the gate of the guard `output` (FM§6.10) |
   | `crates/zygo-hooks/src/session_start.rs:69-75` (`with_overrides`) | overrides over the view, for `results` and `work_units` | a loop over the modules whose `ToggleKey` has `session: true` |
   | `crates/zygo/src/cmd/help.rs:60-67` | the config values, for the `now:` text | the `now` function of the verb row (FM§6.7) |

   Each change is an own check of a handler that moves to `Toggles` with the same sources in the same order (HC§6.3). The no-change set proves the equal result.

   Two sites do not change: `crates/zygo-hooks/src/workspace.rs:253` and `:1081` read `view.mail` alone. The key `mail` has `ViewUse::Both`, which needs the config value too (HC§6.3), and these hooks load no config. The view value is the config value of the launch (`crates/zygo-launch/src/launcher.rs:938-945`), so the read is correct as it is. A config read in the hook would let an edit of the config change a session that runs.
3. The proxy sites (`crates/zygo-proxy/src/session.rs:320-327`, `redact_stage.rs:155`, `:189`, `forward.rs:1039`) read `features.redaction.*`, which are not module toggles (HC-D11). They do not change.

### 6.2 The tool contribution (P5-10) **(author)**

**The declaration.** `ModuleSpec.tools` holds `ToolDecl` values (HC§6.2 rule 1):

```rust
pub struct ToolDecl {
    pub name: &'static str,
    pub gate: Gate,
    pub before: Option<HookCall>,      // the tool-bound hook call (FM§6.6)
    pub listed: &'static str,          // the criterion id that grades the listing (FM§6.14)
}
pub struct HookCall { pub hook: &'static str, pub event: &'static str }
```

The gates are those of HC§6.2 rule 4. `before` is `work`/`begin` for `work_begin`, `work`/`verdict` for `work_verdict`, `work`/`status` for `plan_status` (SL§6.7), and `None` for each other tool. A test in `zygo-core` fails when a `before.hook` is not a declared hook.

**What the declaration does not hold.**

- **The description and the input schema** are in the behavior table, not in `zygo-core`. Reasons: the schema of `work_verdict` is built from constants of the crates above `zygo-core` (`crates/zygo-mcp/src/tools/work.rs:187-202`), and the description of each mail tool depends on the session (`def`, `crates/zygo-mcp/src/tools/mail.rs:247-250`: the end `NO_WAKE` for a direct member, else `NO_POLL`).
- **A capability declaration (FM-D3).** A tool does not declare what it touches. No approval reads such a declaration (roadmap question 7, **operator**), and no check can compare it with the code, so it would be a statement that no test keeps true. Roadmap question 4 leaves this to the spec. What each tool touches today is in the table below, as a record.

**The behavior table.** `crates/zygo-mcp/src/tools/mod.rs`:

```rust
pub struct ToolGroup {
    pub names: &'static [&'static str],                     // the declared names that this row gives
    pub make: fn(&McpCtx) -> Vec<Box<dyn Tool>>,            // the tools of the session
    pub defs: fn(direct: bool) -> Vec<ToolDef>,             // the definitions, with no session
}
pub const TOOLS: &[ToolGroup] = &[ /* compact; results; work; plan_status; workspace_down; mail */ ];
```

- A row is a group, because the tools of one feature share state: the three result tools share one read-back writer (`crates/zygo-mcp/src/tools/results.rs:51-55`), and the three mail tools share one `Mail` value (`mail.rs:137-148`).
- `defs(direct)` gives the definitions with no session. It is the one source of the description and the schema: `Tool::def` of each tool that `make` gives returns the value of `defs` for the member kind of the session. A test compares the two for each tool, for a pane member and for a direct member. The report of HC§6.9 (overhead figure 2) reads `defs(false)`.
- A test calls `table_faults` (HC§6.7) with the declared tool names and the names of all rows.
- `make` of a row is the function of today, with no change to what it gives: `results::tools`, `work::tools`, `workspace_down::tools`, `mail::tools` (FM§6.4). `plan_status` has a row of its own.

**What each tool touches (record).**

| Tool | Reads | Writes | Starts |
|---|---|---|---|
| `compact` | nothing | nothing; the proxy sees the call (`compact.rs:13`) | |
| `result_*` | the result store of the session | one read-back row in the usage store (`results.rs:27-48`) | |
| `work_begin` | nothing | nothing; the `work` hook makes the record (`work.rs:50`) | |
| `work_verdict` | the session view, the config, the overrides | the usage store (`work.rs:262`) | `git`, on a keep above the monitor level (`work.rs:246`) |
| `workspace_down` | `workspace.json` | nothing | `zygo down`, in its own process group, 5 s limit (`workspace_down.rs:104-111`) |
| `mail_*` | the workspace state, the mail store, the config | the mail store, the outbox | `zygo mail sync` for a remote address; a tmux wake (`mail.rs:205-219`) |

### 6.3 Enable and disable; the toggles (P5-11, P5-19) **(author)**

A module is turned on and off only through its `[features]` key, in the layers that HC§6.2 rule 2 gives. There is no approval step and no digest **(operator, 2026-11-27)**. `base`, `statusline`, `plan`, `workspace` and `lead_edit` cannot be turned off.

**Where a key can be set (no change).**

| Layer | Keys |
|---|---|
| Team config, user config | each key |
| Repository `.zygo.toml` | none (`KEPT`, `crates/zygo-config/src/repo_file.rs:48`) |
| Profile | each key whose `ToggleKey.profile` is true: `results`, `work_units`, `compact_tool` |
| Session override | each key whose `ToggleKey.session` is true: `results`, `work_units` |

**What the value does for each kind** is HC§6.3. In short: a tool is not listed; a hook is not wired, but for `trim` (`WhenSupported`); a sentence, a guard, a doctor check and a config check do not run; a verb is not gated; a segment is not gated by the hook (SL-D2). The verbs that change a value stay as they are: `results on|off`, `units on|off`, `compact-tool on|off` (`crates/zygo/src/cmd/results.rs:6-20`, `units.rs:6-13`, `compact_tool.rs:11-23`). `mail` and `workspace_tool` get no verb.

**Derived from the registry.** The typed structs stay: `Features` (`crates/zygo-config/src/features.rs:7-18`), `SessionView` (`crates/zygo-core/src/session_view.rs:19-48`) and `Overrides` (`crates/zygo-core/src/overrides.rs:11-24`). The TOML form, the JSON form and the treatment of an unknown key do not change. Each struct gets a read and a write by key:

```rust
impl Features    { pub fn toggle(&self, key: &str) -> Option<bool>; pub fn set_toggle(&mut self, key: &str, on: bool) -> bool; }
impl SessionView { pub fn toggle(&self, key: &str) -> Option<bool>; pub fn set_toggle(&mut self, key: &str, on: bool) -> bool; }
impl Overrides   { pub fn toggle(&self, key: &str) -> Option<bool>; pub fn set_toggle(&mut self, key: &str, on: bool) -> bool; }
```

`toggle` gives `None` for a key that the struct has no field for, and for an `Overrides` field that is not set. `set_toggle` gives `false` for a key with no field. Each is one `match` on the key, in the file of the struct. These six functions are the only code that maps the text of a toggle key to a field.

The sites that hold a hand-written list of keys today read the registry in its place:

| Site | Today | After P5-19 |
|---|---|---|
| `features_ok` (`crates/zygo-config/src/profile.rs:160-192`) | `"results" \| "work_units" \| "compact_tool"` | the keys with `profile: true`; the texts `not a feature key` and `must be true or false` and the `redaction` part do not change |
| `profile_features` (`crates/zygo-proxy/src/team.rs:234-245`) | the same three keys | the keys with `profile: true` |
| `profile_features` (`crates/zygo-proxy/src/session.rs:428-445`) | the same three keys | the keys with `profile: true`, through `set_toggle` |
| the view write of the launcher (`crates/zygo-launch/src/launcher.rs:938-945`) | four fields | the keys whose `view` is not `No`, through `SessionView::set_toggle` |

`RedactionFeatures` and the `redaction.*` parts of these sites stay by hand (HC-D11). `Merged::with_overrides` (`crates/zygo-config/src/layers.rs:894-927`) does not change: it applies four fields in a fixed order, two of them not toggles, and the order decides which key a team refusal names (`refuse_team`, `:929-935`). `with_session` (`crates/zygo/src/cmd/verbs.rs:256-284`), the read forms' config, stays by hand with it: it applies each of the four fields on its own, through `with_overrides`, and skips a refused field.

**The rule for a new key.** A new `ToggleKey` needs: a field of `Features`; a field of `SessionView` when its `view` is not `No`; a field of `Overrides` when its `session` is true; and its arm in each `match` above. The test of HC§11 item 8 is widened: for each key, `Features::default().toggle(key)` is `Some(default)`; `SessionView::default().toggle(key)` is `Some` exactly when `view` is not `No`; `Overrides::default().set_toggle(key, true)` is true exactly when `session` is true.

### 6.4 The migration of the tools (P5-12) **(author)**

`build_with` (`crates/zygo-mcp/src/tools/mod.rs:14-37`) keeps its name and its signature. Its body becomes:

1. Make the `HostCtx` of the process from the `McpCtx`: the client, the session directory, and `Toggles` with the config source `ctx.features.toggle(key)`. One function makes it; the test of HC§11 item 6 uses the same function.
2. For each row of `TOOLS` in table order, but the two rows of step 3: find the names of the row that `HostCtx::listed` accepts. When none is listed, do not call `make`. Else call `make`, and keep each tool whose name is listed. A tool whose name is not a name of the row is an error.
3. **The two closures of the signature are a test seam, and they keep today's rule.** The closure `results` takes the place of `make` for the row of the result tools, and `work` for the row of `work_begin` and `work_verdict`. For these two rows, `build_with` reads only the toggle of the module (`results`, `work_units`): with the toggle off the closure is not called; with it on the closure is called, and each tool that it gives is kept. The `Need` values of the declarations are not applied to these two rows here. Reason: tests of the no-change set call `build_with` with no session directory and with closures that give tools (`crates/zygo-mcp/tests/mcp_server.rs:294`, `:372-373`, `:404-407`). `build` gives the same list as the gate, because `results::tools` and `work::tools` keep their own session check (below).
4. Put the tools in the order of `order::TOOLS`. A tool of a closure whose name is not in the list keeps its place after the listed tools, in the order in which the closure gave it.
5. Refuse two tools of one name, with today's text (`mod.rs:31-35`).

- `McpCtx` keeps its three fields, and `McpCtx::resolve_with` keeps its overlay of the view and of the overrides (`crates/zygo-mcp/src/tool.rs:66-88`): tests of the no-change set read `ctx.features` after it. `Toggles` then applies the same sources a second time, which gives the same value.
- **The gate code that is removed:** the three `if` lines of `build_with` (`mod.rs:20-27`), and no more.
- **The gate code that stays (FM-D18).** `workspace_down::tools` (`workspace_down.rs:39-46`), `mail::gate` (`mail.rs:97-106`), and the session check of `results::tools` and `work::tools` (`results.rs:52`, `work.rs:20`) keep their checks. Tests of the no-change set call these functions directly and compare the result with an empty list (`mcp_server.rs:670`, `:675`, `:689`, `:1070`; `crates/zygo-mcp/tests/mail_tools.rs:146-150`; `work.rs:347-350`). The host gate runs before them and gives the same answer; the test of HC§11 item 6 proves that for each client and each session kind. They are the second gates that FM-G1 permits. A new tool has no check of its own.
- What also stays in `make`, because it is not a gate (HC§6.3): `workspace_down` gives no tool when the path of the binary cannot be read (`workspace_down.rs:49`); the mail row gives no tool when the config does not load (`mail.rs:52-54`).
- `order::TOOLS` holds `plan_status` directly after `work_verdict`, when P5-7 is built.
- When P5-10 is done before P5-7 starts, P5-7 builds `plan_status` as a declaration and a row of its own (roadmap, "Plan of work" item 6). The closure `work` does not replace that row.

### 6.5 The tool-name users (P5-13) **(author)**

HC§6.11 already makes three sites read the constants of `zygo_core::module::tools`. P5-13 does the rest.

1. **The model-visible name.** `ClientSpec` has the parse `mcp_server` and no function for the other direction (`crates/zygo-core/src/client/mod.rs:264-268`). It gets the field

   ```rust
   /// The model-visible name of the MCP tool (second argument) of the server (first argument), in the client's form.
   pub mcp_tool: fn(&str, &str) -> String,
   ```

   Claude Code: `mcp__<server>__<tool>`. OpenCode: `<server>_<tool>`. A test in `zygo-core` proves, for each client, that `mcp_server(mcp_tool(s, t), t)` is `Some(s)`. The server name is the constant `zygo_core::module::tools::SERVER` (`"zygo"`). The field is a part of descriptor concern 5 (K§6.1.2), which A-6 grades; it is not a new concern (K-D5). The scanner of HC§6.11 and the wiring of FM§6.6 use the field. The first row that needs it adds it: the boundary check of P5-29, or P5-16. P5-13 does items 3 to 5.
2. **The Claude Code matchers** (`crates/zygo-launch/src/client/claude_code/mod.rs:525-526`) come from `ToolDecl.before` (FM§6.6).
3. **The Responses parse** (`responses_compact_tool`, `crates/zygo-proxy/src/window.rs:116-125`) builds its suffix from `tools::COMPACT`. Its form (`mcp__…__compact`) stays in the proxy: the route has no client descriptor, because the Codex client is deferred **(operator, 2026-11-30)**.
4. **A text that names a tool inside a sentence does not change.** The sites: the `STORE` sentence (`crates/zygo-hooks/src/session_text.rs:9`), the pre-compact text (`pre_compact.rs:317`), the mail texts (`crates/zygo-hooks/src/mail.rs:13-122`, `crates/zygo-workspace/src/mail/wake.rs:22`), the marker texts (`crates/zygo-results/src/view.rs:22`, `:37`), the guard texts (`crates/zygo-work/src/guards.rs:26`, `hooks.rs:163`) and `crates/zygo-workspace/src/down.rs:102`. A tool name cannot change (HC-C1), and the scanner does not flag a name inside other text (HC§6.11). A sentence that is built from the registry would be one more mechanism for no failure that can occur.
5. **The proxy and `compact`.** The proxy names the tool by its constant. The declaration holds no field for the proxy behavior: one reader exists, and the constant is the link.

### 6.6 The hook contribution (P5-16) **(author)**

**The hook table.** `TABLE` keeps its name and its row type (HC§6.1). The test of HC§11 item 7 becomes a `table_faults` call with the declared hook names and the row names. `run` (`crates/zygo/src/cmd/hook.rs:84-129`) does not change: the lookup is by name, the exit code is 0 (HC-C2).

**The host gates no hook call (FM-D7).** HC-D20 lets P5-16 move a check to the host where the no-change set proves an equal result. P5-16 moves none. Each handler makes its checks in an order that is behavior (`trim` gives the mechanics text before it reads `results`; `work --event verdict` refuses a subagent before it reads `work_units`), and a move gives the user nothing.

**The wiring of Claude Code.** The function `hooks` (`crates/zygo-launch/src/client/claude_code/mod.rs:504-568`) becomes a walk over one table of the adapter:

```rust
struct Wire { event: &'static str, matcher: Option<&'static str>, hook: &'static str, args: &'static str, when: When }
enum When { Always, Member, NotMember }
const WIRING: &[Wire];          // in the order of today, for each event
const TOOL_CALLS_AFTER: &str = "guard";   // the tool-bound entries follow this hook in PreToolUse
const OWN_KEY: &[&str] = &["token", "statusline"];   // wired by a settings key of their own
```

The rows of `WIRING`, which are today's entries:

| Event | Matcher | Hook and arguments | `when` |
|---|---|---|---|
| `PreToolUse` | `Edit\|Write\|NotebookEdit` | `role-guard` | `Always` |
| `PreToolUse` | `Edit\|Write\|NotebookEdit\|Read\|Bash` | `guard` | `Always` |
| `PreToolUse` | `*` | `workspace --event pre-tool` | `Always` |
| `PostToolUse` | `Bash\|Read\|Grep\|Glob\|WebFetch` | `trim` | `Always` |
| `PostToolUse` | `*` | `work` | `Always` |
| `PostToolUse` | `*` | `workspace --event tool-end` | `Always` |
| `PostToolUseFailure` | `*` | `work` | `Always` |
| `PostToolUseFailure` | `*` | `workspace --event tool-end` | `Always` |
| `SubagentStop` | none | `work` | `Always` |
| `SubagentStop` | none | `workspace --event subagent-stop` | `Always` |
| `Stop`, `StopFailure` | none | `workspace --event stop` | `Always` |
| `SessionEnd` | none | `workspace --event session-end` | `Always` |
| `SessionStart` | none | `session-start --event member` | `Member` |
| `SessionStart` | none | `session-start` | `NotMember` |
| `UserPromptSubmit` | none | `prompt` | `Always` |
| `UserPromptSubmit` | none | `workspace --event prompt` | `Always` |
| `SubagentStart` | none | `session-start` | `Always` |
| `SubagentStart` | none | `workspace --event subagent-start` | `Always` |
| `PreCompact` | none | `pre-compact` | `Always` |

Rules:

1. An entry is written when `HostCtx::listed` accepts the module and the gate of its hook, and its `when` holds. This gives today's conditions: `role-guard` has `Need::Lead`; `workspace` has `Need::Member`; `work` is `WhenActive` with the toggle `work_units`; `trim` is `WhenSupported` (HC§6.2 rule 4). `When` is only for the two forms of `session-start`.
2. **The tool-bound entries.** For each declared tool with a `before`, in `order::TOOLS` order, one `PreToolUse` entry is written when the tool is listed for the launch: the matcher is `mcp_tool(SERVER, name)`, the command is `<hook> --event <event>`. They follow the entry of `TOOL_CALLS_AFTER`. This gives today's two entries (`:525-526`) and the `plan_status` entry of SL§6.7.
3. The entry form, the key of an event with no entry, and the two settings keys of `OWN_KEY` are those of today (`:506-512`, `:542-547`, `:581`). No entry has a timeout, as today.
4. A test in `zygo-launch` calls `table_faults` with the declared hook names and the distinct hook names of `WIRING` and `OWN_KEY`. Thus a new hook fails the test until the adapter wires it or names it as not called (rule 5).
5. An adapter has a list `NOT_CALLED: &[(&str, &str)]` (hook name, reason) for a hook that the client cannot call. For Claude Code it is empty.

**The wiring of OpenCode.** The V2 plugin of P5-35 is one static file with one substitution, and its conditions run in the plugin from the environment (today: `crates/zygo-launch/src/client/opencode/mod.rs:26` (`PLUGIN`), `:585` (the substitution); V§6.4.1). Its text is in the no-change set (FM-C5). P5-16 does not generate it and does not change it. The adapter gets two lists, which state what the plugin does:

- `CALLED`: the hooks that the plugin runs. By V§6.4.4 to V§6.4.7 these are `workspace`, `role-guard`, `guard`, `trim`, `work`, `session-start` and `pre-compact`.
- `NOT_CALLED`: `token`, `statusline` and `prompt`, each with its reason (the client has no key helper hook, no status surface; for `prompt`: OpenCode gets no `/zygo:<verb>` commands, only the `zygo-cli` skill (base spec §15.5); the plugin's prompt hook point gives the session id only, for the mail line and `ws("prompt")`, and never sends the prompt text to `zygo hook prompt`; `crates/zygo-launch/src/client/opencode/mod.rs:45`). *(changed 2026-12-02, FM-32, D58 f of FM-10.)*

A test calls `table_faults` with the declared hook names and the names of the two lists, and it finds a call of each `CALLED` hook in the plugin text. The lists follow the plugin: when the plugin of P5-35 differs from the list above, the row writes the lists from the plugin.

The plugin runs `work` and `trim` at each tool call with no check of a toggle; the handler decides (`crates/zygo-launch/src/client/opencode/opencode-plugin.js:281` (`trim`), `:287` (`work`)). That stays. A gate of the launch in the plugin would change what a session override does on OpenCode.

**The client adapter trait** does not change. The tables are private to each adapter.

### 6.7 The verb contribution (P5-17) **(author)**

Today a verb is four hand-written things: a row of `SPECS` (`crates/zygo-core/src/verbs.rs:19-49`), a row of `VERBS` at the same index (`crates/zygo/src/cmd/verbs.rs:41-62`), a variant of `Cmd` with its dispatch arm (`crates/zygo/src/cmd/mod.rs:245-380`, `:589-631`), and for eight verbs an arm of the `now:` text (`value`, `crates/zygo/src/cmd/help.rs:43-70`). Three more lists name verbs: the slash argument texts and bodies of `down` and `mail` (`crates/zygo-plugins/src/embedded.rs:11-15`, `:36-40`), `NO_SHELL_FORM` (`crates/zygo-hooks/src/prompt.rs:20`), and the `decision` case of `run_verb` (`mod.rs:502`).

**What stays, because tests of the no-change set read it.** `VERB_SPECS` is a slice of `VerbSpec`; `VERBS` is a slice of `Verb`, and the row `i` of `VERBS` points to the row `i` of `VERB_SPECS` (`std::ptr::eq(v.spec, &specs[i])`, `crates/zygo/tests/cli_surface.rs:194-198`; `v.spec.name`, `crates/zygo/tests/slash_parity.rs:351`, `:515`, `:539`; `for v in VERB_SPECS`, `crates/zygo-plugins/tests/snapshot.rs:27-28`). HC§6.1 keeps a table and its row type in this case. Thus the two lists and their tie by position stay.

**The declaration.** `ModuleSpec.verbs` holds `VerbDecl { name, gate, capability }` (the gate is not applied, HC§6.3; `capability` is FM§6.14). It says which module owns the verb. `order::VERBS` is the order of `VERB_SPECS` (HC§11 item 7).

**The verb data.** `VerbSpec` (`crates/zygo-core/src/verbs.rs:12-17`) gets four fields, which take the place of the three side lists:

```rust
pub struct VerbSpec {
    pub name: &'static str,
    pub args: &'static str,
    pub summary: &'static str,
    pub scope: Scope,
    pub slash_args: Option<&'static str>,    // the argument hint of the slash form, when it differs (down, mail)
    pub slash_body: Option<&'static str>,    // the body of the command file, when it differs (down, mail)
    pub shell_fallback: bool,                // false: the timeout reply names no shell command (down, workspace, lead-edit; D37)
    pub raw_args: bool,                      // true: the arguments go to the handler with no --save parse (decision)
}
```

`DOWN_SLASH_ARGS`, `MAIL_SLASH_ARGS` (`verbs.rs:54-57`), `DOWN_BODY`, `MAIL_BODY` (`crates/zygo-plugins/src/embedded.rs:11-15`) and `NO_SHELL_FORM` (`crates/zygo-hooks/src/prompt.rs:20`) go away; their values are the field values. The fallback of the prompt hook to the verb `help` for a name that is not known stays (`prompt.rs:115-119`).

**The behavior table.** `Verb` keeps `spec` and `handler` and gets one field:

```rust
pub struct Verb { pub spec: &'static VerbSpec, pub handler: VerbFn, pub now: Option<NowFn> }
pub type NowFn = fn(&VerbCtx, Option<&Merged>, bool) -> Option<String>;
```

`now` gives the text after `now: ` in `zygo help`. Its arguments are those of `value` today, without the name (`crates/zygo/src/cmd/help.rs:43`): the verb context, the config when it loads, and the C7 flag `hide`. `help.rs` loads the config one time, as today (`:73`), and has no `match` on a verb name. A test calls `table_faults` with the declared verb names and the names of `VERB_SPECS`.

**The command line.** The `Cmd` variants stay: clap makes `zygo --help` and `zygo <verb> --help` from them, and both are pinned (HC§6.10; `every_verb_has_a_row_and_a_cli_command`, `slash_parity.rs:349-361`). The dispatch finds a verb by the name of the parsed subcommand and calls `run_verb`; `run_verb` reads `raw_args` and compares no name (`crates/zygo/src/cmd/mod.rs:500-506`). The dispatch keeps an arm only for a command that is not a verb, and for the four verbs that have a shell path of their own: `down`, `ls`, `decision` and `mail` (`mod.rs:595-610`).

**The slash form and the command files** read `VerbSpec`: the prompt hook reads `shell_fallback`; `embedded::files()` reads `slash_args` and `slash_body` (`embedded.rs:23-56`). The golden of the embedded files proves the equal bytes.

**What a new verb is after P5-17:** a `VerbDecl` in its module, a row of `VERB_SPECS`, a row of `VERBS` at the same place, and a `Cmd` variant. The tests name each missing piece: `table_faults`, the position test of `cli_surface.rs`, and the `--help` test of `slash_parity.rs`. Today it is those four and up to four more edits (the three side lists and the `now` arm).

**A verb whose shell form is refused** (`lead-edit`, L§6.11) keeps its refusal in its handler. `VerbSpec` has no field for it.

### 6.8 The session-text contribution (P5-18) **(author)**

The contribution kind is a sentence of the mechanics text (`mechanics`, `crates/zygo-hooks/src/session_text.rs:18-30`). `order::SENTENCES` is `redact`, `attribution`, `store`, `nav`, `trailer`.

```rust
pub struct SentenceDecl { pub name: &'static str, pub gate: Gate, pub capability: &'static str }   // zygo-core

pub struct Sentence { pub name: &'static str, pub text: &'static str, pub text_for: Option<fn(&SessionView) -> Option<String>>, pub also: Option<fn(&SessionView) -> bool> }
pub const SENTENCES: &[Sentence];                                                                   // session_text.rs
```

- `mechanics(v)` keeps its signature. It makes a `HostCtx` from the view that its caller gives (the client of the view; `Toggles` with the view as its one source), and joins with one space the `text` of each sentence (or the text that its `text_for` gives for the view, when `text_for` is set and gives one), in `order::SENTENCES` order, that is `active` and whose `also` holds.
- The callers apply the overrides to the view before the call, as today (`with_overrides`, `crates/zygo-hooks/src/session_start.rs:69-75`; the launcher calls with the view of the launch, `crates/zygo-launch/src/client/claude_code/mod.rs:443`).
- `store` is of `results` and `trailer` is of `work_units`; their gate is the module toggle, which is the view value (`ViewUse::Replaces`). `redact`, `attribution` and `nav` are of `base`. `nav` has `also: |v| v.navigation`: navigation is switched by a plugin selection, not by a module toggle (§15.4).
- The words do not change (roadmap P5-18). The `text` of a sentence is a constant, so the report of HC§6.9 reads it with no session. Only `nav` sets `text_for`: it gives the sentence with the name of the navigation plugin of the session (NP§6.3), and the `text` of `nav` is the act-lite wording.

**Not a sentence contribution.** The other sections of `build` (`session_text.rs:50-80`: the prompts, the work item, the legend, the alias sentence, the capabilities, the lead edit text) are made from the roles and the limits of the session, in a fixed order. They stay code of `build`. The mail item and the resume note of a member (`crates/zygo-hooks/src/workspace.rs:1041`, `:1085`) and the pre-compact text stay where they are.

### 6.9 The doctor check and the config check contributions (P5-20) **(author)**

**Doctor.** `order::DOCTOR` is `agents`, `act-lite`, `tmux`, `secret-store`, `providers`, `server`, `plugins`, `icons`, `preview`, `repo-policy`, `workspace-files`, `mail-twin`. This is today's order of the lines (`report`, `crates/zygo/src/cmd/doctor.rs:223-272`; `run`, `:504-510`), with `preview` at the place that SL§6.5 gives.

```rust
pub struct DoctorCheck { pub name: &'static str, pub lines: fn(&DoctorCtx) -> Vec<String>, pub in_report: bool }
pub const DOCTOR_CHECKS: &[DoctorCheck];       // crates/zygo/src/cmd/doctor.rs
```

- `DoctorCtx` holds what the functions of today get: the probe environment, the merged config, the paths.
- `report(env, merged)` keeps its signature and gives the lines of the checks with `in_report: true` (the first ten). `run` prints the lines of all checks. The exit code rules do not change (`:451-476`).
- `workspace-files` gives the lines of `definition_lines` (`:277-377`), the pool lines included.

**Config check.** `order::CONFIG` is `catalog`, `server-token`, `roles`, `statusline`, `limits-members`, `limits-lead-edit`, `mail`, `schema-rules`, `loadouts`, `provider-flags`, `redaction`, `update-clients` (node UP-7, client model design K§6.5.4). The names up to `redaction` are today's order of the rule blocks of `check_with` (`crates/zygo-config/src/check.rs:111-262`); `update-clients` is not one of those blocks: it is a `ConfigCheck` function of its own (`update_clients`, the last row of `CONFIG_CHECKS`).

```rust
pub struct ConfigCheck { pub name: &'static str, pub run: fn(&Config, RepositoryLoadout) -> Vec<Violation> }
pub const CONFIG_CHECKS: &[ConfigCheck];       // crates/zygo-config/src/check.rs
```

- `check` and `check_with` keep their signatures, the type `Violation` and the order of the result: the violations of each check, in `order::CONFIG` order.
- The violations that the verb adds itself (`loadout_checks`, `release_violations`, the workspace files warning; `crates/zygo/src/cmd/config.rs:275-309`) stay in the verb.

**The gate.** Each check of today is of an `Always` module (FM§6.1), so the gate is true for each, and no line changes. The declaration of a check has `clients: All` and no `Need`; a test in `zygo-core` fails on a breach, because `zygo doctor` and `zygo config check` run with no client and no session. The process makes its `Toggles` from the merged config only.

Each table has its `table_faults` test.

### 6.10 The guard registry (P5-21) **(author)**

`enum Guard` (`crates/zygo-work/src/policy.rs:8-21`) stays as the id type of a guard: the log, the usage store and the tests use it. It gets `Guard::ALL`. The declarations give the owner and the gate; the behavior table gives the rest.

```rust
pub struct GuardDecl { pub name: &'static str, pub gate: Gate, pub capability: &'static str }     // zygo-core

pub struct GuardRow {
    pub name: &'static str,
    pub id: Guard,
    pub level: LevelRule,
    pub pre_tool: Option<fn(&PreTool, Level) -> Option<String>>,    // the text of the event, when the guard finds one
}
pub enum LevelRule { Fixed(Level), Policy }
pub const GUARDS: &[GuardRow];                                       // crates/zygo-work/src/guards.rs
```

`order::GUARDS` and the declarations:

| Guard | Module | Gate | `level` | `pre_tool` |
|---|---|---|---|---|
| `redaction` | `base` | none | `Fixed(Enforce)` | yes |
| `attribution` | `base` | none | `Fixed(Enforce)` | yes |
| `scope` | `work_units` | none | `Policy` | yes |
| `navigation` | `base` | `also: ["work_units"]` | `Policy` | yes |
| `output` | `results` | `needs: [View]`, `also: ["work_units"]` | `Policy` | yes |
| `trailers` | `work_units` | none | `Policy` | yes |
| `claims` | `work_units` | none | `Policy` | no |
| `repeat` | `work_units` | none | `Fixed(Monitor)` | no |
| `dispositions` | `work_units` | none | `Policy` | no |
| `lead` | `lead_edit` | `needs: [Lead]` | `Fixed(Enforce)` | no |

**The chain.** `guard_tool` (`crates/zygo-work/src/guards.rs:58-121`) keeps its signature. It makes one `PreTool` value with what the blocks of today compute (the tool, its input, the agent, the `cwd`, the command and its segments, the open unit, the edit path, the session), then walks `order::GUARDS`. For each row with a `pre_tool`:

1. Skip the row when the guard is not `active`.
2. Skip the row when its `level` is `Policy` and the call has no policy.
3. Call `pre_tool` with the level (`Fixed`, or `Policy::level`). A text makes one event.

`record` and `print` do not change (`:126-179`).

- This is today's result. With no policy, only `redaction` and `attribution` run (`run_with`, `:42-52`). The `HostCtx` of the hook has the toggle sources of `units_on` (overrides, view, config; `crates/zygo-work/src/hooks.rs:547-555`), so a guard of `work_units`, or with `also: ["work_units"]`, is active exactly when `units_on` is true.
- **`output`.** Today it needs `store_on`: the view loads, and the override or the view value of `results` is true (`:191-193`). The gate gives the same: `Need::View`, and the toggle `results` (override, then view). `store_on` is removed.
- **`navigation`** keeps its test of `view.navigation` in its `pre_tool` (`:97-101`); that value is not a module toggle.
- **The four guards with no `pre_tool`** keep their call sites and their checks: `claims` and `repeat` in the `work` hook (`hooks.rs:473-476`, `:513-519`), `lead` in the `role-guard` hook (`crates/zygo-hooks/src/role_guard.rs:73-79`), `dispositions` in `work_verdict` (`crates/zygo-mcp/src/tools/work.rs:42-46`). The registry holds their name, their owner and their level rule.
- `Guard::name` and `Policy::level` (`policy.rs:28`, `:71-77`) read the row. `Guard::CONFIGURED` and `zygo_config::GUARDS` (`crates/zygo-config/src/schema.rs:526`) do not change: they are the keys of `[guards]` and the order of the levels line.
- Tests: `table_faults` with the declared guard names and the row names; each `Guard` of `Guard::ALL` has one row.

### 6.11 The closed registries **(author)**

Each one follows HC§6.8: one constant table in its own crate, a test, one construction site, the order of the table. None is in `ModuleSpec`.

#### 6.11.1 Work-item sources (P5-22)

```rust
pub struct SourceRow { pub name: &'static str, pub make: fn() -> Box<dyn Source> }
pub const SOURCES: &[SourceRow];        // crates/zygo-work/src/sources.rs: work-graph, beads, github, branch
```

- `by_name` (`sources.rs:32-40`) finds the row. The trait `Source` (`:20-30`) does not change.
- A name of `[work] sources` that has no row is skipped with no message, as today (`crates/zygo-work/src/current.rs:100`, `:143`).
- A test: the names are unique; the names equal the default value of `[work] sources` (`crates/zygo-config/src/schema.rs:627-637`), in that order; `make().name()` of each row is its name.
- **No `progress` method (FM-D12).** The roadmap row holds an author recommendation for one. SL§6.6 gave the plan reader as one function of `zygo-work` with rules that are those of a file tree (the main worktree, no process, a size limit, a time limit). One format exists. A method with one implementer, whose contract is those file rules, binds the reader to the format as much as the function does. A second format adds the method when it exists.

#### 6.11.2 Output shapers and runners (P5-23)

A `Shaper` is the label of the step that changed the text; the steps run in one fixed order (`run`, `crates/zygo-results/src/shape/mod.rs:41-84`). The order stays **(operator, O§7)**.

```rust
impl Shaper { pub const ALL: [Shaper; 9]; }
pub const SHAPERS: &[(Shaper, &'static str)];       // shape/mod.rs: the name of each label

pub struct RunnerRow {
    pub id: Runner,
    pub shaper: Shaper,
    pub hidden_by: fn(&str) -> bool,
    pub has_summary: fn(&str) -> bool,
    pub section: fn(&str) -> Vec<bool>,
    pub may_have_section: fn(&str) -> bool,
    pub view: /* the type of the three view functions of runner.rs:149-153 */,
}
pub const RUNNERS: &[RunnerRow];                    // shape/runner.rs: libtest, pytest, gotest
```

- `Shaper::as_str` reads `SHAPERS` (`mod.rs:142-152`). The names do not change: the usage store holds them (`trims.shaper`).
- The five `match` sites on `Runner` (`runner.rs:90-162`) read the row. `ALL_RUNNERS` (`command.rs:406`) and the list at `runner.rs:169` are the ids of `RUNNERS` in table order, which is the order that O§7.6 names ("in the table's order").
- `runners_of` (`command.rs:1092-1109`) stays a function: it is the grammar of a command line.
- Tests: each `Shaper` has one name and the names are unique; each `Runner` has one row. Each list of all variants is made by an exhaustive `match`, as `all_has_every_step` does (`mod.rs:178-195`).

#### 6.11.3 Proxy stages (P5-24)

```rust
pub struct StageRow { pub name: &'static str, pub make: fn(&StageDeps) -> Arc<dyn Stage> }
pub const STAGES: &[StageRow];          // crates/zygo-proxy/src/pipeline.rs
```

- The rows, in order, with the names of §7.3: `resolution` (`PassthroughStage`), `meter` (`WindowStage`), `cache` (`CacheStage`), `provider` (`ProviderStage`), `redaction` (`RedactStage`).
- `StageDeps` holds what the three constructors of today pass: the key resolver, the test hosts, the redaction limits.
- `Pipeline::with` (`pipeline.rs:159-161`) is the one construction site. `Pipeline::new`, `with_test_hosts` and `with_redact_limits` keep their signatures. The field `stages` stays public: a test builds a pipeline from one stage (`crates/zygo-proxy/tests/claude_kind.rs:1480`).
- No toggle adds or removes a stage. The `redaction.*` checks stay inside `RedactStage` (FM-C2).
- No test pins the order today. The row adds one: the names of `STAGES` are the five names above, in that order.

#### 6.11.4 Dialect translators (P5-24)

```rust
pub struct Translator { pub upstream: Dialect, pub request: RequestFn, pub response: ResponseFn }
pub const TRANSLATORS: &[Translator];   // crates/zygo-proxy/src/translate/mod.rs: openai, openai-chat
```

- `translate_request` (`translate/mod.rs:39-48`) finds the row of `to`. With no row it gives today's error, `no translation to this dialect`.
- `translate_response` (`:50-57`) finds the row of `from`. With no row it uses the row of `openai`, as the `_` arm does today.
- A test: each `Dialect` but `Anthropic` has one row.
- **Not in the table.** The stream mapper, the Responses client direction (`responses_client.rs`), and the ten other sites that branch on the dialect (the error shape, the upstream path, the credential header, the usage line, the effort field and others) stay as they are. Each of the ten is an exhaustive `match`, so the compiler names each one when a dialect is added. A table would make that a failure at run time.

#### 6.11.5 The multiplexer factory (P5-26)

```rust
pub type Mux = tmux::Tmux;                                        // crates/zygo-workspace/src/mux/mod.rs
pub fn open(program: PathBuf, socket: Option<PathBuf>) -> Mux;    // the one construction site
```

- `Tmux::new` becomes visible only inside `mux` (`pub(super)`), and the module `tmux` becomes visible only inside the crate (`pub(crate)`; `crates/zygo-workspace/src/down.rs:579-580` calls two functions of it). The compiler then refuses each construction outside `mux`. The 30 direct sites under `crates/*/src` and the sites in the tests call `mux::open`, and name the type `Mux`.
- `server` (`crates/zygo-workspace/src/up.rs:355-359`) and `mux_of` (`crates/zygo/src/cmd/member.rs:368-370`) stay, and call `open`.
- `Mux` is an alias, not a boxed trait value: one site needs a method that the trait does not have (`run_shell_background`, `crates/zygo-workspace/src/mail/wake.rs:218`), one function needs a `Sync` type (`after_send_with`, `wake.rs:424`), and tmux is the only backend (OP5). A second backend makes `Mux` an enum; the sites do not change then.
- The three functions that find the tmux program (`crates/zygo/src/cmd/mod.rs:119`, `crates/zygo-hooks/src/workspace.rs:704`, `crates/zygo-mcp/src/tools/mail.rs:110`) are not construction and do not change.

### 6.12 The order of the rows

| Row | Waits for |
|---|---|
| P5-10 | P5-15; the `tools/list` goldens of P5-29 |
| P5-12 | P5-10 |
| P5-11, P5-19 | P5-15 (one row can build both; they have one design, FM§6.3) |
| P5-13 | P5-12 |
| P5-16 | P5-15; P5-10 (`ToolDecl.before`); P5-35 with its plugin golden. It adds `mcp_tool` when the boundary check of P5-29 did not (FM§6.5) |
| P5-17, P5-18, P5-20, P5-21 | P5-15; the goldens of P5-29 |
| P5-22, P5-23, P5-24, P5-26 | nothing of this document; P5-25 when the table uses `table_faults` |
| P5-14 | P5-12 |
| P5-28 | P5-12, P5-16 to P5-21; P5-1 for the segments |
| P5-30 | P5-28 |

P5-22 no longer waits for P5-6 (FM-D12).

### 6.13 The no-change set

The set of HC§6.10 applies. Added to it, as tests that exist and compare exact values: `crates/zygo-work/tests/guards.rs` and `policy.rs` (P5-21); `crates/zygo-config/tests/config_layers.rs`, `profile.rs` and `loadout_gate.rs` (P5-19, P5-20); `crates/zygo-hooks/tests/shaping.rs` (P5-23); `crates/zygo-proxy/tests/claude_kind.rs` (P5-24).

One more edit is permitted in a test file, besides those of HC§6.10: the construction of the multiplexer (`Tmux::new(…)` becomes `mux::open(…)`, and the type name), in the P5-26 row only.

### 6.14 Conformance (P5-14, P5-30) **(author)**

**Tools (P5-14).** `ToolDecl.listed` names the criterion that says that the tool is listed to the model. The registry (`docs/conformance/capabilities.toml`) gets these criteria; no capability changes its tier:

| Criterion | Text | Tools | Claude Code | OpenCode |
|---|---|---|---|---|
| A-17.1 (exists) | The `compact` tool is listed to the model. | `compact` | met | not-met |
| A-7.8 | The tools `result_view`, `result_search` and `result_tree` are listed to the model of a session with `[features] results` on. | the three result tools | met | met |
| A-19.5 | The tools `work_begin` and `work_verdict` are listed to the model of a session with `[features] work_units` on. | the two work tools | met | met |
| WA-3.5 | The tools `mail_send`, `mail_read` and `mail_list` are listed to the model of a member with `[features] mail` on. | the three mail tools | met | met |
| WA-4.1 (new capability WA-4, "Workspace stop tool", tier extra, standard text: "The `workspace_down` MCP tool (workspaces design AU65).") | The `workspace_down` tool is listed to the model of a pane member with `[features] workspace_tool` on. | `workspace_down` | met | met |
| A-9.11 (with P5-7) | The `plan_status` tool is listed to the model of a session with `[features] work_units` on. | `plan_status` | met | met |

The evidence of each `met` grade is the `tools/list` golden test of that client (HC§6.10).

The conformance test (`crates/zygo-core/tests/conformance.rs`) gets one check: for each declared tool and each client of `Agent::ALL`, the grade of `listed` is `met` exactly when the `clients` of the tool's gate and of its module's gate accept the descriptor of the client. Thus a tool that a client does not get cannot be graded `met`, and a `Clients::Fact` cannot change with no change of the grade. The feature matrix shows the new criteria in the cells of A-7, A-9, A-19, WA-3 and WA-4, with no change to the generator.

**The other kinds (P5-30).** `HookDecl`, `VerbDecl`, `SentenceDecl`, `GuardDecl` and `SegDecl` each have the field `capability: &'static str`: the id of the capability that grades the client support of the contribution. A doctor check, a config check and a metric do not depend on the client and get no field. The values:

| Contribution | Capability |
|---|---|
| hook `token` | A-1 |
| hooks `trim` | A-7 |
| hook `session-start`; each sentence | A-8 |
| hook `statusline`; each segment | A-9 |
| hook `role-guard`; guard `lead` | A-15 |
| hook `pre-compact` | A-18 |
| hooks `work`, `guard`; each other guard | A-19 |
| hook `workspace` | WA-2 |
| hook `prompt`; each verb | A-23 (new) |

- **A-23, "Slash verbs", tier extra** (A-22 is the update notices, K-D42). Standard text: "A typed `/zygo:<verb>` line runs the verb (§17.1)." Criterion A-23.1: "A typed `/zygo:<verb>` line runs the verb, and the line does not reach the model." Claude Code: met, with the evidence `test:crates/zygo/tests/slash_parity.rs::slash_and_cli_same_reply_and_effect_for_every_verb`. OpenCode: not-met, with the reason "zygo has no prompt hook for OpenCode (base spec 17.1)". The union rule (K-D5) asks for this capability: the slash form is a feature that one client supports, and no capability names it today.
- The conformance test gets one more check: the `capability` of each declaration, and the `listed` of each tool, is an id of the registry.
- No check compares a hook or a segment with a grade. A capability of this kind can be `met` through a second path (A-9 is met on OpenCode through `zygo status`), so the declaration cannot decide the grade.

### 6.15 Owners of state

| State | Owner | Readers |
|---|---|---|
| A declaration and its fields | the descriptor file of its module (`crates/zygo-core/src/module/<id>.rs`) | each seam |
| The description and the schema of a tool | `defs` of its row in `TOOLS` | `Tool::def`; the report of HC§6.9 |
| The value of a toggle | `Toggles` (HC§6.12); its sources are `Features`, `SessionView` and `Overrides`, each read by key | the gate; the handlers |
| The Claude Code hook wiring | `WIRING` of the Claude Code adapter, with the declarations | the launcher |
| The hooks that OpenCode calls | the plugin text (P5-35); `CALLED` and `NOT_CALLED` state it | the test of FM§6.6 |
| The verb data | `VERB_SPECS`; the owner module of a verb is its `VerbDecl` | help, the prompt hook, the embedded files |
| The level of a guard | `GuardRow.level`, with `Policy` | the chain; the four other call sites |
| The construction of the multiplexer | `mux::open` | each caller |

### 6.16 Flows and hostile input

- **Normal path.** `zygo mcp` starts, makes its `HostCtx`, and `build_with` lists the tools (FM§6.4). The launcher makes its `HostCtx` and writes the wiring (FM§6.6). A hook process runs its handler; a seam inside it (`mechanics`, `guard_tool`) makes its `HostCtx` from what the handler read.
- **A failure partway.** A row of `TOOLS` whose `make` gives no tool (the config does not load, the binary path cannot be read) gives a shorter list; the server starts. A view that does not load makes each contribution with `Need::View` not supported (HC§6.3). A `table_faults` fault is a test failure, not a failure at run time; at run time a declared tool with no row is not listed, and a hook with no `TABLE` row gives the `unknown hook` line and exit 0 (`hook.rs:95-98`).
- **Two actors.** The registry and each table are constants. Two processes share no state through them. A session override that changes during a session is read by each new hook process, as today; the tool list and the wiring keep the value of the launch (HC§6.13).
- **Each other entry to the same behavior.** The slash form and the shell form of a verb use one row of `VERBS`. `mechanics` has three callers, and each one gets the same sentences for one view. A guard is reached from the Claude Code hook and from the OpenCode plugin through the same `guard` hook.
- **Hostile input.** This design adds no input from outside: the declarations and the tables are compiled. The inputs that exist keep their rules: a toggle key in a profile is checked by `features_ok` against the registry; a key that is not in the registry is refused there with `not a feature key`, as today. `toggle` and `set_toggle` take a key that is not known and give `None` or `false`; they do not panic. A tool name in a `tools/call` that is not listed is unknown, as today (`crates/zygo-mcp/src/server.rs:135`).

## 7. Decisions

| Id | Decision | By |
|---|---|---|
| FM-D1 | `base` is divided: the modules `statusline`, `plan`, `workspace` and `lead_edit`, each `Always`; the contributions of FM§6.1 | author |
| FM-D2 | The plan report is one module `plan`; `plan_status` has `also: ["work_units"]` (changes the owner that SL-D11 gave; the behavior is the same) | author |
| FM-D3 | A tool declares no capability (what it touches); question 4 | author |
| FM-D4 | The description and the schema of a tool are in its row (`defs`), not in `zygo-core`; a row is a group of tools | author |
| FM-D5 | A tool-bound hook call is a field of the tool declaration (`before`); the proxy behavior of `compact` is not a field; question 5 | author |
| FM-D6 | The typed structs `Features`, `SessionView` and `Overrides` stay; each gets a read and a write by key; the key lists come from the registry; question 6 | author |
| FM-D7 | The host gates no hook call; P5-16 moves no own check | author |
| FM-D8 | The Claude Code wiring is one table of the adapter and the declarations; the OpenCode plugin is not generated, and two lists state what it calls | author |
| FM-D9 | `VERB_SPECS` and `VERBS` stay, tied by position, because tests of the no-change set read them; `VerbSpec` takes the three side lists; `Verb` gets `now`; the dispatch is by name; the `Cmd` variants stay | author |
| FM-D10 | The sentence kind is the mechanics sentences only; the other sections of the session text stay code | author |
| FM-D11 | `enum Guard` stays; the chain walks `order::GUARDS`; the four guards outside the chain keep their call sites | author |
| FM-D12 | The source contract gets no `progress` method (changes the recommendation of roadmap row P5-22) | author |
| FM-D13 | The translator table holds the two translate functions only; the ten other dialect sites stay exhaustive matches | author |
| FM-D14 | The multiplexer factory is `mux::open` with the alias `Mux`; the compiler refuses a construction outside `mux` | author |
| FM-D15 | A tool names its `listed` criterion, and a test ties it to the client gate; each other client-facing declaration names its capability; new: A-7.8, A-19.5, WA-3.5, WA-4, A-9.11, A-23; questions 3 and 9 | author |
| FM-D16 | The config check and the doctor line of the `[mail]` table are of `workspace`, not of `mail` | author |
| FM-D17 | `zygo usage --modules` does not print a module with no tool, no sentence and no metric (changes HC§6.9) | author |
| FM-D18 | The functions that make the tools of today keep their own checks, and the two closures of `build_with` keep the toggle rule alone, because tests of the no-change set call them directly; the host gate runs before them | author |

## 8. Alternatives considered and rejected

- **`base` not divided.** One descriptor file then lists five hooks of four features, and HC-G1 is not met for the status line, the workspace and the lead edit.
- **A module `guards`.** The guards belong to three features (`results`, `work_units`, `lead_edit`), and the `guard` hook must run with work units off.
- **The description and the schema of a tool in `zygo-core`.** The schema of `work_verdict` needs constants of higher crates, and the mail descriptions depend on the session.
- **One row for each tool.** The tools of one feature share one writer or one state value; three rows make three of them, or need a shared cache that the host must own.
- **`Features` as a map of keys.** The TOML form and the typed errors of a value that is not a boolean change, and each `c.features.results` in the code changes, for no gain to the user.
- **The OpenCode plugin generated from the registry, with the listed hooks as a substitution.** The plugin text is in the no-change set, and a launch gate in the plugin changes what a session override does on OpenCode.
- **Host gates for hook calls.** HC-D20; the order of a handler's checks is behavior.
- **The `Cmd` variants replaced by one external subcommand.** `zygo --help` and `zygo <verb> --help` change.
- **One list of verb data in the declarations, and `VERBS` keyed by name.** Three test files of the no-change set read `VERB_SPECS` as a slice and compare `VERBS[i].spec` with `VERB_SPECS[i]` by address.
- **The checks of `workspace_down::tools`, `mail::gate`, `results::tools` and `work::tools` removed.** Tests of the no-change set call these functions with no host and want an empty list.
- **A sentence built from the registry for each text that names a tool.** A tool name cannot change; the mechanism prevents no failure.
- **A `progress` method in `Source`.** FM§6.11.1.
- **A dialect table with a function for each of the twelve sites.** The compiler check of an exhaustive `match` is lost.
- **`Box<dyn Multiplexer>` from the factory.** One site needs a method outside the trait, and one needs `Sync`; each test double would need new methods.
- **A check that compares each hook declaration with a grade.** A capability can be met through a second path.
- **A generated "modules" section in `docs/conformance.md`.** The matrix shows the new criteria in the cells that exist.

## 9. Files to create or change

The rows build these. This spec's pull request changes only this file and the roadmap.

| File | Row | Why |
|---|---|---|
| `crates/zygo-core/src/module/mod.rs`, `order.rs`, the descriptor files | each row | the declaration types and the declarations of its kind |
| `crates/zygo-core/src/module/statusline.rs`, `plan.rs`, `workspace.rs`, `lead_edit.rs` | P5-28 | the four new modules |
| `crates/zygo-mcp/src/tools/mod.rs`, `compact.rs`, `results.rs`, `work.rs`, `workspace_down.rs`, `mail.rs` | P5-10, P5-12 | `TOOLS`, `defs`, `build_with` |
| `crates/zygo-config/src/features.rs`, `profile.rs`; `crates/zygo-core/src/session_view.rs`, `overrides.rs`; `crates/zygo-proxy/src/team.rs`, `session.rs`; `crates/zygo-launch/src/launcher.rs` | P5-11, P5-19 | the read and the write by key; the key lists from the registry |
| `crates/zygo-core/src/client/mod.rs`, `claude_code.rs`, `opencode.rs`; `crates/zygo-core/tests/client_tools.rs` | P5-16, or the boundary check of P5-29 | `mcp_tool` |
| `crates/zygo-proxy/src/window.rs` | P5-13 | the Responses parse reads the constant |
| `crates/zygo-launch/src/client/claude_code/mod.rs`, `crates/zygo-launch/src/client/opencode/mod.rs`; `crates/zygo/src/cmd/hook.rs` | P5-16 | `WIRING`; `CALLED` and `NOT_CALLED`; the `table_faults` tests |
| `crates/zygo-core/src/verbs.rs`; `crates/zygo/src/cmd/verbs.rs`, `mod.rs`, `help.rs`; `crates/zygo-plugins/src/embedded.rs`; `crates/zygo-hooks/src/prompt.rs` | P5-17 | the four fields of `VerbSpec`; `now`; the dispatch by name |
| `crates/zygo-hooks/src/session_text.rs` | P5-18 | `SENTENCES`; `mechanics` |
| `crates/zygo/src/cmd/doctor.rs`; `crates/zygo-config/src/check.rs` | P5-20 | `DOCTOR_CHECKS`; `CONFIG_CHECKS` |
| `crates/zygo-work/src/guards.rs`, `policy.rs` | P5-21 | `GUARDS`; the chain; `Guard::ALL` |
| `crates/zygo-work/src/sources.rs` | P5-22 | `SOURCES` |
| `crates/zygo-results/src/shape/mod.rs`, `runner.rs`, `command.rs` | P5-23 | `SHAPERS`, `RUNNERS` |
| `crates/zygo-proxy/src/pipeline.rs`, `translate/mod.rs` | P5-24 | `STAGES`, `TRANSLATORS`; the order test |
| `crates/zygo-workspace/src/mux/mod.rs`, `mux/tmux.rs`; each file with a `Tmux::new` call (the 10 files of the recon, and the tests) | P5-26 | `mux::open`, `Mux` |
| `crates/zygo-hooks/src/trim.rs`, `session_start.rs`; `crates/zygo-work/src/hooks.rs`, `guards.rs`; `crates/zygo/src/cmd/help.rs` | P5-28 | the toggle reads of FM§6.1 |
| `docs/conformance/capabilities.toml`, `claude-code.toml`, `opencode.toml`; `docs/conformance.md`, `.json`; `crates/zygo-core/tests/conformance.rs`, `conformance/model.rs` | P5-14, P5-30 | the criteria, the grades, the two checks |
| `docs/specs/` (the base-spec changes of FM§12); `CLAUDE.md` | the row of each change | the text follows the code |

## 10. Left to the builder

- The private helpers, the names of the test functions, the body of each `match` by key.
- The fields of `PreTool`, `DoctorCtx` and `StageDeps`, inside what FM§6.9 to FM§6.11 say they hold.
- The type of `RunnerRow.view`, `RequestFn` and `ResponseFn`: the types of the functions that the `match` arms call today.
- How the dispatch reads the name of the parsed subcommand.
- The number of commits of a row, and if P5-11 and P5-19 are one node (the work graph decides).
- A test that finds a call of a hook in the OpenCode plugin text: its exact pattern, from the form of the V2 plugin.

## 11. Premises

| Id | Premise | Confirmed by | If it does not hold |
|---|---|---|---|
| PF1 | The V2 plugin of P5-35 calls the seven hooks of `CALLED` and not the three of `NOT_CALLED` (V§6.4.4 to V§6.4.7). | The P5-35 row, when the plugin is written. | The P5-16 row writes the two lists from the plugin. No other part changes. |
| PF2 | OpenCode lists each tool but `compact` to the model, so the new `listed` criteria are `met` for it. | The `tools/list` goldens of P5-29 for the client `opencode`. | The criterion is `not-met` with its reason for that client, and the check of FM§6.14 fails until the `clients` of the gate says so; the row then changes the gate, with a new golden by its own row. |
| PF3 | The move of each own check of FM§6.1 to `Toggles` gives the same result. | The no-change set, in the P5-28 row. | The handler keeps the read that differs, and the row names it in its pull request. |

## 12. Base-spec changes

Each change is made by the row that builds its part.

| Spec | Change |
|---|---|
| HC§6.2 | `ToolDecl`, `VerbDecl`, `SentenceDecl`, `GuardDecl` take the place of `Decl` for their kinds; `HookDecl` and `SegDecl` get `capability`; the ten modules of FM§6.1; `module::tools::SERVER` |
| HC-G2, HC§6.3 | The functions of today that make tools keep their own checks behind the host gate (FM-D18) |
| HC§6.9 | A module with no tool, no sentence and no metric is not printed (FM-D17) |
| HC§6.10 | The added files of FM§6.13; the one more permitted edit |
| HC§11 item 5, item 8 | The ten modules; the widened toggle test of FM§6.3 |
| SL§6.1, SL§6.7, SL§6.8, SL-D11 | The line 1 segments are of `statusline`; the tool, the verb and the line 2 segments of the plan report are of `plan` (FM-D2) |
| K§6.1.2 concern 5 | The field `mcp_tool` |
| K§6.2.2; §8.1 of the base spec | The criteria A-7.8, A-19.5, WA-3.5, A-9.11; the capabilities WA-4 and A-23 (A-22 is taken by K-D42) |
| §13.2 (`docs/specs/2026-11-18-zygo-design.md:669`) | The source contract as the code has it (`lookup` gives a result with a reason; `looks_up`), and the table `SOURCES` |
| §15.4 (`:791`) | Names `mail` as a toggle that a profile cannot set, as the code has it (`features_ok`) |
| §17.1 | A verb is one declaration and one row |
| W§13 (`docs/specs/2026-11-20-workspaces-design.md:587`) | The one construction site `mux::open` |
| Roadmap P5-10, P5-22, P5-28 | P5-10 has no capability declaration (FM-D3); P5-22 has no `progress` method and does not wait for P5-6 (FM-D12); in P5-28 the pre-compact text is of `base`, and the plan report is the module `plan` |

## 13. Acceptance

Each item is a test or a command. All items: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures. For each migration row: the pull request changes no golden file and no expected value of the no-change set (HC§6.10, FM§6.13), and `scripts/check-test-edits.sh` lists no test logic edit in a file of the set.

**P5-10.**

1. `TOOLS` exists; `table_faults` with the declared tool names and the row names gives no fault; a planted row with an unknown name, and a declared tool with no row, each give the fault text of HC§6.7.
2. For each tool and for a pane member and a direct member, `Tool::def` of the tool that `make` gives equals the value of `defs`.
3. A `before` that names a hook that is not declared fails the test of `zygo-core`.

**P5-12.**

4. `build_with` holds no `if` on a field of `Features` and names no tool function but through `TOOLS` and its two closures. The `tools/list` goldens pass with no changed file, for each client and each of the nine session kinds. The tests of `crates/zygo-mcp/tests/` pass with no changed file.
5. With `results` off, the closure `results` is not called; with `results` on and no session directory, it is called and its tools are listed (the tests `feature_switches_remove_their_tools_and_skip_their_seams` and `duplicate_tool_names_are_refused_naming_the_name` pass with no change).
6. A `make` of a row that is not one of the two closures, and that gives a tool whose name is not of its row, is an error that names the tool.

**P5-11, P5-19.**

7. The widened toggle test of FM§6.3 passes. A planted `ToggleKey` with no field of `Features` fails it.
8. `features_ok`, the two `profile_features` functions and the view write of the launcher hold no string literal that is a toggle key. The tests of `crates/zygo-config/tests/profile.rs` and `config_layers.rs` pass with no changed expected text.
9. For each key: a profile sets it exactly when `profile` is true; a session override sets it exactly when `session` is true; the view holds it exactly when `view` is not `No`.

**P5-13.**

10. For each client, `mcp_server(mcp_tool("zygo", t), t)` is `Some("zygo")` for each declared tool `t`.
11. `crates/zygo-proxy/src/window.rs` holds no string literal whose value is `compact` or ends with `__compact`; the proxy tests pass with no change.

**P5-16.**

12. The three Claude Code settings goldens of HC§6.10 and `settings.json` pass with no changed file. `claude_code/mod.rs` holds no literal of a model-visible tool name.
13. `table_faults` passes for `TABLE`, for the Claude Code wiring (`WIRING` and `OWN_KEY`), and for the OpenCode lists. A planted declared hook that no list names fails each of the two wiring tests.
14. The OpenCode plugin golden passes with no changed file, and the test finds a call of each `CALLED` hook in the plugin text.
15. With a planted tool that has a `before` and is listed, the wiring holds one more `PreToolUse` entry with the matcher of `mcp_tool`, after the entries of the tools before it in `order::TOOLS`.

**P5-17.**

16. `DOWN_SLASH_ARGS`, `MAIL_SLASH_ARGS`, `DOWN_BODY`, `MAIL_BODY` and `NO_SHELL_FORM` do not exist; `help.rs` has no `match` on a verb name and no comparison with one; `run_verb` and `embedded::files` compare no verb name.
17. The embedded files golden, the two help goldens, `slash_parity.rs`, `cli_surface.rs` and `crates/zygo-plugins/tests/snapshot.rs` pass with no changed file.
18. `table_faults` passes for the declared verbs against `VERB_SPECS`; a planted declared verb with no row fails it.

**P5-18.**

19. `mechanics` holds no `if` on a field of the view; the tests of `crates/zygo-hooks/tests/session_text.rs`, `subagent_text.rs` and `reinject.rs` pass with no change.
20. `table_faults` passes for `SENTENCES`, and `order::SENTENCES` is the five names of FM§6.8.

**P5-20.**

21. `crates/zygo/tests/usage_doctor.rs` (the section order test included) and `definition_doctor.rs` pass with no change; `report` gives the lines of the first ten checks.
22. The tests of `config_layers.rs` that compare violations pass with no change; a config with a fault in each of the eleven checks gives the violations in `order::CONFIG` order.
23. A declared check with a `Need`, or with `clients` that is not `All`, fails the test of `zygo-core`.

**P5-21.**

24. `guard_tool` holds no block for one guard; `crates/zygo-work/tests/guards.rs` and `policy.rs` pass with no change.
25. `table_faults` passes for `GUARDS`; each `Guard` of `Guard::ALL` has one row; `store_on` does not exist.

**P5-22, P5-23, P5-24, P5-26.**

26. `by_name` has no `match` on a name; the three tests of FM§6.11.1 pass.
27. `Shaper::as_str` and the five runner functions have no `match` on a variant; `crates/zygo-hooks/tests/shaping.rs` passes with no change; the tests of FM§6.11.2 pass.
28. The names of `STAGES` are `resolution`, `meter`, `cache`, `provider`, `redaction`, in that order; `Pipeline::with` holds no stage type name outside the rows; each `Dialect` but `Anthropic` has one row of `TRANSLATORS`; `crates/zygo-proxy/tests/` passes with no changed expected value.
29. `grep -rn 'Tmux::new' crates` finds a match only in `crates/zygo-workspace/src/mux/`; a construction of `Tmux` outside `mux` does not compile (a `compile_fail` doc test).

**P5-14, P5-30.**

30. The registry holds the criteria and the capabilities of FM§6.14 with the grades of its tables; `cargo test -p zygo-core --test conformance` passes; `docs/conformance.md` and `.json` are written again by the generator.
31. A planted grade `met` for `A-17.1` in `opencode.toml` fails the check of the `listed` criterion; a planted `capability` id that is not in the registry fails the id check.

**P5-28.**

32. `Module::ALL` holds the ten modules of FM§6.1 in that order, and a test compares the contributions of each module with the table of FM§6.1.
33. The sites of the table of FM§6.1 item 2 hold no read of a module toggle by a field of `SessionView`, `Overrides` or `Features`. The two `view.mail` reads of `workspace.rs` are as before.
34. The no-change set passes with no changed file. `zygo usage --modules` prints no block for `statusline`, `workspace` and `lead_edit`.

## 14. Risks

- **The rows are many and each is small.** Fifteen rows change the same descriptor files. The work graph orders them so that two rows do not edit one module file at one time.
- **Four tool functions have a gate behind the host gate (FM-D18).** A change of a gate in a declaration, with no change of the function, gives a tool list that is the stricter of the two. The test of HC§11 item 6 and the `tools/list` goldens find a difference.
- **A `table_faults` test is the only link between a declaration and its row.** A table that a test does not check is a second list again. Each table of this document names its test in the acceptance.
- **The division of `base` changes HC§11 item 5 and the ids in the report.** P5-27 is built after P5-28 in the roadmap order (HC-D19), so no stored row holds an id that changes.
- **P5-16 for OpenCode is two lists and a test.** The plugin is the owner. The lists can be wrong against the plugin in a way that the test does not find (a call under a condition that never holds). The review gate of the node is the control.
- **FM-D12 changes a recommendation that the roadmap holds.** When a second plan format arrives, the method is added then, with the bounds that SL§6.6 gives the reader.

## Change log

- 2026-12-01: first text.
- 2026-12-01, after the one audit (11 findings, each confirmed against the code): the two closures of `build_with` keep the toggle rule alone, and the four tool functions keep their checks (FM-D18); `VERB_SPECS` and `VERBS` stay, tied by position, with the side lists in `VerbSpec` (FM-D9); the slash capability is A-23; the two `view.mail` reads stay; the type of `now`; `mcp_tool` is added by P5-16 or the boundary check; `with_overrides` does not change; acceptance items 4, 5, 8, 11, 16 to 18 and 33; the visibility of the module `tmux`; the roadmap text of P5-28.
- 2026-12-01 (lead): FM§6.8 gets the field `text_for` of `Sentence`, because of NP§6.3 (`docs/specs/2026-12-01-navigation-plugin-choice-design.md`): the sentence `nav` names the navigation plugin of the session. `text` stays a constant with the act-lite wording, and the report of HC§6.9 reads `text`. The work graph puts the navigation row (NP-1) before the sentence row (FM-14).
- 2026-12-02 (FM-32, phase 5 D58 f, D96): FM§6.6 states the OpenCode reason for `prompt` as FM-10 built it (`NOT_CALLED`, `crates/zygo-launch/src/client/opencode/mod.rs:45`), and its line references name the code of the branch. FM§12 does not change.
- 2026-12-05 (PH-27; plugin host design PH§12 row FM§6.1): the module table of FM§6.1 becomes the plugin table of PH§6.1, as built: the three core modules of `Module::ALL`, the six default-set plugins with their toggles, contributions and rights, and the parts of the moved modules that stay in the core (D37, D51, D55, D57, D58). The table of P5-28 stays as history text.
- 2026-12-08 (phase 11, node SP-1, `[phase5:146]`): FM§6.1 and FM§6.3 name the present lines (`workspace.rs:253`, `:1081`; `launcher.rs:938-945`; `session.rs:320-327`; `forward.rs:1039`; `layers.rs:894-935`), and FM§6.3 names `with_session` (`crates/zygo/src/cmd/verbs.rs:256`), which stays by hand with `Merged::with_overrides`. No behaviour changes.
- 2026-12-08 (phase 11, node SP-1, `[plugin-host:61]`): FM§6.11.3 and FM§6.13 name `crates/zygo-proxy/tests/claude_kind.rs`, the target that `passthrough.rs` became.
