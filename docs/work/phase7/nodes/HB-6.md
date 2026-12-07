# HB-6 — `zygo auth server add|list|rm` stores, lists and removes the team server token

**Size:** 2 🥟
**Capability:** implementation
**Spec:** design.md §2 item 4; D4 (accepts D6 of `docs/work/phase6/decisions.md`); A§5.7 (`docs/specs/2026-12-03-auth-providers-design.md:142`)
**Files:** `crates/zygo/src/cmd/auth.rs`, `crates/zygo/tests/auth_cli.rs`, `docs/specs/2026-12-03-auth-providers-design.md`
**Consumes:** `set_reporting` (HB-5)
**Produces:** `zygo auth server add` (reads the token from stdin into the `keychain:` ref of `cfg.server.token`), `zygo auth server list` (the line `server <ref> set|missing`, or `server no key`), `zygo auth server rm`; `zygo auth server status` → exit 2 (usage). `zygo auth list` (no provider) prints the `server` line after the provider lines. When a provider named `server` is configured, `zygo auth server <verb>` acts on that provider, as `list` does for a provider named `list` (`auth.rs:131`). `keychain_name`, `key_add`, `key_list`, `key_rm` take `(label: &str, key: Option<&KeyRef>)` in place of `(p, def)`.
**Seams:** `run_in(tokens, ctx, store, …)` (`crates/zygo/src/cmd/auth.rs:121`) with a fake store, driven by `crates/zygo/tests/auth_cli.rs`.
**Acceptance:** `cargo test --locked -p zygo --test auth_cli` → exit 0; the new tests show: `server add` stores the stdin token under the ref of `[server] token`; `server list` shows `set` then, after `server rm`, `missing`; `zygo auth list` holds a `server` line; a provider named `server` keeps the provider verbs; `server status` exits 2; an `env:` ref for the token gives exit 2 with the variable name.
**Premises:** `cfg.server.token` is a `KeyRef` (`crates/zygo-config/src/schema.rs`, `ServerConfig`): it is → as written; it is a plain string → the label form reads it as a `keychain:` ref by the same parser as provider keys, and the amendment says so. The A§5.7 amendment (dated, citing D4) adds the `server` row to the verb table.
