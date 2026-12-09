# zygo: providers, auth kinds and subscription logins — design

**Status:** approved 2026-12-03 (D1)
**Date:** 2026-12-03
**Ledger:** `docs/work/auth-providers/decisions.md` (rows `D<n>`)
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`), `docs/specs/2026-11-25-client-model-design.md` (`K§n`), `docs/specs/2026-11-24-workspace-definition-design.md` (`R§n`). `A§n` is a section of this document; `PAn` are its premises.

Each decision cites its ledger row. Rows `By operator` are the operator's decisions; rows `By author` are recommendations for the gate. Code references are `file:line` at commit `376770b6` (`main`, 2026-12-03).

This document does not plan work nodes. The operator decides later when to plan it (D2).

---

## 1. Intent

The proxy translates Anthropic Messages to the OpenAI Responses API (K§6.4). A Claude Code session can send a request to a GPT model when a provider for that model exists. Three things stop the operator from using a ChatGPT subscription that way:

- A provider credential is a fixed key (`KeyRef`: `env:` or `keychain:`, `crates/zygo-config/src/schema.rs:309-357`). A subscription login is an OAuth token that expires.
- A provider is not a named thing. Its block (`base_url`, `dialects`, `key`) is repeated inside each `[[model]]` (`crates/zygo-config/data/catalog.toml`).
- The Claude subscription is a session mode (`zygo claude --passthrough`, §12), not a provider. A passthrough session skips role resolution (`crates/zygo-proxy/src/passthrough.rs:181-235`), so it cannot send one role to Claude and another to GPT.

This design makes the provider the one abstraction (D17): a named entry with a **kind** (its auth method), a **dialect** (its API style), and an account where the kind has one. Passthrough becomes the `claude` kind, and `--passthrough` goes away (D16). A role pins a provider (D22). The ChatGPT login is the `codex` kind; the Grok login is the `grok` kind (D32, D33).

## 2. Goals

- **A-G1.** In one `zygo claude` session, a role pinned to `claude` runs on the Claude Code login and a role pinned to `codex` runs on the ChatGPT login.
- **A-G2.** Each surface of `--passthrough` has a stated replacement (A§5.8). A workspace pool member works as it does today (R§9.5).
- **A-G1b.** The same for a role pinned to `grok`, on the Grok login (D32, D33).
- **A-G3.** More than one `codex` or `grok` account and more than one Claude login, through config directories, not advertised: no README text, no help line beyond the verb list (D7).
- **A-G4.** `zygo auth <provider> <verb>` manages every credential: keys, Claude logins, ChatGPT logins (D8, D18). `zygo keys` goes away.
- **A-G5.** A token never appears in a log, a result, the usage store, a session file, `config show` or an error body.

## 3. Non-goals

- A Google provider kind (D5).
- A change of provider in the middle of a tool call (D4). A conversation that changes provider between turns loses the earlier provider's reasoning items (K§6.4.3, `reasoning_dropped:<n>`).
- zygo reading or renewing a Claude login token (D20). Claude Code keeps and renews its own login.
- The `claude`, `codex` and `grok` kinds in serve mode (D27).
- A compatibility layer for the old config form (D19).
- A `zygo codex` launcher (K§6.3).

## 4. Terms

- **Provider:** a named entry: kind, base URL, dialects, credential settings, flags. Defined once; routes refer to it by name.
- **Kind:** the provider's auth method. `api-key`, `claude`, `codex`, `grok` (A§5.1).
- **Dialect:** the provider's API style: `anthropic`, `openai` (Responses), `openai-chat`. The type exists (`zygo_core::Dialect`).
- **Route:** one way to serve a model: `{ provider, upstream_model, price }`.
- **Account:** one login. For `codex`: a `CODEX_HOME` directory, named by the provider entry. For `claude`: the `CLAUDE_CONFIG_DIR` that Claude Code launches with, chosen per session (A§5.5).
- **Pin:** a role's chosen provider: `<model>@<provider>` (D22); with the one-million window, `<model>@<provider>[1m]` (A§5.3: the suffix comes last).
- **Login mode:** a Claude Code launch that keeps Claude Code's own login (today's passthrough launch, §12.3). **Key mode:** a launch with `apiKeyHelper` (today's normal launch).

## 5. Behaviour

### 5.1 Provider kinds (D17)

| Kind | Base URL | Dialects | Credential | Local only |
|---|---|---|---|---|
| `api-key` | required | required | `key = "env:…"` or `"keychain:…"`; no key = a local endpoint. Header by dialect (`x-api-key` for `anthropic`, `authorization: Bearer` otherwise), as `crates/zygo-proxy/src/forward.rs:92-103`. | no |
| `claude` | fixed `https://api.anthropic.com` | fixed `anthropic` | the client's own login header, checked against the allowlist of the `CLAUDE_AI` row (`passthrough.rs:29-44`). Only a client whose descriptor names that credential sends one (Claude Code, `crates/zygo-core/src/client/claude_code.rs:35`). | yes |
| `codex` | fixed: the Codex backend (PA1) | fixed `openai` | the token in the account's `auth.json`; zygo renews it (A§5.6). | yes |
| `grok` | fixed: the host that PA6 finds | fixed: the dialect that PA6 finds | the token in the Grok CLI's login file in the account's directory; zygo renews it when the form allows (A§5.6a). | yes |

A kind is data plus a small trait (A§6). A later kind is a new row and a new impl. A Grok API key needs no kind: it is an `api-key` provider (built-in `xai`, `env:XAI_API_KEY`, dialects from PA6).

### 5.2 Config form (D17, D19)

```toml
[provider.anthropic]          # built-in
kind = "api-key"
base_url = "https://api.anthropic.com"
dialects = ["anthropic"]
key = "env:ANTHROPIC_API_KEY"

[provider.claude]             # built-in
kind = "claude"

[provider.codex]              # built-in; account "default" = ~/.codex
kind = "codex"

[provider.codex-work]         # an extra account: a second instance
kind = "codex"
account = "work"

[[model]]
id = "claude-opus-5-5"
  [model.facts]               # unchanged
  [[model.route]]
  provider = "anthropic"
  upstream_model = "claude-opus-5-5"
  price_usd_per_mtok = { input = 4.0, output = 20.0, cache_read = 0.20, cache_write = 8.0, cache_write_5m = 5.0 }
  [[model.route]]
  provider = "claude"
  upstream_model = "claude-opus-5-5"
```

- `enabled`, `flags` and `forward_headers` move to the provider. `config check` refuses a field that the kind does not take (`base_url` on `claude`, `key` on `codex`, `account` on `api-key`), a route to an unknown provider, and a route whose provider's dialects are fixed and do not match.
- A route on a `claude`, `codex` or `grok` provider has no price; its cost is 0 (D28).
- Providers merge across layers by name, as the per-model providers do today (`crates/zygo-config/src/layers.rs:205,409`). Routes merge by `(model, provider)`.
- The old form (`[[model.provider]]`) is refused by `config check` with a message that shows the new form (D19). The change converts the built-in catalog and the operator's config in the same pull request; zygo has no converter.

### 5.3 Roles and pins (D21, D22)

- No pin exists today: a role names a model only (`schema.rs:375-397`); §10.4 "pinning" is the runtime cache pin (`crates/zygo-proxy/src/session.rs:247`). This design adds the config pin.
- Each place that names a model for a role takes `<model>` or `<model>@<provider>`: `[role.<name>] model`, a profile's `overrides`, `roles.<name>.model`, and `--model`.
- **The order of the `[1m]` suffix.** `resolve_with` removes a final `[1m]` before it parses the pin (`crates/zygo-proxy/src/resolve.rs:53-57`), so the accepted form of a pin with the one-million window is `<model>@<provider>[1m]`. The form `<model>[1m]@<provider>` has the suffix inside the provider name and gives `zygo_unknown_model` (`:63`).
- `resolve()` (`crates/zygo-proxy/src/resolve.rs:29-75`): with a pin, the candidate list is the pinned route only; without a pin, the routes in config order, as today. The runtime cache pin still applies inside an unpinned list.
- The built-in roles stay unpinned, and each Claude model lists `anthropic` before `claude` (D21). The operator pins roles in the operator's own config or profile, for example `overrides = { lead = "claude-opus-5-5@claude", code = "gpt-6.2-astra@codex" }`.

### 5.4 Launch mode (D23, D24)

- At launch, the launcher resolves each effective role (main role, the four model rows, the subagent model, the custom roles) against the config. **Login mode** when the first usable candidate of any of them is a `claude` provider; else **key mode**. "Usable" uses the same key check as stage 5 (`crates/zygo-proxy/src/provider.rs:85-117`).
- Login mode writes what the passthrough launch writes today plus the model rows: `ANTHROPIC_BASE_URL`, the hint and custom headers with `X-Zygo-Token`, `ANTHROPIC_MODEL` and the model rows, `availableModels`, `modelPicker`, and `model` on generated subagents. It does not write `apiKeyHelper`, `DISABLE_LOGIN_COMMAND` or `DISABLE_LOGOUT_COMMAND`. The refusals of today's passthrough launch stay in login mode: `--bare`, `CLAUDE_CODE_SIMPLE`, a managed `apiKeyHelper` or API key (`crates/zygo-launch/src/client/claude_code/mod.rs:670-698`). The refusal of role names (same place) goes away: role names now resolve.
- Key mode is today's normal launch.
- The profile applies in both modes, except to a pool member (A§5.8). Today a passthrough launch drops it (`crates/zygo-launch/src/launcher.rs:419,440-441`).
- In login mode the proxy identifies the session by `X-Zygo-Token` (`crates/zygo-proxy/src/identity.rs:35-49`); in key mode by the helper token, as today.
- A role pinned to `claude` in a session whose client sends no Claude login (OpenCode) → launch exit 2: "`<role>` is pinned to claude, which needs Claude Code". An unpinned `claude` route in such a session drops, as a candidate with a missing key does.
- PA5 checks that Claude Code in login mode sends a role name (`lead`) unchanged as `model`.
- PA8 checks that a `behavesAs` field on a `modelPicker` row lets Claude Code take a role name as a Claude model, with no unknown-model warning.
- `/model <role>` saves the role name as the operator's default in `settings.json` of the Claude Code config folder (`CLAUDE_CONFIG_DIR` of the launch, else `~/.claude`), in both modes. The launcher keeps the `model` value of that file before the agent starts. When the agent ends, on each end path, it sets `model` back to the kept value (it removes the key when there was none), when the value at the end differs from the kept value and is a role name of the session. A value that is not a role name (an operator change to a real model id) is kept. The restore changes no other key, writes the whole file by a rename in the same folder with the file's mode, and does not create the file; a file that is not a JSON object is left as it is. Limits: a plain `claude` that starts during the zygo session reads the session's value; a launcher that ends by `SIGKILL` restores nothing. PA9 checks it.

### 5.5 Claude logins (D20, D31)

- zygo never reads, stores or renews a Claude login. The `claude` kind forwards the client's header, only to `api.anthropic.com`, and removes it from every other route (today's host check, `forward.rs:465-492`).
- A Claude account is a directory `<data_dir>/auth/claude/<name>/` (0700). `zygo auth claude add <name>` creates it and runs `claude` with `CLAUDE_CONFIG_DIR` set, for the operator to `/login`.
- A session chooses its Claude account by the profile field `claude_account = "<name>"`; without it, Claude Code's own default directory. The launcher sets `CLAUDE_CONFIG_DIR` (the code exists: `crates/zygo/src/cmd/client/claude_code.rs:160-180`).
- A workspace pool member (R§9.5) keeps its pool directory as its `CLAUDE_CONFIG_DIR` (D29).

### 5.6 ChatGPT logins (D25, D26)

- A `codex` provider's account is a `CODEX_HOME`: `default` = `~/.codex` (no `add` step, so an existing `codex login` works); another name = `<data_dir>/auth/codex/<name>/` (0700).
- zygo reads the token from the vendor's `auth.json` there and does not copy it. Reason: one login and one refresh chain shared with the Codex CLI; two chains for one login conflict when the vendor rotates the refresh token (PA2).
- **Refresh.** When the token expires within the margin that PA2 gives, the provider takes an exclusive lock on the file, reads it again, refreshes only if it is still old, and writes it back atomically in the vendor's form. One refresh at a time per account. A failed refresh → `503 zygo_auth_refresh_failed`, with the vendor's error code and no token.
- **Request.** The provider adds the headers PA1 confirms (bearer token, account id, others) and forces the body fields PA1 confirms (expected: `store: false`, `stream: true`, `instructions` present). A non-streamed client request is streamed upstream and collected.
- `KeyScrub` (`forward.rs:1260-1310`) gets the access token as the key.
- No login in the account → the candidate drops; when all drop → `503 zygo_auth_missing` "run zygo auth <provider> add".
- The catalog lists the GPT model ids that PA3 confirms, each with an `openai` route and a `codex` route.

### 5.6a Grok logins (D32, D33)

- A `grok` provider's account is a Grok CLI config directory: `default` = the Grok CLI's own default directory (PA6); another name = `<data_dir>/auth/grok/<name>/` (0700).
- The rules of A§5.6 apply: read the vendor's file, no copy, refresh under a lock, the same errors, the scrub.
- PA6 decides the host, the dialect, the token form and whether a refresh is possible. If the Grok CLI login gives no token that a third program can use, the `grok` kind is dropped by a new ledger row; the `xai` `api-key` provider stays.
- The catalog lists the Grok model ids that PA6 confirms, each with an `xai` route and a `grok` route.

### 5.7 CLI: `zygo auth` (D8, D18, D26)

`zygo auth <provider> <verb>`, where `<provider>` is a configured provider name. The verb acts by the provider's kind.

| Verb | `api-key` | `claude` | `codex` and `grok` |
|---|---|---|---|
| `add [<name>]` | reads the key from stdin into the provider's `keychain:` ref (as `zygo keys set` today, `crates/zygo/src/cmd/keys.rs`). An `env:` ref → exit 2 with the variable name. | creates the account directory and runs `claude` there for `/login`; `<name>` required | creates the account directory and runs the vendor login (`codex login` with `CODEX_HOME`; the Grok CLI login with its directory variable, PA6); without `<name>`: `default` |
| `list` | the provider, its key ref, `set`/`missing` | each account: name, directory, `logged in`/`no login` (from the presence of the login, not its content) | each account: name, directory, `ok`/`expired`/`no login`, expiry time |
| `status [<name>]` | `list` line plus one live request | `list` line | `list` line plus one live request (one refresh if expired) |
| `rm [<name>]` | removes the key | removes the account directory; `default` refused | removes the account directory; `default` refused |

`zygo auth list` (no provider) *(changed 2026-12-05, D69)* prints, for each configured provider in the order of the provider names, the lines of `zygo auth <provider> list`. It exits 0 when every provider printed its lines; a provider that cannot print gives its stderr line, the others still print, and the exit is 1. The one argument `list` was an exit 2 before (no verb), so every form of `zygo auth <provider> <verb>` keeps its meaning; a provider named `list` keeps `zygo auth list <verb>`.

`zygo auth server <verb>` *(changed 2026-12-06, D4 of `docs/work/phase7/decisions.md`)* stores, lists and removes the team server token of `[server] token`, which no command handled after `zygo keys` was removed. It acts as the `api-key` column does, with the label `server` for the provider name:

| Verb | `server` |
|---|---|
| `add` | reads the token from stdin into the `keychain:` ref of `[server] token`. An `env:` ref → exit 2 with the variable name; no `[server] token` → exit 2. A plain string is read as a `keychain:` ref by the same parser as provider keys. |
| `list` | the line `server <ref> set\|missing`, or `server no key` when `[server] token` is not set |
| `rm` | removes the token |
| `status` | exit 2 (usage): the token has no live request in v0.6.7 |

`zygo auth list` (no provider) prints the team-token line after the provider lines; a failed read of the token is marked `error` on the line and gives the exit 0, as for a provider's `list`. A provider named `server` keeps `zygo auth server <verb>`, as a provider named `list` keeps `zygo auth list <verb>`; the team-token line of `zygo auth list` is `server token …` (D7 of `docs/work/backlog-remediation-3/decisions.md`), so it never reads as a provider line named `server`. A name after the verb → exit 2.

A missing vendor CLI on `add` → exit 2 with the CLI name. No output holds a secret. `zygo keys` is removed; `zygo doctor` reports the key store backend as today.

### 5.8 What happens to each passthrough surface (D16)

| Surface today | Becomes |
|---|---|
| `zygo claude --passthrough` (`crates/zygo/src/cmd/client/claude_code.rs:22-24`) | removed; the flag → exit 2: "pin roles to the claude provider" |
| Session `passthrough` (`crates/zygo-proxy/src/session.rs:144,238,317-354`) | removed; the session records its launch mode |
| `PassthroughStage` in place of `ResolveStage` (`passthrough.rs:181-235`, `pipeline.rs:169`) | removed; `ResolveStage` runs for every session; the `claude` kind supplies the credential at stage 5 |
| `zygo_passthrough_local_only` (`routes.rs:139-140`) | `config check` and `zygo serve` refuse `claude`, `codex` and `grok` providers (D27) |
| `zygo_passthrough_token_invalid`, `zygo_passthrough_no_login` | `zygo_session_token_invalid`, `zygo_claude_no_login` |
| Loadout pane `passthrough` (`crates/zygo-config/src/schema.rs:1028`), `takes_passthrough` (`schema.rs:936-948`, `check.rs:445,486`) | removed; `pool` stays |
| Pool member `passthrough = true` (`crates/zygo-workspace/src/up.rs:1105`), saved launch (`state.rs:198`, `loadout.rs:79,249`) | the member keeps its pool `CLAUDE_CONFIG_DIR`, and each of its roles whose model has a `claude` route is pinned to `claude`; no profile applies to it, as R§9.5 says (D29) |
| Status line "passthrough" segment (`crates/zygo-hooks/src/statusline/render.rs:745-751`, `statusline/data.rs:419-490`) | the segment shows the main role's provider when its kind is `claude`, `codex` or `grok` (D30) |
| Usage `passthrough` column (`crates/zygo-usage/src/schema.rs:22,128`) | rows record the provider name; the column stays for old rows and new rows write it from the kind (D28) |
| `docs/passthrough.md`, `README.md:35,146`, base §12, R§9.5 | rewritten for the `claude` kind |

### 5.9 Serve mode (D27)

`zygo serve` refuses a config with a `claude`, `codex` or `grok` provider: `config check` error "subscription providers are local only". Reason: §12.1, a subscription credential never passes through a shared server.

## 6. Seams

- `ProviderKind` trait: `credential(&Provider, &RequestCtx) -> Result<Credential>` and `headers(&Credential, Dialect) -> HeaderMap`; `codex` adds `refresh(account)`. Unit tests drive each kind; the `codex` tests use a temp `CODEX_HOME` and a local fake token endpoint.
- Config: `config check` tests for the new form, each refusal, and the merge.
- `resolve()`: pin tests in `crates/zygo-proxy/tests/`.
- Launch mode: `crates/zygo-launch/tests/claude_code.rs` (login and key mode written files and environment).
- Proxy: the existing test harness with a fake Codex backend and a fake token endpoint; the passthrough tests become `claude` kind tests.
- `zygo auth`: integration tests with fake `claude` and `codex` CLIs on `PATH`.
- Pool: the existing workspace tests for `apply_pool`.

## 7. Premises

Live runs on the operator's accounts, each with its record in `fixtures/` and a row in `docs/premises.md`. PA1 to PA3 come first for the `codex` kind, PA6 for the `grok` kind. PA5 comes first for the launch mode.

- **PA1. Codex backend request.** The base URL, required headers, required body fields and the streamed event form. Pass: one translated request from a `zygo claude` session gets a streamed answer.
- **PA7. Codex refresh lock.** While another process holds `flock` on `auth.lock` in `CODEX_HOME`, Codex 0.173.0 makes no refresh POST (scratch `CODEX_HOME`, made-up tokens, `strace -f -e flock,fcntl`). Pass: zygo's lock of `auth.lock` keeps a Codex refresh and a zygo refresh from running at once. Run by hand: `scripts/premises/live-codex-lock.sh`. Fail (`fcntl` locks): the lock call of `auth.lock` changes to `fcntl`. Recorded result (`fixtures/codex-login/lock/result.json`, 2026-12-07 with `strace`): PA7 failed on Codex 0.173.0. Codex locks `auth.lock` with `flock` (`kind: flock`) and waits on it, but it takes the lock after its refresh POST, only to write the new tokens (`held_posts: 1`). So the lock orders the two writes but cannot stop a Codex refresh and a zygo refresh from running at once (D30 in `docs/work/phase7/decisions.md`, which replaces D11).
- **PA2. Codex token refresh.** The `auth.json` form, the refresh endpoint and body, whether the refresh token rotates, the access-token lifetime. Pass: a refresh by zygo leaves `codex` logged in.
- **PA3. Codex model list.** The GPT model ids that a Pro plan accepts on the Codex backend.
- **PA8. `behavesAs` in login mode.** A `modelPicker` row with `behavesAs` set to a `claude-` model lets Claude Code take a role name as that model. Pass: with `behavesAs`, `/model lead` shows no unknown-model warning; without it, the warning shows. Run by hand: `sh scripts/premises/live-login-roles.sh pa8`. Recorded result (`fixtures/claude-code/live/pa8/result.json`, 2026-12-08): PA8 verified on Claude Code 2.1.340.
- **PA9. `/model` leaves the default.** Claude Code's `/model <role>` saves the role name in the user settings file of its config folder. Pass, in login mode and in key mode: after a `zygo claude` session ends, `model` in that file is its value at the start (or absent, as it was), and no other key changed (A§5.4). Run by hand: `sh scripts/premises/live-model-default.sh --zygo <path>`. Recorded result (`fixtures/claude-code/live/pa9/result.json`, 2026-12-08): PA9 verified on Claude Code 2.1.340.
- **PA6. Grok login.** The Grok CLI's login directory and its variable, the token file form, the API host and dialect the token works on, the refresh rule, and the model ids a SuperGrok plan accepts. Pass: one translated request from a `zygo claude` session on the Grok login gets an answer, and a refresh by zygo leaves the Grok CLI logged in.
- **PA5. Role names in login mode.** Claude Code logged in with `/login` and `ANTHROPIC_BASE_URL` set sends `--model lead`, `/model lead` and a subagent `model = "code"` unchanged. Fail: the launcher writes vendor model ids in login mode and the proxy maps them back by a session table; a new ledger row records it.

Any premise outcome that changes this design is a new ledger row.

## 8. Alternatives rejected

- **zygo reads the Claude login from the config directory (Claude account mode).** zygo would renew a token that Claude Code also renews, and PA-type checks would be needed on each OS (macOS keeps it in the keychain). Passthrough already gives the login; the account is only which directory Claude Code launches with (D20).
- **zygo runs its own OAuth login and keeps tokens in its key store.** A second refresh chain conflicts with the Codex CLI when the refresh token rotates; OAuth client code per vendor.
- **Read OpenCode's `auth.json` for the ChatGPT login.** It ties zygo to a third client's private file form.
- **Keep `--passthrough` as a session mode beside the `claude` kind.** Two ways to say one thing; a passthrough session cannot mix providers.
- **A session-wide provider preference in place of per-role pins.** It cannot send `lead` to Claude and `code` to GPT in one session.
- **A converter for the old config form.** The operator is the only user (D19).

## 9. Acceptance

- `cargo test -p zygo-config` → pass: the new form, each refusal of A§5.2, the pin syntax, the old form refused.
- `cargo test -p zygo-proxy` → pass: pins in `resolve()`; the `claude` kind (header only to its host, removed elsewhere, `zygo_claude_no_login`); the `codex` and `grok` kinds (token read, refresh under the lock with two concurrent requests and one refresh, refresh failure, headers and forced fields, scrub, `zygo_auth_missing`); serve refusal.
- `cargo test -p zygo-launch` → pass: login mode and key mode, the OpenCode pin refusal, the `--passthrough` exit 2.
- `cargo test -p zygo-workspace` → pass: a pool member pins its Claude roles to `claude` and gets no profile.
- `cargo test -p zygo --test auth_cli` → pass: each verb for each kind, the `default` refusal, the missing-CLI exit 2, no secret in any output.
- `cargo test -p zygo-scan --test forbidden_content` → pass.
- `zygo config check` on the converted `~/.config/zygo/config.toml` → no error.
- PA1, PA2, PA3, PA5 and PA6 records exist in `fixtures/`, and `docs/premises.md` has their rows.

## Changes

- 2026-12-03 (D34): the `grok` kind (A§5.6a, PA6) moves to Phase 7; this program does not build it.
- 2026-12-05 (D69, operator): `zygo auth list` with no provider lists every configured provider, with the lines of `zygo auth <provider> list` for each one (A§5.7). The config keeps providers by name, so the order is the name order, not the order of the config file.
- 2026-12-06 (D5, D6, operator): A§5.6 "Refresh" is now as follows. The refresh takes two exclusive locks, in this order: `auth.lock` (the file that Codex locks; created with mode 0600 when missing), then `auth.json.lock` (zygo's own). Each wait is bounded (`LOCK_WAIT`, 100 s: the refresh POST's 30 s connect and 60 s read timeouts plus a 10 s margin, so a waiter behind a refresh in flight does not fail) and ends in `lock_failed`, with no POST. Under both locks, before the read: when `auth.json.zygo-recovery` parses as a login whose access-token `exp` is later than that of `auth.json`, it is written back to `auth.json` and removed; else it is removed. After each good write back, a recovery file is removed. A request on an account whose recovery file exists takes the locked path, also when the token is not due. PA7 (A§7) is the live check that Codex waits on `auth.lock`. It failed on Codex 0.173.0: Codex takes `flock` on `auth.lock` after its refresh POST, only for its write (`fixtures/codex-login/lock/result.json`, `kind: flock`, `held_posts: 1`). zygo keeps both locks: the `flock` of `auth.lock` keeps a zygo write and a Codex write apart. A Codex refresh at the same moment as a zygo refresh can still spend the refresh token twice; the recovery file covers the zygo side (D30 in `docs/work/phase7/decisions.md`; see its row in `docs/premises.md`).
- 2026-12-08 (phase 11, node SP-1, `[phase6:74]`): A§5.3 and the term "Pin" state the order of the `[1m]` suffix as built: `<model>@<provider>[1m]` is accepted, and `<model>[1m]@<provider>` gives `zygo_unknown_model`.
