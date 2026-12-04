# PH-6 — `[plugin.<name>]` tables merge over the config layers, and a profile with `plugins_exact = true` loads

**Size:** 3 🥟
**Spec:** plugin host design PH§6.4 (`config` import: the plugin's own table, merged over the layers of §6.1), PH§6.9 (`plugins_exact`), PH§7 (`crates/zygo-config/`); PH§11 item 3 (`[plugin.<name>]`, `plugins_exact`); D22
**Files:** `crates/zygo-config/src/schema.rs`, `crates/zygo-config/src/profile.rs`, `crates/zygo-config/src/layers.rs`, `crates/zygo-config/src/typed.rs`, `crates/zygo-config/src/check.rs`, `crates/zygo-config/src/lib.rs`, `crates/zygo-config/tests/plugin_config.rs`
**Consumes:** —
**Produces:** `Config.plugin` (`BTreeMap<String, toml::Table>`: the `[plugin.<name>]` tables after the merge), `ProfileConfig.plugins_exact` (`bool`, default false)
**Seams:** `zygo_config::load` and `zygo_config::check` (test target `plugin_config`).
**Acceptance:** `cargo test --locked -p zygo-config --test plugin_config` → zero failures, with a test for each of: a `[plugin.<name>]` key of the repository layer wins over the user layer and the user layer over the team layer, key by key; a table for a plugin that is not installed loads and is kept; `plugins_exact = true` with a `plugins` map loads; `plugins_exact` outside a profile is refused by `config check`; a config with neither key loads as today
**Premises:** the selection that `plugins_exact` changes is in PH-7. The default set in `default_on` (`crates/zygo-config/data/marketplace.toml:7`) changes in PH-26, when the plugins exist in the pinned `act101` tag.
