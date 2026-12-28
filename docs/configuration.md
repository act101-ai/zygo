# zygo Configuration & CLI Reference

This document is the user-facing reference for configuring `zygo` and using its CLI commands.

## Configuration Layers

`zygo` merges configuration from lowest to highest precedence:

1. **Built-in defaults** — shipped inside the `zygo` binary (catalog, default roles, built-in marketplace).
2. **Team config** — served from `[server] url` in serve mode. Team policy locks (e.g., `redaction.secrets = true`, `guards.min_level`) cannot be weakened by lower or higher layers.
3. **User config** — `~/.config/zygo/config.toml` (override with `ZYGO_CONFIG`).
4. **Repository config** — `.zygo.toml` in the repository root (guard levels, work-item hints, limits; cannot set providers, keys, or loadouts).
5. **Profile** — `[profile.<name>]` in user config, or approved `.zygo/profiles/<name>.toml`.
6. **Loadout pane** — `[[loadout.<name>.window.pane]]` settings in user config, or approved `.zygo/workspace.toml`.
7. **Launch flags** — CLI flags passed to `zygo claude` or `zygo opencode`.
8. **Session overrides** — runtime changes made with `zygo <verb>` or `/zygo:<verb>`.

Inspect the merged configuration and every key's source layer with:

```sh
zygo config show                  # all keys with source layer comments
zygo config show --layer user     # keys set in user config only
zygo config show --json           # machine-readable JSON output
zygo config check                 # validate configuration and workspace files
```

---

## Key Configuration Sections

### Providers & Credentials (`[provider.<name>]`)

Built-in providers (`anthropic`, `openai`, `claude`, `codex`) default to environment variables or vendor logins. To store an API key in your OS keychain instead of an environment variable:

```toml
[provider.anthropic]
key = "keychain:anthropic"
```

Then store the key securely with:

```sh
zygo auth anthropic add
zygo auth list
```

### Roles & Model Profiles (`[role.<name>]`, `[profile.<name>]`)

```toml
[user]
default_profile = "balanced"

[role.lead]
model = "claude-opus-5-5"

[profile.balanced]
overrides = { read = "claude-haiku-4-5", code = "claude-sonnet-4-6" }
```

Inspect active catalog models, context windows, prices, and role mappings:

```sh
zygo models
zygo models --profile balanced
zygo models --json
```

### Features, Guards, Results & Redaction

```toml
[features]
results = true
work_units = true
compact_tool = true

[features.redaction]
secrets = true      # inline DLP (fail-closed)
content = false     # optional content redaction

[results]
trim_threshold_bytes = 8192
shape = true

[guards]
claims = "notify"   # off | monitor | notify | enforce

[limits]
subagent_max_turns = 20
max_members = 8
```

### Status Line (`[statusline]`)

```toml
[statusline]
icons = "nerd"      # auto | nerd | plain
line2 = true

[learn]
capture = false     # opt-in live 0600 friction capture (also [profile.<name>].learn_capture and pane learn_capture)
```

### Workspaces, Loadouts & Mail (`[workspace]`, `[loadout.<name>]`, `[mail]`, `[restore]`)

```toml
[workspace]
auto_tmux = true    # start zygo claude/agy/opencode in tmux (also team config, .zygo.toml and [profile.<name>].auto_tmux)
default_loadout = "solo"
drain_timeout = "10m"

[loadout.pair]
slice = "zygo-work.slice"   # optional systemd slice unit (Linux only)

[[loadout.pair.window]]
name = "dev"
layout = "even-horizontal"

[[loadout.pair.window.pane]]
kind = "claude-code"
name = "lead"
job = "orchestrator"

[[loadout.pair.window.pane]]
kind = "opencode"
name = "worker"
job = "worker"
cwd = "branch:feature"

[mail]
keep = "30d"
max_unread = 500
wake_gap = "30s"

[restore]
terminal = "kitty"          # konsole | gnome-terminal | kitty | wezterm | iterm2 | none
```

See [docs/workspace-files.md](workspace-files.md) for repository-defined `.zygo/workspace.toml` and `.zygo/profiles/`.

---

## CLI Command Reference

### Setup & Diagnostics
- `zygo init [--non-interactive] [--yes]` — check environment (agents, tmux, icons, credentials) and write a starter `config.toml`.
- `zygo doctor [--json] [--strict]` — verify agents, `act-lite`, tmux, credentials, server, plugins, icons, and preview (`--strict` exits 1 on any `fail:`).
- `zygo status [--json]` — show mode, profile, work item, repo policy, and live session stats.
- `zygo models [--profile <name>] [--json]` — list catalog models, providers, context windows, prices, and role mappings.
- `zygo completions <bash|zsh|fish|powershell>` — print shell completion script to stdout.
- `zygo gc [--dry-run] [--json]` — prune stale `.cwasm` plugin caches, orphaned temp dirs, expired tool results, stale `learn`/`learn-state` captures, and `VACUUM` `usage.db`.
- `zygo update [--check] [--version <v>]` — check for or install a new zygo release.

### Launching Agents
- `zygo claude [flags] [-- <claude-args>...]` — launch Claude Code through zygo (`--learn-capture <on|off>` overrides `learn.capture`).
- `zygo opencode [flags] [-- <opencode-args>...]` — launch OpenCode through zygo (`--learn-capture <on|off>` overrides `learn.capture`).
- `zygo agy [flags] [-- <agy-args>...]` — launch Antigravity. Default launch is native (no proxy, native Gemini models); `[user] default_profile` and `[user] transport = "proxy"` alone do not turn the proxy on. Only an explicit `--profile <name>` or a loadout pane `profile` turns on proxy mode (local proxy only; `--server`, `[server] url`, and pane `transport = "local-only"` with `profile` are refused).
- `--tmux`, `--no-tmux` on `zygo claude`, `zygo agy` and `zygo opencode` — override `auto_tmux` for one launch; `--tmux` exits 1 when tmux cannot be used.
- `zygo serve [--listen <addr>] [--tls-cert <path> --tls-key <path>]` — run zygo proxy in team server mode.

### Workspaces, Mail & Recovery
- `zygo up [--loadout <name>] [--reset] [--no-attach] [--all]` — start or restore a tmux workspace.
- `zygo down [--now] [--timeout <dur>] [--wait] [--all]` — gracefully drain, snapshot, and stop a workspace.
- `zygo ls [--json]` (alias: `zygo list`) — list known workspaces.
- `zygo attach [<name>]` — attach to a running workspace.
- `zygo workspace [approve]` — inspect workspace members or approve `.zygo/` repository files.
- `zygo mail <send|ls|read|ack|sync|clear|...>` — workspace mailbox messaging and git branch sync.
- `zygo restore [--all | <session>... | --discard <session>...] [--terminal <prog>] [--json]` — list, discard, or resume crashed/disconnected sessions.
- `zygo session <pid|folder>` — locate a live or restorable session by PID or directory.
- `zygo loadout <list|show>` — inspect configured loadouts.
- `zygo ws <forget|forget-pane>` — remove saved workspace or pane state.

### Plugins, Credentials, Config & Usage
- `zygo auth <provider> add|list|status|rm` / `zygo auth list` — manage provider API keys and vendor logins.
- `zygo config show [--layer <name>] [--json]` / `zygo config check` — inspect or validate configuration.
- `zygo plugins [list|ls [--json] | sync | enable|disable|approve <m>:<p> | check <dir>]` — manage and validate plugins.
- `zygo marketplace <add|list|ls|update|remove>` — manage plugin marketplaces.
- `zygo profile [<name>|none | list|ls | show <name> | use <name>]` — inspect or switch default model profile.
- `zygo usage [--session <id> | --since <date>] [--daily] [--sync] [--modules] [--plugins] [--json]` — view token, cost, savings, daily rollups, module, and plugin usage.
- `zygo learn [--all] [--since <date>] [--min-occurrences <n>] [--output <path>] [--json]` / `clear` / `capture [on|off|reset] [--save]` — scan local transcripts and `0600` friction captures into secret-redacted rules, clear captures, or switch live capture.
- `zygo work [<id>|clear | report]` — manage current work item and view work-unit reports.
- `zygo decision <new|ls|show|deps|check>` — manage architecture/work decision records.
- `zygo help [<verb>]` — show all verbs with current values and scopes.
