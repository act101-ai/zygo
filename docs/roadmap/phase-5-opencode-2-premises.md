# Phase 5: OpenCode 2.x premise run (P5-33)

**Status:** run on 2026-11-30 with OpenCode 2.4.3 on Linux. Results only; no decision. This document gives the premise data for the OpenCode 2 spec (rows P5-34 to P5-38 of `docs/roadmap/phase-5.md`).

**Scope.** zygo supports only OpenCode 1.x on `main`. Thus this run adds files and changes none: `docs/premises.md`, `fixtures/opencode/`, `scripts/premises/run-opencode.sh`, `scripts/premises/run-opencode-oc1.sh` and `scripts/premises/live-opencode.sh` stay as the 1.x record. Row P5-33 says "update" for these files; that update is for P5-38, when the minimum version goes up.

**How to run it again.** `sh scripts/premises/run-opencode-v2.sh` writes `fixtures/opencode-v2/`. `scripts/premises/run-all.sh` does not call it. The script needs `opencode` 2.x on `PATH`, `python3` and `curl`. It uses `tmux` for the TUI part, `strings` for the names in the executable and `ss` for the listening sockets; without one of these tools, that part is not run and `result.json` says so.

**Isolation.** Each OpenCode process of the script has `env -i` with `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME` and `TMPDIR` in the run folder. `opencode debug paths` must show only paths in the run folder (`fixtures/opencode-v2/paths.txt`), or the script stops. Each command that can reach a server has `--standalone` or `--server <url of the private server>`. No command of the script reached the shared background service of the user. The model endpoint is the mock upstream (`scripts/premises/mock_upstream.py`); the model replies are synthetic. The session key is made at run time. At the end the script fails if a process of the run still runs.

**Words in this document.**

- **Observed**: the script or a command gave this result. The evidence column names the fixture file.
- **Inferred**: a conclusion of the author from an observed result, from the OpenCode documentation, or from text in the OpenCode executable. Not tested.
- **Not run**: no result. The reason is given.
- `result.json` is `fixtures/opencode-v2/result.json`. A reference such as `result.json` B is the section of that file that starts with that letter.

## 1. Premise table

Results: **holds** (the premise text of `docs/premises.md` is true on 2.4.3 as written), **holds with change** (the function is there; a name, a shape or a condition changed, and zygo's code must change), **fails** (the premise text is false on 2.4.3), **not run**.

| Premise | Result on 2.4.3 | Observed | Evidence |
|---|---|---|---|
| P4 inline config outranks the user and project configs | holds with change | `OPENCODE_CONFIG_CONTENT` wins for `model`, `agent.build.model`, the model's `limit.context`, the edit permission, and a same-name `mcp.zygo` entry (the project entry's command did not start). Other objects are merged: provider `headers`, `models`, `mcp` entries of other names. Change 1: when `OPENCODE_CONFIG_DIR` is set, OpenCode does not read the user config `~/.config/opencode/opencode.json`; it reads `<OPENCODE_CONFIG_DIR>/opencode.json` in its place. Change 2: the config applies only in the process of the server (see A). Change 3: permissions are one ordered rule list; the rules of all layers stay in it and the inline rule is last. Exception: a provider disable of the project config wins against the inline config (see POC2) | `result.json` B; `debug-config.json`; `api/model.json`; `api/agent.json`; `requests.json` |
| P5 `mcp` entries, subagents and commands from the inline config; skills and plugins from `OPENCODE_CONFIG_DIR` | holds with change | The inline `mcp.zygo` server connects. Its tools are **not** in the tool list of the request (default "Code Mode"): the model must call the `execute` tool with `tools.zygo.probe_tool(...)`. With `codemode: false` on the entry, the tools are in the request as `zygo_probe_tool` and `zygo_result_view`. The inline subagent is listed and named in the request. The inline command is listed and expands with its arguments, but `opencode run --command` does not exist; the server API (`session.command`) ran it. The skill of `<config dir>/skills/` is listed and named in the request. A V2 plugin folder `<config dir>/plugins/<name>/index.js` loads. The 1.x plugin file `<config dir>/plugins/zygo.js` does **not** load (state `failed`) | `result.json` C, D, G; `api/plugin.json`; `api/mcp.json`; `api/skill.json`; `api/command.json`; `out/run-command-flag.txt` |
| Q2 config mechanism and plugin hooks | holds with change | Each 1.x hook that zygo uses has a V2 function, with a new name and a new shape (see C). The turn cap (`steps: 2`) holds: at the second step the request ends with the assistant text "MAXIMUM STEPS REACHED", the tools stay listed, and the request now has `tool_choice: {"type": "none"}`. `permission.edit: deny` removes `edit` and `write` from the request. MCP tool names: see P5 | `result.json` C, H; `plugin-hooks.json`; `events.json` |
| Q7 (OpenCode half) each key, env name and flag zygo writes | holds with change | Each top-level key that zygo writes is in the published schema; the schema marks 8 of them deprecated (`agent`, `command`, `disabled_providers`, `enabled_providers`, `permission`, `plugin`, `provider`, `small_model`). `OPENCODE_CONFIG_CONTENT` and `OPENCODE_CONFIG_DIR` are in the executable. Flags: the TUI refuses `-m` and `--agent`; `run --command` is gone | `q7-schema.json`; `binary-env-names.txt`; `help/`; `out/tui-m.txt`; `out/tui-agent.txt` |
| POC1 `options.apiKey` as `{file:<absolute path>}` | holds | The mock accepted the requests of the zygo provider with the session key of the token file (a path with a space). After the run, the files of the run folder that hold the key are the token file and three captured API replies. New: the server API returns the key in clear (`GET /api/model`, `GET /api/provider`, `GET /api/config`); `opencode debug config` shows `***` | `result.json` B ("credential the mock saw", "files of the run that hold the session key") |
| POC2 `enabled_providers = ["zygo"]`; a `disabled_providers` with `zygo` in the user or project config does not disable zygo | **fails** | Part 1 holds: with the inline `enabled_providers` only `zygo/...` models are listed, and no request went to the provider of the user config. Part 2 fails: a project `.opencode/opencode.json` with `disabled_providers: ["zygo", "google"]` disables zygo. `opencode models` lists nothing and `opencode run` ends with "No model is available for session ..."; no request reached the mock. A user config with `disabled_providers: ["amazon-bedrock", "zygo"]` has no effect when `OPENCODE_CONFIG_DIR` is set (the file is not read), and disables zygo when `OPENCODE_CONFIG_DIR` is not set. Not run: an environment key, a stored login, an OAuth login | `result.json` B "POC2 provider disable" |
| PW4 plugin sees the `sessionID`; `-s <id>` resumes; idle event; the plugin sees the `task` tool before it runs | holds with change | Each hook event has `sessionID`. `run -s <id>` resumes. There is no `session.idle` and no `session.status` event; the turn end is `session.execution.succeeded`. The tool is `subagent`, not `task`; `execute.before` sees it before the child session exists, and a throw stops it (no child session). The child runs in the background: the tool returns at once and the child's result comes later as a new user message of the parent | `result.json` C, H; `event-order-subagent.txt`; `plugin-hooks.json` |
| PW9 (OpenCode half) SIGTERM ends OpenCode with the conversation saved | holds | SIGTERM to the idle TUI (`--standalone`): the TUI, its server and the MCP servers were gone after 0.2 s. `--session=<id>` then resumed; the request of the second prompt held the first prompt and its reply. A signal in the middle of a turn is not covered | `result.json` A "TUI --standalone", H |
| PM2 (OpenCode half) `send-keys -l` plus a separate `Enter` submits a prompt | holds | The typed text made a request in the idle TUI | `result.json` H; `tui/tui-after-prompt.txt` |
| PM3 (OpenCode half) a context line of the plugin reaches the model | holds with change | The hook is `ctx.session.hook("context")`; `event.system.push({type: "text", text})` puts the text in each main request, as the last system block | `result.json` C; `requests.json` |
| PO3 the after hook gives stdout and stderr together | holds with change | The tool is `shell`. `event.result.output.output` and `event.result.content[0].text` were "out-line\nerr-line\n" | `result.json` H |
| PO4 the text the model sees for a `result_view` reply is the reply plus a fixed wrapper | holds with change | Wrapper 0 bytes for replies of 8000 and 800 bytes, through `execute` (Code Mode) and as a direct tool (`codemode: false`). A call by the direct name while Code Mode is on gets one more text block (`<tool-repair>...`) before the reply. Replies above OpenCode's cut limit: not run | `result.json` D |
| ST3 the transform runs on the first main request after a compaction | holds with change | The `context` hook ran for the first main request after the compaction (its last message was the `<conversation-checkpoint>` text), and that request held the hook text | `result.json` H |
| ST4 the transform runs for a subagent request with the subagent's model | holds with change | The `context` hook ran for the child session with `model {id: "code", providerID: "zygo"}`. New: the event has `agent` (`zygo-code`) and `sessionID`, which the 1.x input did not show | `result.json` H; `plugin-hooks.json` "session.context (child session)" |
| SP1 a detached sync child with the user's SSH agent | not run | It needs private GitHub repositories and the user's credentials. Observed only: `node:child_process` works in a V2 plugin, in `setup` and in a hook | `result.json` C |
| PW11 (tmux; the live runs name OpenCode) | not run | The premise is about tmux, not about OpenCode | none |
| AU3 | not run | `docs/premises.md` has no row with this id | none |

## 2. Answers

### A. Config delivery

Observed (`result.json` A, `timing.txt`):

1. **`--standalone`.** The client starts its own server as a child process: `opencode serve --stdio --port 0`. The server gets the client's environment. `OPENCODE_CONFIG_CONTENT` applied (the request had the inline header and model). `OPENCODE_CONFIG_DIR` applied (the plugin of that folder ran). After `opencode run --standalone` ended, no process of the run was left.
2. **Private server.** `opencode serve --port 0 --hostname 127.0.0.1` prints `server listening on http://127.0.0.1:<port>` and `server password <generated>` on stdout. A client without `OPENCODE_PASSWORD` gets "Server at ... requires a password; set OPENCODE_PASSWORD". With `--server <url>` and the password, the config and the environment of the **server** apply. The client had another `OPENCODE_CONFIG_CONTENT` (header value `client-env`) and another environment mark: no request had the client's header, and the plugin and the MCP server saw the server's mark.
3. **Private server, late load.** Before the first prompt, `GET /api/agent` gave no agents and `GET /api/mcp` gave no servers. After the first prompt both were complete. The plugin `setup` ran at the first prompt, not at server start.
4. **Exit.** SIGTERM to the private server: gone in 0.1 to 0.2 s, no process left. SIGTERM to the TUI with `--standalone`: TUI, server and MCP servers gone. SIGKILL to the TUI with `--standalone`: 5 s later no process of the run was left.
5. **Times on this machine** (one machine, a mock endpoint): private server start to "server listening" 0.4 to 0.7 s; `run --standalone` with one prompt, start to exit, 1.6 to 2.2 s; TUI `--standalone` to the prompt box 0.7 to 0.9 s. One command in the manual tests, the first OpenCode command in a new `HOME`, took 11 s; the script did not show this again and the cause is not known.
6. **Port.** `--port 0` gives a free port. While the TUI ran with `--standalone`, its processes had one listening TCP socket (`ss -ltnp`).

Inferred: the shared background service ignores the client's `OPENCODE_CONFIG_CONTENT` and `OPENCODE_CONFIG_DIR` for the same reason as the private server in item 2 (the config belongs to the server process). This run did not connect to the shared service, so upstream issue anomalyco/opencode#58141 is not tested here.

For a launch per session, both ways are usable. `--standalone` has less to manage: no port, no password, and the server ends with the client. A private `serve` needs the password and its own stop, and its lists are not complete before the first prompt.

### B. Config shape

Observed (`result.json` B, `debug-config.json`, `inline-config.json`, `api/`):

1. **The V1 shape that zygo writes today works on 2.4.3.** `provider.zygo` with `npm: "@ai-sdk/anthropic"` became package `@opencode/ai/providers/anthropic` (no download in the run). `options.baseURL` reached the endpoint (`POST /v1/messages` on the mock). `options.apiKey` as `{file:...}` was read (POC1). `options.headers` reached the endpoint (`x-zygo-session`). `models.*.limit` applied (`max_tokens` 4000; `limit.context` 333333). `model` applied. `small_model` applied to the title request (model `read`). `agent.*` applied: `mode`, `prompt` (shown as `system`), `model`, `steps`, `permission.edit` (the request of an agent with `edit: deny` has no `edit` and no `write` tool). `default_agent: "plan"` showed in the TUI ("Plan · lead zygo"). `mcp.zygo` with a local command started. `command` entries are listed and expand.
2. **In-memory conversion.** `opencode debug config` shows each source in V2 names: `providers`, `agents`, `permissions`, `policies`, `mcp.servers`, `commands`. `enabled_providers` and `disabled_providers` become `policies` with action `provider.use`.
3. **Native V2 shape works too** (`inline-config-native.json`): `providers.zygo` with `package`, `settings`, `headers`; `agents` with `system` and `permissions`; `agents.title.model`; `policies`; `mcp.servers` with `codemode` and `protocol`; `commands`; `plugins` with an absolute folder path. The request had the header, the model, the session key, and no `edit` or `write` tool.
4. **Precedence.** Order of the sources in `debug config`: `<OPENCODE_CONFIG_DIR>/opencode.json`, the folder `OPENCODE_CONFIG_DIR`, the project `.opencode/opencode.json`, the folder `.opencode`, then the inline document. The inline value won for each single value that the script set in more than one layer. The edit rules of the agent `build` were, in order: allow (config folder file), ask (project), deny (inline), deny (inline agent); the request had no edit tool.
5. **The user config is not read under `OPENCODE_CONFIG_DIR`.** With the variable set, `~/.config/opencode/opencode.json` is not a source: no header, no model, no MCP server of that file showed. Without the variable, the file and its folder are the first two sources.
6. **Headers that OpenCode adds to each model request:** `x-opencode-session-id`, `x-opencode-session`, `x-session-id`, `x-session-affinity`, `x-opencode-project`, `x-opencode-client`, `user-agent: opencode/latest/2.4.3/cli`; a request of a child session also has `x-opencode-parent-session-id` and `x-parent-session-id`.

Not run: the system config (`/etc/opencode/opencode.json(c)`) and the managed config need administrator rights. Inferred from the OpenCode documentation (https://opencode.ai/docs/migrate-v1/) and from the load order in the executable: these two rank above the inline config, and their `policies` rank above all other policies.

### C. Plugin

Observed (`result.json` C, `plugin-hooks.json`, `events.json`, `scripts/premises/opencode/zygo-probe-v2/index.js`):

A folder `<OPENCODE_CONFIG_DIR>/plugins/<name>/` with one file `index.js` loads. The file has `import { Plugin } from "@opencode/plugin"` and `export default Plugin.define({ id, async setup(ctx) { ... } })`. The import resolved with no `package.json` and no `node_modules`. A plugin named by an absolute folder path in the `plugins` config key also loads. The 1.x file plugin fails with "Plugin must export a default definition with an id and an effect or setup function"; the TUI shows "Plugin failed" and the other plugins still run.

| 1.x hook that zygo uses | V2 function | Observed on 2.4.3 |
|---|---|---|
| `tool.execute.before` (a throw denies) | `ctx.tool.hook("execute.before", fn)` | Event keys: `tool`, `input`, `sessionID`, `id` (the call id; was `callID`), `messageID`, `agent`, `codemode`, `info`. Tool names: `shell` (was `bash`), `subagent` (was `task`), `execute`, and MCP tools as `<server>_<tool>`. **Deny: `throw new Error(reason)`.** The model gets a `tool_result` with `is_error` and the text `{"error":{"type":"unknown","message":"<reason>"},"content":[]}`; the tool does not run; `execute.after` is not called. A second way: `ctx.permission.hook("evaluate", fn)` with `event.effect = "deny"` and `event.message`; the error type is then `permission.rejected`, and `execute.after` is called with status `error`. The hook can also replace `event.input` |
| `tool.execute.after` (`output.output = text`) | `ctx.tool.hook("execute.after", fn)` | Event keys as before plus `status` (`completed` or `error`) and `result`. For `shell`, `result` has `output` (`exitCode`, `wallTimeSeconds`, `output`), `content` (a list of text parts) and `metadata`. **Replace: `event.result = {...event.result, content: "new text"}`**; the model got the new text |
| `experimental.chat.system.transform` (`output.system.push(text)`) | `ctx.session.hook("context", fn)` | Event keys: `sessionID`, `agent`, `model` (`id`, `providerID`, `variant`), `system`, `messages`, `tools`, `options`. **Add: `event.system.push({type: "text", text})`**; the text is the last system block of each main request. The hook is not called for a title request or a compaction request |
| `chat.message` (push a synthetic text part with a `prt_` id) | `ctx.session.hook("prompt", fn)` | Event keys: `sessionID`, `messageID`, `prompt` (`text`, `files`), `delivery`, `metadata`. **There is no parts list and no part id.** Three ways gave the model a line: (1) add to `event.prompt.text`: the line is saved as user text; (2) `ctx.session.synthetic({sessionID, text, description})` from the hook: a saved message of type `synthetic`, with a server-made `msg_` id, that the model gets as one more user message before the prompt; (3) in the `context` hook, push a text block to the last user message: in that request only, not saved. The hook also runs for the prompt of a child session |
| `experimental.session.compacting` (`output.context.push(text)`) | `ctx.session.hook("compaction", fn)` | Event keys as `context`. One call per compaction. `event.system.push(...)` put the text in the compaction request. There is no `output.context`. The compaction request uses the main model with the full system text and the tool list; the reply must use OpenCode's summary template, or the compaction fails ("Compaction summary did not match the required template") |
| (title request) | `ctx.session.hook("title", fn)` | The title request has its own hook (keys `sessionID`, `model`, `system`, `messages`, `options`); text pushed to `event.system` reached the title request. The `context` hook text is not in a title request |
| `event` (`session.created`, `session.status`, `session.idle`, `session.deleted`; `properties.info.parentID`) | `for await (const e of ctx.event.subscribe({signal}))` | An event is `{id, type, created, data, location, durable}`. There is no `properties`. `session.created` has `data.sessionID`, and for a child `data.parentID`, `data.agent`, `data.model`, `data.title`. Busy: `session.execution.started` (`data.sessionID`). Idle: `session.execution.succeeded`. Not seen in the run: `session.status`, `session.idle`, `session.updated`, `session.deleted`. Tool events: `session.tool.called`, `session.tool.success`, `session.tool.failed` (`data.id`, `data.executed`) |

More observed results:

- `node:child_process` works in `setup` and in a hook (`spawnSync("/bin/echo")`, status 0). The plugin runs in the server process and has the server's environment.
- **Load order.** A `setup` that waits 6 s: `opencode run --standalone` waited; the prompt hook ran after `setup` ended, the first request had the context text and the first tool call went through the hooks. In the TUI, the plugin got `session.created` before the first prompt hook. With `opencode run` as the first client of a server, the plugin did not get `session.created` of that first session in the manual tests (the session was made before the plugin loaded); the prompt hook still ran.
- **Subagent order** (`event-order-subagent.txt`): `execute.before` for `subagent` in the parent, then the child's prompt hook, `execute.after` in the parent (the result has `status: "running"`) and the child's `session.created`; the child's `session.execution.succeeded` comes later, and the parent then gets a request with `<background-result kind="subagent" ...>` as a new user message. The order of events of two sessions that run at the same time is not the same in each run.

### D. MCP

Observed (`result.json` D, `mcp-log.jsonl`, `api/mcp.json`):

1. A local server of the inline `mcp.zygo` entry registers; `GET /api/mcp` shows `connected` after the first prompt.
2. **Premise P5 tool names.** Default: the tools are not in the request tool list. The system text lists `tools.zygo.probe_tool(...)` for the `execute` tool ("Code Mode"). A call by the name `zygo_probe_tool` still runs, with a `<tool-repair>` note before the reply. In the plugin hooks and in the permission check the tool name is `zygo_probe_tool` in both cases. With `codemode: false` on the entry, `zygo_probe_tool` and `zygo_result_view` are in the request tool list and a direct call gives the plain reply.
3. **Protocol.** Default: OpenCode first sends `server/discover` with protocol version `2026-07-28`; the probe server answers "not found"; OpenCode then sends `initialize` with `2025-11-25`. With `protocol: "legacy"` on the entry, OpenCode sends only `initialize` with `2025-11-25`. `clientInfo` is `{name: "opencode", version: "2.4.3"}`.
4. Each `tools/call` has the session id in `_meta["ai.opencode/sessionID"]`.
5. The MCP server process has the environment of the OpenCode server.

### E. Command line

Observed (`fixtures/opencode-v2/help/`, `result.json` E):

- Root (the TUI): `--standalone`, `--server`, `--auto`, `--continue`/`-c`, `--session`/`-s`, `--prompt`, and a directory argument. `opencode -m ...` and `opencode --agent ...` end with "Unrecognized flag".
- **Model and agent for the TUI:** the config keys `model` and `default_agent`. The TUI showed "Plan · lead zygo" for `model: "zygo/lead"` and `default_agent: "plan"`. `run` and `mini` have `--model`/`-m` and `--agent`; `run -m zygo/code --agent plan` gave model `code`.
- **`--session=<id>` / `-s <id>`:** resumes an existing session. For an id that does not exist and starts with `ses`, OpenCode makes a new session **with that id** (the request had it in `x-opencode-session-id`, and `session list` shows it). An id that does not start with `ses` gives `Expected a string starting with "ses"`.
- **`--auto`:** a root flag (TUI) and a `run` flag. `mini` and the other subcommands do not list it. Effect: for an agent with `permission.bash: "ask"`, `run` without `--auto` rejects the call ("This non-interactive run cannot ask the user for permission"); with `--auto` the command ran. The TUI shows "auto" in its status line.
- `run --command` does not exist. Subcommands of 2.4.3: `upgrade`/`update`, `uninstall`, `acp`, `api`, `debug`, `auth`, `mcp`, `plugin`, `models`, `stats`, `mini`, `run`, `session`, `service`, `reload`, `machine`, `pair`, `serve`. Gone from the 1.18.16 list (`NO_AUTO`, `crates/zygo-launch/src/client/opencode/mod.rs:535`): `completion`, `attach`, `providers`, `agent`, `web`, `export`, `import`, `github`, `pr`, `plug`, `db`. New: `api`, `mini`, `service`, `reload`, `machine`, `pair`.
- `--standalone` and `--server` are flags of each subcommand that reaches a server (`run`, `mini`, `models`, `session`, `api`, `reload`, `stats`, `auth`, `machine`, `debug config`, `debug agents`, `mcp list`, `plugin list`).

### F. Sessions

Observed (`result.json` F, `api/session-child.json`, `api/session-list.json`):

- State is in one SQLite file, `XDG_DATA_HOME/opencode/opencode.db`. Table `session_v2` has the columns `id`, `parent_id`, `agent`, `model`, `title`, `time_busy`, `time_idle`, `idle_outcome` and more; the child session of the run has a value in `parent_id`.
- **Ways for zygo to learn the session id:** (1) zygo gives the id itself with `--session=ses_<...>`; (2) each plugin hook event has `sessionID`; (3) each model request has the header `x-opencode-session-id`, so the proxy sees it; (4) the `shell` tool sets `OPENCODE_SESSION_ID` in the command's environment (the value was the session id); (5) each MCP `tools/call` has it in `_meta`; (6) `opencode session list --format json` (keys `id`, `title`, `directory`, `projectId`, `created`, `updated`).
- **Parent and child:** `session.created` with `data.parentID`; the request headers `x-opencode-parent-session-id` and `x-parent-session-id` on each request of a child; `GET /api/session/<id>` gives `parentID`, `agent`, `model`. `opencode session list` shows top sessions only.

### G. Skills, agents and commands as files

Observed (`result.json` G): `<config dir>/skills/<name>/SKILL.md` is listed and named in the request. `<config dir>/agents/<name>.md` (V1 frontmatter `description`, `mode`) is listed with its body as `system`, and named in the request. `<config dir>/commands/<name>.md` is listed and expands with its arguments.

### H. The other OpenCode rows

See the table in section 1: PW4, PW9, PM2, PM3, PO3, PO4, ST3, ST4, SP1, and the turn cap of Q2.

## 3. Results that do not agree with the desk research

1. **`OPENCODE_CONFIG_DIR` is not one more folder. It takes the place of the user config folder.** OpenCode 2.4.3 does not read `~/.config/opencode/opencode.json` when the variable is set.
2. **MCP tools are not `<server>_<tool>` in the request by default.** They are behind the `execute` tool (Code Mode). `codemode: false` gives the 1.x names.
3. **A project config can disable the zygo provider** (POC2 fails).
4. **A private server needs a password.** `serve` makes one and prints it; the client needs `OPENCODE_PASSWORD`.
5. **The server API gives the provider key in clear** to each client that has the server password.
6. **An unknown `--session` id is not an error.** OpenCode makes the session with that id.
7. **`opencode run --command` is gone.** The desk research named only the TUI flags `-m` and `--agent`.
8. **There is a `title` session hook**, and the `context` hook does not run for title and compaction requests.
9. **Events have `data`, not `properties`**, and there is no `session.status` or `session.idle`.
10. **A subagent runs in the background.** The `subagent` tool returns before the child ends.

Results that agree: V1 plugins do not run; `Plugin.define({id, setup(ctx)})` with `ctx.tool.hook`, `ctx.event.subscribe` and `ctx.session.hook`; the V1 config fields are converted in memory; the TUI has no `-m` and no `--agent`, and `run` and `mini` have them; a server ignores the config environment of its client.

## 4. Consequences for the spec

For P5-34 (launch with a private server):

1. `--standalone` gives the per-session config and leaves no process. It is a root flag for the TUI and a flag of `run` and `mini`.
2. Each OpenCode subcommand that zygo passes through and that reaches a server (`models`, `session`, `mcp list`, `debug config`, `api`, and others) also needs `--standalone` or `--server`; without it the command talks to the shared service, which does not have zygo's config. The spec must decide what zygo does for these subcommands.
3. With a private `serve`, zygo must hold the password and stop the server. The password goes to the client in `OPENCODE_PASSWORD`.
4. `OPENCODE_CONFIG_DIR` hides the user's `~/.config/opencode/` (config file, and by inference its `agents/`, `skills/`, `plugins/` and `commands/`; only the config file was tested). The spec must decide if zygo copies or links the user's content into its folder.
5. The server API gives the session key in clear. With `--standalone` the server has a listening TCP socket; the spec must state who can reach it (open question 2).

For P5-35 (V2 plugin):

1. The plugin is a folder `plugins/zygo/index.js` in zygo's config folder. zygo must not write the 1.x file `plugins/zygo.js`: it fails and the TUI shows the failure.
2. The mapping is the table in section C. Deny stays "throw an error with the reason".
3. The mail line (M§7.2) has no direct equivalent: there are no message parts. The spec must select one of the three ways in section C.
4. The member events must change: `data.parentID` on `session.created`; busy is `session.execution.started`; idle is `session.execution.succeeded` (and, by the names in the executable, `session.execution.failed` and `session.execution.interrupted`; `failed` was seen in the manual tests, `interrupted` was not tested). `task` becomes `subagent`. The call id is `event.id`.
5. A child runs in the background, so the parent's turn can end before the child ends, and the parent starts again when the child's result comes. The turn rules of the member code (AU27) assume that a child ends in the parent's turn; the spec must give new rules.
6. The session-text hook can now tell the agent and the session: the `context` event has `agent` and `sessionID`.
7. The title request has its own hook. The spec must say if zygo adds text there.
8. The same change applies to the `opencode/plugin.js` file of a delivered §15 plugin.

For P5-36 (command line):

1. Flag table for the root, `run` and `mini`: see E and `fixtures/opencode-v2/help/`. The TUI takes no `-m` and no `--agent`; zygo's picked model and agent for the TUI go into the config (`model`, `default_agent`).
2. `--auto` goes first for the TUI and after `run`; no other subcommand takes it.
3. The subcommand list of `NO_AUTO` changes (see E).
4. zygo can give the session id itself (`--session=ses_...`), which removes the need to learn it after the start.
5. `run --command` is gone.

For P5-37 (config shape):

1. Both shapes work on 2.4.3. The V1 shape needs no change today; the published schema marks 8 of its keys deprecated.
2. The spec must decide on Code Mode for `mcp.zygo`. Default: the model sees no `zygo_*` tool in the request and calls `execute`. `codemode: false` keeps the 1.x names in the request. The key is accepted in both shapes (the V1 `mcp` entry schema in the executable has `codemode`; tested only in the V2 shape).
3. `protocol: "legacy"` on the entry removes the `server/discover` probe (V2 shape; tested).
4. The preflight must read the project config for a provider disable of `zygo` (`disabled_providers`, and by inference `policies` with `provider.use`). The user config needs no preflight while `OPENCODE_CONFIG_DIR` is set. The system and managed configs are not tested.
5. zygo can also deliver config as `<OPENCODE_CONFIG_DIR>/opencode.json`; it ranks below the project config, so the inline config is still necessary for the keys zygo must own.

For P5-38 (minimum version):

1. The pin of this run is 2.4.3.
2. The rows of `docs/premises.md` to record again at that time: P4, P5, Q2, Q7, POC1, POC2, PW4, PW9, PM2, PM3, PO3, PO4, ST3, ST4, SP1, and the OpenCode notes of PW11.

For the proxy (not a P5 row): each model request has `x-opencode-session-id`, and a child request has `x-opencode-parent-session-id`.

## 5. Open questions

1. Does the shared background service ignore the client's config environment in the same way as a private server? Not tested (the run must not touch the user's service).
2. Who can connect to the TCP socket of a `--standalone` server, and does it need a password? Not tested.
3. System config and managed config against the inline config: not tested (administrator rights).
4. Does `OPENCODE_CONFIG_DIR` also hide the user's `agents/`, `skills/`, `plugins/`, `commands/` and the TUI file `cli.json` of `~/.config/opencode/`? Only the config file was tested.
5. `session.deleted`, `session.execution.failed` and `session.execution.interrupted`: names from the executable; the script did not make these events.
6. A signal in the middle of a turn, and a signal to a zygo launcher in front of OpenCode (PW9 limits): not tested.
7. Tool output above OpenCode's cut limit (PO4): not tested.
8. An environment key, a stored login and an OAuth login with `enabled_providers` (POC2 part 1): not tested.
9. Does Code Mode change what the zygo proxy must do for tool names (trim, result shaping, the `compact` tool of A-17)? A design question for the spec.
10. macOS and Windows: this run is Linux only.
