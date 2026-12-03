# zygo: auth providers — design

**Status:** proposed 2026-12-03
**Date:** 2026-12-03
**Ledger:** `docs/work/auth-providers/decisions.md` (rows `D<n>`)
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`), `docs/specs/2026-11-25-client-model-design.md` (`K§n`). `A§n` is a section of this document; `PAn` are its premises.

Each decision has a mark. **(operator)**: the operator made it. **(author)**: the author made it; the operator can change it at the gate. Code references are `file:line` at commit `376770b6` (`main`, 2026-12-03).

This document does not plan work nodes. The operator decides later when to plan it **(operator, D2)**.

---

## 1. Intent

The proxy already translates Anthropic Messages to the OpenAI Responses API (K§6.4, `crates/zygo-proxy/src/translate/responses.rs`). A Claude Code session can therefore send a request to a GPT model when a provider for that model exists. Today each upstream credential is a fixed key (`KeyRef`: `env:` or `keychain:`, `crates/zygo-config/src/schema.rs:309-357`). A subscription login (a ChatGPT plan, a Claude plan) is not a fixed key: it is an OAuth token that expires and that the owner renews.

The Claude subscription works today only as passthrough: Claude Code sends its own login token on each request and the proxy forwards it (§12.4, `crates/zygo-proxy/src/passthrough.rs:72-87`). zygo holds no subscription credential.

This design adds **auth providers**: a subscription login becomes a credential source that the proxy uses for upstream requests. The first two are `claude` and `chatgpt`. With `chatgpt`, a Claude Code session runs GPT models on the operator's ChatGPT plan.

## 2. Goals

- **A-G1.** A `zygo claude` session sends a request for a GPT model to the ChatGPT Codex backend on the operator's ChatGPT subscription, through the existing Messages ↔ Responses translation.
- **A-G2.** Claude subscription passthrough becomes the `claude` auth provider **(operator, D6)**. A `zygo claude --passthrough` session works as it does today.
- **A-G3.** One auth provider can hold more than one account. An account is a config directory **(operator, D7)**. The feature is not advertised: no README text, no help line beyond the verb list.
- **A-G4.** `zygo auth <provider> <verb>` manages the accounts **(operator, D8)**.
- **A-G5.** A token never appears in a log, a result, the usage store, a session file or an error body.

## 3. Non-goals

- A Google (Gemini) auth provider **(operator, D5)**: "I won't take that risk with Google because my life is in there."
- A change of model or provider in the middle of a tool call **(operator, D4)**. A conversation that changes provider between turns loses the earlier provider's reasoning items, as K§6.4.3 already states (`reasoning_dropped:<n>`).
- An auth provider in serve mode (D14).
- A `zygo codex` launcher. That is K§6.3; this design does not need it.
- Advice or text about the vendors' terms beyond the README sentence that §12.1 already has. The operator accepts the risk for the operator's own accounts **(operator, D3)**.

## 4. Terms

- **Auth provider:** a kind of subscription login, with its token form, its refresh rule, its upstream host and its request headers. Built-in: `claude`, `chatgpt`. It is data plus one refresh function, in the form of the §12.2 credential-type rows.
- **Account:** one login of one auth provider. It has a name and a config directory. The account `default` is the vendor's own default directory.
- **Config directory:** the directory where the vendor's own CLI keeps its login. For `chatgpt` it is a `CODEX_HOME` (default `~/.codex`; token file `auth.json`). For `claude` it is a `CLAUDE_CONFIG_DIR` (default `~/.claude`).
- **Auth reference:** the provider config field `auth = "<provider>[/<account>]"`. It is the alternative to `key`.

## 5. Behaviour

### 5.1 Accounts (D9, D10)

- An account is a name and a config directory. zygo keeps the list in `<data_dir>/auth.toml` (0600, written in the same way as `keys.toml`, `crates/zygo-config/src/keys.rs:141-166`). The file holds names and paths only, never a token.
- `default` exists for each auth provider without an entry: it is the vendor's default directory. So the operator's existing `codex login` (or OpenCode-era Codex login) works with no `add` step.
- A named account gets a directory `<data_dir>/auth/<provider>/<name>/`, mode 0700.
- zygo reads the token from the vendor's file in the config directory. It does not copy the token into its own key store. Reason: the vendor CLI and zygo share one login and one refresh chain. Two refresh chains for one login conflict when the vendor rotates the refresh token (PA2).

### 5.2 CLI (D11)

`zygo auth <provider> <verb>`; `<provider>` is `claude` or `chatgpt`.

| Verb | Does |
|---|---|
| `add [<name>]` | Creates the account directory and runs the vendor CLI login with the directory set (`CODEX_HOME=<dir> codex login`; `CLAUDE_CONFIG_DIR=<dir> claude` then `/login`). Without `<name>`: logs in `default`. |
| `list` | One line per account: name, directory, state (`ok`, `expired`, `no login`), expiry time. Never a token. |
| `status [<name>]` | One account: the `list` line, plus a live check that the token works (one refresh if expired). |
| `rm <name>` | Removes the entry and its directory. `default` is refused: zygo does not delete the vendor's own directory. |

A missing vendor CLI on `add` → exit 2 with the CLI name and its install hint. The CLI follows the `keys` verb pattern (`crates/zygo/src/cmd/keys.rs:12-27`).

### 5.3 Provider config (D12, D15)

- A provider entry takes `auth = "<provider>[/<account>]"` in place of `key`. `config check` refuses an entry with both, an unknown provider, and an unknown account.
- Built-in provider `chatgpt` (catalog data): base URL of the Codex backend (PA1), dialect `openai`, `auth = "chatgpt"`, price 0. It serves the GPT models that the account's plan lists (PA3); the catalog lists the ids that PA3 confirms.
- The built-in roles do not change: every role stays a Claude model. A GPT model is used by its id (`/model <id>`, `--model <id>`), or by a profile override that points a role at it.
- The usage row of a request on an auth provider has cost 0 and the label `subscription:<provider>/<account>`.

### 5.4 Proxy

- **Stage 5 (provider).** A candidate with `auth` gets its token from the auth provider at request time, in place of `SystemKeys` (`crates/zygo-proxy/src/provider.rs:19-26`). An account with no login → the candidate drops, as a missing key does today; when all drop → `503 zygo_auth_missing` "run zygo auth <provider> add".
- **Refresh.** When the token expires within 60 seconds (PA2 gives the margin), the auth provider takes an exclusive lock on the token file, reads it again, refreshes only if it is still old, and writes it back atomically in the vendor's form. One refresh at a time per account. A failed refresh → `503 zygo_auth_refresh_failed`, with the vendor's error code but no token.
- **Headers.** The auth provider supplies the upstream headers: for `chatgpt`, `authorization: Bearer <access token>` plus the account header and the other headers PA1 confirms; for `claude`, `authorization: Bearer <token>` plus `anthropic-beta: oauth-2025-04-20` (§12.4). Each is marked sensitive.
- **Request shape.** The `chatgpt` provider forces each field PA1 confirms (expected: `store: false`, `stream: true`, `instructions` present). A non-streamed client request is streamed upstream and collected.
- **Scrub.** `KeyScrub` (`crates/zygo-proxy/src/forward.rs:1260-1310`) gets the access token as the key, so a copy in a response is replaced.

### 5.5 The `claude` auth provider and passthrough (D13)

- The `CLAUDE_AI` credential-type row (`crates/zygo-proxy/src/passthrough.rs:32-44`) becomes the `claude` auth provider's data. Passthrough is the `claude` auth provider in **client** mode: the credential is the client's own header, as today. §12.3 and §12.4 do not change for `zygo claude --passthrough`.
- In **account** mode (`auth = "claude[/<account>]"` on a provider), the proxy reads the token from the account's config directory and sends it. Any client then uses the Claude subscription, also OpenCode.
- PA4 decides where Claude Code keeps the token for a config directory on each OS. If a platform keeps it where zygo cannot read it, account mode is not available on that platform, and `zygo auth claude add` says so; client mode still works.

### 5.6 Serve mode (D14)

`zygo serve` refuses a config with an `auth` provider: `config check` error "auth providers are local only". The reason is §12.1: a subscription credential never passes through a shared server.

## 6. Seams

- `AuthProvider` trait: `token(account) -> Result<Token>`, `headers(&Token) -> HeaderMap`, `refresh(account)`. Unit tests drive it against a temp config directory and a local fake token endpoint.
- `zygo auth` verbs: integration tests with a fake vendor CLI on `PATH` that writes a token file.
- Proxy stage 5: the existing proxy test harness with a fake Codex backend (records headers and body) and a fake token endpoint.
- `config check`: the existing config tests.

## 7. Premises

Each premise is a live run on the operator's accounts, with its record in `fixtures/` (as the agent premises, `docs/premises.md`). The plan runs PA1 to PA3 first: the `chatgpt` provider depends on them.

- **PA1. Codex backend request.** The base URL, the required headers (account id, originator, others), the required body fields, and the streamed event form. Pass: one translated request from a `zygo claude` session gets a streamed answer. Fail: record the error; the design changes by a new ledger row.
- **PA2. Token refresh.** The token file form of `auth.json`, the refresh endpoint and body, whether the refresh token rotates, and the access-token lifetime. Pass: a refresh by zygo leaves `codex` logged in.
- **PA3. Model list.** The GPT model ids that a Pro plan accepts on the Codex backend.
- **PA4. Claude token location.** Where Claude Code keeps the login of a `CLAUDE_CONFIG_DIR` on Linux and on macOS (file or OS keychain), and whether a zygo refresh leaves Claude Code logged in.

## 8. Alternatives rejected

- **zygo runs its own OAuth login (PKCE) and keeps tokens in its key store.** It makes a second refresh chain for the same login, which conflicts with the vendor CLI when the refresh token rotates (PA2), and it puts OAuth client code in zygo for each vendor. The vendor CLI already does the login.
- **Read OpenCode's `auth.json`.** It ties zygo to a third client's private file form. The vendor's own directory is the source both CLIs share.
- **Accounts as keys (`keychain:` entries).** A key does not expire; an OAuth token does. The refresh rule needs the vendor's file.
- **Change the built-in roles to GPT models.** It changes every session's behaviour. A profile override does it for one operator.

## 9. Acceptance

- `cargo test -p zygo-config` → pass, with tests for `auth` parsing and the `config check` refusals (A§5.3, A§5.6).
- `cargo test -p zygo-proxy --test auth` → pass: token read, refresh under the lock (two concurrent requests, one refresh), refresh failure, the `chatgpt` headers and forced fields, the scrub, `503 zygo_auth_missing`.
- `cargo test -p zygo-proxy --test passthrough` → pass with no test changed (A-G2).
- `cargo test -p zygo --test auth_cli` → pass: `add`, `list`, `status`, `rm`, the `default` refusal, the missing-CLI exit 2, and no token in any output.
- `cargo test -p zygo-scan --test forbidden_content` → pass.
- PA1 to PA4 records exist in `fixtures/` and `docs/premises.md` has their rows.
