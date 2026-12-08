# Phase 11 backlog

- The `zygo plugins` verb path that makes the scratch session copy has no test of its own [crates/zygo/src/cmd/plugin_verbs.rs] (found in ST-1)
- `plugin_host.rs` rebuilds the manifest `wasm` path because the check crate's `wasm_path` is `pub(crate)`; one shared accessor would remove the copy [crates/zygo-launch/src/plugin_host.rs] (found in ST-1)
- A failed team read in `migrate::run` returns `Ok` with no warning line, so a lasting team-server outage hides the skipped migration [crates/zygo-plugins/src/migrate.rs] (found in TR-1)
- The CI `check` legs on macOS and Windows have no Rust cache; their time on a PR run is not measured yet [.github/workflows/ci.yml] (found in CI-1)
