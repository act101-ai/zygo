# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

- Build: `cargo build --release`. Toolchain: Rust 1.98 (`rust-toolchain.toml`).
- Format: `cargo fmt --all` (`rustfmt.toml`); for the plugins, `cargo fmt --manifest-path plugins/Cargo.toml --all`. CI checks `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check`.
- All tests: `cargo test --workspace --locked --no-fail-fast`
- One crate: `cargo test -p zygo-proxy`
- One test: `cargo test -p zygo-proxy --test claude_kind <test_name>`
- Install scripts: `sh scripts/test-install.sh` (macOS, Linux), `pwsh scripts/test-install.ps1` (Windows)
- Docs checks: `sh scripts/check-premises.sh` (also in the CI `premises` job), `cargo test -p zygo-core --test conformance` (also in the workspace tests). Write `docs/conformance.md` and `docs/conformance.json` again: `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance conformance_tree`
- Premise script tests: `sh scripts/test-check-premises.sh` runs every case in about 3 minutes. It is exempt from the 10 s per-test limit (operator, 2026-12-09; `docs/work/backlog-remediation-3/decisions.md` D3).

CI (`.github/workflows/ci.yml`) starts for each pull request and each push to `main`, and `release.yml` calls it before the builds. No change is filtered out: a docs-only change starts CI too. A branch gets CI through its pull request only. The plan and the pass records decide what runs: the `scope` job (`python3 scripts/ci/scope.py plan`) gives each unit (a workspace crate, `install`, `premises`) a hash of its inputs and reads the pass records, which are git refs `refs/ci/pass/<system>/<unit>/<hash>/r`. A unit that passed with the same hash in an earlier run does not run again; the `record` job writes a record for each unit that ran and passed. The cargo tests run on ubuntu-latest only, spread over at most 4 parallel `test-shard` jobs (shards): `scope.py` splits the planned crates by a weight table that it holds, each crate runs in exactly one shard, and each shard makes one `cargo test --locked --no-fail-fast -p <crate>` call for each of its crates (the job first installs `libdbus-1-dev` and `pkg-config`, and builds the plugins when its shard holds a `DEFAULT_SET` crate). The `test-shard` job reads the Rust cache and does not save it; the `test` job, the check that the main ruleset requires, passes when each shard passed or none started; the `cache` job builds and saves that cache on a push to `main`, when no cache exists for the key. The `check` job runs `cargo check --locked -p zygo --bin zygo` (no feature, no test) on ubuntu-latest, macos-latest and windows-latest when the plan holds the crate `zygo`; a failed `check` fails the `test` check and stops the record of `zygo`. The install-script test runs on ubuntu-latest, macos-latest and windows-latest. The `premises` job (the premise script tests and `sh scripts/check-premises.sh`) runs on ubuntu-latest and macos-latest. The `scope-test` job runs the script tests (`python3 -m unittest discover -s scripts/ci -p '*_test.py'`) on each run; the `fmt` job (ubuntu-latest) runs `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` (the plugin workspace) on each run. The format check is not a unit: it has no pass record. `.github/workflows/ci-prune.yml` deletes each day the records whose commit is older than 14 days. Design: `docs/specs/2026-11-29-ci-result-cascade-design.md`.

## Architecture

zygo is one binary that wraps a coding agent. The base spec is `docs/specs/2026-11-18-zygo-design.md`; later specs in `docs/specs/` extend it.

Launch (`zygo claude`, `zygo opencode`; spec §8.2): the launcher loads the config, starts the proxy in its own process on `127.0.0.1`, creates the session directory `~/.cache/zygo/sessions/<session>/`, syncs plugins, writes the agent's per-session config and starts the agent as a child. The agent calls zygo back: `zygo hook <name>` (hooks, status line) and `zygo mcp` (tools `compact`, `result_*`, `work_*`, `plan_status`, `workspace_down`, `mail_*`). Each model request passes the proxy stages identity, resolution, meter, cache, provider, redaction, plugin (§7.3). `zygo serve` runs the proxy as a team server; hooks, MCP, results and plugins stay local. `zygo up` and `zygo down` drive tmux; there is no daemon.

Crates, in dependency order:

- `zygo-core`: ids, paths, session directory, hook payloads; the module data registry (`module`: `Module`, one descriptor file for each module, the order lists; host contract design HC§6.2).
- `zygo-config`: config layers and built-in data; `zygo-usage`: usage store.
- `zygo-redact`, `zygo-results`: redaction, result store.
- `zygo-plugin-host`: the plugin host: the WebAssembly engine, the host interface `zygo:host` (`wit/`), manifests, rights and call limits (plugin host design PH§6.2).
- `zygo-plugins`, `zygo-work`: marketplaces, work units.
- `zygo-proxy`: server, request pipeline, provider translation.
- `zygo-workspace`: workspace state, snapshot, loadouts, drain, tmux.
- `zygo-mcp`, `zygo-hooks`: the two callback entry points.
- `zygo-launch`: launcher and agent adapters.
- `zygo`: the CLI; verbs in `src/cmd/`.
- `zygo-scan`: no code; owns the scan test target `forbidden_content`.
- `fixtures/`: test data from the pinned agents (`claude-code`, `opencode`, `codex`, `agy` including `agy/gateway` shrunk recordings of agy 1.6.2 gateway mode), tmux, the zygo marketplace (`zygo-marketplace`: the premise records MK-P1 to MK-P3 and the pin file of the prerelease run) and act-lite (`act-lite`: help, status and MCP tool output, language list); `shaping`: command output cases for output shaping; `mail-sync`: the record of the live run of mail sync premise SP1. `scripts/premises/run-all.sh` rewrites the agent fixtures; its OpenCode step (`run-opencode.sh`) needs OpenCode 2.x and writes `fixtures/opencode/` (the OpenCode 2.4.3 data).
- `tests/forbidden_content.rs`: a test target of `crates/zygo-scan`; scans every file for forbidden words and credential-shaped strings.
- `tools/test-edits`: crate `zygo-test-edits`, the one workspace member outside `crates/`; the helper of the per-node test-edit check. Run: `sh scripts/check-test-edits.sh <parent> <node file>`; the script builds the helper from `<parent>`. Tests of the script: `sh scripts/test-check-test-edits.sh`.
- `plugins/`: the first-party zygo plugins, a cargo workspace outside the main build (plugin host design PH§6.10): `zygo-plugin-api` (the guest bindings) and the default set `zygo-compact`, `zygo-hud`, `zygo-shaping`, `zygo-mail`, `zygo-workspace`, `zygo-work`, each a `wasm32-wasip2` crate with its manifest `zygo/plugin.toml`. Build: `sh scripts/build-plugins.sh [<name> ...]` writes `target/plugins/<name>/`; no `.wasm` file is committed.
- `marketplace/`: the files of the zygo marketplace that the repository keeps: `README.md`, `LICENSE`, `marketplace.head.json` (it lists `act-lite`, `act101-skills` and `structured-dialog` as external entries). `sh scripts/build-marketplace.sh` makes the whole tree in `target/marketplace/` (the plugins of `plugins/` and the client plugin `zygo:zygo`, written by `cargo run -p zygo-plugins --example client_plugin`). The release job `marketplace` runs `sh scripts/publish-marketplace.sh`, which pushes the tree to `act101-ai/zygo-marketplace` and tags it; no committed file holds a pin. Design: `docs/specs/2026-12-07-zygo-marketplace-design.md`.
- `docs/premises.md`, `docs/conformance.md`: results per agent premise and capability, with the pinned minimum versions. `docs/passthrough.md`: passthrough risk and limits.

Configuration layers, lowest first (§6.1): built-in defaults, team config, user config `~/.config/zygo/config.toml`, repository `.zygo.toml`, profile, loadout pane, launch flags, session overrides.

Configuration scope rule (operator, 2026-12-06): each setting that a user can choose is a scoped value. When you add or change a feature that has such a setting:

- Give the setting a key or flag at each layer where it can apply: `[user]`, `[profile.<name>]`, the loadout pane, the launch flag and the session verb (`zygo <verb>` at run time).
- The highest layer that sets a value wins. With no layer set, the built-in default applies.
- Resolve the layers in one function, at launch; a session override stays above the config layers, also at resume.
- `zygo config check` refuses a bad value at each layer. At launch, a bad value is skipped to the next lower layer, with one warning line.
- Test the precedence of each layer, and test that the resolved value reaches its consumers.

## Releases

- Version numbering: `*.0` releases (for example `1.0.0`, `1.1.0`) are minor/major releases of the project's own changes. For patch releases (`x.y.z` with `z > 0`), an odd patch number (for example `1.0.1`, `1.0.3`) is a release of the project's own changes, and an even patch number (for example `1.0.2`) is only for a release that corrects a defect that a person outside the project reported.

## Work graphs

- Size work items in 🥟 as `docs/sizing.md` says.
- Work programs live in `docs/work/<program>/`.
- When a work graph is complete (every node `DONE` or `DROPPED`), the delivery pull request deletes `graph.md`, `history.md` and `nodes/`. `decisions.md` and `design.md` stay. Git history keeps the deleted files.
- A graph with an open node keeps all its files.
- Findings that a program does not fix go to the global backlog `docs/backlog.md`, one line each, with a `[source:line]` tag. A batch program takes its lines from there, and its delivery removes the lines that it closed. When the work-graph tool writes a program `backlog.md`, the delivery moves its open lines into `docs/backlog.md` and deletes the file.
