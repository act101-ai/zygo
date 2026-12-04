# Backlog

Found during the run and not fixed now, one line each.

- AP-1 (for AP-8): in login mode, `/model <name>` writes `"model"` into the user's `~/.claude/settings.json`, also with `--setting-sources project`; a session's `/model` changes the operator's default model outside zygo. Evidence: `scripts/premises/live-login-roles.sh` saves and restores the key.
- AP-1 (for AP-8): an interactive Claude Code start first sends one request with the account's default vendor model id (`claude-opus-5-5`, no tools) before `/model`; AP-8 must cover it (`ANTHROPIC_MODEL` is set in `crates/zygo-launch/src/client/claude_code/mod.rs:196`). Evidence: `fixtures/claude-code/live/pa5/requests.json` seq 9.
- AP-1: Claude Code warns that the model `lead` is unknown and assumes a 1M-token context; the effect of a `behavesAs` row in login mode is not tested.
- AP-1: each Claude Code start sends `HEAD /api/hello` to the base URL with no credential; the proxy must not treat it as a model request.
- AP-1: PA5 is not tested on macOS (Keychain login) or with the model-row variables (`ANTHROPIC_DEFAULT_*_MODEL`, `CLAUDE_CODE_SUBAGENT_MODEL`).
- AP-1: the live PA5 run leaves transcript folders under `~/.claude/projects/` and trusted `projects` entries in `~/.claude.json` for its temporary repositories; the script deletes none of them.
- AP-3 (for AP-4, AP-17): a user layer cannot remove a built-in route; routes merge by (model, provider), so a user `[[model]]` with a built-in id keeps the built-in `anthropic` route first and the user's routes follow as fallbacks (`crates/zygo-config/src/layers.rs:369`). The only control is to replace or disable `[provider.anthropic]`.
- AP-3: a user `[[model]]` that replaces a built-in model whole loses the built-in `[model.facts]` (behaviour before this program).
- AP-3: the fixed-dialect check skips `codex` routes until AP-13 fills `ProviderKind::Codex.fixed()` (`crates/zygo-config/src/provider_kind.rs:45`).
- AP-2: `scripts/premises/tls_recorder.py:36`, `:41` serve only `api.anthropic.com` and drop `Authorization`; `live-codex-login.sh` carries its own recorder.
- AP-2: `fixtures/codex-login/result.json:148` `response_content_type` is null for the model request; cause not found.
- AP-2: `docs/premises.md:7` Codex minimum is `0.172.0`; PA1 to PA3 ran on 0.173.0.
- AP-2 (for AP-13): Codex tries a WebSocket on the responses path before HTTPS; the PA1 plan type is `prolite`, not Pro (A§7 PA3).
- AP-5 (high, see the ledger row on the server token): no CLI stores, lists or removes the `[server] token` keychain entry after `zygo keys` is removed; old `crates/zygo/src/cmd/keys.rs:135` listed it.
- AP-5: `crates/zygo-config/src/keys.rs:298-301` `Auto::set_reporting` stores in the OS store, then fails on a corrupt key file and returns `Err`; `zygo auth <p> add` exits 1 but the new key is stored.
- AP-5: `zygo auth` `run()` probes the OS key store before it parses arguments.
- AP-4: `crates/zygo-proxy/src/session.rs:320` `SessionState::status()` looks up the main role's raw `model`; a pinned role (`m@p`) shows as `m@p` with no window data before the first request. Fix: use `pin::parse(..).model`.
- AP-4 (for AP-8): the OpenCode TUI pick passes `zygo/<role>@<provider>` into OpenCode's inline `model` as typed (`crates/zygo-launch/src/client/opencode/mod.rs` near line 282).
- AP-4: only `<model>@<provider>[1m]` is accepted; `<model>[1m]@<provider>` gives `zygo_unknown_model`.
- AP-4: `config check` checks only pin faults in a profile value; a profile's unknown model is still left to `profile::validate` at launch.
- AP-6: `zygo-proxy` has two types named `RequestCtx`: `kind::RequestCtx` (`crates/zygo-proxy/src/kind/mod.rs:17`) and the pipeline's (`crates/zygo-proxy/src/pipeline.rs:46`).
- AP-6: `kind::usable` leaves out the `require_zdr` check; the contract's signature gives it no config.
- AP-6 (until AP-7): `crates/zygo-proxy/src/passthrough.rs:206`: a passthrough session with a user `claude` or `codex` provider now gets 503; before it was sent with no credential.
- AP-7 (for AP-8, AP-9): a `--passthrough` session resolves a vendor id as a direct catalog id with the `anthropic` route first, so with `ANTHROPIC_API_KEY` set it goes out on the key, not the login (`crates/zygo-config/data/catalog.toml`, `crates/zygo-proxy/src/resolve.rs`).
- AP-7: in key mode with no Anthropic key, a built-in Claude model now gives `zygo_provider_unavailable`, not `zygo_provider_key_missing`: the `claude` route drops for "no login" (`crates/zygo-proxy/src/provider.rs:127`).
- AP-7 (for AP-8): `kind::usable` is always false for `claude` (no request headers); do not use it unchanged to choose login mode (`crates/zygo-proxy/src/kind/mod.rs:110`).
- AP-7 (for AP-16): `docs/passthrough.md:21` names the old error codes, and `crates/zygo-proxy/tests/claude_kind.rs:1489` checks for them.
- AP-7: a login-mode session reports no `model` in status before its first request (`crates/zygo-proxy/src/session.rs:327`).
- AP-8 (review): in serve mode every key counts as present, so only a pin gives login mode; the decision reads the local config, not the server's team config (`crates/zygo-launch/src/launcher.rs:500`, `launch_mode.rs` `launch_keys`). Not in the contract.
- AP-8 (for AP-9): the ignored test `crates/zygo/tests/workspace_definition.rs:907` (`e3_item_15_a_pool_member_with_a_profile`) now fails: with no `anthropic` key a non-pool member starts in login mode.
- AP-8: fixtures `crates/zygo-launch/tests/fixtures/claude_code/env-passthrough.json` and `agents-passthrough.json` are no longer read; `settings-passthrough.json` is kept only by the list at `claude_code.rs:1998`.
- AP-8 (for AP-16): `docs/live-checks.md:777`, `docs/specs/2026-11-18-zygo-design.md:638-639`, `docs/specs/2026-11-20-workspaces-design.md:655` quote the old "--passthrough" and role-name refusal texts.
- AP-8 (for AP-9): `--passthrough` still drops the profile (`crates/zygo-launch/src/launcher.rs:443`).
- AP-8: `crates/zygo-launch/tests/plugin_delivery_store.rs` fails in parallel when `/tmp` is nearly full ("No space left on device"); it passes with `--test-threads=1`.
