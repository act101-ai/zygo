# zygo: plugin host and marketplace plugins — design

**Status:** approved 2026-12-04 (D9).
**Date:** 2026-12-03
**Ledger:** `docs/work/plugin-host/decisions.md` (rows `D<n>`)
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`), `docs/specs/2026-11-30-host-contract-design.md` (`HC§n`), `docs/specs/2026-12-01-feature-modules-design.md` (`FM§n`), `docs/specs/2026-12-01-plugin-sources-design.md` (`PS§n`), `docs/specs/2026-12-03-phase-6-design.md` (`P6§n`), `docs/specs/2026-12-03-auth-providers-design.md` (`A§n`). `PH§n` is a section of this document; `PPn` are its premises.

Each decision cites its ledger row. Rows `By operator` are the operator's decisions. Rows `By author` are recommendations for the gate. Code references are `file:line` at commit `5c2f1ef6` (`design/auth-providers`, 2026-12-03).

This document does not plan work nodes. A planning step adds them to `docs/work/phase6/graph.md` after the operator approves this design.

---

## 1. Intent

The operator's direction (D1), 2026-12-03:

> "we're jamming a bunch of features together that nobody asked for. feeling bloated. i said we wanted a modular architecture. there is where it comes into play. in this case an actual plugin architecture. i don't want these shipping in the main exe. we're going to have to have a marketplace. and each of these will be an installable plugin. and we can benchmark tools and figure out what really works."

Today each zygo feature is a module compiled into the binary (HC§1). The host contract put third-party modules, a manifest and an install step out of scope (HC§3, operator 2026-11-27). This design reverses that non-goal.

After this design:

- zygo is a small core plus plugins (D2).
- A plugin is a WebAssembly component that runs in a sandbox inside zygo (D3). WebAssembly is a portable compiled format. One `.wasm` file runs on Linux, macOS and Windows.
- A plugin ships through the existing marketplace system (§15). One package can hold a zygo part and a client part (D4).
- The plugins that replace today's features are installed by default. An upgrade changes nothing for a current user (D5).
- The host records which plugins were active in each session and request. A later harness compares sessions with and without a plugin (D7).

## 2. Goals

- **PH-G1.** The `zygo` binary holds no optional feature code. The core is the list of PH§5.1 (D2, D6).
- **PH-G2.** A plugin is one `.wasm` component and one manifest. It runs on all three operating systems with no rebuild (D3).
- **PH-G3.** A plugin is a kind of entry in a `marketplace.json`. Sync, check, approval, store and snapshot of §15 carry it (D4).
- **PH-G4.** An upgrade from the last release to the first plugin-host release gives the same tools, hooks, verbs, HUD bytes, session text and guard results. The no-change set of HC§6.10 proves it (D5, HC-C1).
- **PH-G5.** A plugin reaches only what the host gives it. A plugin that runs a program or uses git declares that right, and a person approves the right before install (D6, D10).
- **PH-G6.** The usage store records the active plugin set of each session and each proxy request from the first release (D7).
- **PH-G7.** First-party plugins build from `plugins/` in this repository and publish to the built-in `act101` marketplace, pinned and pre-approved by digest (D8).

## 3. Non-goals

- The benchmark harness: tasks, scoring, run counts (D7). It gets its own interview and spec later.
- A plugin that runs as a separate program, or a native shared library (D3).
- A separate registry or a second built-in marketplace for zygo plugins (D4, D8).
- Redaction, auth providers or the usage meter as plugins (D6). A plugin can never remove a safety rule.
- A client adapter as a plugin. Clients stay compiled (HC§1).
- The rewrite of the four Phase 6 feature specs (P6-1, P6-3, P6-4, P6-6). Each is rewritten as a plugin spec after this design is approved (D17).
- A plugin store user interface beyond the verbs of §15.2 and §15.8.
- Hot reload of a plugin in a session that runs. A changed plugin applies at the next launch.

## 4. Constraints

- **PH-C1.** HC-C1 holds for the default set: no change for the user at upgrade (D5).
- **PH-C2.** C6: a hook never breaks the agent and always exits 0. A plugin fault is a missing contribution, not a failed hook (PH§6.5).
- **PH-C3.** §14 and HC-C3: the usage store holds metadata only. Attribution stores plugin names, versions and digests, not inputs or outputs.
- **PH-C4.** HC-C4: each new usage field is additive. `SCHEMA_VERSION` (`crates/zygo-usage/src/store.rs:68`) does not change.
- **PH-C5.** HC-C5 and O-C6: no CI test measures elapsed time. Speed is a premise (PP1), measured live.
- **PH-C6.** PS-C6: no CI test uses the network. A test uses a local git repository as the marketplace.
- **PH-C7.** Redaction runs before any plugin proxy stage. A plugin stage sees only the redacted request (D6).
- **PH-C8.** HC-C8: the crates form no cycle. The new host crate depends on no crate above `zygo-core`, `zygo-config`, `zygo-usage`, `zygo-results` and `zygo-redact` (`crates/zygo-plugin-host/Cargo.toml`, D48).
- **PH-C9.** PS-C2: a launch waits for the network no longer than the sync bounds of §15.3 (20 s in total).
- **PH-C10.** PS-C4: nothing is written to `~/.claude` or the user's OpenCode config.

## 5. Terms

- **Core:** the code in the `zygo` binary (PH§5.1).
- **Plugin:** a marketplace entry with a zygo part. It may also hold a client part.
- **zygo part:** the folder `zygo/` of a plugin: `zygo/plugin.toml` (the manifest) and `zygo/plugin.wasm` (the component).
- **Client part:** the parts of §15.1 that the client loads: skills, agents, commands, hooks, MCP servers, output styles.
- **Component:** a WebAssembly component (component model). It imports host functions and exports the functions of its contributions.
- **Host interface:** the WIT package `zygo:host`. WIT is the interface language of the component model. It has a major version (PH§6.4).
- **Extension point:** a place where the core calls plugin code (PH§6.3).
- **Contribution:** one thing a plugin gives to one extension point. HC§5 uses the same word.
- **Right:** a capability outside the sandbox that a plugin declares and a person approves (PH§6.6).
- **Default set:** the first-party plugins that are installed with no user action (D5).
- **On-request plugin:** a first-party plugin that a user installs with `zygo plugins enable` (D5).
- **Plugin set:** the sorted list of `(plugin, version, digest)` of the plugins active in one session.
- **Precompiled module:** the machine code that the engine makes from a `.wasm` file for one host. zygo caches it by digest (PH§6.2).

## 6. Decided approach

### 6.1 Core and plugins (D2, D5, D6)

**Stays in the core**

| Part | Reason |
|---|---|
| Launcher, config, session directory | A session cannot start without them. |
| Proxy and auth providers (A§5) | Each model request needs them. |
| Redaction | A safety rule. Removing a plugin never leaks a secret. |
| Usage meter | Costs and benchmarks read it. |
| Result store | Shaping plugins save each original output in it. |
| Hook and MCP plumbing, the plugin host, the marketplace (§15) | The plugins run on them. |
| HUD frame | The layout and the drop rules. The segments are plugins. |
| Output shaping pipeline | The eligibility rules, the result marker and the store call. Plugins supply the filters. |

**Default set** (installed by default, removable; D5)

*(Amended 2026-12-08, phase 11 node SP-1, `[plugin-host:130]`: the Contributions column follows the manifests `plugins/*/zygo/plugin.toml` (D31, D37, D51, D55, D57). The core keeps the tool `work_verdict` (D55) and the verbs `units` and `compact-tool`, which write the toggle keys `work_units` and `compact_tool` (`crates/zygo-core/src/module/base.rs`).)*

| Plugin | Contributions | Rights | Replaces module (FM§6.1) |
|---|---|---|---|
| `zygo-shaping` | shaping filters `cargo-test`, `pytest`, `go-test`, `dedup` | none | the filters of `results` |
| `zygo-hud` | 21 HUD segments of line 1: `phase`, `work`, `worktree`, `model`, `profile`, `ctx`, `bar`, `threshold`, `tokens`, `spend`, `quota`, `quota.reset`, `cache`, `runtime`, `stale`, `marker`, `update`, `git`, `effort`, `mode`, `percent` | none | the line 1 segments of `statusline` |
| `zygo-work` | tools `work_begin`, `plan_status`; hooks `work`, `role-guard`; guards `scope`, `trailers`, `claims`, `repeat`, `dispositions`, `lead`; verbs `plan`, `lead-edit`; sentence `trailer`; nine line 2 segments `plan.program`, `plan.bar`, `plan.count`, `plan.running`, `plan.blocked`, `plan.round`, `plan.ready`, `plan.report`, `plan.age` | right git, right probe, right work_units | `work_units`, `plan`, `lead_edit` |
| `zygo-compact` | tool `compact` | none | `compact_tool` |
| `zygo-workspace` | tool `workspace_down`; hook `workspace`; verbs `up`, `down`, `ls`, `workspace`; the doctor check `mail-twin`; the config checks `limits-members`, `mail`, `loadouts` | run `tmux` | `workspace`, `workspace_tool` |
| `zygo-mail` | tools `mail_send`, `mail_read`, `mail_list`; verb `mail`; segments `name`, `mail`; mail sync | right exec zygo tmux, right git, right fs workspace, right inherit_env zygo tmux, right zygo_verbs mail, right probe, right env ZYGO_WORKSPACE ZYGO_PANE ZYGO_SESSION TMUX | `mail`, crate `zygo-mail-sync` |

**On-request plugins** (D5)

| Plugin | Feature |
|---|---|
| `zygo-loop` | P6-4 Loop detection |
| `zygo-continue` | P6-3 Continuation at Stop, with the `execute-work` skill as its client part |
| `zygo-quota` | P6-6 Quota HUD |
| `zygo-cargo-build` | P6-1 Cargo build filter |

The plugin names are author choices (D12). The modules `base`, `results` (store, `trim` hook, `trimmed` segment) and `statusline` (frame) stay core. The verb `zygo compact` and the `pre-compact` hook stay in `base`; only the MCP tool `compact` moves (D6: "Compaction: the `compact` tool").

### 6.2 The runtime (D3, D11)

- **Engine.** `wasmtime`, with the component model. The interface is written in WIT (D11).
- **Crate.** A new crate `zygo-plugin-host` holds the engine, the linker, the host functions and the call wrappers. `zygo-hooks`, `zygo-mcp`, `zygo-proxy`, `zygo-work` and `zygo` call plugins only through it.
- **Precompiled cache.** `zygo hook` is one process for each hook call (§8.2). Compiling a component in each call is too slow. The host keeps precompiled modules in `~/.cache/zygo/plugins/<digest>-<engine>.cwasm`. `<engine>` is the wasmtime version and target. The first launch after a sync compiles each selected plugin. A hook process loads the precompiled file. A missing or mismatched file is compiled again; a load error falls back to a compile. PP1 measures the cost.
- **Session copy.** A changed plugin applies at the next launch (PH§3). At launch, under the store lock, `select` copies the zygo part of each plugin of the set (`zygo/plugin.toml` and its component) to `<session>/plugin-set/<marketplace>/<name>/<version>/zygo/` (a hard link, or a plain copy when the link fails) and writes the record `<session>/plugin-set/manifest.json` (digest and SHA-256 of each copied file). `store_dir` of each plugin of `plugins.json` is its copy folder. `Session::open` with the record checks each plugin only against the record and its copy, and reads nothing of the shared store, so a later sync or a writer of the store changes no running session. A session folder with no record (written before this change) keeps the check against the store manifest.
- **Instances.** A hook or verb process makes one instance for each plugin it calls. The proxy and the MCP server are long-lived; each keeps a pool of instances for each plugin and session.
- **Sandbox limits for each call.**
  - Time: an epoch deadline. Default 50 ms for proxy stages, guards, HUD segments and shaping filters; 2 s for hooks, MCP tools and verbs (D13).
  - The call has one end, its start plus its limit. A host call that waits or runs a program (`exec.run`, `git.run`, `spawn.run`, `spawn.run-until`, `spawn.start`, `git-ext.run`, `git-ext.run-until`, `lock.acquire`, `session-files.lock`, `sessions.proxy-status`) waits at most the time left to that end, and fails at once when none is left. A call with no limit (a verb in CLI mode, D43) has no end; the plugin's own `wait-ms` and `timeout-ms` apply.
  - Memory: 64 MiB for each instance (D13).
  - No WASI network. No WASI file system except the roots of PH§6.6.
- **Binary size.** The engine adds to the `zygo` binary. PP2 records the size before and after. D1 accepts the cost: "Your concern was features nobody asked for, not the size of the runtime" (transcript, option B of D3).

### 6.3 Extension points (D6, D14)

The operator approved seven extension points (D6). The migration of the default set needs four more, because those modules contribute them today (FM§6.1). D14 adds them.

| Extension point | Called by | Call | Result |
|---|---|---|---|
| Proxy stage | `zygo-proxy` pipeline, after `redaction` (`crates/zygo-proxy/src/pipeline.rs:156-162`) | `on-request(req-meta, body)` and `on-response(resp-meta, events)` | pass, or a changed body |
| Hook | `zygo hook <name>` (`crates/zygo/src/cmd/hook.rs:22`) | `on-hook(event, payload)` | the hook output fields of the client contract |
| Guard | the `PreToolUse` guard run (`crates/zygo-work/src/guards.rs:60-95`) | `check(tool-call, level)` | allow, notify with text, or deny with text |
| HUD segment | the status-line frame (`crates/zygo-hooks/src/statusline/`) | `render(status-payload, width)` | text, drop priority, or nothing |
| Shaping filter | the shaping pipeline (`crates/zygo-hooks/src/trim.rs:29`) | `matches(command)` and `shape(command, output)` | a shorter view, or no change; for the four placed filters of `zygo-shaping` (`PLACED`: `cargo-test`, `pytest`, `go-test`, `dedup`) the core keeps the view as the filter gives it, with no length test (`placed_view`, `crates/zygo-results/src/shape/filter.rs:61-64`), so the view of `dedup` (repeated lines counted) can be longer than its input |
| MCP tool | `zygo mcp` tool list (`crates/zygo-mcp/src/tools/mod.rs:23`) | `list()` and `call(name, args)` | a JSON schema; a tool result |
| CLI verb | `zygo <verb>` (`crates/zygo/src/cmd/verbs.rs`) | `run(args, tty)` | stdout, stderr, exit code |
| Session-text sentence (D14) | the session text | `sentence(session-facts)` | text or nothing |
| Doctor check (D14) | `zygo doctor` | `check()` | ok, warn or fail with text |
| Config check (D14) | `zygo config check` | `check(plugin-config)` | errors |
| Metric (D14) | `zygo usage --modules` (HC§6.9) | `metric(rows)` | named counts |

Rules:

- The core keeps the gate, order and deadline rules of HC§6.3 to HC§6.5 for each point. A plugin declares a contribution in its manifest; the host lists it. A plugin holds no gate code for a listing (HC-G2).
- Order: core contributions first, then default-set plugins in the order of the table in PH§6.1, then other plugins by name. The existing order lists of `zygo_core::module::order` keep their names and fix the order inside the default set, so the HUD bytes and the guard order do not change.
- Two contributions with one name: the second is refused at load, with one line that names both plugins (HC§6.8).
- A Stop rule (P6-3) is a hook contribution on the `Stop` event. A new HUD line is a segment. P6-4 is a guard plus a `PostToolUse` hook.

### 6.4 The host interface (D11, D15)

- The WIT package `zygo:host` has one world, `plugin`. It lives in `crates/zygo-plugin-host/wit/`.
- **Exports** (one interface for each extension point of PH§6.3). A plugin exports only the interfaces its manifest declares.
- **Imports** that every plugin gets:
  - `log`: a line to the zygo log, tagged with the plugin name.
  - `config`: the plugin's own table `[plugin.<name>]`, merged over the layers of §6.1.
  - `state`: a key-value store in the plugin's data root (PH§6.6).
  - `results`: save an original output and get its result ID; read a result by ID.
  - `session`: the session ID, the client descriptor facts (K§6.1.4), the effective toggles, the guard level.
  - `clock`: wall time and a monotonic time.
- **Imports that need a right** (PH§6.6): `exec` (run a named program) and `git` (run git through the hardened builder `git_command`, `crates/zygo-plugins/src/sync.rs:38-82`, PS-C1).
- **Version.** The package has a major version, `zygo:host@1`. A manifest lists the majors it supports: `interface = [1]`. zygo turns off a plugin that lists no major it supports. The launch prints `plugin <m>:<p>: needs host interface <n>, zygo has <k>; plugin off` (D15). A new major keeps the old one for one minor release of zygo.

### 6.5 Faults (D16)

- A trap, a deadline miss or a memory limit ends the call. The host treats the contribution as absent for that call: no stage change, no hook output, no segment, no filter, a guard allow.
- A tool or verb fault returns an error result that names the plugin, and exit code 1 for a verb.
- The host writes one log line and counts the fault in the usage store (PH§6.8). Exception (D13, 2026-12-06): a deadline miss at a 50 ms point (proxy stage, guard, segment, filter) is a load effect, not a defect. It gives the absent contribution and the log line, but it is not counted in the usage store and does not count toward the three faults. A trap or a memory limit at any point, and a deadline miss at a 2 s point, count as before.
- After three faults in one session, the host turns the plugin off for the rest of that session and prints one line on the next HUD refresh: `plugin <name> off: faults`.
- A guard at `enforce` that faults allows the call. This matches P6§5: "If attribution or the evidence needed for a denial is missing, observe without denying."
- A hook always exits 0 (PH-C2).

### 6.6 Rights and the sandbox (D6, D10, D18)

- The operator approved two rights (D6):
  - `exec`: run a program. The manifest names each program: `exec = ["tmux"]`. The host runs only those names, found on `PATH`, with no shell.
  - `git`: run git through `git_command` (PS-C1).
- File roots (D18). WASI gives a plugin only these preopened folders:

  | Root | Access | Given to |
  |---|---|---|
  | `data` | read and write | every plugin: `<data_dir>/plugin-data/<name>/` (D62) |
  | `session` | read and write | every plugin: `$ZYGO_SESSION_DIR/plugins-state/<name>/` |
  | `repo` | read | a plugin that declares `fs = ["repo:read"]` |
  | `workspace` | read and write | a plugin that declares `fs = ["workspace"]`: the workspace state folder of today |

  A first-party plugin that moves keeps the file paths of today. Its root maps to the old path (for example the mail store and the workspace state). PH-C1 needs this.
- Each right and each file root other than `data` and `session` is shown at approval (PH§6.7). Example lines: `right exec tmux`, `right git`, `right fs repo:read`.
- The core never gives a plugin the key store, an auth token, a raw request before redaction, or the usage database handle.

### 6.7 Package, marketplace entry and check (D4, D19)

- **Entry.** A zygo plugin is an entry of `.claude-plugin/marketplace.json` as today (§15.1). Its plugin folder holds a `zygo/` folder. The entry needs no new key.
- **Manifest** `zygo/plugin.toml`:

  ```toml
  name = "zygo-workspace"           # equals the entry name
  version = "0.5.1"                 # equals plugin.json version
  interface = [1]
  wasm = "plugin.wasm"
  toggle = "workspace"              # optional: the [features] key that gates it (PH§6.9)
  exec = ["tmux"]                   # rights, optional
  git = false
  fs = ["workspace"]

  [contributes]
  tools = ["workspace_down"]
  hooks = ["workspace"]
  verbs = ["up", "down", "ls", "workspace"]
  doctor = ["tmux", "workspace-files", "mail-twin"]
  config = ["limits-members", "mail", "loadouts"]
  ```

- **Check** (§15.6). `zygo plugin check` adds:
  - `zygo/` is a part of `PARTS` (`crates/zygo-plugins/src/check.rs:238`).
  - The manifest parses. Its name and version equal the entry and `plugin.json`.
  - The `.wasm` file is a valid component. Its exports equal the manifest contributions. Its imports are in `zygo:host` and match the declared rights.
  - Size (D19): `zygo/plugin.wasm` up to 16 MiB; the plugin total up to 20 MiB. The other files keep the 1 MiB limit of §15.6. PP3 records the sizes of the first-party plugins.
- **Code** (§15.7). The `.wasm` file and the manifest are code items. They enter the digest. A plugin with a zygo part always has code.
- **Snapshot** (§15.3). The client snapshot does not copy `zygo/`. The host reads the zygo part from the verified store copy (`read_verified`, `crates/zygo-plugins/src/store.rs:193`).

### 6.8 Attribution (D7, D20)

- A new table `plugin_sets`: `set_id`, `plugin`, `version`, `digest`, `interface`. `set_id` is a hash of the sorted rows.
- A new nullable column `plugin_set` on `requests` (`crates/zygo-usage/src/schema.rs:6`) and on the session record. The launcher writes the set at launch; the proxy writes it on each request row.
- A new table `plugin_faults`: `session`, `plugin`, `point`, `kind`, `count`, and the nullable column `ts`: the Unix seconds of the last fault of the row. Each fault write sets it. The full open adds the column to an older table (one time for each path in a process) and gives each row with no `ts` the `ts` of its session's `plugin_sessions` row, else the time of the open. A fault written through a bounded open of a table with no `ts` is kept without it; the next full open dates it. A fault write with no `usage.db` makes the file with the full schema (`Store::open_bounded_create`, under the bound of the write); a read of the count makes nothing.
- The prune (`retain_days`; 0 keeps all) deletes, in its one transaction, `plugin_faults` and `plugin_sessions` rows with `ts` below the cutoff, then each `plugin_sets` set with `ts` below the cutoff that no remaining `plugin_sessions` row and no remaining `requests.plugin_set` names. A fault row or a set with no `ts` is kept. `plugin_sets` has the nullable column `ts` too: each write of a set (also a set stored already) sets it, so a set that waits for its `plugin_sessions` row is never pruned. The full open adds the column and dates each set from the earliest `plugin_sessions.ts` that names it, else the time of the open.
- A request row written through a full-open store never loses its set id: a `requests` table that lost `plugin_set` gets the column again. A bounded open keeps the row without its set (O§6.5 item 3).
- No row for each plugin call (HC-D16 holds).
- `zygo usage --plugins` groups tokens, cost and time by plugin set, and shows each plugin with and without (D20). The harness of D7 reads the same tables.
- All fields are additive (PH-C4). Old rows have a null set.

### 6.9 Selection, defaults and toggles (D5, D21, D22)

- The built-in marketplace data lists the default set in `default_on` (`crates/zygo-config/data/marketplace.toml:7`), with `act-lite`.
- The `[features]` toggles of §15.4 keep their keys and defaults. A toggle gates the contributions of the plugin that names it in `toggle` (D21). `features.mail = false` thus works as today.
- `zygo plugins disable act101:zygo-mail` removes the plugin. `zygo plugins enable act101:zygo-loop` adds an on-request plugin.
- A profile key `plugins_exact = true` makes the profile's `plugins` map the whole selection (D22). A benchmark profile names exactly the plugins under test (D5).
- A plugin whose interface does not match, or whose code is not approved, is not loaded. The launch prints one line for it (§15.3).
- With no network and no store copy, the launch runs the core only. It prints one line: `plugins missing (offline): <names>` (D8).

### 6.10 Publishing first-party plugins (D8, D23)

- Source: `plugins/<name>/` in this repository. Each is a crate built for `wasm32-wasip2`, outside the main workspace build. Each is a CI unit of its own (the `scope` plan, `scripts/ci/scope.py`).
- Build: a reproducible release build. PP4 proves two builds give the same bytes.
- Release (D23):
  1. A zygo release builds each `.wasm` file.
  2. The release opens a change to the `act101` marketplace repository with the plugin folders.
  3. After the `act101` tag exists, `scripts/pin-builtin-marketplace.sh` pins the tag and writes each plugin digest to the pre-approved list (`approved`, `crates/zygo-plugins/src/builtin.rs:58`).
  4. The zygo release that ships the pin follows.
- A default-set plugin that matches its pinned digest needs no approval prompt (§15.9).

### 6.11 Third-party plugins (D10)

- They come only from marketplaces that the user or the team adds (§15.8).
- The approval step of §15.7 and PS§6.11 shows the plugin's rights and file roots, then asks.
- Nothing from a third-party marketplace is pre-approved.

### 6.12 Serve mode (D24)

- Proxy-stage plugins run where the proxy runs. In `zygo serve`, the server runs the proxy-stage plugins of the team config only. A user's own plugins add no stage to a shared server.
- Hooks, MCP, HUD, verbs and shaping run on the user's machine, as today.

### 6.13 The migration of each existing module (D17, D25)

- Each module of the default set moves in its own work node. The node order is PH§6.14.
- A node moves the module's descriptor (`crates/zygo-core/src/module/<id>.rs`) to the plugin manifest, its behavior-table rows to the plugin crate, and its tests to the plugin crate or to a host test.
- The no-change set of HC§6.10 runs against the plugin build. A node is done when that set passes with the module removed from `Module::ALL` (`crates/zygo-core/src/module/mod.rs:202`).
- `Module::ALL` keeps `base`, `results` and `statusline`. Plugin contributions are dynamic entries of the same seams.
- `docs/conformance.md` is written again after each node (`ZYGO_WRITE_CONFORMANCE=1`).

### 6.14 Order of work (D17)

1. The host: the crate `zygo-plugin-host`, the WIT package, the precompiled cache, the faults, the attribution tables.
2. Marketplace support: the `zygo/` part, the check, the rights at approval, the selection keys, the offline line.
3. The publish path: `plugins/`, the CI units, the release steps, the pin.
4. The move of each default-set module, smallest first: `zygo-compact`, `zygo-hud`, `zygo-shaping`, `zygo-mail`, `zygo-workspace`, `zygo-work`.
5. The four Phase 6 features as on-request plugins, after their specs are rewritten against `zygo:host@1`.

P6-7 auth providers is core. Its graph nodes do not change (D17).

### 6.15 Owners of state

| State | Owner | Place |
|---|---|---|
| Plugin code and manifest | plugin store (§15.3) | `~/.cache/zygo/marketplaces/…`, verified store copy |
| Plugin code of a session | the launch | `$ZYGO_SESSION_DIR/plugin-set/`, copy and record (PH§6.2) |
| Precompiled modules | `zygo-plugin-host` | `~/.cache/zygo/plugins/` |
| Plugin data | the plugin | `<data_dir>/plugin-data/<name>/` (D62), or the mapped old path |
| Plugin session state | the plugin | `$ZYGO_SESSION_DIR/plugins-state/<name>/` |
| Plugin sets, faults | `zygo-usage` | the usage database |
| Approvals | `zygo-plugins` | `approvals.toml`, as today |

### 6.16 Hostile input

- A plugin from a marketplace is untrusted. It gets no right that is not declared and approved.
- A `.wasm` file that is not a component, or that imports a function outside `zygo:host`, fails the check and is not stored.
- A precompiled file is trusted only when its name holds the verified digest and the engine version, and the file is in a folder that only the user can write.
- A plugin cannot change the redacted request into one with a secret: it never sees the secret (PH-C7).
- A plugin's text output (hook text, guard text, segments) passes the same scrub as module text today.

## 7. Seams and files

- New crate `crates/zygo-plugin-host/`: engine, linker, WIT, cache, limits, faults. Unit tests use small test components built from `crates/zygo-plugin-host/tests/fixtures/`.
- `crates/zygo-plugins/`: the `zygo/` part, the manifest parse, the check, rights in the approval text.
- `crates/zygo-config/`: `[plugin.<name>]` tables, `plugins_exact`, the `default_on` list.
- `crates/zygo-usage/src/schema.rs`: `plugin_sets`, `plugin_faults`, the `plugin_set` column.
- The seams of PH§6.3: `crates/zygo-proxy/src/pipeline.rs`, `crates/zygo/src/cmd/hook.rs`, `crates/zygo-work/src/guards.rs`, `crates/zygo-hooks/src/statusline/`, `crates/zygo-hooks/src/trim.rs`, `crates/zygo-mcp/src/tools/mod.rs`, `crates/zygo/src/cmd/verbs.rs`, `crates/zygo/src/cmd/doctor.rs`, `crates/zygo-config/src/check.rs`.
- New `plugins/<name>/` for each plugin of PH§6.1.
- `scripts/pin-builtin-marketplace.sh`, `crates/zygo-plugins/src/builtin.rs`, `crates/zygo-config/data/marketplace.toml`.
- `scripts/ci/scope.py`: a unit for each plugin.
- `.github/workflows/release.yml`: the build and publish steps of PH§6.10.

## 8. Premises

Live runs, each with its record in `fixtures/` and a row in `docs/premises.md`.

- **PP1. Hook-path cost.** A `zygo hook` call that loads one precompiled first-party plugin and calls it once. Pass: the added time is under 10 ms at the median on Linux and macOS. Fail: a new ledger row decides a resident hook process.
- **PP2. Binary size.** The release `zygo` binary before and after the engine. The record states both sizes. No pass bound; the operator reads it.
- **PP3. Plugin sizes.** The `.wasm` size of each first-party plugin after a release build. Pass: each fits the limits of D19.
- **PP4. Reproducible build.** Two release builds of one plugin on two machines give the same digest. Fail: the pin uses the digest of the release build, and the release keeps the built file as the one source.
- **PP5. Proxy-path cost.** One request through a pass-through plugin stage. Pass: the added time is under 1 ms at the median.

Any premise outcome that changes this design is a new ledger row.

## 9. Alternatives rejected

- **Only the four new features as plugins** (option A of D2). It keeps the bloat of the existing features and proves the host on less.
- **A separate program for each plugin** (option A of D3). One process start on each call; on the proxy path that hits each model request. One build for each operating system.
- **Native shared libraries** (option C of D3). Rust has no stable binary interface. A plugin fault crashes zygo. One build for each operating system.
- **A separate registry for zygo plugins** (option B of D4). It needs its own sync, approval and store. A feature with a skill is published twice.
- **Nothing installed by default** (option A of D5). An upgrade removes features in use.
- **Every first-party plugin by default** (option C of D5). It brings back the bloat.
- **The harness in this phase** (option A of D7). The host and the migration are the largest work; the harness design needs real plugins and data first.
- **A new zygo marketplace** (option B of D8). A second pin, sync and release path, and no feature gain.

## 10. Left to the builder

- The exact WIT type names and record fields, inside the calls of PH§6.3.
- The pool size of the proxy and MCP instance pools.
- The text of each new line, in the form that PH§6 gives.
- Whether a plugin crate uses `cargo component` or the `wasm32-wasip2` target with `wit-bindgen`.

## 11. Acceptance

- `cargo test -p zygo-plugin-host` → pass: load, call, deadline, memory limit, trap as absent contribution, three faults turn a plugin off, interface mismatch line, precompiled cache hit, miss and bad file, no right without a declaration.
- `cargo test -p zygo-plugins` → pass: the `zygo/` part, the manifest checks, the export and import checks, the size limits, rights in the approval text, the snapshot without `zygo/`.
- `cargo test -p zygo-config` → pass: `[plugin.<name>]`, `plugins_exact`, the default set.
- `cargo test -p zygo-usage` → pass: the new tables and column; `SCHEMA_VERSION` unchanged; old rows read.
- After each migration node: the no-change set of HC§6.10 passes with the module removed from `Module::ALL`.
- `cargo test -p zygo --test cli_surface` → pass with the default set installed from a local test marketplace.
- An offline launch with an empty store runs the core and prints the missing-plugins line.
- `cargo test -p zygo-scan --test forbidden_content` → pass.
- PP1 to PP5 records exist in `fixtures/`, and `docs/premises.md` has their rows.

## 12. Base-spec changes

- HC§3: the non-goal "third-party modules, modules installed from outside, a module that runs out of process, a manifest file, an approval step" is removed (D1). HC§1 "A module is compiled into the binary" becomes "A core module is compiled into the binary; every other feature is a plugin."
- §15.1: a plugin may hold a `zygo/` part.
- §15.4: a toggle gates a plugin's contributions (D21).
- §15.6: the size limits of D19; the zygo part checks.
- §15.7: the `.wasm` file and manifest are code; rights and file roots show at approval.
- §15.9: `default_on` holds the default set; the pin covers first-party zygo plugins.
- §7.3: plugin stages run after `redaction`.
- FM§6.1: the module table becomes the plugin table of PH§6.1 as each node lands.
- P6§2, P6§4, P6§5, P6§7: each feature is an on-request plugin.

## 13. Risks

- **Hot-path cost.** A slow load in `zygo hook` slows each tool call. PP1 decides; the fallback is a resident process.
- **Size of the migration.** Six modules move. Each node is one module, proven by the no-change set.
- **Release coupling.** A zygo release waits for an `act101` tag. A failed publish blocks the pin, not the build.
- **First launch needs the network.** A new install offline has the core only until a sync succeeds (D8).
- **Engine updates.** A wasmtime upgrade makes every precompiled file stale. The cache key holds the engine version, so the next launch compiles again.

## Changes

- 2026-12-06 (D13): PH§6.5: a deadline miss at a hot point (proxy stage, guard, segment, filter) gives an absent contribution with its log line, but it does not reach the `plugin_faults` usage store and does not turn the plugin off. A trap, a memory fault, and a deadline miss at a 2 s point count as before.
- 2026-12-04 (D41, D42, D43, D44, D45, D46, D47, D48, D49): `zygo:host` becomes 1.1.0, additive under major 1 (PH§6.4). It adds the imports `invocation`, `member`, `core-config`, `lock`, `secrets`, `probe`, `spawn` and `git-ext`, and a CLI mode for `zygo <verb>` with zygo's stdio and no time limit. PH§6.2: hot points stay at 50 ms; other points take a declared `[limits]` value up to a cap. PH§6.6: the rights `env`, `inherit_env`, `zygo_verbs`, `config` and `probe`; `exec zygo` is the running binary; git runs in any folder. PH§6.1: the default-set rights of D45 replace D28. *(Amended 2026-12-08, phase 11 node SP-1, `[plugin-host:149]`: 1.1.0 also adds the interface `session-files` (D64; `crates/zygo-plugin-host/wit/host.wit:305`): the files of the calling session's own folder that a first-party plugin shares with the core at the core's paths. `zygo-work` gets `plan-status.json`, `lead-edit-base.json`, `execute-run.json` and `work/<agent>.jsonl`, `.begin.json` and `.lock`; `zygo-workspace` gets `activity.json`, `activity.lock`, `view.json`, `mail-seen.json`, `mail-offered.json` and `session.log` (append only). Only the first-party identity of those plugins gets them, and the interface gives no `token`, no `url`, no `pid` and no `env` table of `settings.json`; no link is followed.)*
- 2026-12-05 (D62): PH§6.6, PH§6.15: the `data` root of a plugin is `<data_dir>/plugin-data/<name>/`, apart from the plugin store `<data_dir>/plugins/<marketplace>/...`; before, it was `<data_dir>/plugins/<name>/`, so a plugin named like a marketplace got that marketplace's store copies. An old data folder `<data_dir>/plugins/<name>/` moves once, at its first use, when it is not the folder of a marketplace in the store manifest.
- 2026-12-07 (D15, D16, D17 of `docs/work/phase7/decisions.md`, proposed): PH-G7, PH§6.10 and the risk "Release coupling" of PH§13 are replaced by `docs/specs/2026-12-07-zygo-marketplace-design.md` (MK§6.1, MK§6.4, MK§6.5). The built-in marketplace becomes `zygo` (`act101-ai/zygo-marketplace`); one release run publishes it, tags it and pins it; a failed publish stops the release; no zygo release waits for an `act101` tag. The sections are not rewritten. Where PH§6.1, PH§6.9 and PH§6.15 write `act101:<plugin>` for a default-set plugin, read `zygo:<plugin>`.
- 2026-12-07 (D15 to D17, D21 of `docs/work/phase7/decisions.md`; approved with MK-7): the replacement of PH-G7, PH§6.10 and the risk "Release coupling" of PH§13 by `docs/specs/2026-12-07-zygo-marketplace-design.md` is in force. The first release run with the new flow passed (prerelease v0.6.7-rc.2, MK-P1).
- 2026-12-08 (D5 of `docs/work/phase10/decisions.md`, proposed): `zygo:host` becomes 1.2.0, additive under major 1 (PH§6.4). It adds the function `probe.link-count: func(path: string, follow: bool) -> option<u32>`, the number of hard links of an existing absolute path (none for a path that is not there, not absolute, or on a system with no link count); it needs the right `probe` as `probe.stat` does. The record `meta` does not change, so a plugin built on 1.1.0 loads unchanged. The text of 1.1.0 is in `crates/zygo-plugin-host/wit/deps/zygo-host-1.1.0/`; the host serves the interfaces of 1.1.0 under `@1.1.0` and `@1.2.0`, and `probe.link-count` under `@1.2.0` only.
- 2026-12-08 (phase 10, B3): PH§6.7: `Host::load` runs `rights::check` on each component, with the import and export names that it already reads for its other checks (no second parse of the bytes), and refuses a plugin that the check reports: one line `plugin <m>:<p>: <first error>; plugin off`, with the label and the error escaped. Before, the check ran only at the check and approval step, so a cache edited after it, or a check that was skipped, gave a component with imports that its manifest does not grant, and each host function was the only guard. The guards of the host functions stay.
- 2026-12-08 (phase 11, ST-1): PH§6.2, PH§6.15: the launch writes a copy of the zygo part of each plugin of the set and its record to `<session>/plugin-set/`; `store_dir` is the copy folder, and a session loads only the copy. A sync, an update or a write to the store changes only new launches (PH§3). `[plugin-host:142]`: a store writer can no longer change a file and the store manifest together to change what a session loads.
- 2026-12-08 (phase 11, HH-1, `[plugin-host:141]`, `[plugin-host:52]`, `[plugin-host:46]`): PH§6.4, PH§6.6 and D46: `git-ext.run` `set-env` no longer allows each `GIT_*` name. It allows a `HOME` inside a root, and these names: `GIT_OPTIONAL_LOCKS`, `GIT_TERMINAL_PROMPT`, `GIT_CONFIG_NOSYSTEM`, `GIT_CEILING_DIRECTORIES`, `GIT_DISCOVERY_ACROSS_FILESYSTEM`, `GIT_NO_LAZY_FETCH`, `GIT_NO_REPLACE_OBJECTS` and each `GIT_TRACE*`. (The last two names are set by the default-branch read of the workspace plugin, R§6.1; neither names a program or a config source.) `GIT_CONFIG_GLOBAL`, `GIT_CONFIG_SYSTEM` and `GIT_ASKPASS` pass only with the empty value or the null device. A refused name fails the call before git starts. Every plugin session gets `zygo_plugin_host::hardened_git()` (the body is `zygo_config::repo_file::hardened_git_command`): the guard, hook, HUD, session-text, MCP and launcher sessions, and the test helper. The HUD and session-text sessions no longer get a builder that cannot start.
- 2026-12-08 (phase 11, HH-2, `[plugin-host:135]`, `[plugin-host:137]`, `[plugin-host:153]`): PH§6.2, PH§6.4, PH§6.6: a host call that waits or runs a program waits at most the time left of the call, and fails at once with no time left (a call with no limit keeps none). `probe.private-socket` needs an absolute path; with `create-parent` it makes only the socket's own folder, with mode 0700, and only when its parent exists. A plugin call no longer sets the process umask to `077`. What a plugin makes through WASI stays private by its folder: each writable root (`data`, `session`, `workspace`, `workspace-cache`) has mode 0700 when the call starts, and an existing root with another mode gets it. A program that a plugin starts has the umask of zygo with no extra step.
- 2026-12-08 (phase 11, node SP-1, `[plugin-host:75]`, `[plugin-host:130]`, `[plugin-host:131]`, `[plugin-host:149]`): PH§6.1 (the extension-point row "Shaping filter" states that the core keeps the view of a placed filter with no length test; the default-set table follows the manifests `plugins/*/zygo/plugin.toml`), PH-C8 (five allowed dependencies: `zygo-redact` is the fifth, D48) and the `zygo:host` 1.1.0 entry (the interface `session-files`, D64).
- 2026-12-08 (phase 11 completion review F1–F3): PH§6.4 and D46: the null device of `git-ext.run` `set-env` is `/dev/null` on Unix and `NUL` on Windows only, because `NUL` is a relative file that a plugin can write on Unix. A `GIT_TRACE*` name passes only with a value that turns tracing off (the empty value, `0` or `false`, in any case). A `HOME` inside a root passes only when the same `set-env` sets `GIT_CONFIG_GLOBAL` to the null device.
- 2026-12-10 (backlog-remediation-8, P1, D4): PH§6.2, PH§6.7: the manifest key `concurrent` (bool, default false) opts a stage plugin into an instance pool. A `concurrent` plugin has at most `POOL_MAX` = 4 instances in one session; any other plugin has one. The proxy no longer holds the session lock for the whole chain: it holds it for the contribution list and, for each call, for the start (`LoadedSet::begin`) and the end (`LoadedSet::finish`); the plugin call runs with no lock. A call takes a free instance, makes one below the cap, or waits for one; the wait and the making of an instance do not use the 50 ms of the call. A fault drops its instance, and the next call makes another.
- 2026-12-10 (backlog-remediation-8, M1, D6, D8): PH§6.4: `zygo:host` becomes 1.3.0, additive under major 1. It adds `probe.idle: func(session: string, timeout-ms: u32) -> result<idle-answer, string>` with `variant idle-answer { idle, quiet(u32), busy }` (`quiet` holds the milliseconds left in the quiet window). It needs the right `probe` and is served under `@1.3.0` only; an older plugin loads unchanged. The host implements it through the trait `IdleProbe` that the caller of the host supplies (`HostEnv::idle`, `SessionOpts::idle`): the core rules of the mail wake and `zygo down` (`zygo_workspace::mail::wake::ready_at`), so one copy of the rules exists. A host built with no prober gives the error `no idle probe`. The text of 1.2.0 is in `wit/deps/zygo-host-1.2.0`.
- 2026-12-10 (backlog-remediation-8, F4, D6, D8, D18, `[crates/zygo-plugin-host/src/imports/mod.rs:287]`): PH§6.4, PH§6.6: `probe.idle` needs the right `probe` and the first-party identity of `zygo-mail` (`first_party::IDLE`), as `work_units` needs that of `zygo-work`. Any other caller gets an error text, and the host makes no status request.
- 2026-12-10 (backlog-remediation-8, F6, D4, D18, `[crates/zygo-plugin-host/src/host.rs:272]`): PH§6.2, PH§6.7: `concurrent = true` needs a `proxy-stage` contribution. `rights::check` reports `declares concurrent = true and no proxy-stage contribution`, so `zygo plugin`, the marketplace sync check and a load with the rights check refuse the plugin (one line, plugin off). A load without the rights check ignores the key on such a plugin: the pool cap is `POOL_MAX` only for `concurrent` with a stage contribution. The calls of a `concurrent` plugin at any other point (tool, hook, verb and the rest) pass a one-slot gate of the plugin before they take an instance, so they run one at a time; stage calls take up to `POOL_MAX` instances.
