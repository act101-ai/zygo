# zygo: host contract — design

**Status:** proposed 2026-11-30; corrected the same day after the one audit (change log)
**Date:** 2026-11-30
**Release:** roadmap rows P5-15, P5-25, P5-27 and P5-29 (`docs/roadmap/phase-5.md`). The rows go to the rendezvous branch `phase-5` (roadmap, "Plan of work" item 4).
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`; C3 to C7, §14, §15.4), `docs/specs/2026-11-25-client-model-design.md` (`K§n`; K-G2, K§6.1.1, K§6.1.4, K§6.2), `docs/specs/2026-11-24-output-shaping-design.md` (`O§n`; O-C2, O-C6, O-C8, O-C10, O§6), `docs/specs/2026-11-21-statusline-hud-design.md` (`H§n`; H-C2, H-C5). `HC§n` is a section of this document.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are `file:line` at commit `990276d7` (`main`, 2026-11-30).

This is the first of the four Phase 5 specs (roadmap, "Plan of work" item 1). It decides the eight questions of "Open questions for the host contract spec" and the five questions of "Open questions for module metrics". The feature module spec, the status line spec and the OpenCode 2 spec build on it.

---

## 1. Intent

The operator's goal **(operator, 2026-11-27)**: "a fully plugin-driven architecture for every part that we foresee extension." zygo is a plugin host. A feature is delivered as one module. A module is compiled into the binary behind a contract. Clients stay compiled.

**Change 2026-12-05 (plugin host design PH§12, PH§6.1, D1, D2; node PH-27).** The paragraph above is the history text. "A module is compiled into the binary" now reads: "A core module is compiled into the binary; every other feature is a plugin." A plugin is a WebAssembly component that runs in the plugin host (crate `zygo-plugin-host`, interface `zygo:host`, `crates/zygo-plugin-host/wit/host.wit`) and ships through a marketplace (§15). As built, `Module::ALL` holds the three core modules `base`, `results` and `statusline` (`crates/zygo-core/src/module/mod.rs:202`). The six other modules of FM§6.1 moved to the default-set plugins of PH§6.1 (`plugins/*/zygo/plugin.toml`); the core keeps their declarations in `PLUGIN_DECLS` (`work_units`, `plan`, the hook, verbs and checks of `zygo-workspace`, `lead_edit`), `PLUGIN_SEGMENTS` and `PLUGIN_TOGGLES` (`crates/zygo-core/src/module/mod.rs`), so the gates, the order and the no-change set of HC§6.3 to HC§6.10 still apply. Clients stay compiled. *(Note 2026-12-08, phase 11 node SP-1, `[plugin-host:149]`: the host interface `zygo:host` 1.1.0 also holds the interface `session-files` (D64; `crates/zygo-plugin-host/wit/host.wit:305`): the files of the calling session's own folder that a first-party plugin shares with the core at the core's paths. `zygo-work` gets `plan-status.json`, `lead-edit-base.json`, `execute-run.json` and `work/<agent>.jsonl`, `.begin.json` and `.lock`; `zygo-workspace` gets `activity.json`, `activity.lock`, `view.json`, `mail-seen.json`, `mail-offered.json` and `session.log` (append only). Only the first-party identity of those plugins gets them, and the interface gives no `token`, no `url`, no `pid` and no `env` table of `settings.json`; no link is followed; plugin host design PH§12.)*

Today no one place lists what a feature owns. A feature crosses many sites, and each site has its own gate:

- The MCP tool list is an `if` chain with hard-coded gates (`build_with`, `crates/zygo-mcp/src/tools/mod.rs:14-37`).
- The hook table is a static list (`TABLE`, `crates/zygo/src/cmd/hook.rs:22-33`), and the wiring for Claude Code is a function that names each hook (`hooks`, `crates/zygo-launch/src/client/claude_code/mod.rs:504-568`).
- The verbs are two lists tied by an index (`SPECS`, `crates/zygo-core/src/verbs.rs:19`; `VERBS`, `crates/zygo/src/cmd/verbs.rs:27-62`).
- A toggle is read at many sites, and the sites do not use one rule. The MCP server reads the merged config, then the session view, then the overrides (`crates/zygo-mcp/src/tool.rs:59-89`). The trim hook reads the overrides, then the view (`crates/zygo-hooks/src/trim.rs:333`). The mail tools need the config value and the view value (`crates/zygo-mcp/src/tools/mail.rs:97-106`).

This spec gives the one contract and the one registry that the other Phase 5 specs use. It also gives the proof that a migration to the registry changes nothing for the user, and the metrics that show what a module does.

## 2. Goals

- **HC-G1** One registry lists each module and each contribution of each module. A person reads one folder to learn what a feature owns.
- **HC-G2** The host owns the gates, the order, the deadlines and the refusal of two entries of one name. A tool, a sentence, a segment, a guard and a check have no gate code of their own; a hook handler and a verb keep theirs (HC§6.3). (2026-12-02, FM-D18: the four functions that make the tools of today keep their own checks behind the host gate, except the two closure rows of HC§6.3.)
- **HC-G3** The client registries of Phase 4 and the module registry have one shape (P5-25).
- **HC-G4** A new module is: one descriptor file, and one row in a behavior table for each contribution. The compiler and the checks list each missing piece (as K-G2 does for a client).
- **HC-G5** A migration of a seam to the registry changes nothing for the user. A fixture that exists before the migration proves it (P5-29).
- **HC-G6** One report shows, for each module and each of its tools, the use count, the measured saving and the overhead (P5-27).

## 3. Non-goals

- Third-party modules, modules installed from outside, a module that runs out of process, a manifest file, an approval step **(operator, 2026-11-27)**.
  **Change 2026-12-05 (plugin host design PH§12, D1; node PH-27):** this non-goal is removed; the line above is the history text. Third-party plugins from a marketplace, a manifest file (`zygo/plugin.toml`) and an approval step of their rights are in scope (PH§6.6, PH§6.7, PH§6.11). A plugin still runs inside the zygo process, in the WebAssembly sandbox, never as a separate program or a native library (PH§3, D3).
- A change to the §15 plugin system **(operator, 2026-11-27)**.
- The contract of one contribution kind in full (the tool schema form, the hook wiring form, the segment layout). The feature module spec and the status line spec decide these on the base of HC§6.
- The migration of a seam. This spec migrates none. The rows P5-10 to P5-28 migrate.
- A new `[features]` key, a new name for a key, or a change of a default.
- A benchmark with the module on and off. HC§6.9 measures only what one run can show.
- A time-saving figure and a spend figure for overhead (HC§6.9, HC-D17).
- A record of each hook run or of each proxy stage in the usage store (HC-D16).

## 4. Constraints

- **HC-C1** No change for the user: the same tool names, the same `tools/list` for each client and feature set, the same replies, the same hook wiring, the same session text, the same HUD bytes, the same verbs (roadmap P5-12, P5-28).
- **HC-C2** C6: a hook never breaks the agent and always exits 0.
- **HC-C3** §14: the usage store holds metadata only: no body, no prompt, no tool input. O-C2 applies to each new stored field.
- **HC-C4** O-C8: each new stored field is additive. `SCHEMA_VERSION` (`crates/zygo-usage/src/store.rs:68`) does not change.
- **HC-C5** O-C6: no CI test measures elapsed time or has a deadline.
- **HC-C6** O-C10: a write to a busy usage database from a hook or from the MCP server waits at most `HOOK_DB_BOUND` (`crates/zygo-usage/src/store.rs:72`).
- **HC-C7** H-C5 and §14 N16: provider names and prices never leave the server. §3: nothing leaves the machine.
- **HC-C8** The crates do not form a cycle. `zygo-core` depends on no zygo crate; `zygo-launch` does not depend on `zygo-mcp` (the `Cargo.toml` files of `crates/`).
- **HC-C9** No module names a client. A module reads a fact of the client descriptor (K§6.1.4).

## 5. Terms

- **Module**: a feature module (roadmap "Intent"). It is not a §15 plugin.
- **Contribution**: one thing that a module gives to the host. The kinds: MCP tool, hook handler, verb, HUD segment, session-text sentence, doctor check, config check, guard, metric.
- **Declaration**: the data that names one contribution: its name and its gate. It holds no code.
- **Descriptor**: the data of one module: its id, its toggle, its gate and its declarations (`ModuleSpec`).
- **Behavior table**: a compiled table that gives the code of each declared contribution of one kind.
- **Seam**: the place where the host calls the contributions of one kind.
- **Closed registry**: a seam that is not a module contribution kind (HC§6.8).
- **Listing**: the act that makes a contribution visible before a call: the `tools/list` reply, the hook wiring that the launcher writes, the verb list.
- **No-change set**: the tests and golden files of HC§6.10.

## 6. Decided approach

### 6.1 Two layers and the crate layout **(author)**

The contract has two layers, as the client contract has (K§6.1.1).

```
zygo (binary)      cmd/hook.rs      BEHAVIOR TABLE: hook handlers
                   cmd/verbs.rs     BEHAVIOR TABLE: verb handlers
                   cmd/doctor.rs    BEHAVIOR TABLE: doctor checks
zygo-mcp           tools/mod.rs     BEHAVIOR TABLE: MCP tools
zygo-hooks         statusline/, session_text.rs
                                    BEHAVIOR TABLES: HUD segments, sentences
zygo-work          guards.rs        BEHAVIOR TABLE: guards
zygo-usage         module_metrics.rs  BEHAVIOR TABLE: metrics
zygo-config        check.rs         BEHAVIOR TABLE: config checks
   (each crate reads the descriptors through Module::spec())
zygo-core          module/mod.rs    DATA REGISTRY: struct Module(Kind), Module::ALL,
                                    Module::spec(), the gate function, the order lists
                   module/<id>.rs   one ModuleSpec constant for each module
                   registry.rs      table_faults, shared with the client tables
```

- **Lower layer, `zygo_core::module`.** It holds data only. Each crate can read it, because only `zygo-core` is below all crates (HC-C8). A descriptor field holds only `std` types, `zygo-core` types and function pointers to pure functions, as `ClientSpec` does (`crates/zygo-core/src/client/mod.rs:214-328`). `zygo-core` gets no new dependency.
- **Upper layer.** The code of a contribution stays in the crate that has its dependencies today. Each kind has one behavior table, in the crate that calls the seam. A table is keyed by the declared name, not by a `match` on the module.
- A module is thus one descriptor file and its rows in the behavior tables. Its code is not moved to one crate. The descriptor file is the one place that lists what the feature owns (HC-G1).

The behavior tables are built by the rows that migrate each seam (P5-10, P5-16, P5-17, P5-18, P5-20, P5-21, P5-1, P5-27). The table for a kind has this form, and each row that builds one follows it:

```rust
pub const <KIND>S: &[<Row>] = &[ ... ];     // each row gives its declared name and its code
```

A table that exists keeps its name and its row type when a test of the no-change set reads it: `TABLE` with `Hook { name, run, reads_stdin }` (`crates/zygo/src/cmd/hook.rs:14-33`; read by `crates/zygo/tests/cli_surface.rs:281-286`).

A test in the crate of the table calls `table_faults` (HC§6.7) with the declared names of that kind and the row names. It fails when a declared contribution has no row or two rows, or when a row names no declared contribution.

### 6.2 The data registry

`crates/zygo-core/src/module/mod.rs`. The form copies `Agent` (`crates/zygo-core/src/client/mod.rs:161-206`, `:450-512`):

```rust
#[derive(Clone, Copy)]
pub struct Module(Kind);            // PartialEq and Eq written by hand; Kind is private

modules! { Base, Results, WorkUnits, CompactTool, WorkspaceTool, Mail, Statusline, Plan, Workspace, LeadEdit }

impl Module {
    pub const COUNT: usize;
    pub const ALL: [Module; Module::COUNT];                 // in id order of the macro call
    pub const fn spec(self) -> &'static ModuleSpec;         // exhaustive match on Kind
    pub fn as_str(&self) -> &'static str;                   // spec().id
}
impl FromStr for Module;   // by id; the error text lists the ids
impl Display for Module;   // the id
impl Debug for Module;     // the kind name
```

`Module` has no `Serialize` and no `Deserialize`: a store holds the id as text (HC§6.9) and a reader uses `FromStr`.

```rust
pub struct ModuleSpec {
    pub id: &'static str,
    pub toggle: Toggle,
    pub gate: Gate,
    pub tools: &'static [ToolDecl],
    pub hooks: &'static [HookDecl],
    pub verbs: &'static [VerbDecl],
    pub segments: &'static [SegDecl],   // status line design SL§6.1 (P5-1)
    pub sentences: &'static [SentenceDecl],
    pub doctor_checks: &'static [Decl],
    pub config_checks: &'static [Decl],
    pub guards: &'static [GuardDecl],
    pub metrics: &'static [MetricDecl],
}

pub struct Decl { pub name: &'static str, pub gate: Gate }   // the doctor checks and the config checks
pub struct HookDecl { pub name: &'static str, pub gate: Gate, pub reads_stdin: bool, pub deadline: Option<Duration>, pub capability: &'static str }
                                    // the gate of a hook applies at a listing only (HC§6.3)
pub struct ToolDecl { pub name: &'static str, pub gate: Gate, pub before: Option<HookCall>, pub listed: &'static str }
pub struct HookCall { pub hook: &'static str, pub event: &'static str }
pub struct VerbDecl { pub name: &'static str, pub gate: Gate, pub capability: &'static str }
pub struct SentenceDecl { pub name: &'static str, pub gate: Gate, pub capability: &'static str }
pub struct GuardDecl { pub name: &'static str, pub gate: Gate, pub capability: &'static str }
pub struct MetricDecl { pub name: &'static str, pub label: &'static str, pub unit: Unit }
pub enum Unit { Count, Tokens, Usd }

pub struct Gate {
    pub clients: Clients,
    pub needs: &'static [Need],
    pub also: &'static [&'static str],     // ids of other modules that must be on
    pub listed: Listed,
}
pub enum Clients { All, Fact(fn(&ClientSpec) -> bool) }
pub enum Need { SessionDir, View, Member, PaneMember, Lead }
pub enum Listed { WhenActive, WhenSupported }

pub enum Toggle { Always, Key(ToggleKey) }
pub struct ToggleKey {
    pub key: &'static str,      // the [features] key
    pub default: bool,
    pub profile: bool,          // a profile can set it
    pub view: ViewUse,          // how the copy in the session view is used
    pub session: bool,          // a session override can set it
}
pub enum ViewUse { No, Replaces, Both }

/// The tool names that code outside `crates/zygo-mcp/src/tools/` must name (HC§6.11).
pub mod tools { pub const SERVER: &str; pub const COMPACT: &str; pub const WORK_BEGIN: &str; pub const WORK_VERDICT: &str; pub const PLAN_STATUS: &str; }
```

2026-12-02 (FM-32; FM§12 row HC§6.2; FM§6.2, FM§6.7, FM§6.8, FM§6.10, FM§6.14; built by FM-3, FM-31, HC-8, SL-12): rule 1 is applied. `ToolDecl`, `VerbDecl`, `SentenceDecl` and `GuardDecl` take the place of `Decl` for their kinds; `Decl` stays for the doctor checks and the config checks. `HookDecl`, `VerbDecl`, `SentenceDecl`, `GuardDecl` and `SegDecl` (SL§6.1) have `capability`: the id of the capability that grades the client support of the contribution (FM§6.14). `ToolDecl.before` is the tool-bound hook call and `ToolDecl.listed` the criterion that grades the listing (FM§6.2). `module::tools` also holds `SERVER` (`"zygo"`, the name of zygo's MCP server, FM§6.5) and `PLAN_STATUS` (SL-D11, FM-D2). (`crates/zygo-core/src/module/mod.rs:297-403`, `:534-545`.)

Rules:

1. A later spec can add a field to the declaration type of its kind (for example the description and the input schema of a tool, P5-10). It replaces `Decl` for that kind with a type that has `name` and `gate` as its first two fields. It does not change `Gate`, `Toggle` or the rules of HC§6.3 to HC§6.6.
2. The six modules and their toggles **(author)**. The keys, the defaults and the flags are today's values (`crates/zygo-config/src/features.rs:5-37`; `features_ok`, `crates/zygo-config/src/profile.rs:159-191`; `Overrides`, `crates/zygo-core/src/overrides.rs:11-24`; `SessionView`, `crates/zygo-core/src/session_view.rs:19-48`):

   | Module id | Toggle | Default | Profile | View | Session |
   |---|---|---|---|---|---|
   | `base` | `Always` | | | | |
   | `results` | key `results` | true | yes | `Replaces` | yes |
   | `work_units` | key `work_units` | true | yes | `Replaces` | yes |
   | `compact_tool` | key `compact_tool` | true | yes | `Replaces` | no |
   | `workspace_tool` | key `workspace_tool` | false | no | `No` | no |
   | `mail` | key `mail` | true | no | `Both` | no |
   | `statusline` | `Always` | | | | |
   | `plan` | `Always` | | | | |
   | `workspace` | `Always` | | | | |
   | `lead_edit` | `Always` | | | | |

   The id of a module with a key is its key (HC-D7). `base` owns each contribution that no toggle turns off. The feature module spec can divide `base` into more `Always` modules; the contract does not change for that.

   2026-12-02 (FM-32; FM§6.1, FM-D1; built by FM-23 to FM-26, checked by FM-30): `base` is divided. `Module::ALL` holds ten modules in this order: `base`, `results`, `work_units`, `compact_tool`, `workspace_tool`, `mail`, `statusline`, `plan`, `workspace`, `lead_edit`. The four new modules are `Always`; no key, default or flag changes. Rule 4 is the state when P5-15 was done; the contributions of each module are now those of the table of FM§6.1.
3. `features.redaction.secrets` and `features.redaction.content` are not module toggles. They gate a proxy stage, and a proxy stage is a closed registry (HC§6.8). They stay as they are.
4. What the descriptors declare when P5-15 is done: the toggles of rule 2, and the tools, hooks and verbs of this table. The other slices are empty until the row of their kind fills them.

   | Module | Tools | Hooks | Verbs |
   |---|---|---|---|
   | `base` | | `token`, `statusline`, `session-start`, `role-guard`, `prompt`, `pre-compact`, `guard`, `workspace` | each verb of `VERB_SPECS` that is not in another row |
   | `results` | `result_view`, `result_search`, `result_tree` | `trim` | `results` |
   | `work_units` | `work_begin`, `work_verdict` | `work` | `units` |
   | `compact_tool` | `compact` | | `compact-tool` |
   | `workspace_tool` | `workspace_down` | | |
   | `mail` | `mail_send`, `mail_read`, `mail_list` | | `mail` |

   The gates of these declarations are today's gates, in the words of HC§6.3:

   | Declaration | `clients` | `needs` | `listed` |
   |---|---|---|---|
   | tool `compact` | `Fact(lists_compact_tool)` | none | `WhenActive` |
   | tools of `results`, tools of `work_units` | `All` | `SessionDir` | `WhenActive` |
   | tool `workspace_down` | `All` | `SessionDir`, `View`, `PaneMember` | `WhenActive` |
   | tools of `mail` | `All` | `SessionDir`, `View`, `Member` | `WhenActive` |
   | hook `trim` | `All` | none | `WhenSupported` |
   | hook `work` | `All` | none | `WhenActive` |
   | hook `role-guard` | `All` | `Lead` | `WhenActive` |
   | hook `workspace` | `All` | `Member` | `WhenActive` |
   | each other hook of `base` | `All` | none | `WhenActive` |
   | each verb | `All` | none | not used: the gate does not apply to a verb (HC§6.3) |

   The gate of a hook says if the hook is wired for a launch. The client adapter owns the rest of the wiring: the events of the client, the matcher, the `--event` argument, the number of entries for one hook, and the hooks that the client cannot call (`hooks`, `crates/zygo-launch/src/client/claude_code/mod.rs:504-568`; the OpenCode plugin). P5-16 states that form.

   `HookDecl.reads_stdin` is the value of `TABLE`. `HookDecl.deadline` is `Some(3 s)` for `statusline`, `Some(5 s)` for `prompt` and for `role-guard`, and `None` for each other hook (HC§6.5). The constants of `module::tools` hold the declared names `compact`, `work_begin` and `work_verdict`; a test compares them with the declarations.
5. A name is unique in its kind across all modules. A module id is unique. A toggle key is unique. A test in `zygo-core` fails on each breach, and on an `also` entry that is not a module id or is the module itself. The MCP server keeps its check at run time (`crates/zygo-mcp/src/tools/mod.rs:31-35`).

### 6.3 The gate **(author)**

One function decides if a contribution is listed and if it is active.

```rust
pub struct HostCtx<'a> { /* agent, toggles, and the session state, each read at its first use */ }
impl HostCtx<'_> {
    pub fn supported(&self, module: Module, gate: &Gate) -> bool;
    pub fn active(&self, module: Module, gate: &Gate) -> bool;
    pub fn listed(&self, module: Module, gate: &Gate) -> bool;
}
```

- `supported` is true when, for the gate of the module and for the gate of the declaration: `clients` accepts the descriptor of the client, and each `Need` is present. `SessionDir`: the process has a session directory. `View`: the session view loads. `Member`: the view has a workspace marker. `PaneMember`: `Member`, and the marker is not `direct` (`crates/zygo-core/src/session_view.rs:171-174`). `Lead`: the effective role of the view is its main role (the test of `crates/zygo-launch/src/client/claude_code/mod.rs:514`).
- `active` is true when `supported` is true, the module is on in the toggles, and each module of `also` (of both gates) is on.
- `listed` is true when the contribution is active, or when its `listed` is `WhenSupported` and it is supported. `WhenSupported` is for a contribution that a launch writes into a file and that a session override can turn on later: the hook `trim` is in the Claude Code wiring with `results` off (`:504-568`, `PostToolUse`), and the handler decides at each call (`crates/zygo-hooks/src/trim.rs:333`).

Where the host applies the gate:

| Kind | At a listing | At a call |
|---|---|---|
| MCP tool | `listed`, when the MCP server starts | the tool list of the listing; a tool that is not listed is unknown, as today |
| Hook handler | `listed`, when the launcher writes the wiring | **not gated by the host.** The handler keeps its own checks. |
| Verb | **not gated.** Each verb is listed and can be called. | not gated |
| Sentence, segment, guard, doctor check, config check | `active` | `active`, except `zygo hook statusline`, which applies no segment gate (SL§6.1, SL-D2) |
| Metric | not gated: the report shows each module | not gated |

- **A verb is not gated**, because a verb is the way a person turns a module on again (`results on`, `units on`, `compact-tool on`), and a shell verb has no session. A verb is in the descriptor of its module to show the owner.
- **A hook call is not gated by the host**, because two handlers do work before their toggle check, and that work must stay (HC-C1): `trim` gives the mechanics text after a compaction before it reads `results` (`take_flag`, `crates/zygo-hooks/src/trim.rs:243-253`), and `work --event verdict` refuses a subagent before it reads `work_units` (`crates/zygo-work/src/hooks.rs:182-189`). Each handler keeps its read of its toggle (`units_on`, `crates/zygo-work/src/hooks.rs:547-555`; `crates/zygo-hooks/src/trim.rs:333`). P5-16 can move a check to the host only where the no-change set proves an equal result.
- **A row that moves a gate** from the code of a tool, a sentence, a segment, a guard or a check to its declaration proves the equal result with the no-change set.
- After the gate, the code of a contribution can still give no entry for a cause that is not a gate: `workspace_down` gives no tool when the path of the binary cannot be read (`crates/zygo-mcp/src/tools/workspace_down.rs:38-51`). The row type of a behavior table permits this.
- 2026-12-02 (FM-32; FM§12 row HC-G2, HC§6.3; FM-D18, FM§6.4; built by FM-5, with D64 a of SL-12): the functions that make the tools of today keep their own checks. `results::tools` and `work::tools` give no tool with no session folder (`crates/zygo-mcp/src/tools/results.rs:51-52`, `work.rs:19-20`); `workspace_down::tools` reads `features.workspace_tool`, the session folder and the view (`workspace_down.rs:38-48`); `mail::gate` reads `features.mail` and the view value `mail` (`mail.rs:97-106`). Tests of the no-change set call these functions with no host and want an empty list. The two closures of `build_with` keep the toggle rule alone: the closure `results` (for the row whose owner module is `results`) and the closure `work` (for the row that holds `work_begin`) are called when the toggle of the module in the config is on, and no `Need` is applied (`build_from`, `crates/zygo-mcp/src/tools/mod.rs:44-116`). For `workspace_down` and the mail tools the host gate runs first, and a tool is listed only when both the gate and its function give it. For the two closure rows (`result_*`, `work_begin`, `work_verdict`), only the config toggle applies (D64 a): no host gate.

The one owner of a toggle value in the host is `Toggles`:

```rust
impl Toggles {
    pub fn new(config: &dyn Fn(&str) -> Option<bool>,
               view: &dyn Fn() -> Option<&SessionView>,
               overrides: &dyn Fn() -> Option<&Overrides>) -> Toggles;
    pub fn on(&self, module: Module) -> bool;
}
```

For a `ToggleKey`, `on` gives the first value that exists, in this order:

1. the override value, when `session` is true;
2. the view value, when `view` is `Replaces` or `Both`;
3. the config value, `config(key)`;
4. `default`.

With `Both`, a view value of true gives on only when the config value exists and is true. An `Always` module is on. A source is read at its first use and at most one time for each process; a source that the rules above do not reach is not read.

This gives today's values for each tool: the MCP server reads the merged config, then the view replaces `results`, `compact_tool` and `work_units`, then the overrides replace `results` and `work_units` (`crates/zygo-mcp/src/tool.rs:59-89`); the mail tools need the config value and the view value (`crates/zygo-mcp/src/tools/mail.rs:97-106`; pinned by `crates/zygo-mcp/tests/mail_tools.rs:146-148`); `workspace_tool` is read from the config only (`crates/zygo-config/src/features.rs:11-13`). It is also the order of `units_on`, with `default` as its last step.

The process entries:

| Entry | `config` | View and overrides |
|---|---|---|
| `zygo mcp` (`crates/zygo/src/cmd/mcp.rs:10-30`) | the merged config that it loads today; a config that does not load ends the server, as today | from the session directory |
| the launcher | the merged config of the launch | the view that the launch writes |
| `zygo hook` (`run`, `crates/zygo/src/cmd/hook.rs:84-129`) | the host loads no config; a handler keeps its own config read | the host reads none. `zygo hook prompt` reads no session view (W§18 #89, `docs/specs/2026-11-20-workspaces-design.md:432`; pinned by `crates/zygo/tests/cli_surface.rs:613`) |
| the verb runner (`run_verb`, `crates/zygo/src/cmd/mod.rs:500-506`) | no gate is applied, so the host reads nothing | |

### 6.4 Order **(author)**

The host owns the order. A declaration has no rank. For each seam where the order shows, one list gives the order, and a test fails when the list and the declarations of that kind do not hold the same names, each one time.

| Seam | What the order decides | Where the list is |
|---|---|---|
| MCP tools | the order of `tools/list` | `zygo_core::module::order::TOOLS` |
| Verbs | the order of `zygo help` and of the command files | `zygo_core::module::order::VERBS` |
| Session-text sentences | the order of the mechanics text | `zygo_core::module::order::SENTENCES` |
| Guards | the order of the chain and of the reply texts | `zygo_core::module::order::GUARDS` |
| Doctor checks, config checks | the order of the output lines | `zygo_core::module::order::DOCTOR`, `::CONFIG` |
| HUD segments | the default place and the drop rank | the four order lists `zygo_core::module::order::LINE_1`, `::LINE_1_DROPS`, `::LINE_2`, `::LINE_2_DROPS` of SL§6.1, with the test of SL§6.1 (`order::segment_faults`) in place of the general test (P5-1) |
| Hook chain of one client event | the order of the calls for one event | the client adapter of each client (`crates/zygo-launch/src/client/<client>/`), because the events are the client's |
| Hook table | none: the lookup is by name | no list |

When P5-15 is done, `TOOLS` and `VERBS` exist and hold today's order (`build_with`; `SPECS`). Each other list is made by the row that fills its kind.

### 6.5 Deadlines **(author)**

The host gives a deadline; the host does not stop a contribution. A contribution runs in the process of its seam, and a thread cannot be stopped safely.

| Kind | Rule |
|---|---|
| Hook handler | `HookDecl.deadline`. The declaration records the bound of the hook. The values are today's: 3 s for `statusline` (H-C2; `BOUND`, `crates/zygo-hooks/src/statusline/mod.rs:24`), 5 s for `prompt` (inside it, the wait for the verb stays `HOOK_DEADLINE`, 4.5 s, `crates/zygo-hooks/src/prompt.rs:16`), 5 s for `role-guard` (`BOUND`, `crates/zygo-work/src/lead_edit.rs:16`). The time starts where it starts today for each handler; the declaration records the value and moves no start. `None`: the handler has no deadline of its own, as today; the client's hook time limit applies. |
| HUD segment, session-text sentence | No deadline. The code is a pure function of data that the host collected. It reads no file, starts no process and uses no network. |
| Guard | No deadline of its own. It runs in its hook. |
| MCP tool | No deadline, as today. The client owns the time limit of an MCP call. |
| Verb | No deadline. In the slash form, the deadline of the `prompt` hook applies, as today. |
| Doctor check, config check | No deadline. |
| Metric | No deadline. It runs only in the report (HC§6.9). |
| A write of the host to the usage store from a hook or from the MCP server | `HOOK_DB_BOUND` (HC-C6). A write that fails is dropped. |

A new hook declares its deadline. A kind that has "No deadline" gets one only by a change to this table.

### 6.6 A contribution to a seam **(author)**

- Each seam is the host's. A module does not own a seam. Thus each module can contribute to each seam: `results` gives a tool, a hook, a sentence, a guard and a HUD segment.
- When a contribution of one module needs another module to be on, its gate names that module in `also`. Example: the output guard is a contribution of `results` and runs only with work units on (`guard_tool`, `crates/zygo-work/src/guards.rs:59-121`); its `also` is `work_units`.
- A module does not call the code of a contribution of another module. Code that two modules use is library code of a crate (for example the result store of `zygo-results`), not a contribution.
- A set that a feature wants to extend, and that is not one of the nine kinds, is a closed registry (HC§6.8).

### 6.7 One shape for the registries (P5-25) **(author)**

"One shape" means these four rules. The client registries and the module registry follow them.

1. **The data registry** is an opaque id type around a private kind, declared by a macro, with `COUNT`, `ALL`, `spec()` and `FromStr` by id (`Agent`; `Module`).
2. **A behavior table** is a constant slice of rows keyed by the id or by the declared name (`ADAPTERS`, `crates/zygo-launch/src/client/mod.rs:15`; `SHIMS`, `crates/zygo/src/cmd/client/mod.rs`; the tables of HC§6.1).
3. **One check for each table.** `zygo_core::registry::table_faults(words, declared, rows) -> Vec<String>` reports, for each declared name in order, no row or more than one row; then, in row order, each row that names nothing declared. `words` gives the three words of the messages: the entry word, the table word and the set name. The texts are `<entry> <name>: no row in the <table> table`, `<entry> <name>: <n> rows in the <table> table` and `<table> row <row>: no <entry> of <set> has this id`. For the adapter table the words are `client`, `adapter` and `Agent::ALL`, which gives today's texts (`crates/zygo-launch/src/client/mod.rs:34-41`, pinned at `:79-93`). The function of today (`table_faults`, `crates/zygo-launch/src/client/mod.rs:29-45`) moves to `zygo-core` in this form. The adapter table test, the shim table test and each module table test call it. The fault texts of the adapter table do not change.
4. **No branch outside the registry.** No code outside the registry folder matches on the kind, and no code names a registered name as a literal (HC§6.11 for modules; K§6.1.4 for clients).

A client is not a module and is not a contribution **(operator: clients stay compiled)**. A module reaches a client only through `Clients::Fact`, which reads a `ClientSpec` field (HC-C9). `Agent`, `ClientSpec`, `AgentAdapter`, `ADAPTERS`, `adapter_for`, `SHIMS` and `shim_for` keep their names and their signatures.

### 6.8 Closed registries **(author)**

These seams are not module contribution kinds: work-item sources (P5-22), output shapers and runners (P5-23), proxy stages and dialect translators (P5-24), and the multiplexer backend (P5-26). No `[features]` key of a module gates them, and the proxy stages run in the proxy, where C3 to C5 hold.

Each one gets the shape of HC§6.7 rules 2 and 3 in its own crate, and no entry in `ModuleSpec`: one constant table of the built-in entries; `table_faults` or a test of unique names; one construction site; the order is the order of the table. They get no contract in common with the modules. The feature module spec states the row type of each.

### 6.9 Module metrics (P5-27)

**What is recorded (author).** One new table in the usage store. The MCP server writes one row for each `tools/call` of a tool that the registry declares.

```sql
CREATE TABLE IF NOT EXISTS tool_calls (
    ts INTEGER NOT NULL,
    session TEXT NOT NULL,
    module TEXT NOT NULL,      -- the module id
    tool TEXT NOT NULL,        -- the declared tool name
    ok INTEGER NOT NULL,       -- 0: an error reply or a tool failure
    latency_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS tool_calls_session ON tool_calls(session);
CREATE INDEX IF NOT EXISTS tool_calls_ts ON tool_calls(ts);
```

- The table is part of `SCHEMA` (`crates/zygo-usage/src/schema.rs:5-91`); `SCHEMA_VERSION` does not change (HC-C4). `prune` deletes its old rows with the other tables (`crates/zygo-usage/src/store.rs:408-421`).
- The row holds no tool input and no reply (HC-C3). `module` and `tool` are names of the registry, a closed list.
- The writer is the MCP server, after it writes the reply. It uses `Store::open_bounded` with `HOOK_DB_BOUND`, as the read-back write does (`crates/zygo-mcp/src/tools/results.rs:27-49`). A write that fails is dropped with no message; the reply is not changed and not delayed.
- `open_bounded` makes no table (`crates/zygo-usage/src/store.rs:312-319`). The launcher opens the store in full at each launch (`crates/zygo-launch/src/launcher.rs:396-398`), which makes the table. Before that open, a write fails and is dropped.
- A reader takes a missing table as no rows, as the saving report does for `readbacks` (`crates/zygo-usage/src/savings.rs:199-203`).
- Serve mode: the table is written on the client, as `trims` and `readbacks` are (§14). Nothing goes to the server (HC-C7).
- A row is written for a call of a declared tool that the server lists. `ok` is 1 for a normal reply. `ok` is 0 for a tool failure (`isError`) and for an invalid-parameters error (`crates/zygo-mcp/src/server.rs:133-154`). A call of an unknown name, or of a tool that is not listed, writes no row.
- The session id is the one that the read-back write uses (`crates/zygo-mcp/src/tools/results.rs:53`). With no session id, no row is written.

**What is not recorded (author, HC-D16).** A hook run and a proxy stage get no row. A row for each hook run is a database write in each hook process of each tool call. The time of a hook and of a stage is measured on demand by `#[ignore]` tests, as O§8.5 does, and not in CI (HC-C5).

**The metric contribution.** A module declares a metric (`MetricDecl`) and gives its code in the behavior table `zygo_usage::module_metrics::METRICS`. The code gets the read transaction of the report, the filter (`Filter`, `crates/zygo-usage/src/query.rs:9-12`) and the rates function that `Store::report` gets today (`crates/zygo-usage/src/savings.rs:179`; the caller makes it from the config catalog, `crates/zygo/src/cmd/usage.rs:75-87`). It gives one value: a count, a token count, or a spend with its count of requests that had no price. It writes nothing. `zygo-usage` gets no new dependency. The metrics when P5-27 is done:

| Module | Metric name | Label | Unit | Source |
|---|---|---|---|---|
| `results` | `kept_out` | `tokens kept out of context (estimate)` | Tokens | the net figure of O§6.2 (`Savings`, `crates/zygo-usage/src/savings.rs:16-27`) |
| `results` | `spend_avoided` | `estimated spend avoided` | Usd | the carried figure of O§6.3 |
| `work_units` | `units` | `work units` | Count | distinct `(session, unit)` of `work_units` |
| `work_units` | `guard_events` | `guard events` | Count | the sum of `work_units.guard_events` |

The two `results` figures are the figures of `zygo usage`; the two reports give equal values for one filter.

**Saving (author, HC-D17).** A saving is a measured counterfactual only: bytes that zygo kept out of the context, which it counted. No benchmark arm is run. A module with no such measure shows no saving. No time-saving figure exists, because zygo measures no time that a module saved.

**Overhead (author).** Two figures:

1. **Tool call time**: the median and the maximum of `latency_ms`, for each tool.
2. **Context tokens in each request (estimate)**: for a module, the bytes of the JSON of each of its declared tool definitions (name, description, input schema, as the declaration of P5-10 holds them), plus the bytes of each of its declared session-text sentences, divided by `BYTES_PER_TOKEN` and rounded up. Each declared tool and sentence counts, with no gate and for no one client. The figure is for one request. It is not multiplied by a request count, and it has no spend figure: zygo does not know which part of a request the provider read from its cache.

Figure 2 reads the tool definitions and the sentences from the registry. Thus the P5-27 row depends on P5-15, P5-12 and P5-18 (the roadmap row is amended).

**The report (author).** `zygo usage --modules`, with the same `--session` and `--since` flags as `zygo usage` (`crates/zygo/src/cmd/usage.rs:17`). No new verb, and the `VerbSpec` of `usage` does not change (`crates/zygo-core/src/verbs.rs:22`). `--modules` with `--sync` is a usage error. The output of `zygo usage` without the flag does not change. The slash form is the same verb. The HUD and `zygo doctor` show no part of it (H-C2; the HUD reads no new table).

```
scope: <the scope line of zygo usage>
<module id>:
  <tool>: <n> calls, <n> failed, median <n> ms, max <n> ms
  context in each request (estimate): <n> tokens
  <metric label>: <value>
```

- The modules are in the order of `Module::ALL`; the tools in the order of `order::TOOLS`; the metrics in declaration order.
- A tool with no row prints `<tool>: 0 calls`. A module with no tool, no sentence and no metric is not printed (FM-D17); after P5-28 these are `statusline`, `workspace` and `lead_edit`. *(2026-12-02, FM-32; FM§12 row HC§6.9, built by HC-13: `modules_text`, `crates/zygo/src/cmd/usage.rs:238-249`.)*
- The context line is absent when its value is 0.
- A `Tokens` value is an integer. A `Usd` value has the three forms of `zygo usage`: `≈$` with 4 decimals, the same with `(<n> requests had no price)`, and `unknown (config does not load)` (`crates/zygo/src/cmd/usage.rs:91-112`). A `Count` value is an integer.
- A stored row whose `module` or `tool` is not in the registry of this binary is counted under a last block `other:` with the line `  <n> calls of names that this zygo does not know`. A stored name is never printed.
- A missing database gives the scope line and each module with zero values. The report opens the store read-only and makes no file (`open_read_only`, `crates/zygo-usage/src/store.rs:214`).
- The report tells the agent nothing about its window (C7): it prints no window size and no threshold.

### 6.10 The no-change proof (P5-29, fixtures)

The fixtures are made first, before a row migrates a seam. The no-change set is these files. A stored file is compared byte for byte. `ZYGO_BLESS=1` writes the new stored files again, as it does for the shaping goldens (`crates/zygo-hooks/tests/shaping.rs:678`).

**New golden files (author).**

| Seam | Golden | Test |
|---|---|---|
| `tools/list` | `crates/zygo-mcp/tests/golden/tools_list/<client id>/<kind>.json`: the full `tools/list` result (names, descriptions, input schemas, order), pretty-printed, for each client of `Agent::ALL` and each session kind below | `crates/zygo-mcp/tests/tools_list_golden.rs` |
| Claude Code hook wiring | `crates/zygo-launch/tests/fixtures/claude_code/settings-member.json`, `settings-units-off.json`, `settings-not-lead.json`, in the form of the `settings.json` that exists | `crates/zygo-launch/tests/claude_code.rs` |
| Embedded plugin files | `crates/zygo-plugins/tests/golden/embedded/`: each file that `embedded::files()` gives (`crates/zygo-plugins/src/embedded.rs:23-56`) | `crates/zygo-plugins/tests/embedded_golden.rs` |
| Verb list | `crates/zygo/tests/golden/help/verb-help.txt` (the output of `zygo help`) and `cli-help.txt` (the output of `zygo --help`) | `crates/zygo/tests/help_golden.rs` |

The session kinds of `tools/list`:

| Kind | Session |
|---|---|
| `no-session` | no session directory; default config |
| `plain` | a session directory, not a member; default config |
| `member` | a pane member; each of the five module keys on |
| `direct` | a direct member; each of the five module keys on |
| `member-no-<key>` | as `member`, with one key off; one kind for each of the five keys |

That is 9 kinds for each client. Each kind sets a key to the same value in the config and in the view, as a launch does (`crates/zygo-launch/src/launcher.rs:737-740`).

**Tests that exist and are in the set as they are.** They compare exact text today.

| Seam | Tests |
|---|---|
| Tool replies | `crates/zygo-mcp/tests/readbacks.rs`, `work_verdict.rs`, `mail_tools.rs`, `mcp_server.rs`; `crates/zygo/tests/mcp_stdio.rs` |
| Claude Code launch files | `crates/zygo-launch/tests/claude_code.rs` with `crates/zygo-launch/tests/fixtures/claude_code/` |
| OpenCode config and plugin | `crates/zygo-launch/tests/opencode.rs` |
| Hook table names | `crates/zygo/tests/cli_surface.rs` (the list of ten names) |
| Session text and hook output | `crates/zygo-hooks/tests/session_text.rs`, `subagent_text.rs`, `hook_render_sites.rs`, `hook_render.rs`, `reinject.rs` |
| HUD | `crates/zygo-hooks/tests/statusline_render.rs` with `crates/zygo-hooks/tests/golden/` |
| Verbs | `crates/zygo/tests/cli_surface.rs`, `slash_parity.rs`; `crates/zygo-plugins/tests/snapshot.rs` |
| Doctor, config check | `crates/zygo/tests/usage_doctor.rs`, `definition_doctor.rs`, `definition_surfaces.rs`; `crates/zygo-config/tests/config_layers.rs` |
| Usage report | `crates/zygo/tests/usage_doctor.rs`; `crates/zygo-usage/tests/savings.rs`, `report_snapshot.rs` |

2026-12-02 (FM-32; FM§12 row HC§6.10; FM§6.13): the set also holds these tests, which exist and compare exact values: `crates/zygo-work/tests/guards.rs` and `policy.rs` (P5-21, FM-17); `crates/zygo-config/tests/config_layers.rs`, `profile.rs` and `loadout_gate.rs` (P5-19, P5-20; FM-1, FM-2, FM-15, FM-16); `crates/zygo-hooks/tests/shaping.rs` (P5-23, FM-19); `crates/zygo-proxy/tests/claude_kind.rs` (P5-24, FM-20).

**The OpenCode wiring.** P5-35 writes the OpenCode plugin again as a V2 plugin, and P5-16 builds on P5-35. The golden of the generated OpenCode plugin text is thus made by the P5-35 row, when the V2 plugin is done, and before P5-16 starts. It is `crates/zygo-launch/tests/fixtures/opencode/plugin-v2.golden`.

**The rule for a migration row.** A row that migrates a seam (P5-12, P5-13, P5-16 to P5-21, P5-28) changes no golden file, no expected value and no test function of the no-change set. It can change, in a test file of the set, only the code that builds the input of a test, when a signature that the test calls changes: the `McpCtx` literal and the `build_with` call (`crates/zygo-mcp/tests/mcp_server.rs:291-294`, `:341`; `mail_tools.rs:75`; `readbacks.rs:236`). The per-node test-edit check (`scripts/check-test-edits.sh`) finds a changed literal and a removed test; the "Test logic edits" list of such a node holds no entry for a file of the set. A change that a later spec decides for the user (for example the removal of the verbose style, P5-2) is made by its own row, which names the changed file of the set. (2026-12-02, FM§6.13: one more edit is permitted in a test file of the set, in the P5-26 row only (FM-22): the construction of the multiplexer, `Tmux::new(…)` → `mux::open(…)`, and the type name `Mux`.)

### 6.11 The boundary check (P5-29) **(author)**

The check follows K§6.1.4: the compiler first, then one scanner test.

**The compiler.** `Module` is opaque. Outside `zygo_core::module`, the compiler refuses a variant path, a read of the field, a construction and a pattern of the kind, as it does for `Agent`. The doc comment of `Module` holds the same four `compile_fail` blocks as the doc comment of `Agent` (`crates/zygo-core/src/client/mod.rs:18-160`), and `crates/zygo-core/tests/agent_doc_pairs.rs` pins them too.

**The scanner.** One test, `crates/zygo-core/tests/module_boundary.rs`. It uses the scan of `crates/zygo-core/tests/client_boundary.rs` (the walk, the test-only rule, the list input rules); the shared code moves to a helper module under `crates/zygo-core/tests/`. The rules that differ:

- **Registered names**: each declared tool name of each module, and, for each client of `Agent::ALL`, the model-visible form of that name for the server name `zygo` (for example `mcp__zygo__work_begin`). The names are read from the registry at test time.
- **Flagged**: a string literal whose whole value is a registered name. A literal that holds a name with other text is not flagged, as in K§6.1.4. Thus a sentence that names a tool is not flagged.
- **Allowed folders**: `crates/zygo-core/src/module/` and `crates/zygo-mcp/src/tools/`.
- **Exception list**: `docs/conformance/module-boundary-exceptions.toml`, in the form and with the input rules of `docs/conformance/boundary-exceptions.toml` (`file`, `item`, `reason`, `approved`). `crates/zygo-core/tests/conformance/model.rs` adds the file to `NOT_GRADE_FILES`.
- **Not scanned**: hook names, verb names, module ids and toggle keys. Their values (`work`, `prompt`, `token`, `results`, `mail`) are common words and are literals with other meanings at many sites. For these kinds the control is the table check of HC§6.7 rule 3 and the no-change set.

When the check is built (after P5-15), the tree has literals that equal a registered name outside the allowed folders. The row closes each one in one of two ways:

- **An exception entry**, when the literal is not the tool. The value `compact` is also a verb name, a launch option name, a status line style and a proxy route segment. The eleven sites (ten since 2026-12-01, see the note below), each with the reason of its entry:

  | Site | Reason |
  |---|---|
  | `crates/zygo-core/src/verbs.rs:23`, `crates/zygo/src/cmd/mod.rs:615`, ~~`crates/zygo/src/cmd/help.rs:44`~~ (removed) | `the verb name` |
  | `crates/zygo/src/cmd/client/claude_code.rs:151`, `crates/zygo/src/cmd/client/opencode.rs:127` | `the launch option name` |
  | `crates/zygo-proxy/src/client.rs:186`, `:192` | `the proxy route segment` |
  | `crates/zygo-hooks/src/statusline/render.rs:28`, `crates/zygo/src/cmd/statusline.rs:19`, `crates/zygo-config/src/schema.rs:660`, `crates/zygo-core/src/session_view.rs:133` | `the status line style` |

  Each entry names the file and the item that holds the literal. The entries are approved with this spec.

  2026-12-01 (FM-12, D44): the help.rs site is gone; ten sites remain.

  2026-12-02 (SL-2, SL-7; D78 b): the list holds six entries. The cmd/mod.rs site and the four status line style sites above are gone (FM-13; SL-2: the styles are removed). SL-7 adds one entry: `crates/zygo/src/cmd/statusline.rs`, item `STYLES`, reason `the removed status line style name`. The first word `compact` or `verbose` of `zygo statusline` gives the line of SL§6.2, so the verb keeps the removed style word as a literal that is not the tool.
- **A read of the registry**, when the literal is the tool: the proxy match on `compact` (`compact_tool`, `crates/zygo-proxy/src/window.rs:105-107`) and the two matchers of the Claude Code wiring (`crates/zygo-launch/src/client/claude_code/mod.rs:525-526`). Each site names the tool by its constant of `zygo_core::module::tools` (`COMPACT`, `WORK_BEGIN`, `WORK_VERDICT`); the wiring makes the model-visible form from the constant. The no-change set proves that the result is the same. This is the part of P5-13 that the check needs; P5-13 keeps the rest. The Responses parse (`responses_compact_tool`, `crates/zygo-proxy/src/window.rs:116-125`) holds only a part of a name (`__compact`); the scanner does not flag it, and P5-13 decides it.

Output: each violation as `file:line:column` and the literal. The limits of K§6.1.4 ("Not covered") apply: a comparison of ids and a name built from parts are not found; the review gate of the node is the control.

### 6.12 Owners of state

| State | Owner | Readers |
|---|---|---|
| The module list and each declaration | `zygo_core::module` (compiled) | each crate, through `Module::ALL` and `spec()` |
| The value of a toggle in one process | `Toggles`, made one time by the process entry of `zygo mcp` and of the launcher; in a hook process, the read of the handler (HC§6.3) | the gate functions; the handler |
| The order of a seam | the list of HC§6.4 | the seam |
| The `tool_calls` rows | the MCP server (the one writer) | `zygo usage --modules` |
| The exception list | `docs/conformance/module-boundary-exceptions.toml`, edited by hand in a pull request | the scanner test |
| The golden files | the tests of HC§6.10; written only with `ZYGO_BLESS=1` | the same tests |

### 6.13 Flows and hostile input

- **Normal path, a tool call.** `zygo mcp` starts, builds `HostCtx`, lists the active tools in `order::TOOLS` order. A `tools/call` runs the tool, writes the reply, then writes the `tool_calls` row.
- **A failure partway.** The usage database is busy or has no table: the row is dropped; the reply is already written. The view cannot be read: the MCP server prints its one warning line and uses the config values, as today (`crates/zygo-mcp/src/tool.rs:59-89`); a contribution that needs `View` is not active.
- **Two actors.** Two sessions write `tool_calls` at one time: each write is one statement on a WAL database with the bound of HC-C6; the slower one is dropped at the bound. Two reports read at one time: each has its own read transaction.
- **Each other entry to the same behavior.** The MCP server and the launcher read a toggle through `Toggles`. A hook handler keeps its own read, which has the same order (HC§6.3). A session override that turns `work_units` off after the launch leaves the wiring and the tool list of the launch, as today.
- **Hostile input.** The registry is compiled, so it takes no input. The inputs that this design adds: (1) the rows of `tool_calls`, which another zygo version or a person can write: the report prints no stored name and counts an unknown name under `other`; a negative or very large `latency_ms` is clamped to the range 0 to 86 400 000 for the median and the maximum. (2) The exception list: unknown keys, an absolute path, a `..` part, an empty reason and a reason over 300 characters are refused, by the rules that `client_boundary.rs` has. (3) The flags of `zygo usage --modules`: the parse of `zygo usage` applies (`crates/zygo/src/cmd/usage.rs:26-48`).

## 7. Decisions

| Id | Decision | By |
|---|---|---|
| HC-D1 | A module is compiled in, with no approval and no manifest; clients stay compiled; the unit is the feature | operator, 2026-11-27 |
| HC-D2 | Registration is an explicit compiled list (the `modules!` call and the behavior tables), not collection at link time (question 1) | author |
| HC-D3 | Two layers: descriptors in `zygo-core`, behavior tables in the crate of each seam; the code of a module is not moved to one crate (question 2) | author |
| HC-D4 | A module declares what it needs as `Need` values; the host reads the session state one time for each process and gives it to the contribution (question 3) | author |
| HC-D5 | The host gives a deadline and does not stop a contribution; the table of HC§6.5 (question 4) | author |
| HC-D6 | The host owns the order through one list for each seam; a declaration has no rank (question 5) | author |
| HC-D7 | The id of a module with a toggle is its `[features]` key; no key changes; `base` holds the rest (question 7) | author |
| HC-D8 | Each seam is the host's; each module can contribute to each seam; `also` names a second module that must be on (question 6) | author |
| HC-D9 | One toggle rule in the host (override, view, config, default), with `ViewUse::Both` for `mail`; it gives today's value at each tool | author |
| HC-D20 | The host gates no verb and no hook call; a hook gate applies at the wiring only; each handler keeps its own checks | author |
| HC-D10 | The registry-only seams are closed registries with the shape of HC§6.7 and no entry in `ModuleSpec` (question 8) | author |
| HC-D11 | `features.redaction.*` are not module toggles | author |
| HC-D12 | "One shape" is the four rules of HC§6.7; `table_faults` moves to `zygo-core`; no client type changes its name | author |
| HC-D13 | The no-change set is the existing exact tests and the new golden files of HC§6.10; the test-edit check guards it | author |
| HC-D14 | The scanner checks tool names only; hook names, verb names, ids and keys are not scanned | author |
| HC-D15 | Metrics are stored in one new additive table `tool_calls` of the usage store (metrics question 1) | author |
| HC-D16 | No row for a hook run or a proxy stage; their time is measured on demand outside CI (metrics question 3) | author |
| HC-D17 | A saving is a measured counterfactual only; no benchmark arm; no time saving; no spend figure for overhead (metrics questions 2 and 3) | author |
| HC-D18 | The report is `zygo usage --modules`; no new verb; the HUD and `zygo doctor` show no part (metrics question 4) | author |
| HC-D19 | The P5-27 row depends on P5-15, P5-12 and P5-18 | author |

## 8. Alternatives considered and rejected

- **Collection at link time** (a registration macro in each crate, collected by the linker). The compiler does not name a missing piece, the order is not defined, and it needs a new dependency. K-G2 asks for the opposite.
- **One crate for each module.** The code of one feature needs the dependencies of `zygo-mcp`, `zygo-hooks`, `zygo-work`, `zygo-launch` and the binary crate. One crate for each module needs a new layout of all crates, and it cannot keep HC-C8 without a split of most of them. The gain, one folder for each feature, is given by the descriptor file.
- **A trait `Module` with one method for each kind**, implemented in the binary crate. The crates below the binary (`zygo-mcp`, `zygo-hooks`, `zygo-launch`) cannot see the implementations, and they call the seams.
- **A rank number in each declaration** for the order. The order of a seam is then in many files, and two equal ranks need a second rule.
- **The host stops a contribution at its deadline.** A thread cannot be stopped safely, and a process for each contribution changes the cost of each hook.
- **A row in the usage store for each hook run.** A write in each hook process of each tool call; the measure adds the overhead that it measures.
- **Benchmark arms with the module off.** Each figure then needs a second run of real work. O§6 measures in one run.
- **A new verb `zygo modules`.** It adds a verb, a slash command and a command file for one report. The flag gives the same report.
- **Modules as entries of the embedded `zygo` plugin, or as §15 plugins.** The operator decided against it (2026-11-27).
- **A scan of hook names and verb names.** The names are common words; the exception list would be longer than the registry.
- **New module ids that differ from the keys** (for example `work-units`). A second name for one thing, with a mapping table and no gain.

## 9. Files to create or change

The rows build these. This spec's pull request changes only this file and the roadmap.

| File | Row | Why |
|---|---|---|
| `crates/zygo-mcp/tests/tools_list_golden.rs`, `crates/zygo-mcp/tests/golden/tools_list/` | P5-29 (fixtures) | the `tools/list` goldens |
| `crates/zygo-launch/tests/claude_code.rs`, `crates/zygo-launch/tests/fixtures/claude_code/settings-{member,units-off,not-lead}.json` | P5-29 (fixtures) | the wiring goldens |
| `crates/zygo-plugins/tests/embedded_golden.rs`, `crates/zygo-plugins/tests/golden/embedded/` | P5-29 (fixtures) | the command file goldens |
| `crates/zygo/tests/help_golden.rs`, `crates/zygo/tests/golden/help/` | P5-29 (fixtures) | the verb list goldens |
| `crates/zygo-core/src/module/mod.rs`, `order.rs`, one `<id>.rs` for each of the six modules; `crates/zygo-core/src/lib.rs` | P5-15 | the data registry, the gate function, `Toggles`, the order lists |
| `crates/zygo-core/src/registry.rs` | P5-25 | `table_faults` |
| `crates/zygo-launch/src/client/mod.rs`, `crates/zygo/src/cmd/client/mod.rs` | P5-25 | the tables call the shared `table_faults` |
| `crates/zygo-mcp/tests/`, `crates/zygo/tests/`, `crates/zygo-config/tests/` (new test files) | P5-15 | the tests of HC§11 items 6 to 8 |
| `crates/zygo-core/tests/module_boundary.rs`, a shared scan helper under `crates/zygo-core/tests/`, `crates/zygo-core/tests/client_boundary.rs`, `crates/zygo-core/tests/agent_doc_pairs.rs`, `crates/zygo-core/tests/conformance/model.rs` | P5-29 (boundary) | the scanner |
| `docs/conformance/module-boundary-exceptions.toml` | P5-29 (boundary) | the exception list |
| `crates/zygo-proxy/src/window.rs`, `crates/zygo-launch/src/client/claude_code/mod.rs` | P5-29 (boundary) | the three sites that read the registry |
| `scripts/ci/scope.py`, `scripts/ci/` tests | P5-29 (boundary) | the new list file under `docs/conformance` is an input of `zygo-core` already (`scope.py:158`); the row confirms it with a test |
| `crates/zygo-usage/src/schema.rs`, `store.rs`, `module_metrics.rs`, `lib.rs` | P5-27 | the table, the insert, the prune, the metric table and the queries |
| `crates/zygo-mcp/src/server.rs` | P5-27 | the row after each call |
| `crates/zygo/src/cmd/usage.rs` | P5-27 | the `--modules` report; the usage text (`USAGE`, `:17`) gets `[--modules]` |
| `docs/specs/2026-11-18-zygo-design.md` | P5-27 | §14 names the new table; the `zygo usage` text names the flag |
| `CLAUDE.md` | P5-15 | the crate list names the module registry of `zygo-core` |

## 10. Left to the builder

- The body of the `modules!` macro, the private helpers, the names of the test functions.
- The form of the shared scan helper and how the two scanner tests share it.
- The row type of each behavior table (the rows that build them decide it, inside HC§6.1).
- The SQL of the median and of the metric queries.
- The exact column widths and the plural forms of the report lines, inside the forms of HC§6.9.
- The stub session directories that make the nine session kinds of HC§6.10.
- A mask for a value in a golden that changes with the machine or the version (a path, a version number), in the form of the placeholders of `crates/zygo-launch/tests/claude_code.rs:204-214`.

## 11. Acceptance

Each item is a test or a command. All items: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures.

**P5-29, fixtures (first; depends on nothing).**

1. `cargo test -p zygo-mcp --test tools_list_golden` passes, and `crates/zygo-mcp/tests/golden/tools_list/` holds 9 files for each client of `Agent::ALL`.
2. `crates/zygo-launch/tests/claude_code.rs` compares the three new settings files; `cargo test -p zygo-plugins --test embedded_golden` and `cargo test -p zygo --test help_golden` pass.
3. A change of one byte in one new golden makes its test fail; `ZYGO_BLESS=1` writes the file again. A test proves each of the two.
4. The pull request changes no file under `crates/*/src`.

**P5-15.**

5. `Module::ALL` holds the six modules of HC§6.2 rule 2 in that order; a test compares each id, toggle key, default and flag with the table. (2026-12-02, FM-32; FM§6.1, built by FM-26, checked by FM-30: after P5-28 `Module::ALL` holds the ten modules of FM§6.1 in that order; `module_ids_toggles_and_flags_match_rule_2`, `crates/zygo-core/tests/module.rs:67`, and `module_all_and_each_row_equal_the_table`, `crates/zygo-core/tests/module_table.rs:299`.)
6. A test in `zygo-mcp`: for each client and each session kind of HC§6.10, the set of declared tools that the gate function lists, in `order::TOOLS` order, equals the names in the golden of that kind.
7. A test in `zygo`: the declared hook names equal the names of `TABLE`, and each `reads_stdin` equals the `TABLE` value; the declared verb names equal the names of `VERB_SPECS`, and `order::VERBS` has their order.
8. A test in `zygo-config`: the toggle keys equal the boolean fields of `Features`; for each key, `features_ok` accepts it exactly when `profile` is true; a `Features::default()` value equals each `default`. (2026-12-02, FM-32; FM§6.3, built by FM-1: the test is widened: for each key, `Features::default().toggle(key)` is `Some(default)`, `SessionView::default().toggle(key)` is `Some` exactly when `view` is not `No`, and `Overrides::default().set_toggle(key, true)` is true exactly when `session` is true; `module_toggle_by_key_follows_the_registry`, `crates/zygo-config/tests/module_toggles.rs:90`.)
9. Tests of `Toggles`: each of the three sources alone; view over config; override over view; `ViewUse::No` ignores the view; `ViewUse::Both` needs the config value and the view value; a key with `session: false` ignores the override; no source gives `default`; `Always` gives on; a source that is not reached is not read (a counting closure).
10. Tests of the gate functions: each `Need` present and absent; `Clients::Fact`; `also` on and off; `WhenSupported` listed with the module off and not active. A test in `zygo-launch`: for the launches of the Claude Code settings goldens, `listed` of each declared hook equals the presence of that hook in the golden.
11. The uniqueness test of HC§6.2 rule 5 passes, and a planted second `compact` makes it report the name.
12. `cargo test -p zygo-core --doc` passes with the four `compile_fail` blocks of `Module`.
13. The pull request changes no file of the no-change set, and no seam reads the registry yet: `build_with`, `TABLE`, `VERBS` are not changed.

**P5-25.**

14. `zygo_core::registry::table_faults` exists; `crates/zygo-launch/src/client/mod.rs` has no `table_faults` function of its own; the four adapter table tests and the shim table test pass with no change to an expected text.

**P5-29, boundary check (after P5-15).**

15. `cargo test -p zygo-core --test module_boundary` passes on the tree with the list, and fails without the list on the exception sites only.
16. A planted literal `"work_begin"`, and a planted `"mcp__zygo__work_begin"`, in a file outside the allowed folders each fail with `file:line:column`. A literal that holds the name with other text passes. A planted literal under `#[cfg(test)]` passes.
17. `crates/zygo-proxy/src/window.rs` and `crates/zygo-launch/src/client/claude_code/mod.rs` hold no literal that the scanner flags; they use the constants of `zygo_core::module::tools`; the no-change set passes with no changed file.
18. `cargo test -p zygo-core --test client_boundary` and `--test conformance` pass.

**P5-27 (after P5-15, P5-12 and P5-18).**

19. A full open of an old database adds `tool_calls`; `SCHEMA_VERSION` is 1; `open_read_only` opens a database with and without the table.
20. One `tools/call` of each declared tool through `serve` writes one row with the module id, the tool name and `ok`; a tool failure and an invalid-parameters error write `ok = 0`; an unknown name writes no row; the row holds no argument of the call. A database that stays busy past `HOOK_DB_BOUND` gives the same reply bytes and no row: on a WAL database the open succeeds, and the insert fails at the bound (`ToolCalls::record`, `crates/zygo-mcp/src/server.rs`), which drops the store; the next call opens it again.
21. `zygo usage` without `--modules` prints the same bytes as before the row (the tests of `crates/zygo/tests/usage_doctor.rs` are not changed).
22. `zygo usage --modules` on a stored fixture prints the exact text of HC§6.9 (an inline expected text): the modules in `Module::ALL` order, the `0 calls` line, the `other:` block for an unknown name, no block for a module with no tool, no sentence and no metric (FM-D17), and the scope line for `--session` and `--since`.
23. The `kept_out` and `spend_avoided` values equal the two figures of `zygo usage` for the same filter, in each of the three spend forms.
24. With no database, the report prints zero values and makes no file.
25. `prune` deletes old `tool_calls` rows.
26. No test of the row measures elapsed time: the latency in a test comes from an injected clock.

## 12. Base-spec changes

- §14 (`docs/specs/2026-11-18-zygo-design.md:738-752`): the table list, the retention sentence and the serve-mode sentence name `tool_calls`. The P5-27 row makes the change.
- §10.7 (`:537-547`): the `zygo usage` text names `--modules`. The P5-27 row makes the change.
- K§6.1.1 is not changed: the client layers stay; HC§6.7 states their shape.

## 13. Risks

- **The descriptors and the seams differ until each seam migrates.** Between P5-15 and the migration rows, the registry is a second list. The tests of HC§11 items 6 to 8 fail when the two lists differ.
- **The host gates fewer kinds than the roadmap row names.** P5-15 says that the host owns the gates. For a hook call and a verb the gate stays in the handler (HC-D20), because a host gate changes what the user gets. P5-16 can move a hook check to the host where the no-change set proves it.
- **`base` is large.** It holds most hooks and verbs. The feature module spec divides it; this spec does not need the division.
- **The exception list starts with eleven entries for one word.** A new site with the literal `compact` fails the check until a person adds an entry. That is the intended control, and its cost is one list entry.

## Change log

- 2026-11-30, after the audit of the first text (14 findings, each confirmed against the code): the host gates no verb and no hook call (HC-D20); the toggle rule keeps the mail rule of today (`ViewUse::Both`) and has `default` as its last step (HC-D9); `Need::Lead` and the `Member` need of `workspace`; the client adapter owns the wiring form; `table_faults` takes three words; the constants of `module::tools`; the metric row gets the rates function; the rows of `tool_calls` for an error reply; the edits that a migration row can make in a test file of the no-change set; the session kinds set a key in the config and in the view.
- 2026-12-01 (lead): HC§11 item 21 excepts one literal of `crates/zygo/tests/usage_doctor.rs`: the usage text of `zygo usage`, which HC§9 changes (`USAGE` gets `[--modules]`). The row P5-27 (node HC-13) changes that one expected text and no other line of the file.
- 2026-12-02 (SL-1, P5-1): the three rows of status line design SL§12: HC§6.2 `segments` holds `SegDecl`; HC§6.3 `zygo hook statusline` applies no segment gate; HC§6.4 the HUD segment row names the four order lists of SL§6.1 and their test.
- 2026-12-02 (SL-7, D78 b): HC§6.11 note: the exception list holds six entries; the new entry is the removed status line style word of `crates/zygo/src/cmd/statusline.rs` (item `STYLES`), which `zygo statusline` refuses with the line of SL§6.2.
- 2026-12-03 (L§6.12): HC§6.11 note: the exception list holds seven entries; the new entry is the Claude Code `SessionStart` source `compact` in `crates/zygo-hooks/src/session_start.rs` (item `lead_edit_at_start`), which resets the lead edit count.
- 2026-12-02 (FM-32; feature modules design FM§12 rows HC§6.2, HC-G2 and HC§6.3, HC§6.9, HC§6.10, HC§11 items 5 and 8): the typed declarations, `capability`, the ten modules and `module::tools::SERVER` (HC§6.2; FM-3, FM-23 to FM-26, FM-31, HC-8); the four tool functions keep their checks behind the host gate, except the two closure rows, which apply the config toggle only (FM-D18, D64 a; FM-5); no block for a module with no tool, sentence or metric (FM-D17; HC-13), also in item 22; the files of FM§6.13 and the one more permitted edit (HC§6.10; FM-22); items 5 and 8 follow FM§6.1 and FM§6.3 (FM-26, FM-30, FM-1).
- 2026-12-05 (PH-27; plugin host design PH§12, D1): HC§1 "A module is compiled into the binary" becomes "A core module is compiled into the binary; every other feature is a plugin", with the as-built core (`Module::ALL`: `base`, `results`, `statusline`) and the default-set plugins of PH§6.1; the HC§3 non-goal "third-party modules, modules installed from outside, a module that runs out of process, a manifest file, an approval step" is removed. The history text of both stays.
- 2026-12-08 (phase 11, node SP-1, `[phase5:154]`, `[plugin-host:61]`): the cites of HC§6.9 and HC§11 name the present lines (`store.rs:312-319`, `launcher.rs:396-398`, `tool.rs:59-89`). HC§11 item 20 states the insert failure as built: on a WAL database the open succeeds, and the insert fails at the bound. The HC§6.10 note names `claude_kind.rs`, the target that `passthrough.rs` became.
