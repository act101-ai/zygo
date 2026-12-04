# PH-8 — `zygo usage --plugins` shows tokens, cost and time by plugin set, and each plugin with and without

**Size:** 2 🥟
**Spec:** plugin host design PH§6.8 (the verb); D20
**Files:** `crates/zygo/src/cmd/usage.rs`, `crates/zygo/tests/usage_plugins.rs`
**Consumes:** `query::plugin_sets` (PH-4), `Store::insert_plugin_set` (PH-4), `RequestRow.plugin_set` (PH-4)
**Produces:** `zygo usage --plugins` (the flag; with `--sync` it is a usage error, as `--modules` is)
**Seams:** `zygo usage` (test target `usage_plugins`, with rows written through `zygo_usage::Store`).
**Acceptance:** `cargo test --locked -p zygo --test usage_plugins` → zero failures, with a test for each of: two sets with request rows give one group each with their sums; a plugin in one set and not the other shows a with and a without figure; rows with a null set are one group; `--plugins --sync` is a usage error; `--session` and `--since` filter the rows
**Premises:** the usage line `USAGE` of `crates/zygo/src/cmd/usage.rs:21` gets the flag; the help golden `crates/zygo/tests/golden/help/` changes only when the verb help names the flags (a change named in the node's report).
