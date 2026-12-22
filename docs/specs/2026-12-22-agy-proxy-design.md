# zygo: proxy mode of `zygo agy` — design

**Status:** draft for the operator, 2026-12-22.
**Date:** 2026-12-22
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`), `docs/specs/2026-11-25-client-model-design.md` (`K§n`, `K-Dn`), `docs/specs/2026-12-03-auth-providers-design.md` (`A§n`). `AP§n` is a section of this document.
**Related decisions:** `docs/work/portable-agent-capabilities/decisions.md`, named here as D2, D13, D22, D26 and D27.
**Evidence:** a live probe of agy 1.6.2 (2026-12-22) with a local mock server, its recorded requests in `fixtures/agy/gateway/`, and four more runs by the author on the same day (marked "author's run"). The two Google pages of AP§11 were read on 2026-12-22.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are at commit `b90e615cc`.

This document does not plan work nodes. AP§13.5 gives the order of the slices. It is not legal advice (AP§11).

---

## 1. Intent

`zygo agy` starts Antigravity (program `agy`) with the client's own Google login and no proxy. This stays the default. A user who names a profile wants the models and the login or key of that profile. This design lets `zygo agy` send the model requests of such a session through the zygo proxy, and it makes sure that a session with a Google login never does.

## 2. Terms

| Term | Meaning |
|---|---|
| Native mode | agy uses its own login and its own model host. zygo starts no proxy. This is the transport `local-only` (D2). |
| Proxy mode | agy sends each model request to the zygo proxy on `127.0.0.1`. This is the transport `proxy`. |
| Gateway mode | The mode of agy in which it sends model requests to a URL from `AGY_LLM_GATEWAY_URL`, with a key and no sign-in. Google documents it as the "enterprise gateway". Proxy mode uses it. |
| Gateway family | Each environment variable whose name starts with `AGY_LLM_GATEWAY_`. |
| Explicit profile | A profile that is named for this launch (AP§6.1). `[user] default_profile` is not one. |
| genai | The wire format of the Gemini API: `POST …/models/<model>:streamGenerateContent`. It is the default wire format of gateway mode. |
| Messages form | The request and reply form of the Anthropic Messages API. The proxy uses it between its stages (§7.6). |
| Tier | One of three model classes of agy: flash-lite, flash, pro. agy uses a tier model for its own small requests (titles, some subagents). |
| Thought signature | The field `thoughtSignature` of a genai reply part. agy sends it back unchanged in the next request. |
| Conversation | One saved dialog of agy, with an ID. All modes keep conversations in `~/.gemini/antigravity-cli`. |
| Mode record | The entry that zygo keeps for a conversation that was made in proxy mode (AP§9.1). |
| Proof | The check, before agy starts, that agy uses the gateway that zygo set (AP§8.3). |
| Administrator file | `admin_settings.json`, which an organization installs. Google says that it wins over environment variables. |

## 3. Goals

- **AP-G1** `zygo agy` with no explicit profile starts in native mode and prints no line about profiles **(operator)**.
- **AP-G2** `zygo agy` with an explicit profile uses the proxy, with the login or key and the models of that profile **(operator)**.
- **AP-G3** No request of a session with a Google login goes through the proxy. zygo has no Google login for agy and gets none **(operator)**.
- **AP-G4** When proxy mode was asked for and cannot be made sure, agy does not start. zygo never changes to native mode by itself.
- **AP-G5** Tools, thinking and the token limits of the model are correct in proxy mode.
- **AP-G6** The text of a conversation does not change its provider without a decision of the user.

## 4. Non-goals

- A Gemini provider behind the proxy (the proxy sends genai to Google). A user who wants Gemini models uses native mode.
- A team server (`zygo serve`) for agy (AP§8.5).
- A profile with a Claude login for agy (AP§6.3).
- A change of native mode, other than AP§8.1.
- Key mode of agy (`GEMINI_API_KEY` with `GOOGLE_GEMINI_BASE_URL`). The probe shows that it goes to Google when the base URL is missing.

## 5. Facts of today

Code:

- **F1** The launcher gives agy the default transport `local-only` and stops with `zygo: agy requires local-only transport and does not support --server` for `proxy` or `--server` (`crates/zygo-launch/src/launcher.rs`, the transport block). The agy adapter refuses again (`crates/zygo-launch/src/client/agy/mod.rs`, `build`, `refusal`).
- **F2** `ClientSpec.dialect` of agy is `None` (D22). Thus a requested profile, also `default_profile`, gives the line `zygo: profile validation unavailable for this client; launching without the profile`.
- **F3** The transport is resolved in one function, `zygo_config::resolve_transport`: session override, flag, loadout pane, profile, `[user]`, then the default of the client.
- **F4** The proxy takes two client wire formats: Messages (`/anthropic/v1/messages`) and OpenAI Responses (`/openai/v1/responses`). `POST /openai/v1/chat/completions` answers `zygo_route_not_in_v1`. A Responses request is turned into Messages form and its reply is turned back (`crates/zygo-proxy/src/translate/responses_client.rs`). No route takes genai or chat completions from a client.
- **F5** The proxy carries an Anthropic `thinking` block through a client that only returns an opaque value: `encode_thinking` and `decode_thinking` bind the block to the provider and the model (`translate/reasoning.rs`).
- **F6** Stage 1 finds the session from `x-zygo-session` and the token in `authorization: Bearer` (`identity.rs`).
- **F7** `ResumeTransportStore` keeps a transport for a conversation, with the key client, history folder and conversation ID (D13). A resume with no ID stops when the folder has such entries.
- **F8** In native mode the child environment keeps provider settings (`local_child_env`). An inherited gateway family passes to agy unchanged. In proxy mode `child_env` removes `ANTHROPIC_*`, `OPENAI_*`, `OPENROUTER_*`, the provider key variables and the rows of the client.
- **F9** The roles are `lead`, `design`, `plan`, `triage`, `review`, `code`, `read`. For Claude Code the cheap alias goes to `read` and the middle alias to `code`.

agy 1.6.2 (probe report, fixtures):

- **F10** Gateway mode starts from the gateway family only. It needs no sign-in. `--settings` refuses a `gateway` key.
- **F11** With no `AGY_LLM_GATEWAY_MODELS`, agy reads `GET /v1beta/models?pageSize=1000` from the gateway. With the variable set it does not, and each name gets `maxOutputTokens` 4096 and no thinking.
- **F12** A genai request has only these headers: `User-Agent` with `auth_method=gateway`, `Authorization: Bearer <key>`, one `X-Goog-Ext-…` client tag, and the headers of `AGY_LLM_GATEWAY_HEADERS`. It has no session header of its own.
- **F13** A genai function call has no ID. The body has `labels`; for the main conversation `labels.cascade_id` and `labels.root_cascade_id` are the conversation ID. A title request has no such label and no earlier turn.
- **F14** A chat completions request (wire format `openai`) has tool call IDs, but no `labels` and no field for thinking.
- **F15** Requests that the probe saw all went to the gateway. The other host was `www.gstatic.com` (plugin marketplace data). Not tested: automatic compaction, image generation, commit messages, Auto mode safety checks, the Orchestrator model.
- **F16** Without `--no-server` agy can attach to a shared server process, which has its own environment.

Author's runs (agy 1.6.2, empty home folder, local mock):

- **F17** `agy models` in gateway mode reads `GET /v1beta/models` with the key, the extra headers and `auth_method=gateway`. With a gateway that does not answer, it prints built-in Gemini names and exits 0.
- **F18** A list entry with `outputTokenLimit` 32000 and `"thinking": true` gave requests with `maxOutputTokens` 32000 and `thinkingConfig {includeThoughts: true, thinkingBudget: 1024}`.
- **F19** agy sent the `thoughtSignature` of a function call part back in the next request. It did not send the thought text back.
- **F20** The binary also knows `AGY_LLM_GATEWAY_WIRE_PROTOCOL`, `_EXTRA_MODELS`, `_CA_CERT`, `_CLIENT_CERT`, `_CLIENT_KEY` and `_PROXY_URL`, and the message `Gateway authentication is disabled by enterprise policy (gateway.enabled is false in admin_settings.json)`.

## 6. Which mode a launch gets

### 6.1 The explicit profile **(operator: the rule; author: the sources)**

A profile is explicit for an agy launch when one of these names it:

| Source | Why it counts |
|---|---|
| The flag `--profile <name>` | The user typed it for this launch. |
| The loadout pane key `profile` of a pane with `kind = "agy"` | The user wrote it for this one pane and this client. |
| The record of a session that zygo starts again (`zygo up`, restore after a crash, a member resume) | zygo repeats a launch that named the profile. |

`[user] default_profile` is **not** read for agy. Reason: it is one value for all clients, and it would move a Google-login user to another provider with no action. `--profile none` means no profile, as today.

A manual resume (`zygo agy --conversation <id>`) with no `--profile` does not take a profile from the mode record. It stops with a line that names the profile (AP§9.2). Reason: one rule, "proxy mode only with a profile in the launch", and no surprise.

### 6.2 The transport **(author)**

This design adds no setting. The mode is the existing setting `transport` (F3), with these rules for agy:

| Layer | Key | Effect for agy |
|---|---|---|
| Built-in default | — | `proxy` with an explicit profile, else `local-only`. |
| `[user]`, team | `transport` | Not read. Reason: it is a value for all clients, as `default_profile` is. |
| `[profile.<name>]` | `transport` | `local-only`: the explicit profile applies in native mode (plugins, output style, work size; no models). |
| Loadout pane | `transport` | As the flag. |
| Launch flag | `--transport` | `local-only` wins over the profile. `proxy` with no explicit profile stops the launch (exit 2). |
| Session | the mode record | A conversation keeps its mode (AP§9). The verb `zygo transport` is refused in an agy session. |

The layers resolve in `resolve_transport`, at launch. `zygo config check` refuses a pane with `kind = "agy"` that has `transport = "proxy"` and no `profile`, or that has `server`.

### 6.3 The profile must be usable **(author)**

With an explicit profile, each of these stops the launch with exit 2, before the proxy and the session. agy does not start "without the profile", because that would be native mode (AP-G4):

- the profile is not found, or its check fails;
- a role is pinned to a provider of the kind `claude` (A§5.4). The existing line `<role> is pinned to <provider>, which needs Claude Code` stays **(operator)**;
- the main role has no usable provider without a Claude login.

An unpinned `claude` route drops, as today for each client that sends no Claude login. A provider of the kind `api-key` or `codex` (the local ChatGPT login) is usable. Only roles with a usable provider are in the model list (AP§7.2).

To make the profile check run, `ClientSpec.dialect` of agy becomes `anthropic` (AP§7.1). Each client then has a dialect, so the line of F2 and its branch are removed.

## 7. The proxy

### 7.1 Wire format: a new client route for genai **(author)**

The proxy gets these routes. They turn a genai request into Messages form before stage 2 and turn the Messages reply back, as the Responses route does (F4):

- `GET /genai/v1beta/models`
- `POST /genai/v1beta/models/<model>:streamGenerateContent`
- `POST /genai/v1beta/models/<model>:generateContent`

Each other path under `/genai` is 404. Errors use the Gemini form `{"error":{"code","message","status"}}`.

No existing route can be reused: agy speaks genai or chat completions, and the proxy takes neither from a client (F4). Thus the choice is between two new translators:

| Choice | Result |
|---|---|
| genai (chosen) | Limits and thinking come from the model list (F18). The thought signature carries the thinking block (F19, F5). `labels` give the conversation ID (F13). It is the default of agy and the format that Google's page describes first. Cost: synthetic tool IDs and a schema type rewrite. |
| Chat completions | Rejected. No field for thinking in the request or the reply, no conversation ID, no proven limit fields in `GET /v1/models` (F14). Google's page says that the ACP server of agy does not support it. |

After the change to Messages form the request is a Messages request for the stages: resolution with the order of an `anthropic` client, redaction, plugin stage, provider translation. `Dialect` gets no new value. Reason: `Dialect` is also the config value `dialects` of a provider, and a Gemini upstream is a non-goal. A Gemini provider behind the proxy would change this decision.

Mapping, request:

| genai | Messages form |
|---|---|
| `<model>` of the path | `model` |
| `systemInstruction.parts[].text` | `system` |
| `contents[]` with role `user` or `model` | `messages[]` with role `user` or `assistant` |
| part `text` | text block. A part with `thought: true` is dropped. |
| part `functionCall` | `tool_use`. The ID is `call_<n>`, where n counts the function calls of the request in order. Thus the same history gives the same IDs. |
| part `functionResponse` | `tool_result` for the call of the model turn before it, matched by order; the names must be equal, else 400. |
| `thoughtSignature` | `decode_thinking`: the thinking block goes before the block that carried the value. A value for another provider or model is dropped. |
| `tools[].functionDeclarations[]` | `tools[]`; the schema type names become lower case, then the existing schema rules apply. |
| `generationConfig.maxOutputTokens`, `temperature`, `topP` | the same fields, within the model facts. |
| `generationConfig.thinkingConfig` | `thinkingBudget` 0 or absent: thinking off. More than 0: that budget, within the facts. -1: the default of the model. |
| `labels` | Read for AP§9.3. Not sent on. |
| `cachedContent` | Refused with 400: zygo keeps no state. |

When the last model turn has a function call and no valid thinking block, the request goes out with thinking off. Reason: an Anthropic provider refuses such a request with thinking on.

Mapping, reply: text becomes a `text` part. Thinking text becomes a part with `thought: true`, only when the request has `includeThoughts`. A tool call becomes one `functionCall` part when its arguments are complete. The thinking block, encoded with `encode_thinking`, becomes the `thoughtSignature` of the first function call part of the turn, or of the last text part when the turn has no call. The last chunk has `finishReason` and `usageMetadata` (input, cached input, output, total).

### 7.2 Model list **(author)**

`GET /genai/v1beta/models` gives the roles and the custom roles of the session that have a usable provider (AP§6.3). It gives no catalog ID. Each entry:

| Field | Value |
|---|---|
| `name`, `displayName` | `models/<role>`, `<role>` |
| `description` | the description of the role |
| `inputTokenLimit` | the soft window of the role when one is set, else `context_window` of the model facts |
| `outputTokenLimit` | `max_output_tokens` of the model facts |
| `thinking` | `true` when the facts say that the model reasons |
| `supportedGenerationMethods` | `["generateContent"]` |

zygo does not set `AGY_LLM_GATEWAY_MODELS`. Reason: with it, agy does not read the list, and each model gets 4096 output tokens and no thinking (F11). On the genai routes only a name of this list resolves. Each other name, also a catalog ID, is refused with `zygo_unknown_model`. Thus a built-in Gemini name (F17) never goes to a provider.

### 7.3 Tiers **(author)**

| Variable | Role |
|---|---|
| `AGY_LLM_GATEWAY_TIER_FLASH_LITE` | `read` |
| `AGY_LLM_GATEWAY_TIER_FLASH` | `code` |
| `AGY_LLM_GATEWAY_TIER_PRO` | the main role |

A tier whose role is off or has no usable provider gets the main role. The mapping is the same as for the aliases of Claude Code (F9). It is not a setting. The tier variables are not on Google's page (AP§11).

### 7.4 Identity **(author)**

`AGY_LLM_GATEWAY_API_KEY` is the session token. `AGY_LLM_GATEWAY_HEADERS` is a JSON object with `X-Zygo-Session`, `X-Zygo-Agent-Version`, and `X-Zygo-Repo` and `X-Zygo-Work` when the session has them. Stage 1 needs no change (F6). The whole session is one agent for the usage rows, as for OpenCode. An ID for each subagent from `labels` is a later step (AP§14, P6).

### 7.5 Web search **(author)**

agy has the function tool `search_web`. For a call of it, agy sends a `:generateContent` request with the Gemini tool `googleSearch` to a tier model. No such request is recorded, and the reply form that agy reads is not known.

In the first delivery web search is not available in proxy mode, for each provider:

- the proxy removes `search_web` from the function declarations, with the adjustment code `tool_removed:search_web`. Thus the model does not call a tool that cannot answer;
- a request with a `googleSearch` tool gets the error 501 `UNIMPLEMENTED` with the text `zygo: web search is not available with a profile`.

A later step can map `googleSearch` to the search tool of a provider that has one. It needs a record of the request and of a reply that agy accepts (AP§14, P4). A provider with no such tool keeps the two rules above.

## 8. Launch

### 8.1 Environment **(author)**

Native mode. zygo sets no `AGY_*` variable and no proxy variable. One new rule: when the inherited `AGY_LLM_GATEWAY_HEADERS` names `x-zygo-session`, zygo removes the whole gateway family and records the names in the session log. Reason: such a family comes from an agy session in proxy mode (a shell that the agent started), and it would send a default launch to a proxy. A gateway family that zygo did not make stays: it is the user's own setting of the client (D2).

Proxy mode.

| Action | Variables |
|---|---|
| Removed | The rows of §8.4 (F8). Each inherited variable of the gateway family. `GEMINI_API_KEY`, `GOOGLE_API_KEY`, `GOOGLE_GEMINI_BASE_URL`, `AGY_ADC_AUTH`. |
| Set | `AGY_LLM_GATEWAY_URL` = `http://127.0.0.1:<port>/genai`; `AGY_LLM_GATEWAY_API_KEY`; `AGY_LLM_GATEWAY_HEADERS`; the three tier variables; the session variables of zygo. |
| Never set | `AGY_LLM_GATEWAY_MODELS`, `_WIRE_PROTOCOL`, `_EXTRA_MODELS`, `_CA_CERT`, `_CLIENT_CERT`, `_CLIENT_KEY`, `_PROXY_URL`. `HTTPS_PROXY`, `HTTP_PROXY` and `ALL_PROXY`: zygo never sets them and never points them to the proxy; the values of the user stay. |

`AGY_LLM_GATEWAY_` joins the prefix list of `crates/zygo-launch/src/env.rs`. The token is in the environment of agy, and each command that the agent starts can read it. agy has no key helper. The token ends with the session and the proxy listens on `127.0.0.1` only.

### 8.2 Arguments **(author)**

zygo adds `--no-server`, and `--model <main role>` when the arguments name no model. Reason for `--no-server`: a shared server has its own environment (F16). It could serve this session with a Google login, or serve a later native launch with the gateway of this session. An agy argument `--server` in proxy mode stops the launch (exit 2).

### 8.3 Proof before the start **(author)**

The environment is not the only source of the gateway settings. The administrator file wins over it, and `~/.gemini/config/config.json` can also hold a gateway. zygo does not read these files: their places and keys can change. It makes agy show what it uses.

1. The proxy runs and the session exists.
2. zygo runs `agy models` with the exact environment and folder of the session, with no input, for at most 20 seconds.
3. The proof passes when the proxy took at least one `GET /genai/v1beta/models` for this session (the right token and `X-Zygo-Session`) with `auth_method=gateway` in the `User-Agent`. The launcher reads this from the session status of the proxy.
4. Else the launch stops: the session ends, agy does not start, exit 1 (AP§10). The output and the exit code of `agy models` are not used (F17).

The proof runs for each launch in proxy mode, also in print mode. Its cost is one more start of agy. It proves that agy reads the gateway of zygo with gateway authentication. It does not prove where each later request goes (AP§11, AP§14 P1).

### 8.4 What stops a launch in proxy mode

No usable profile (AP§6.3), a failed proof (AP§8.3), a refused resume (AP§9.2), `--server` of zygo or of agy, `[server] url`, an agy version below the minimum. In each case agy does not start.

### 8.5 `--server` of zygo **(author)**

Proxy mode uses the local proxy only. `--server`, a pane key `server` or `[server] url` with an explicit profile stops the launch (exit 2). With no explicit profile, `[server] url` has no effect on agy, as today. Reasons: a login never passes a shared server (A§5.9); the launcher cannot see the proof on a remote server; agy accepts a remote gateway with HTTPS only; an older server has no genai route. To open this: a proof that the server reports, and a run against a served proxy.

## 9. Resume across modes

All modes share one history folder. A conversation that was made with a Google login could be opened in proxy mode, and its whole text would go to the provider of the profile. The reverse sends text of another provider to Google.

### 9.1 The mode record **(author)**

Rule: **a conversation is resumed only in the mode that made it.**

In a session in proxy mode, zygo writes an entry in `ResumeTransportStore` (F7) for each main conversation ID that the hooks of agy report: the transport `proxy` and, new, the profile name. A conversation with no entry is a native conversation. This includes each conversation that agy made outside zygo.

Rejected: a separate history folder for proxy mode. A changed home folder removes the settings, the MCP servers and the plugins of the user (D27), and no setting that moves only the history is verified.

### 9.2 At launch **(author)**

| Launch | Conversation | Result |
|---|---|---|
| Proxy mode, `--conversation <id>` | entry `proxy` | Starts. Another profile than the recorded one is permitted. |
| Proxy mode, `--conversation <id>` | no entry | Exit 2. |
| Native mode, `--conversation <id>` | entry `proxy` | Exit 2; the line names the profile. |
| Native mode, `--conversation <id>` | no entry | Starts, as today. |
| Proxy mode, `--continue` | not known before the start | Exit 2: name the conversation. |
| Native mode, `--continue` | the folder has an entry | Exit 2: name the conversation (the rule of D13). |
| Native mode, `--continue` | the folder has no entry | Starts, as today. |

### 9.3 In the session **(author)**

A user can open another conversation inside agy. The launcher does not see this. Thus the proxy checks each genai request:

- a request with a `model` turn must have `labels.root_cascade_id`, and that ID must be admitted, else the error 403 `PERMISSION_DENIED` with the text of AP§10;
- an ID is admitted when it has a mode record, or when the proxy saw it first in a request with no `model` turn (a new conversation);
- a request with no `model` turn passes (a new conversation, a title).

Known limits. A native conversation that agy compacted can pass, when its history then has no `model` turn. A conversation of proxy mode that is opened inside a native session goes to Google: zygo is not in that path.

## 10. Messages **(author)**

Removed: `zygo: profile validation unavailable for this client; launching without the profile` (F2), `zygo: agy requires local-only transport and does not support --server` (F1), `agy supports local-only transport only` (F1).

Native mode prints no new line at a normal start (AP-G1).

| Case | Line | Exit |
|---|---|---|
| Proxy mode starts | `zygo: agy uses profile <name> through the zygo proxy` | — |
| `proxy` asked with no explicit profile | `zygo: agy uses the proxy only with a profile; add --profile <name>` | 2 |
| Profile not found or not valid | `zygo: profile <name>: <reason>; agy was not started` | 2 |
| No usable provider | `zygo: profile <name> gives agy no usable provider for <role>; agy was not started` | 2 |
| `--server`, `[server] url` | `zygo: agy with a profile uses the local proxy only; remove --server` | 2 |
| agy argument `--server` | `zygo: agy --server is not available with a profile` | 2 |
| Proof failed | `zygo: agy did not use the zygo gateway; agy was not started. Look for a gateway in admin_settings.json and in ~/.gemini/config/config.json` | 1 |
| Resume, native conversation, proxy mode | `zygo: conversation <id> was made without a profile; resume it without --profile, or start a new conversation` | 2 |
| Resume, proxy conversation, native mode | `zygo: conversation <id> was made with profile <name>; add --profile <name>` | 2 |
| `--continue` that zygo cannot place | `zygo: name the conversation: --conversation <id>` | 2 |
| `zygo transport` in an agy session | `zygo transport: an agy conversation keeps its mode` | 2 |
| Proxy, conversation not admitted | `zygo: this conversation was made without a profile; start a new conversation` | (reply 403) |

## 11. Google's documents: what is known and what is not

This section reports what two pages say. It is not legal advice, and it does not say that a use is permitted.

Known:

- The enterprise gateway page documents `AGY_LLM_GATEWAY_URL`, `_API_KEY`, `_WIRE_PROTOCOL` (`genai` default, `openai`), `_CA_CERT`, `_MODELS` and `_HEADERS`. It says: "You can't use a gateway and sign in with a Google Account at the same time", and that `admin_settings.json` wins over environment variables. It is written for "developers using Gemini Enterprise".
- The Antigravity terms, item 6, forbid "using entitlements or credentials (such as OAuth tokens) provided by the Antigravity service … within third-party software", and "repurposing the Antigravity harness to act as a raw model proxy for an external agent loop or inference backend". They permit "running the unmodified Antigravity harness through its supported interfaces" and "calling it as a tool or subagent from another harness". Item 8 says that a third-party model has the terms of that model.

How the design relates to these texts:

- zygo reads, keeps and sends no Google credential. In gateway mode agy sends the zygo session token, not a Google token (F12).
- A session with a Google login has no gateway of zygo, and its conversations are refused in proxy mode (AP§8.1, AP§9).
- The agy program is not changed. It is configured through the gateway variables.
- In proxy mode agy is the agent loop and the models are those of the profile. The forbidden case names the other direction: the harness as a model source for another loop.

Not known:

- Whether a user with no Gemini Enterprise contract may use gateway mode. No text was found that permits or forbids it.
- Whether Google reads "raw model proxy" or "supported interfaces" in a way that covers this use.
- The tier variables, `_EXTRA_MODELS`, `_PROXY_URL` and the client certificate variables are not on the page. Google can change or remove them without notice.
- The page gives the header variable as `KEY: VALUE`; the runs used a JSON object, and it worked on 1.6.2.
- On a machine with a real Google login in the keyring, whether a function that the probe did not test (F15) uses that login. The probe used a made-up token. Such a request would go to Google, not to the proxy; AP-G3 holds, but text of a profile session would reach Google.

The current reasons in the conformance files say that the terms forbid a proxy for agy. That is stronger than the text of the terms. AP§13.3 corrects them.

## 12. What stays unavailable in proxy mode

- A team server, and each key that only a team server holds (AP§8.5).
- A role on a Claude login (AP§6.3).
- Web search (AP§7.5). Page reading stays: agy reads pages from the machine itself, with no model request.
- Image generation, and each request for a model name that is not a role: refused (AP§7.2).
- The role effort settings (D15, D17). The flag `--effort` of agy passes unchanged; its effect on a gateway request is not verified.
- A key helper: the token is in the environment (AP§8.1).
- The window rewrite, the `compact` tool, `zygo compact`, the status line, cache markers for the genai route, a usage row for each subagent.
- `:countTokens` and each other genai method: 404.
- A change of mode for a conversation (AP§9).

## 13. Changes

### 13.1 Files

| Part | Files |
|---|---|
| Mode and profile rules | `crates/zygo-launch/src/launcher.rs`, `crates/zygo-config/src/layers.rs`, `crates/zygo-config/src/profile.rs`, `crates/zygo-config/src/check.rs`, `crates/zygo-core/src/client/antigravity.rs` |
| Environment, arguments, proof | `crates/zygo-launch/src/env.rs`, `crates/zygo-launch/src/client/agy/mod.rs`, `crates/zygo-launch/src/launcher.rs`, `crates/zygo-proxy/src/session.rs` (the count of model list reads) |
| genai routes | `crates/zygo-proxy/src/routes.rs`, `pipeline.rs`, `forward.rs`, `errors.rs`, `models.rs`; new `crates/zygo-proxy/src/translate/genai_client.rs` |
| Mode record | `crates/zygo-core/src/resume_transport.rs`, `crates/zygo/src/cmd/hook.rs`, `crates/zygo/src/cmd/transport.rs` |
| Documents | `docs/conformance/agy.toml`, `docs/conformance/capabilities.toml`, `docs/premises.md`, `docs/live-checks.md`, `docs/passthrough.md`, the fixtures line of `CLAUDE.md` |

### 13.2 Fixtures

The files in `fixtures/agy/gateway/` were checked on 2026-12-22 with the patterns of `tests/forbidden_content.rs`: no forbidden word and no credential-shaped string. The key in them is the made-up text of the probe. The `X-Goog-Ext` value is a client tag. The paths start with `/probe/`.

| File | Result |
|---|---|
| `gateway-genai-text.json` | Keep: the form of a main request (labels, 18 tools, `generationConfig`). |
| `gateway-genai-tool-2-result.json` | Keep: a function call and its result with no ID. |
| `gateway-title.json` | Keep: a tier request with no label. |
| `gateway-compact.json` | Keep: several turns and two `user` turns in sequence. |
| `gateway-interactive-index.txt` | Keep: the hosts of one interactive session. |
| `gateway-genai-models.json` | Record again: its reply has no limit fields. |
| `gateway-genai-tool-1-call.json`, `gateway-mcp-2-result.json` | Delete: the same request form as the kept files. |
| `gateway-openai-text.json`, `gateway-openai-tool-1-call.json`, `gateway-openai-tool-2-result.json` | Delete: the rejected wire format. F14 keeps the facts. |
| `keymode-text.json` | Delete: the rejected mode. |

Each kept request is made smaller before the commit: the system text of Antigravity (about 14 KiB, text of Google) becomes one short made-up sentence, three function declarations stay (`read_file`, `search_web`, `call_mcp_tool`), and the conversation IDs become fixed made-up IDs. To record new: a model list with limits and the request that follows it, and a function call with a thought signature and its return (F18, F19).

### 13.3 Conformance reasons

Rule **(author)**: the grade file describes the default launch, native mode. No status changes, except A-12.1. Each reason that says that the terms forbid a proxy is replaced.

| Criteria | New reason |
|---|---|
| A-1.1 | Default launch is native by operator decision (2026-12-22). With an explicit profile each model request goes to the proxy route `/genai` (AP§7). |
| A-1.2, A-1.4 | agy has no key helper. In proxy mode the session token is the gateway key in the environment of agy (AP§8.1). |
| A-1.3 | The default launch keeps the login and the model host of the client by operator decision. zygo reads no login store. |
| A-2.1 to A-2.4 | The default launch sends no request to the proxy. In proxy mode `AGY_LLM_GATEWAY_HEADERS` sets the header (AP§7.4). |
| A-3.1 to A-3.3 | The default launch shows the native models. In proxy mode the list, the default model and the three tiers are roles (AP§7.2, AP§7.3). |
| A-4.1, A-4.2 | No mapping of the built-in subagents of agy to roles is verified. |
| A-9.3, A-9.5, A-9.12, A-16.1, A-17.2 | Not implemented for agy (AP§12). |
| A-10.1 | Add the rows of AP§8.1. |
| A-10.2 | True for the default launch. In proxy mode the token is in the environment of agy (AP§8.1). |
| A-12.1 | Becomes `met` with the launch tests of AP§13.4: an explicit profile applies through the session. |

The eight bar exceptions of agy in `docs/conformance/capabilities.toml` (A-1.1 to A-1.4, A-2.1 to A-2.4) have the same text and an approval of the operator. Their new text needs a new approval (AP§16).

### 13.4 Tests

No test uses a Google account, a real provider or the network.

- **Proxy, with a mock provider.** Each kept fixture request goes to the genai route of a test proxy whose provider is a local mock. The test compares the Messages request that the mock gets and the genai reply. Cases: text; a tool call and its result; the synthetic IDs are the same for the same history; a thought signature out and back; a signature of another model is dropped; thinking off when the block is missing; the model list with limits; an unknown model name; `search_web` removed; `googleSearch` refused; the conversation check of AP§9.3; an error in the Gemini form.
- **Launcher, with a stub `agy`.** The stub records its arguments and environment. For `models` it reads the list from the gateway URL of its environment, or does not, as the case says. Cases: no profile gives native mode with no line, also with `default_profile` set; a profile gives the environment of AP§8.1 and `--no-server`; an inherited zygo gateway family is removed in native mode, another one stays; the proof fails when the stub does not read the list, and agy does not start; each row of AP§9.2; each line of AP§10; `--server`; the precedence of each layer of AP§6.2.
- **Config check.** The pane rules of AP§6.2.
- **Live check**, by hand, in `docs/live-checks.md`: the real agy with an empty home folder against a zygo proxy whose provider is a local mock. It repeats the probe and writes the fixtures.

Each test runs in less than 10 seconds.

### 13.5 Order

1. **Native clean-up.** `default_profile` is not read for agy, the line of F2 goes, the zygo gateway family is removed in native mode, the reasons of AP§13.3 are corrected. An explicit profile still stops the launch.
2. **genai route, text and tools.** The stream route, the model list, the errors, with the mock provider tests. No launcher change.
3. **Proxy mode launch.** The rules of AP§6, the environment, `--no-server`, the proof, the lines, `--server`. A resume in proxy mode stops in this slice.
4. **Resume.** The mode record, the rows of AP§9.2, the conversation check of AP§9.3.
5. **Thinking.** `thinkingConfig` and the thought signature.
6. **Tiers and search.** The `:generateContent` route, the removal of `search_web`, the refusal of `googleSearch`.
7. **Live check and documents.** The new fixtures, `docs/premises.md`, `docs/live-checks.md`, A-12.1.

Slice 3 is the first that a user can reach. Slices 1 and 2 are safe alone.

## 14. Premises to verify

Each is a run with the real agy before or in the slice that needs it.

- **P1** (slice 3) On a machine with a real Google login in the keyring, gateway mode wins, the proof passes, and no model request goes to a Google host.
- **P2** (slice 3) `agy models` gives the same result while a shared server runs.
- **P3** (slice 3) agy shows the text of a gateway error to the user.
- **P4** (later) The `googleSearch` request and a reply that agy accepts.
- **P5** (slice 5) The effect of `--effort` and of each thinking level on `thinkingConfig`.
- **P6** (later) `labels.cascade_id` of a subagent request is not `labels.root_cascade_id`.
- **P7** (slice 4) The history of a compacted conversation, and whether `inputTokenLimit` sets the point of automatic compaction.
- **P8** (slice 6) Which requests use `:generateContent`, and the model names of the functions that F15 lists as not tested.

## 15. Acceptance

1. `zygo agy` with no profile starts native: no proxy, no `AGY_*` variable from zygo, no line about profiles, also with `default_profile` set.
2. `zygo agy --profile <name>` starts agy with the environment of AP§8.1 and `--no-server`, after a proof that passed.
3. A loadout pane with `kind = "agy"` and `profile` starts in proxy mode. `[user] transport = "proxy"` alone does not.
4. With a stub that does not read the model list, agy is not started and the exit code is 1.
5. A profile that is not found, a role pinned to a `claude` provider, and a main role with no usable provider each stop the launch with exit 2. agy never starts "without the profile".
6. In native mode an inherited gateway family with `x-zygo-session` is removed; one without it stays.
7. In proxy mode an inherited `AGY_LLM_GATEWAY_MODELS`, `GEMINI_API_KEY` and `AGY_ADC_AUTH` are not in the environment of agy.
8. The model list holds the roles with their limits. A request for a Gemini model name is refused and reaches no provider.
9. A tool call and its result pass the mock provider with stable IDs. A thinking block returns through the thought signature for the same model and is dropped for another.
10. Each row of AP§9.2 gives its result. A request with a `model` turn and an ID that is not admitted gets 403.
11. `--server`, `[server] url` and the agy argument `--server` stop a launch in proxy mode.
12. The three removed lines of AP§10 are in no source file and no test.
13. No reason in `docs/conformance/agy.toml` says that the terms forbid a proxy.
14. The precedence of each layer of AP§6.2 has a test, and the resolved mode reaches the launcher, the adapter and the proxy session.

## 16. Decisions for the operator

1. **The new text of the eight bar exceptions** (AP§13.3). They have an operator approval, so the author cannot change them. Recommended: approve the texts of AP§13.3.
2. **Use of gateway mode outside a Gemini Enterprise contract** (AP§11). The documents do not answer it. Recommended: go on, with the limits of AP§8 and AP§9, and keep proxy mode off by default.
3. **A gateway family that zygo did not make stays in native mode** (AP§8.1). Then a default launch can use the user's own gateway and not the Google login. Recommended: keep it; the other choice removes each gateway family in native mode.
