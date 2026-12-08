# Phase 11 backlog

- The `zygo plugins` verb path that makes the scratch session copy has no test of its own [crates/zygo/src/cmd/plugin_verbs.rs] (found in ST-1)
- `plugin_host.rs` rebuilds the manifest `wasm` path because the check crate's `wasm_path` is `pub(crate)`; one shared accessor would remove the copy [crates/zygo-launch/src/plugin_host.rs] (found in ST-1)
- A failed team read in `migrate::run` returns `Ok` with no warning line, so a lasting team-server outage hides the skipped migration [crates/zygo-plugins/src/migrate.rs] (found in TR-1)
- The CI `check` legs on macOS and Windows have no Rust cache; their time on a PR run is not measured yet [.github/workflows/ci.yml] (found in CI-1)
- `plugins/target/` (the build output of the plugin workspace) is not in `.gitignore`, so a node checkout that builds the plugins is dirty at `keep` [.gitignore:1] (found in ML-1)
- `admin.rs` builds a forget probe with `Workspace::new`, which now draws a random `created` token that is never written [plugins/zygo-workspace/src/admin.rs:882] (found in ML-1)
- The plugin `in_slice` accepts the slice part at any depth; the core accepts it only below a `user@<digits>.service` part (D4 rule, commit 1b6c9be9) [plugins/zygo-workspace/src/up.rs:1400] (found in ML-3)
- The host `probe.cgroup` truncates a file over 64 KiB and does not refuse it, unlike the build-machine form [crates/zygo-plugin-host/src/imports/members.rs:243] (found in ML-3)
- The host `cgroup` ignores its `proc` argument and reads `/proc`, so `UpOpts.proc_dir` has no effect in the component [crates/zygo-plugin-host/src/imports/members.rs:221] (found in ML-3)
- A tmux call cut by the workspace hook budget still prints "tmux timed out after 2 s" [plugins/zygo-workspace/src/mux/mod.rs:512] (found in ML-2)
- OC-PARSE stays `fail`: the live check expects `run -mzygo/code` to give a model, and OpenCode 2.4.3 refuses it (P3) [docs/live-checks.md] (found in OP-1)
- `EXTERNAL` in the pin parser is a hard-coded list that duplicates the external source of `marketplace.toml` and can drift from it [crates/zygo-config/src/pin_parse.rs] (found in MP-3)
