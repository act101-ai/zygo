# zygo: OpenCode 2 — design

**Status:** proposed 2026-11-30; corrected the same day after the one audit (change log)
**Date:** 2026-11-30
**Release:** roadmap rows P5-34, P5-35, P5-36, P5-37 and P5-38 (`docs/roadmap/phase-5.md`); row P5-33 gave the premise data (`docs/roadmap/phase-5-opencode-2-premises.md`, cited as `PR`)
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`), `docs/specs/2026-11-20-workspaces-design.md` (`W§n`, `AUn`), `docs/specs/2026-11-22-workspace-mail-design.md` (`M§n`), `docs/specs/2026-11-24-session-text-design.md` (`T§n`), `docs/specs/2026-11-24-output-shaping-design.md` (`O§n`), `docs/specs/2026-11-25-client-model-design.md` (`K§n`), `docs/specs/2026-11-30-lead-quick-edit-design.md` (`L§n`). `V§n` is a section of this document. `V-Dn` are its decisions and `PVn` its premises.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are `file:line` at commit `7a67f5f1` (`main`, 2026-11-30). The pinned OpenCode version of this document is 2.4.3, the version of the premise run.

This is the second of the four Phase 5 specs (roadmap, "Plan of work", item 1). It does not plan work nodes.

---

## 1. Intent

zygo supports OpenCode 1.x only, and the launcher refuses OpenCode 2.0 and later (`crates/zygo-core/src/client/opencode.rs:14-17`). OpenCode 2 changed each surface that zygo uses: the config belongs to a server process, 1.x plugins do not load, the TUI lost `-m` and `--agent`, the tool and event names changed, and a subagent runs in the background (`PR` §3).

The operator's decision (roadmap "Intent" item 4) **(operator, 2026-11-30)**: zygo supports OpenCode 2.x, the minimum OpenCode version goes up to 2.x, and zygo drops OpenCode 1.x. The OpenCode parts of P5-9 and P5-16 are built on the V2 plugin.

This document decides how the OpenCode adapter works on OpenCode 2.

## 2. Goals

- **V-G1.** A `zygo opencode` session on OpenCode 2.4.3 or later has the per-session config, the zygo provider, the roles, the MCP server, the hooks and the delivered plugins that a 1.x session has today.
- **V-G2.** Each approved rule that names an OpenCode 1.x mechanism has a stated OpenCode 2 mechanism (V§12).
- **V-G3.** The lead quick-edit rule works on OpenCode (L§6.9) **(operator, 2026-11-30)**.
- **V-G4.** The user's own OpenCode config folder stays in use in a zygo session, as on 1.x.
- **V-G5.** zygo refuses OpenCode 1.x with a clear line.

## 3. Non-goals

- Support for OpenCode 1.x and 2.x at the same time **(operator)**.
- A status line for OpenCode (P5-9) and the hook registry (P5-16). They build on the plugin of this document.
- Client update announcements for OpenCode (P5-32).
- A subagent identity in the proxy. OpenCode 2 sends `x-opencode-session-id` and `x-opencode-parent-session-id` on each model request (`PR` §2 B item 6). The proxy does not read them in these rows; the usage rows of an OpenCode session stay without an agent id (O§6.3).
- The `compact` tool for OpenCode (A-17 stays `none`) and the window rewrite.
- The exit code of a `shell` call in output shaping. OpenCode 2 gives it; O§7.12 stays as it is.
- Code Mode for the tools that zygo delivers (V-D8).
- A change to the §15 plugin system. Only the place and the form of the OpenCode plugin file change (V§6.4.9).

## 4. Constraints

- **V-C1.** No test runs a real `opencode` (K-C5). The premise script `scripts/premises/run-opencode-v2.sh` is the only place that runs it, and the script stays isolated (`PR` "Isolation").
- **V-C2.** zygo writes no file of the user's own OpenCode config (A-5.2).
- **V-C3.** The session token is in no argument and no environment row (A-1.2, §8.4).
- **V-C4.** A client name literal stays inside the three client folders (K§6.1.4).
- **V-C5.** zygo starts no process that outlives the launch (§7.1, "no background daemon").
- **V-C6.** Each row is delivered into the rendezvous branch `phase-5` (roadmap "Plan of work", item 4). The refusal of OpenCode 2.0 and later stays until P5-38 **(operator)**.

## 5. Terms

- **Server**: the OpenCode 2 process that holds the config, the plugins and the MCP servers. A client (TUI, `run`) talks to it.
- **Shared service**: the background server of OpenCode 2 (`opencode serve --service`), which each client uses by default.
- **Private server**: the server that a client starts for itself with `--standalone` (`opencode serve --stdio --port 0`, a child of the client).
- **Session folder**: `<zygo session dir>/opencode/`.
- **Top session**, **child session**: an OpenCode session without, or with, a parent session.
- **Main session**: the top session that zygo records for a workspace member (`member.agent_session`, AU104).
- **Native shape**: the OpenCode 2 config keys (`providers`, `agents`, `policies`, `permissions`, `mcp.servers`, `commands`, `plugins`, `skills`). **V1 shape**: the keys zygo writes today.

## 6. Decided approach

```
zygo opencode
  └─ launcher: version check (V§6.5) → build (session folder, inline config) → preflight (V§6.2.3)
       └─ opencode [--standalone] <user arguments>          environment: OPENCODE_CONFIG_CONTENT
            └─ opencode serve --stdio --port 0              (private server; child of the client; same environment)
                 ├─ plugin  <session folder>/plugins/zygo/index.js   → zygo hook <name> --agent opencode
                 ├─ MCP     zygo mcp --agent opencode
                 └─ model requests → zygo proxy (provider "zygo")
```

### 6.1 Launch with a private server (P5-34)

**6.1.1 `--standalone` (author).** zygo starts each OpenCode client with `--standalone`. zygo does not start `opencode serve` itself.

Reasons, from `PR` §2 A: the private server gets the client's environment, so `OPENCODE_CONFIG_CONTENT` applies; it ends with the client, also after SIGKILL of the client; there is no port and no password for zygo to hold. The session then never touches the shared service.

**6.1.2 Where the flag goes.** The adapter holds a table `STANDALONE` of the command paths whose pinned help lists `--standalone`. For 2.4.3 (`PR` §2 E): the root (TUI), `run`, `mini`, `models`, `session`, `api`, `reload`, `stats`, `auth`, `debug config`, `debug agents`, `mcp list`, `plugin list`. A test compares the table with the help files in `fixtures/opencode-v2/help/`. `machine` is not in the table (note 2026-12-08, OP-1): its help lists the flag, but OpenCode 2.4.3 exits 1 for `machine --standalone list` and `machine list --standalone` (`--standalone starts a server for this command only; a machine needs one that keeps running`; OC-PARSE P12). `session` and `auth` accept the flag after the group word and after the leaf. A launch of `machine` is refused as V§6.1.3 refuses `service` (node OP-2).

**The one rule for the command path.** The root command is `opencode <subcommand> [flags] [<directory>]` (`fixtures/opencode-v2/help/opencode.txt`), so a first token that is not a flag can be a directory. The adapter holds a table `SUBCOMMANDS` with each subcommand name of the pinned root help (with `update`, the second name of `upgrade`). The walk `subcommand` (`crates/zygo-core/src/client/opencode.rs:194-210`) gives the first token that is not a flag and not a flag value. That token is the subcommand only when it is in `SUBCOMMANDS`; each other token is the directory argument, and the launch is a TUI launch. `STANDALONE`, the refusals, `--auto` (V§6.3.3), the pick (V§6.3.2) and the session tokens (V§6.3.4) all use this one rule; `place_auto` no longer has its own token match.

- A TUI launch (no subcommand, with or without a directory): `--standalone` is the first token.
- A command path of the table: `--standalone` is the token directly after the last word of the path.
- When the user's tokens before `--` hold `--standalone` or `--standalone=true`, zygo adds none. A token that turns it off (`--standalone=false`, `--standalone false`, `--no-standalone`) is refused (V§6.1.3).
- Each other command path of `SUBCOMMANDS` gets no flag and passes as the user typed it.

**6.1.3 Refusals (author).** The launch stops with exit 2 and OpenCode does not start, in these cases:

| Case | Line |
|---|---|
| The user's tokens before `--` hold `--server` or `--server=<v>` | `zygo: --server is not supported; zygo starts OpenCode with its own server` |
| The user's tokens before `--` hold `--service` | `zygo: opencode <sub> manages the shared OpenCode service; run it without zygo`, where `<sub>` is the subcommand, or the text `--service` when no subcommand is present |
| The user's tokens before `--` hold `--standalone=false`, `--standalone false` or `--no-standalone` (OC-PARSE P11: OpenCode accepts each and then uses the shared service) | `zygo: --standalone off is not supported; zygo starts OpenCode with its own private server` |
| The subcommand is `service`, `pair` or `machine` (OC-PARSE P12) | the same line as `--service` |
| The subcommand is `acp`, when premise PV6 fails (2026-12-08: PV6 holds on 2.4.3, so `acp` passes) | the same line |

The check is the adapter's `refusal`, which the launcher calls before `build` (`crates/zygo-launch/src/launcher.rs:783-786`). At that place the session directory and the view exist, as they do for a preflight refusal today.

*(Note 2026-12-02, node OC-12, `fixtures/opencode/live/oc-parse.txt` P7: OpenCode 2.4.3 reads `service` as the subcommand in `opencode --pure service --help` and in `opencode -m service --help`; an unknown root flag and a flag that is not a root flag (`-m` is a flag of `run` and `mini`) do not take it as a value. So the walk of V§6.1.2 (`walk` in `crates/zygo-core/src/client/opencode.rs`) does not give a name of `SUBCOMMANDS` as the value of such a flag; the name is the subcommand. `zygo opencode --pure service start`, `-x pair`, `--format service start` and `-m service --help` get the line of this table. Only the root flags with a value of the pinned root help (`ROOT_VALUE_FLAGS`: `--server`, `--session`/`-s`, `--prompt`, `--completions`, `--log-level`) take the next word as their help says (not measured live). Superseded by the note of 2026-12-08 below.)*

*(Note 2026-12-08, node OP-1, OC-PARSE P8: on 2.4.3 a flag before the command word takes the next word only when it is a root value flag, or a boolean before `true` or `false`. After any other flag the next word is the first positional, so `--pure X service --help` and `--model X pair --help` print the root help (`X` is the directory), and `--pure service --help` prints the `service` help. `walk` follows this; `--model zygo/lead run hi` is a TUI launch, which OpenCode refuses (`Unrecognized flag: --model`). After the subcommand, `command_path` skips a word only after a flag with a value by the pinned help (a Required row of `ARG_FLAGS`, a root value flag, a boolean before `true`/`false`); `debug --pure config` is the path `debug config`.)*

Reason: a client that talks to another server does not get the session's config, and a shared service that starts from a zygo session keeps the environment of that session, with the `policies` that refuse each provider except `zygo` (observed on 2026-11-30: a running `opencode serve --service` held `OPENCODE_CONFIG_CONTENT` in its environment). `opencode serve` without `--service` passes as before: it is a foreground server of the session.

**6.1.4 Config delivery without `OPENCODE_CONFIG_DIR` (author).** zygo sets `OPENCODE_CONFIG_CONTENT` only. zygo does not set `OPENCODE_CONFIG_DIR` and does not remove the user's own value. The descriptor's `env_set` becomes `["OPENCODE_CONFIG_CONTENT"]`.

Reason: on 2.4.3, `OPENCODE_CONFIG_DIR` takes the place of the user's config folder. With the variable set, OpenCode does not read the user's `opencode.json` (`PR` §2 B item 5), does not list the user's agents and does not run the user's plugins (probe of 2026-11-30, V§11). On 1.x the user's global folder stayed in use; V-G4 keeps that.

The session folder stays, and the inline config names its content by absolute path:

| Content | Path in the session folder | Inline key |
|---|---|---|
| The zygo plugin | `plugins/zygo/index.js` | `plugins` |
| The plugin file of a delivered §15 plugin | `plugins/plugin-<plugin>/index.js` | `plugins` |
| A delivered skill | `skills/<plugin>-<skill>/` | `skills` |
| `bin/` and `scripts/` of a delivered plugin | `plugin-root/<plugin>/` | none (as today) |

Observed on 2.4.3: a plugin folder named in `plugins` loads and runs next to the user's own plugin (`PR` §2 C; probe of 2026-11-30). A skill folder named in `skills` is accepted, is shown in `opencode debug config`, and OpenCode watches the folder; that the model gets the skill is premise PV1.

**6.1.5 The server socket and the session key.** The private server listens on `127.0.0.1` with a port that the system gives. The client makes a password and gives it to the server in `OPENCODE_PASSWORD`; a request without the password gets HTTP 401 (probe of 2026-11-30, V§11). The server API gives the provider key in clear to a client that has the password (`PR` §3 item 5). zygo does not read, write or log the password. Accepted limit, the same as §8.4: a tool that runs as the same user can read the token file, and can also read the password from the environment of the server process.

**6.1.6 Signals.** No change: the launcher forwards SIGTERM and SIGHUP to the client (§8.2 step 5), and the private server ends with the client (`PR` §2 A item 4).

### 6.2 Config shape (P5-37)

**6.2.1 The native shape (author).** zygo writes the native shape. Reason: zygo drops 1.x, so the V1 shape protects nothing; the published schema marks 8 of the V1 keys deprecated (`PR` Q7 row); `codemode`, `protocol`, `plugins` and `skills` were tested in the native shape (`fixtures/opencode-v2/inline-config-native.json`).

The inline config, key by key. "Today" is `inline_config` (`crates/zygo-launch/src/client/opencode/mod.rs:141-213`); a value that is not named here does not change.

| Native key | Value | Today (V1) |
|---|---|---|
| `$schema` | no change | `$schema` |
| `model` | `zygo/<role>`; the role is `main_role`, or the pick of V§6.3.2 | `model` |
| `default_agent` | no change in rule; also the pick of V§6.3.2 | `default_agent` |
| `providers.zygo` | `{ "package": "aisdk:@ai-sdk/anthropic", "name": "zygo", "settings": { "baseURL", "apiKey": "{file:<token path>}" }, "headers": {…}, "models": { "<role>": { "name": "<role>", "limit": { "context", "output" } } } }` | `provider.zygo` with `npm`, `options` |
| `policies` | `[ { "action": "provider.use", "resource": "*", "effect": "deny" }, { "action": "provider.use", "resource": "zygo", "effect": "allow" } ]` | `enabled_providers`, `disabled_providers` |
| `agents.<built-in>` | `{ "model": "zygo/<role>" }` for `build`, `plan`, `general`, `explore`, each only when its role exists | `agent.<built-in>` |
| `agents.title` | `{ "model": "zygo/read" }`, or `zygo/<main_role>` when the role `read` does not exist | `small_model` |
| `agents.zygo-<role>` | `{ "mode": "subagent", "description", "system": <role prompt>, "model": "zygo/<role>" }` | `agent.zygo-<role>` with `prompt` |
| `agents.<plugin>-<name>` | `{ "mode": "subagent", "description"?, "system": <body> }` | `agent.<plugin>-<name>` |
| edit deny of an agent | `"permissions": [ { "action": "edit", "resource": "*", "effect": "deny" } ]` in the agent (V§6.2.2) | `permission: { "edit": "deny" }` |
| `mcp.servers.zygo` | `{ "type": "local", "command": [<zygo>, "mcp", "--agent", "opencode"], "codemode": false, "protocol": "legacy" }` | `mcp.zygo` |
| `mcp.servers.<plugin>-<name>` | today's entry plus `"codemode": false` | `mcp.<plugin>-<name>` |
| `commands.<plugin>-<name>` | no change in value | `command.<plugin>-<name>` |
| `plugins` | the absolute folder paths of V§6.1.4, the zygo plugin first | not written (config folder) |
| `skills` | the absolute path of each delivered skill folder | not written (config folder) |

The user's own disabled providers are no longer copied: the two `policies` rules refuse each provider that is not `zygo`.

**6.2.2 The edit deny.**

- An agent `zygo-<role>` whose role has `writes = false` gets the deny rule, as today.
- The built-in agent of `main_role`, when the effective role is `main_role`: it gets the deny rule only when lead quick edit is off for the session (the lead edit limit is 0). When quick edit is on, zygo writes no `edit` rule for it, and no `allow` rule (L§6.9 input 1) **(operator)**.
- The descriptor field `lead_quick_edit` becomes `true` for OpenCode (L§6.9 input 4).
- Known limit, which L§6.9 names: with quick edit on, the lead limit is in the plugin only. When OpenCode does not load the zygo plugin, the lead has no limit, and the session has no `guard`, no `trim` and no member events; OpenCode shows "Plugin failed" in the TUI (`PR` §2 C) and zygo prints no line. The lead limit is not a safety barrier (L§1). This document adds no detection.

**6.2.3 Preflight.** The preflight keeps its place (after `build`) and its line (`zygo: <file>: sets <key>; zygo cannot launch with it`, exit 2).

Files read, as JSONC; a file that cannot be read or parsed is skipped, as today:

1. Each file that the preflight reads today (`crates/zygo-launch/src/client/opencode/mod.rs:629-642`): the global folder, the `OPENCODE_CONFIG` file, the project files up to the `.git` entry, and `~/.opencode/`. No premise shows that 2.4.3 ignores one of them, so none is removed.
2. New: when the user's environment has `OPENCODE_CONFIG_DIR`, the files `opencode.json` and `opencode.jsonc` of that folder. On 2.4.3 that folder takes the place of the global folder; the preflight reads the two.
3. New: the system config and the managed config (row P5-37). On Linux the system config is `/etc/opencode/opencode.json` and `/etc/opencode/opencode.jsonc` (`PR` §2 B). The paths of the managed config, and the paths for macOS and Windows: premise PV7.

No longer read: the legacy TOML `config` of the global folder. It was read only for the copy of `disabled_providers`, which ends (V§6.2.1).

A file conflicts when it has one of these keys. Each rule is checked in both shapes:

| Rule | V1 key | Native key |
|---|---|---|
| Defines the provider `zygo` | `provider.zygo` | `providers.zygo` |
| Sets the main model | `model` | `model` |
| Sets the small model | `small_model` | `agents.title.model` |
| Sets the model of an agent that zygo writes | `agent.<n>.model` | `agents.<n>.model` |
| Sets an edit rule of an agent that has zygo's edit deny | `agent.<n>.permission.edit` | a rule with `"action": "edit"` in `agents.<n>.permissions` |
| Disables the provider `zygo` by name (new; POC2 fails on 2.4.3, `PR` POC2 row) | `disabled_providers` holds `zygo` | a `policies` rule with `"action": "provider.use"`, `"effect": "deny"` and `"resource": "zygo"` |

The key named in the line is the key as the file has it.

An allow list that does not name `zygo` is one user intent in two forms: the V1 key `enabled_providers` without `zygo`, and a native `policies` rule with `provider.use`, `deny` and `"resource": "*"`. The two forms get the same result, and premise PV2 decides it.

The system config and the managed config rank above the inline config (inferred, `PR` §2 B). The preflight is thus the only place where zygo can name such a file to the user.

### 6.3 Command line (P5-36)

**6.3.1 The flag tables.** `ARG_FLAGS`, `GLOBAL_BOOLEANS` and `COMMAND_BOOLEANS` (`crates/zygo-core/src/client/opencode.rs:70-142`) are written again from `fixtures/opencode-v2/help/`. A test compares them with the help files, as `session_args_follow_w4_and_the_pinned_help` does today. The class of each flag (AU30):

| Class | Flags of 2.4.3 |
|---|---|
| Session | `-c`/`--continue`, `-s`/`--session` (value), `--fork` |
| Remove | `--prompt`, `-f`/`--file`, `--title`, `-w`/`--worktree`, `--archived`, `--standalone`, `--server`, `--wizard`, `--completions`, `-d`/`--data`, `-H`/`--header`, `--param` |
| Keep | `-m`/`--model`, `--agent`, `--format`, `--thinking`, `--auto`, `--log-level`, `--print-logs`, `--replay`, `--port`, `--hostname` |

The value rule (measured on 2.4.3, OC-PARSE P1, P2, P8): a boolean takes `true` or `false` (`run --auto false`); `run --tracer-x val` is refused (`Unrecognized flag`, exit 1); at the root an unknown flag takes no word. `-m=<v>` is recorded in P9 and `-mzygo/code` is no value (P3, P5).

A flag of the help files that is not in this table gets the class Remove, so that no value of a flag that zygo does not know is saved in the workspace state (W-C7).

**6.3.2 Model and agent for the TUI (author).** The OpenCode 2 TUI refuses `-m` and `--agent` (`PR` §2 E). `picked_model` (`crates/zygo-launch/src/client/opencode/mod.rs:464-486`) reads the tokens as today. When the launch has no subcommand:

- zygo removes `-m <v>`, `--model <v>`, `--model=<v>`, `--agent <v>` and `--agent=<v>` from the tokens before `--`;
- an agent pick sets the inline `default_agent` to the value as typed;
- a model pick sets the inline `model` to the value as typed, and also the `model` of the default agent (`agents.<default_agent>.model`), so that the result does not depend on which of the two keys OpenCode reads first.
- `-m=<v>` is read as `-m <v>` (OC-PARSE P9: `run -m=<v>` takes the model; the TUI refuses `-m` in each form, so zygo removes it).
- A model of the form `zygo/<role>@<provider>` (the pin of A§5.3), from the TUI pick or from `-m`, `--model` of `run` and `mini`, adds the key `<role>@<provider>` to `providers.zygo.models`, with the entry of `<role>` and the name `<role>@<provider>`. OpenCode 2.4.3 uses that key and sends `<role>@<provider>` as the request model, which the proxy reads as the pin (premise checked live 2026-12-08; with only the role keys OpenCode refuses `zygo/lead@anthropic`: `Model unavailable`). A pin of a role that the session lacks adds no key.

With the subcommand `run` or `mini` the tokens stay, because these commands take them. The rule of the effective role (§8.3) does not change. An agent pick that names a subagent is not checked by zygo; OpenCode decides what it does with such a `default_agent`.

**6.3.3 `--yolo`.** `--auto` goes first for the TUI and directly after `run`. Each other subcommand gets none, with today's line and log entry (`crates/zygo-launch/src/client/opencode/mod.rs:510-519`). `NO_AUTO` becomes: `upgrade`, `update`, `uninstall`, `acp`, `api`, `debug`, `auth`, `mcp`, `plugin`, `models`, `stats`, `mini`, `session`, `service`, `reload`, `machine`, `pair`, `serve`. When zygo adds both flags, the order is `--standalone --auto`. When a token before `--` is named `--auto` (its text before any `=`), zygo adds none: OpenCode 2.4.3 refuses a second `--auto` (OC-PARSE P10, exit 1).

**6.3.4 Session id and resume.** `ResumeKind::Capture` stays: the plugin sends the main session (V§6.4.4). A resume adds `--session=<id>` directly after `--standalone` for a TUI launch (`--standalone` stays the first token, V§6.1.2; `--auto` of `--yolo` stands between the two), and directly after the subcommand for `run` and for `mini` (the descriptor's `session_args_after` holds the two names). zygo does not make a session id itself.

Known limit (replaces AU27 limit 2): OpenCode 2 makes a new session for a `--session` id that does not exist (`PR` §3 item 6). A resume of a deleted session thus starts an empty session with the old id, and the failed-fast rule (W§8.2 step 7) does not see it.

**6.3.5 `events_off`.** It returns `false` for each argument list: `--pure` and `attach` are gone, and `--server` is refused (V§6.1.3). AU27 limit 8 ends.

### 6.4 The V2 plugin (P5-35)

**6.4.1 Form.** The source stays one file, `crates/zygo-launch/src/client/opencode/opencode-plugin.js`, written again. The launcher writes it to `<session folder>/plugins/zygo/index.js`. It has `import { Plugin } from "@opencode/plugin"` and `export default Plugin.define({ id: "zygo", async setup(ctx) { … } })` (`PR` §2 C). zygo writes no `plugins/zygo.js`.

`setup` registers the hooks, starts the event loop without a wait, and returns. It does not wait for a `zygo` call.

**6.4.2 The call to zygo.** No change: `zygo hook <name> --agent opencode [extra]`, the JSON on stdin with `cwd`, stderr ignored, a 10 s timer, stdout on exit 0 and else an empty string (§8.7, C6). Member calls stay on one ordered chain.

The plugin keeps the payload form `{ input, output }` that `normalize` reads (`crates/zygo-core/src/client/opencode.rs:281-305`), so that the hook commands do not change:

| Hook | `input` | `output` |
|---|---|---|
| `execute.before` | `tool`, `sessionID`, `callID` (= `event.id`), `agent` | `args` (= `event.input`) |
| `execute.after` | the same, plus `args` and `status` | `output`: always a string (the rule below) |
| `context` | `sessionID`, `agent`, `model: { providerID, id }` | `{}` |
| `compaction` | `sessionID` | `{}` |

The text of `execute.after`, for each tool and each `status`: for `shell`, `event.result.output.output`; else `event.result.output` when it is a string (an MCP tool); else the `text` of each text part of `event.result.content`, joined with a line feed; else the empty string. The value is always a string, so that `normalize` gives each payload its `tool_name` (`crates/zygo-core/src/client/opencode.rs:287-303`).

`normalize` gets the 2.x names: `shell` → `Bash`, and `read`, `edit`, `write`, `grep`, `glob` as today. `tool_response` stays for `Bash` only (O§12 item 1). The edit tool names and their argument keys: premise PV3.

**6.4.3 Session kind.** The plugin keeps the kind of each session for each launch (not only for a workspace member), because the lead rule needs it.

- **K1.** A `session.created` event with `data.parentID` makes `data.sessionID` a child. Without `data.parentID` it makes it a top session. The kind from K1 is final.
- **K2.** `pending` is the set of `subagent` calls (by `event.id`) that passed all steps of `execute.before` (V§6.4.5) in the last 10 s and whose child has no `session.created` event yet. A call leaves the set when a child `session.created` event comes (one call for each event, the oldest first), when its `execute.after` has `status` `error`, and 10 s after it entered.
- **K3.** A session that the plugin sees first in a hook, with no `session.created` event: it is a child when `pending` is not empty, else a top session. This kind is not final: K1 replaces it when the event comes, and when no `session.created` event with `data.parentID` comes for the session in 10 s, the session becomes a top session.

Reason for K2 and K3: the prompt hook of a child runs before its `session.created` event, and the first session of a server can have no `session.created` event at all (`PR` §2 C "Load order", "Subagent order"). A session that the user opens again in the TUI has no event either, and it is a top session.

Known limit: a top session with no `session.created` event, first seen while `pending` is not empty, is a child for at most 10 s. In that time it gets no lead rule and no mail line.

**6.4.4 Main session and turn signals (replaces the rules of AU27).** Only for a workspace member (`ZYGO_WORKSPACE` set).

- **Load.** As today: `--event session` with `{}` commits the pending start. It is sent from `setup`. When `setup` runs for a TUI launch: premise PV8.
- **Activation.** A top session is activated by its `session.created` event, by its `session.execution.started` event, and by its prompt hook. A child is never activated.
- **Deleted.** `session.deleted` marks a session deleted; it is then never the main session.
- **Main session.** The top session that is not deleted and was activated last. A change sends `--event session` with `{ sessionID }`. A child is never sent.
- **Turn set.** `session.execution.started` adds `data.sessionID`, for a top session and for a child. `session.execution.succeeded`, `session.execution.failed` and `session.execution.interrupted` remove it; `session.deleted` removes it.
- **Hold.** When a child's turn ends, its parent owes one start: the result of the child comes to the parent as a new user message and starts it again (`PR` §3 item 10). The hold of that child ends at the parent's next `session.execution.started` event after the child's end, or 10 s after the last moment at which the turn set had a session, whichever is first. This covers the two orders: the parent ended before the child, and the child ended while the parent's turn still ran. Without the hold, the member looks idle for a moment and gets a wake prompt.
- **Signals.** The member is busy while the turn set is not empty or a hold is open. It becomes busy: `--event prompt` with the `sessionID` of the main session. It becomes idle: `--event stop` with the same id. The replies are not read.

A member is thus busy while a top session or a child session of it runs. AU26 rule 2 and rule 3 do not change.

**6.4.5 Tool hooks.**

`execute.before`, in this order:

1. Member, tool `subagent`, in each session: send `--event pre-tool` with `{ sessionID, tool_name: "Agent" }` and wait. A `deny` reply throws `Error(<reason>)`. Else the call is counted by `sessionID` plus `event.id`.
2. Member, each other tool, in a session that is not a child: queue `--event pre-tool` with `{ sessionID, tool_name }` with no wait, and count the call.
3. Lead rule: when `ZYGO_MAIN_ROLE` is not empty, the session is a top session, and the tool is a file-edit tool (a name that `normalize` maps to `Edit` or `Write`, and each name of PV3): run `zygo hook role-guard`. A `deny` reply throws `Error(<reason>)`.
4. Lead check of `plan_status` (status line design SL§6.7, SL§6.9): in a child session, for the tool `zygo_plan_status` (the `mcp_tool` name of `plan_status`): run `zygo hook work --event status` with the payload of step 5 and the key `agent_id` set to `sessionID` (OpenCode gives no `agent_id`; `normalize` keeps a top-level key). A `deny` reply throws `Error(<reason>)`. A top session and each other tool make no call at this step. Step 4 uses the same session kind as steps 2 and 3, so the limits of K1 to K3 apply: a child seen only by K3 for under 10 s is "top" after 10 s and its call is allowed; a top session seen by K3 while a `subagent` call of another session is pending is "child" for up to 10 s.
5. Always: `zygo hook guard`. A `deny` reply throws `Error(<reason>)`.
6. Tool `subagent`, member or not, when no step threw: the call enters `pending` (K2).

A throw stops the tool; the model gets the reason in an error result, and `execute.after` is not called (`PR` §2 C). The 5 s bound of L§6.5 is below the 10 s timer.

`execute.after`:

1. Member and a counted call: queue `--event tool-end`.
2. `zygo hook trim`: when the reply has `hookSpecificOutput.updatedToolOutput.stdout` as a string, the plugin sets `event.result = { ...event.result, content: <that string> }` (`PR` §2 C).
3. `zygo hook work`; the reply is ignored.

**6.4.6 Session text.** `ctx.session.hook("context")`, only when `event.model.providerID` is `zygo`. The receiver rule of T§7.2 does not change: `event.model.id` equal to `ZYGO_MAIN_ROLE` runs `session-start`; each other case runs `session-start --event subagent`. A non-empty reply is pushed as `event.system.push({ type: "text", text })`.

OpenCode 2 does not call this hook for a title request or a compaction request (`PR` §3 item 8). The plugin registers no `title` hook: a title request gets no zygo text.

**6.4.7 Compaction.** `ctx.session.hook("compaction")` runs `zygo hook pre-compact`; a non-empty reply is pushed to `event.system` as a text block.

**6.4.8 The mail line (author).** `ctx.session.hook("prompt")`, only for a member and a session that is a top session: send `--event message` with `{ sessionID }` and wait. For a non-empty reply line the plugin calls `ctx.session.synthetic({ sessionID, text: <line>, description: "zygo mail" })` and then queues `--event message-seen`.

Reason: of the three ways of `PR` §2 C, only the synthetic message is saved in the conversation, is not the user's own text, and is outside the system blocks. Those are the three properties that M§7.2 gives the line. The hook command keeps its check that the session is the member's main session.

**6.4.9 The plugin file of a delivered §15 plugin.** The store part keeps its name, `opencode/plugin.js` (`crates/zygo-plugins/src/check.rs:192-193`). The launcher copies it byte for byte to `<session folder>/plugins/plugin-<plugin>/index.js` and names the folder in `plugins`. The file must be an OpenCode V2 plugin. A V1 file does not load; OpenCode shows "Plugin failed" and the other plugins run (`PR` §2 C). zygo does not convert and does not check the file.

### 6.5 Minimum version (P5-38)

- `min_version` becomes `2.4.3`; `max_version` becomes `None`. The refusal of 2.0 and later ends.
- **Refusal of 1.x (author).** The descriptor gets a field `refuse_below: Option<&str>`, `Some("2.0.0")` for OpenCode and `None` for each other client. A detected version below it stops the launch with exit 1 before any session file, with the line `zygo: OpenCode <v> is not supported; zygo supports OpenCode 2.4.3 or later`. Reason: a 1.x client does not load the V2 plugin, so a session would run with no guard.
- A version from 2.0.0 up to 2.4.3, and an unknown version, start as before (the minimum rule of `docs/premises.md:3`).
- `zygo doctor` (`crates/zygo/src/cmd/doctor.rs:202-221`): a version below `refuse_below` prints `agent opencode: <v> (minimum 2.4.3; not supported)`. The other lines do not change in form.
- `docs/conformance/opencode.toml` gets `version = "2.4.3"` and each grade again, from the tests of P5-34 to P5-37. A-15.3 becomes `met`. A grade that falls gets its reason in the file.
- `docs/premises.md`: the header gets the new minimum, and each row of `PR` §4 "For P5-38" item 2 is recorded again from `fixtures/opencode-v2/`. POC2 is recorded as failed, with a note in §8.7 that the preflight covers it (V§6.2.3).
- Fixtures and scripts: `fixtures/opencode/` (1.x) is deleted and `fixtures/opencode-v2/` is renamed to `fixtures/opencode/`. `scripts/premises/run-opencode-v2.sh` becomes `scripts/premises/run-opencode.sh`; the 1.x scripts `run-opencode.sh` and `run-opencode-oc1.sh` and the 1.x probe files are deleted; `run-all.sh` calls the new script; `live-opencode.sh` is changed for 2.x.

### 6.6 Order of the rows

The roadmap gives P5-34 to P5-37 the one dependency P5-33. This document adds one: P5-37 is before P5-34, because the delivery of V§6.1.4 uses the native keys `plugins` and `skills` **(author)**. P5-37 is thus the first row, and it runs the premises that its preflight needs (PV1, PV2, PV7).

**Tests, fixtures and grade evidence between the rows.** `docs/conformance/opencode.toml` names tests as evidence, and the conformance test fails for a name that does not exist. A row that changes the name of such a test, or removes it, changes the evidence line in the same pull request to the test that takes its place. The grades and the `version` of the file change only in P5-38. A row that writes a test again reads `fixtures/opencode-v2/`; the 1.x fixtures stay until P5-38 for the tests that are not yet written again.

Between the first of these rows and P5-38, OpenCode works with neither version on the branch `phase-5`: the adapter is for 2.x and the launcher still refuses 2.x (V-C6). Thus `phase-5` does not go to `main` between the first of these rows and P5-38 **(author)**.

## 7. Decisions

| Id | Decision | By |
|---|---|---|
| V-D1 | zygo supports OpenCode 2.x and drops 1.x; the 2.x refusal stays until P5-38 | operator, 2026-11-30 |
| V-D2 | The lead quick-edit rule comes to OpenCode with the V2 plugin; no `edit` rule for the lead when quick edit is on | operator, 2026-11-30 |
| V-D3 | Each client starts with `--standalone`; zygo starts no `serve` | author |
| V-D4 | `--server`, `--service`, `service` and `pair` are refused; `acp` by PV6 | author |
| V-D5 | No `OPENCODE_CONFIG_DIR`; plugins and skills by path in the inline config; the user's config folder stays in use | author |
| V-D6 | The native config shape | author |
| V-D7 | The preflight refuses a file that disables the provider `zygo` | author |
| V-D8 | `codemode: false` on each MCP entry that zygo writes; `protocol: "legacy"` on `mcp.servers.zygo` | author |
| V-D9 | A model or agent pick for the TUI goes into the inline config | author |
| V-D10 | Capture stays; zygo makes no session id | author |
| V-D11 | Session kind by K1 to K3; the lead rule and the mail line use it | author |
| V-D12 | The turn set holds top and child sessions, with the hold | author |
| V-D13 | The mail line is a synthetic message | author |
| V-D14 | The receiver rule of the session text stays the model rule; no `title` hook | author |
| V-D15 | Minimum 2.4.3; a version below 2.0.0 is refused | author |
| V-D16 | P5-37 before P5-34; `phase-5` waits for P5-38 | author |

Reason for V-D8: the approved texts name the tools as the model sees them (`mail_read` in M§7.2 and M§7.3; `zygo_compact` in §8.1 note N2), and the proxy matches a tool by its name in the request. With Code Mode on, the tools are not in the request tool list (`PR` §3 item 2). `protocol: "legacy"` removes the `server/discover` probe that `zygo mcp` does not answer.

## 8. Alternatives considered and rejected

| Alternative | Reason for rejection |
|---|---|
| A private `opencode serve` that zygo starts, and clients with `--server` | zygo must hold a password and stop the server; the agent and MCP lists are not complete before the first prompt (`PR` §2 A item 3). `--standalone` gives the same config with no state |
| The shared service | It does not get the session's config (`PR` §2 A, inferred), and one service cannot hold the config of two sessions |
| `OPENCODE_CONFIG_DIR` as today, with a copy or links of the user's folder in the session folder | One more mechanism (links, name collisions, a copy on Windows) for a result that the path keys give with none |
| `OPENCODE_CONFIG_DIR` as today, and the user's folder not in use | A zygo session would lose the user's agents, skills, plugins and config without a word; 1.x did not do this |
| The V1 config shape | It works on 2.4.3 with no change, but 8 of its keys are deprecated, and `codemode` and `protocol` were tested in the native shape only. The tests of the inline config are written again in each case |
| Code Mode on for the zygo tools | The model would not see `mail_read` and the other names as tools; each text that names a tool, and the proxy's tool match, would need a second form |
| zygo makes the session id (`--session=ses_…`) | The user can start a new session in the TUI, so the plugin must send the main session in each case. Two mechanisms for one fact |
| Session kind from the `agent` key of the hook event | zygo does not know the mode of a user's own agent; a lead that uses such an agent would have no limit |
| The mail line in the prompt text | It becomes the user's own saved text |
| The mail line in the `context` hook | It is in one request only and is not saved; M§7.2 makes it part of the saved turn |
| The session text receiver from `agent` and `sessionID` | It can remove the known result N33, but it changes T§7.2. Not needed for 2.x; a later row can do it |
| Keep 1.x support behind a version switch | The operator dropped 1.x |
| No refusal of 1.x (start as before below the minimum) | A 1.x session would run with no plugin, thus with no guard and no lead limit |

## 9. Files to create or change

| File | Change | Row |
|---|---|---|
| `crates/zygo-launch/src/client/opencode/mod.rs` | `inline_config` in the native shape; session folder paths; no `OPENCODE_CONFIG_DIR`; `--standalone`; the refusals; the TUI pick; `NO_AUTO`; the preflight | P5-34, P5-36, P5-37 |
| `crates/zygo-launch/src/client/opencode/opencode-plugin.js` | Written again as the V2 plugin | P5-35 |
| `crates/zygo-core/src/client/opencode.rs` | Flag tables; `events_off`; `normalize` names; `env_set`; `lead_quick_edit`; `min_version`, `max_version`, `refuse_below` | P5-35, P5-36, P5-38 |
| `crates/zygo-core/src/client/mod.rs` and each other descriptor | The field `refuse_below` | P5-38 |
| `crates/zygo-launch/src/launcher.rs` | `version_refusal` reads `refuse_below`. No change for V§6.1.3: the launcher calls the adapter's `refusal` already | P5-38 |
| `crates/zygo/src/cmd/doctor.rs` | The line for a version below `refuse_below` | P5-38 |
| `crates/zygo-launch/tests/opencode.rs`, `stub_launch.rs`, `premise.rs`, `plugin_delivery*.rs`; `crates/zygo-core/tests/client*.rs`, `conformance.rs`; `crates/zygo-workspace/tests/args*.rs`; `crates/zygo-hooks/tests/workspace.rs`, `session_text.rs`, `subagent_text.rs`, `shaping_*.rs`; `crates/zygo/tests/usage_doctor.rs` | The tests that pin 1.x, changed with their row | each |
| `scripts/premises/run-opencode-v2.sh`, `scripts/premises/opencode/` | The premises PV1 to PV8 and the probes of V§11 | P5-34, P5-35, P5-37 |
| `fixtures/opencode-v2/`, `fixtures/opencode/` | New fixtures of the premises; the rename of V§6.5 | P5-34, P5-35, P5-38 |
| `docs/conformance/opencode.toml`, `docs/conformance.md`, `docs/conformance.json`, `docs/premises.md` | V§6.5 | P5-38 |
| The base specs of V§12 | The text changes, each with its row | each |
| `CLAUDE.md` | The fixtures line, when the scripts change | P5-38 |

## 10. Left to the builder

- The names and the order of the functions in the plugin and the adapter.
- How the plugin keeps `pending`, the hold and the turn set.
- The test names and the fixture file names.
- How the flag tables are compared with the help files.
- The order of the rows other than V§6.6.

## 11. Premises

Observed on 2026-11-30 with OpenCode 2.4.3 on Linux, by a probe that is not yet in the premise script (isolated home, `--standalone`). The build adds each to `scripts/premises/run-opencode-v2.sh`, so that a fixture holds it:

- With `OPENCODE_CONFIG_DIR` set, an agent file of the user's `~/.config/opencode/agents/` is not listed and a plugin of the user's `plugins/` folder does not run. Without the variable, the two are in use.
- The server of `--standalone` listens on `127.0.0.1`; its process has `OPENCODE_PASSWORD`; `GET /api/config`, `/api/provider` and `/api/session` without the password give HTTP 401.
- A plugin folder in the inline `plugins` list runs, next to the user's own plugin. A skill folder in the inline `skills` list is in `opencode debug config`, and the server watches the folder.

Premises that the build verifies. Each has the action for the two results, so that no row has to ask.

| Id | Premise | Row | When it holds | When it fails |
|---|---|---|---|---|
| PV1 | A skill folder named in the inline `skills` list is listed to the model, as a skill of the config folder is (`PR` §2 G) | P5-37 | V§6.1.4 as written | zygo sets `OPENCODE_CONFIG_DIR` to the session folder, as on 1.x, and delivers skills in its `skills/` folder; plugins stay in the `plugins` list. The user's config folder is then not in use: the preflight does not read it or a user's own `OPENCODE_CONFIG_DIR`; §8.7 states the limit; V-G4 is recorded as not met; acceptance items 6 and 7 change as they say |
| PV2 | An allow list without `zygo` in a file of a lower layer does not disable the provider `zygo`. Four cases: the V1 key `enabled_providers` and the native `policies` rule (deny `*`), each in a project file and in the user's config folder | P5-37 | No more rule: the inline `allow zygo` rule wins | The preflight refuses each form that disabled `zygo` in the run, in the two shapes, with the key as the file has it |
| PV3 | With the edit permission not denied, the file-edit tools are `edit` and `write`, with the argument keys `filePath` and `newString` that `normalize` maps | P5-35 | No more change | `normalize` maps each observed key. Each observed edit tool that is not `edit` or `write` is a file-edit tool for V§6.4.5 step 3 and a tool with no measure for `role-guard` (L§6.9 input 3) |
| PV4 | A child's `session.created` event, or its prompt hook, reaches the plugin before the child's first `execute.before` (LQ2) | P5-35 | K1 to K3 as written | The window of K2 goes from 10 s to the time until the child's `session.created` event comes (no time limit), and the note of the result goes into L§12 |
| PV5 | An interrupted turn and a failed turn send `session.execution.interrupted` and `session.execution.failed` | P5-35 | V§6.4.4 as written | The plugin uses the event names that the run shows. When no event comes for one of the two cases, W§9.1 records the limit: the member stays busy until its next turn ends |
| PV6 | `opencode acp` uses a server of its own, which gets the environment of the `acp` process, and not the shared service | P5-34 | `acp` passes as the user typed it | `acp` is refused (V§6.1.3) |
| PV7 | The paths of the system config and of the managed config on Linux, macOS and Windows, from the OpenCode documentation and the names in the executable | P5-37 | The preflight reads each path that the run confirms | For a platform with no confirmed path, the preflight reads no such file there, and §8.7 names the platform |
| PV8 | For a TUI launch with `--standalone`, the plugin's `setup` runs when the TUI starts, before the first prompt | P5-35 | V§6.4.4 "Load" as written | `setup` runs at the first prompt. The pending start of a member then stays open until its first prompt; AU92 and AU104 record that for OpenCode |

How a premise is verified: a person runs `sh scripts/premises/run-opencode-v2.sh` with OpenCode 2.4.3, and the row commits the new files of `fixtures/opencode-v2/`. A test of the row reads `fixtures/opencode-v2/result.json` and fails when the entry of the premise is absent or does not agree with the branch that the row built.

Not verified and not a condition of the build: macOS and Windows (the premise run is Linux only; the tests use the stub agent, A-21.1); the system config and the managed config; a signal in the middle of a turn (PW9 limit); tool output above OpenCode's cut limit (PO4 limit).

LQ2 and LQ3 of L§12 are PV4 and PV3.

## 12. Base-spec changes

Each change is made in the pull request of the row that builds it.

| Place | Change |
|---|---|
| §8.2 step 1 and step 5 | `--standalone`; the refusals of V§6.1.3 |
| §8.3 | The TUI pick goes into the inline config (V§6.3.2) |
| §8.7 bullet 1 | `OPENCODE_CONFIG_CONTENT` only; the session folder by path; the preflight files and rules of V§6.2.3 |
| §8.7 bullet 2 | The native provider keys; `policies` in place of the two provider lists; POC2 fails and the preflight covers it |
| §8.7 bullets 3 and 4, N33 | `agents`, `agents.title`, `system`, `permissions`; `mcp.servers` with `codemode` and `protocol` |
| §8.7 bullet 5 | The plugin path `plugins/zygo/index.js` and the V2 hook names |
| §8.1 note N2 | MCP tools are in the request as `<server>_<tool>` because zygo writes `codemode: false` |
| §15.3 | The plugin file goes to `plugins/plugin-<plugin>/index.js` and must be a V2 plugin |
| §17 N65 | The new `NO_AUTO` list |
| AU27, W§9.1 | The rules of V§6.4.3 and V§6.4.4; limits 2, 4 and 8 change |
| AU3, AU30 | The flag classes of V§6.3.1 |
| W§8.2 step 7 | The limit of V§6.3.4 |
| M§7.2 | The synthetic message (V§6.4.8) |
| T§7.1, T§10 | The hook name; the title request gets no text |
| O§7.2, O§7.8, O§7.12 | The tool `shell`; the text and the replace form of V§6.4.5 |
| K§6.1.2 | The descriptor values: `env_set`, `lead_quick_edit`, `refuse_below` |
| L§6.8, L§6.9, L§12 | `lead_quick_edit` is true for OpenCode; LQ2 and LQ3 results |
| `docs/premises.md:3` | The minimum 2.4.3 and the refusal below 2.0.0 |

## 13. Acceptance

Each item is a test or a command, with one exception: item 21 is a run by hand. `cargo test --workspace --locked --no-fail-fast`, `cargo fmt --all --check` and `sh scripts/check-premises.sh` have zero failures after each row. No test runs a real `opencode`; a premise item is decided by the test that reads the committed `result.json` (V§11).

P5-37:

1. A test parses the inline config and finds each key of the table in V§6.2.1 with its value, and none of the V1 keys `provider`, `agent`, `command`, `permission`, `plugin`, `small_model`, `enabled_providers`, `disabled_providers`.
2. A test: with quick edit on, the built-in agent of `main_role` has no `permissions` key; with the limit 0 it has the deny rule; an agent of a role with `writes = false` has the deny rule in the two cases.
3. Preflight tests: one test for each rule of V§6.2.3 in each of the two shapes gives exit 2 and the line with the file and the key; a file with none of the keys passes; a conflict in a user's own `OPENCODE_CONFIG_DIR` folder and in a system config path (a test root in place of `/etc`) is found.
3a. A test reads `fixtures/opencode-v2/result.json` and finds the entries of PV1, PV2 and PV7, and the tests of item 3 agree with the PV2 and PV7 results.

P5-34:

4. Stub launch tests: the TUI launch has `--standalone` as its first token; a TUI launch with a directory argument (`./proj`) has it as its first token too; `run x` has it directly after `run`; `debug config` has it after `config`; `upgrade` has none; a user's own `--standalone` is not doubled.
5. Stub launch tests: `--server http://x`, `serve --service` and the subcommands `service` and `pair` give exit 2 with the lines of V§6.1.3, and the stub agent does not start. `acp` passes or is refused, as the PV6 entry of `result.json` says.
6. A test: the child environment has `OPENCODE_CONFIG_CONTENT` and no `OPENCODE_CONFIG_DIR` from zygo; a user's own `OPENCODE_CONFIG_DIR` reaches the child without change. When PV1 failed: the child environment has `OPENCODE_CONFIG_DIR` with the session folder.
7. A test: after `build`, `plugins/zygo/index.js` exists in the session folder, no `plugins/zygo.js` exists, and the inline `plugins` and `skills` lists hold the absolute paths of each delivered plugin folder and skill folder. When PV1 failed: the `skills` list is absent and the skill folders are in `skills/` of the session folder.
8. A test reads `fixtures/opencode-v2/result.json` and finds the entry of PV6 and the three probes of V§11.

P5-36:

9. A test compares `ARG_FLAGS`, the boolean tables and `STANDALONE` with `fixtures/opencode-v2/help/`.
10. Tests: a TUI launch with `-m zygo/code` has no `-m` token, the inline `model` `zygo/code` and the same model in the default agent; with `--agent plan` it has no `--agent` token and `default_agent` `plan`; `run -m zygo/code` keeps the tokens.
11. Tests: `--yolo` gives `--standalone --auto` first for the TUI and `run --standalone --auto` for `run`; `mini` gets no `--auto` and the line.
12. A test: `events_off` is `false` for each case that was `true` on 1.x.

P5-35:

13. The plugin runs under node in the tests with a stub `ctx`, as the 1.x plugin does today (`crates/zygo-launch/tests/opencode.rs`). Tests for each rule: K1, K2 and K3; the main session; the turn set with a child that ends after its parent; the hold and its 10 s end; the six steps of `execute.before` in order; a `deny` of `role-guard` and of `guard` throws with the reason; `role-guard` is not run for a child session or with an empty `ZYGO_MAIN_ROLE`; the replace form of `execute.after`; the `context` receiver rule; the compaction push; the mail line as one `ctx.session.synthetic` call followed by `message-seen`, and no call for a child session.
14. A test: `normalize` maps a `shell` payload of `fixtures/opencode-v2/plugin-hooks.json` to `Bash` with `tool_response.stdout`.
15. A test: the descriptor has `lead_quick_edit` true for OpenCode, and the session text has the sentence of L§6.8 for quick edit on.
16. A test reads `fixtures/opencode-v2/result.json` and finds the entries of PV3, PV4, PV5 and PV8; the tests of item 13 use the event names and the argument keys of these entries.
16a. Tests for the limits of V§6.4.3 and V§6.4.4: a `subagent` call that `guard` refuses does not enter `pending`; a call whose `execute.after` has `status` `error` leaves it; a session with a K3 kind becomes a top session after 10 s with no event; a child that ends while its parent's turn runs keeps the member busy until the parent's next start or the 10 s end; the `execute.after` text rule for `shell`, an MCP tool, `subagent` and a result with no text.

P5-38:

17. Tests: OpenCode `1.19.6` gives exit 1 with the line of V§6.5 and no session file; `2.0.0` and `2.4.3` start; the test `opencode_2_is_refused_before_any_session_file` is gone.
18. A test: `zygo doctor` prints the lines of V§6.5 for `1.19.6`, `2.1.0` and `2.4.3`.
19. `cargo test -p zygo-core --test conformance` passes with `version = "2.4.3"` in the grade file, the descriptor and the `docs/premises.md` header (K§6.2.5 item 7); A-15.3 is `met`.
20. `sh scripts/check-premises.sh` passes; no file is left in a folder `fixtures/opencode-v2/`.
21. A live run by hand with OpenCode 2.4.3 or later, recorded in the pull request with the session log. Each step passes when its mark is there: (a) `zygo opencode` starts the TUI, and `zygo status` in a second shell shows the session; (b) one prompt gets a reply, and `zygo usage` shows a request row of the session; (c) a lead edit of 41 new lines is refused, and the reply shows the text T1 of L§6.6; (d) a prompt that asks for the `zygo-code` subagent gives a usage row with the model of the role `code`; (e) with one unread mail, the next prompt makes the line `zygo: 1 new messages; read them with mail_read` part of the conversation, and the pull request says how the TUI shows it; (f) `zygo down` ends the member, and a second `zygo up` resumes the conversation.

## 14. Risks

- **A later 2.x release changes a surface again.** The plugin API and the native keys are new. The minimum rule lets a later version start; the premise script shows a change when it is run again.
- **The synthetic mail message in the TUI.** The premise run does not say how the TUI shows it. M§7.2 has no rule for it. The live run of acceptance item 21 shows it.
- **A subcommand that a later 2.x adds.** A name that is not in `SUBCOMMANDS` is read as a directory, and the launch gets `--standalone` as its first token. OpenCode then refuses the flag or runs the command with a private server; in the two cases the session does not reach the shared service.
- **A plugin that does not load** (V§6.2.2): no lead limit and no guard, with no line from zygo.
- **Linux only.** macOS and Windows have no premise run for 2.x.
- **The branch `phase-5` between the rows** (V§6.6).

## Change log

- 2026-11-30: first version.
- 2026-11-30: corrected after the one audit (15 findings; each one confirmed against the code and the fixtures). One rule for the command path, with the directory argument (V§6.1.2). `--service` is refused, and `acp` by premise PV6; the refusals are in the adapter's `refusal`, after the session directory exists (V§6.1.3). The preflight keeps each file it reads today and adds the user's own config folder, the system config and the managed config (V§6.2.3, PV7); an allow list without `zygo` has one result in its two forms (PV2). A flag that is not in the table is removed from saved arguments (V§6.3.1). A TUI model pick also sets the model of the default agent (V§6.3.2). The resume place for `mini` (V§6.3.4). The text of `execute.after` for each tool (V§6.4.2). `pending` is a set, a call enters it after the guards, and a K3 kind ends after 10 s (V§6.4.3). The hold covers a child that ends in its parent's turn (V§6.4.4). The limit of a plugin that does not load is stated (V§6.2.2). PV1 moves to P5-37; premises PV6, PV7 and PV8 are new; the rule for tests and grade evidence between the rows (V§6.6). Acceptance items 3 to 8, 10, 16 and 21 changed.
- 2026-12-02 (SL-17; status line design SL§12): V§6.4.5 gets step 4, the lead check of `plan_status` (SL§6.7), with a sentence that step 4 uses the session kind of steps 2 and 3 and so has the limits of K1 to K3; the steps after it are 5 and 6; V§13 item 13 counts six steps.
- 2026-12-02 (OC-12; D98 (1), oc-parse P7): V§6.1.3 gets a dated note: a name of `SUBCOMMANDS` after an unknown flag, or after a flag that is not a root value flag of 2.4.3, is the subcommand, so the refusals hold for `--pure service`, `-x pair`, `--format service` and `-m service`; the root value flags of the pinned help keep their value.
- 2026-12-08 (OP-1): `machine` leaves `STANDALONE` (OC-PARSE P12: OpenCode 2.4.3 refuses `--standalone` for it); the walk and `command_path` follow the measured value rule (P8); the readings are recorded in `fixtures/opencode/live/oc-parse.txt`.
- 2026-12-08 (OP-2): V§6.1.3 refuses a token that turns `--standalone` off and the subcommand `machine`; PV6 holds on 2.4.3 (run in a private network namespace), so `acp` passes; V§6.3.2 reads `-m=<v>` and adds the model key of a pinned pick; V§6.3.3 adds no second `--auto`; `session.deleted` is recorded in `fixtures/opencode/events.json`.
- 2026-12-08 (phase 11, SP-1, `[phase5:81]`, `[phase5:82]`): V§6.3.4 says `--session=<id>` comes directly after `--standalone` for a TUI launch, as built (`place_standalone` runs last). The `--service` row of V§6.1.3 gives `<sub>` as the subcommand, or `--service` when there is none.
