# PH-2 — A plugin loads from its precompiled file; a missing, mismatched or bad file is compiled again

**Size:** 3 🥟
**Spec:** plugin host design PH§6.2 (precompiled cache), PH§6.15 (row "Precompiled modules"), PH§6.16 (third item), PH§13 (engine updates); PH§11 item 1 (precompiled cache hit, miss and bad file)
**Files:** `crates/zygo-plugin-host/src/cache.rs`, `crates/zygo-plugin-host/src/lib.rs`, `crates/zygo-plugin-host/tests/cache.rs`
**Consumes:** `Host::new` (PH-1), `PluginSource` (PH-1), `Host::load_set` (PH-1)
**Produces:** `zygo_plugin_host::cache::Cache::new(dir: &Path) -> Cache` (the folder `~/.cache/zygo/plugins/`), `cache::file_name(digest: &str) -> String` (`<digest>-<engine>.cwasm`; `<engine>` is the wasmtime version and target), `Cache::precompile(&self, host: &Host, src: &PluginSource) -> anyhow::Result<PathBuf>`, `Host::load_set_cached(&self, plugins: Vec<PluginSource>, cache: &Cache, faults: Box<dyn FaultSink>) -> LoadedSet`
**Seams:** `Cache` and `Host::load_set_cached` (test target `cache`).
**Acceptance:** `cargo test --locked -p zygo-plugin-host --test cache` → zero failures, with a test for each of: a precompiled file is used on the next load (hit); a missing file is compiled and written (miss); a file of another engine name is not used; a corrupt file is compiled again and the load succeeds; a file in a folder that another user can write is not trusted; a file whose name does not hold the verified digest is not used
**Premises:** "used" is shown by a counter or a hook of the cache, not by time (PH-C5).
