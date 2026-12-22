# The `claude` provider (Claude subscription login)

The `claude` provider runs a Claude Code role on your claude.ai subscription login. A role that you pin to it sends its requests with the login that Claude Code stored with `/login`. Redaction, the result store, the soft context window, cache handling, hooks, MCP tools, plugins, work units and the session text still apply (spec §12.1). Role routing applies too: one session can send one role to the `claude` provider and another role to a provider with a key.

`zygo claude --passthrough` is removed. It exits 2: `zygo claude: --passthrough is removed; pin roles to the claude provider: [role.<name>] model = "<model>@claude" (zygo config check names each role)`. The loadout pane key `passthrough` is an error of `zygo config check`.

## Risk and local mode only

The vendor's consumer terms restrict routing subscription credentials through third-party software. Your own account carries that risk.

The `claude` provider works in local mode only. The login goes from Claude Code to the in-process proxy on loopback, and from there to the vendor. It never passes through a shared server. `zygo config check` and `zygo serve` refuse a config with a `claude` or `codex` provider: "subscription providers are local only". A server refuses a login-mode session with `403 zygo_subscription_local_only`.

## The pin form

The built-in config has the provider `[provider.claude]` with `kind = "claude"`. Each built-in Claude model lists the `anthropic` route first and the `claude` route second. The built-in roles are not pinned, so a role goes to the `anthropic` provider until you pin it.

A pin is `<model>@<provider>`. It makes the pinned route the only candidate for that role. You can pin a role in three places:

```toml
[role.lead]
model = "claude-opus-5-5@claude"          # your config

[profile.sub]
overrides = { lead = "claude-opus-5-5@claude", code = "claude-sonnet-5-5@claude" }
```

- `[role.<name>] model` in your config.
- A profile's `overrides`.
- `--model <model>@claude` at launch.

`zygo config check` refuses a pin to an unknown provider and a pin to a provider that the model has no route for.

## Login mode and key mode

At launch, zygo resolves each effective role of the session: the main role, the four model rows, the subagent model and the custom roles. The profile applies first.

- **Login mode.** The first usable candidate of at least one role is a `claude` provider. Claude Code keeps its own login. zygo writes `ANTHROPIC_BASE_URL`, the hint headers, `X-Zygo-Token: <session token>` in `ANTHROPIC_CUSTOM_HEADERS`, the model rows, `availableModels`, `modelPicker` and the `model` of each generated subagent. zygo does not write `apiKeyHelper`, `DISABLE_LOGIN_COMMAND` or `DISABLE_LOGOUT_COMMAND`.
- **Key mode.** No role resolves first to a `claude` provider. zygo writes `apiKeyHelper`, and the proxy calls each provider with zygo's keys. This is the normal launch.

Role names work in both modes: Claude Code sends `lead`, `/model code` and a subagent's `model = "read"` unchanged, and the proxy resolves them.

Login mode refuses these launches with exit 2:

- `--bare`: "login mode does not work with --bare: bare mode reads only API keys".
- `CLAUDE_CODE_SIMPLE` on in the agent's environment: "login mode does not work with CLAUDE_CODE_SIMPLE: bare mode reads only API keys".
- A system-level managed settings file that sets `apiKeyHelper` or an API key: "login mode needs your claude.ai login; a managed setting replaces it".

OpenCode sends no Claude login. A role pinned to `claude` in an OpenCode session stops the launch with exit 2: "`<role>` is pinned to claude, which needs Claude Code". An unpinned `claude` route in that session is dropped, as a candidate with a missing key is.

The status line shows the main role's provider when its kind is `claude` or `codex`.

## Credential type

| Type | Agent | Upstream host | Forwarded credential (allowlist) |
|---|---|---|---|
| `claude-ai` | Claude Code | `api.anthropic.com` | `Authorization: Bearer sk-ant-oat…` only |

The proxy reads this row; it holds no other values for the type. zygo never reads, stores or renews a Claude login. Claude Code keeps and renews it.

## Proxy behaviour

- **Identity.** On `/anthropic/*`, when the `X-Zygo-Token` header is present, it carries the session token, with `X-Zygo-Session`. The session must be a login-mode session. `Authorization` is not read as identity. An invalid or empty token gives `401 zygo_session_token_invalid` "invalid session token; relaunch zygo claude". Without `X-Zygo-Token`, the request identifies itself with the session token of key mode.
- **Model.** Role resolution runs for every session. A pinned role has one candidate: its pinned route. An unpinned role has its routes in config order.
- **Login check.** The `claude` provider takes the login from the request. The request must carry exactly one `Authorization` header and no `x-api-key`. Its value is `Bearer`, one space and one token that starts with `sk-ant-oat`, with more after the prefix and no space or comma. Only a client whose descriptor names the `claude-ai` row sends one (Claude Code). When the login is not there, a pinned `claude` route gives `401 zygo_claude_no_login` "the claude provider needs a claude.ai login (/login)", and nothing is sent upstream. An unpinned `claude` route is dropped, and the next candidate is tried.
- **Upstream.** The login is sent only to `api.anthropic.com` on port 443; the same host on another port does not get it. Every other route gets no login: the proxy removes it. `enabled = false` on the provider drops it, and `require_zdr` still applies.
- **Headers.** The client's `Authorization` and `anthropic-beta` are forwarded unchanged. A `forward_headers` list of the provider does not remove them. No `x-api-key` is added. Every `x-zygo-*` and `x-claude-code-*` header is removed.
- **Usage.** The usage row records the tokens, the role, the provider name `claude` and a cost estimate of 0. The `passthrough` column is 1 for a row on a subscription provider. The login is never logged or stored.

## Error codes

| Status and code | When |
|---|---|
| `401 zygo_session_token_invalid` | `X-Zygo-Token` is present, but it is empty or names no live login-mode session. |
| `401 zygo_claude_no_login` | A role pinned to `claude` and the request has no claude.ai login on the allowlist. |
| `403 zygo_subscription_local_only` | A server gets a login-mode session. |
| `503 zygo_auth_missing` | Each candidate was dropped, and a login provider among them has no login: "no login for provider `<p>`; run zygo auth `<p>` add". |
| `503 zygo_auth_refresh_failed` | zygo could not renew the login of a `codex` provider. The message has the vendor's error code and no token. |

`zygo_passthrough_token_invalid`, `zygo_passthrough_no_login` and `zygo_passthrough_local_only` no longer exist.

## Limits

- Claude Code reads the session token (in `ANTHROPIC_CUSTOM_HEADERS`) once at start. The session has no idle expiry: its token stays valid while its launcher runs.
- A login token in the environment (`CLAUDE_CODE_OAUTH_TOKEN`) is removed by the denylist and is not supported. Use `/login`.

## Antigravity (`zygo agy`)

`zygo agy` starts in **native mode** by default: no proxy, no `AGY_*` gateway variables, and native Gemini models. zygo never reads Antigravity's login store, and a Google login never goes through the proxy.

Only an explicit profile (`--profile <name>` or a loadout pane `profile`) enables **proxy mode** through the local in-process proxy on `/genai`. Proxy mode requires a passing gateway proof (`agy models` hitting `/genai/v1beta/models`) and refuses `--server`, `[server] url`, and `agy --server`. Roles pinned to a `claude` login provider are refused for `agy` in proxy mode. Conversations keep the mode that made them (`--continue` is refused when mode cannot be determined before launch).

## A pool of logins for workspace members

A pool is a folder in user config whose subdirectories are Claude Code config directories, each with its own login. A workspace member that takes a directory from the pool runs on the login of its directory: each of its roles whose model has a `claude` route is pinned to `claude`.

```toml
[workspace]
pool = "~/.claude-interns"   # user config only; `~` expands as for --config-dir; must be absolute after that
```

Each entry of the pool folder whose name does not start with `.` and that is a directory (links followed) is one config directory. Run `/login` once in each, for example with `CLAUDE_CONFIG_DIR=~/.claude-interns/<name> claude`.

- **Which members.** A `claude-code` pane with `pool = true`, in `.zygo/workspace.toml` ([workspace-files.md](workspace-files.md)) or in a user loadout. Defining the pool is your consent to the `claude` provider for these members; there is no other key. A member without `pool = true` is a normal zygo member: it runs on the pins of your config. With no pool configured, `pool = true` has no effect. OpenCode has no pool: `pool` on an `opencode` pane is invalid, and `zygo config check` also refuses `pool` together with `config_dir`.
- **Assignment.** At a fresh build (`zygo up` of a new workspace, or `zygo up --reset`), the pool members in name order (members with no name after them, in pane order) take the directories in name order, in turn: with directories `alice` and `bob`, members `ana`, `ben` and `cy` get `alice`, `bob`, `alice`. Each member saves its directory and that it is a pool member, so a resume or a restore keeps them, even after the pool changes or is removed. The next `zygo up --reset` assigns again.
- **Shown to you.** `zygo up` prints, once per fresh build: `zygo: ana, ben pinned to claude on pool /home/me/.claude-interns; profile rust of ana does not apply to a pool member` (a member with no name is `pane <n>`). `zygo workspace approve` shows the same text in its summary, or the refusal of a pool that `zygo up` would refuse because its path cannot be expanded or `[server] url` is set, ending `; zygo up starts nothing`. A pool that you set after the approval is not in that summary; the pool members still run on it.
- **Profiles.** A profile, from any source, does not apply to a pool member. The launch prints `zygo: profile <n> does not apply to a pool member`.
- **Local mode only.** With `[server] url` set, `zygo up` refuses a plan with a pool member.
- **Refusals.** When the plan has a pool member and the pool does not work, `zygo up` exits 1 and starts nothing: `zygo: pool <dir>: <reason>; nothing started`. When the `pool` path cannot be expanded, `<reason>` is `must be absolute after ~ expansion` or `no home directory`, and `<dir>` is the `pool` text as your config writes it (for example `zygo: pool rel/pool: must be absolute after ~ expansion; nothing started`). Else `<dir>` is the expanded path, and `<reason>` is `a pool member is local mode only, and [server] url is set`, `not a directory`, `no subdirectory`, `not readable (<kind>)` or `a directory name is not UTF-8`. A plan with no pool member does not read the pool.
- **`zygo doctor`.** `pool: <dir>: <k> directories`, or `pool: <dir>: <reason>`. With fewer directories than members, one line per shared directory for the loadout that `zygo up` would choose, for example `pool: /home/me/.claude-interns/alice is shared by ana, ben`.
- **What zygo reads.** zygo reads the names and types of the pool's entries only, and sets `CLAUDE_CONFIG_DIR` for the member. As for any config directory, the launch check reads its `settings.json`: a credential key or a provider switch there stops that member's launch.
