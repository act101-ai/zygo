# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

- Build: `cargo build --release`. Toolchain: Rust 1.98 (`rust-toolchain.toml`).
- Format: `cargo fmt --all` (`rustfmt.toml`). CI checks `cargo fmt --all --check`.
- All tests: `cargo test --workspace --locked --no-fail-fast`
- One crate: `cargo test -p zygo-proxy`
- One test: `cargo test -p zygo-proxy --test passthrough <test_name>`
- Install scripts: `sh scripts/test-install.sh` (macOS, Linux), `pwsh scripts/test-install.ps1` (Windows)
- Docs checks: `sh scripts/check-premises.sh` (also in the CI `premises` job), `cargo test -p zygo-core --test conformance` (also in the workspace tests). Write `docs/conformance.md` and `docs/conformance.json` again: `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance conformance_tree`

CI (`.github/workflows/ci.yml`) runs the cargo tests on ubuntu-latest only (it first installs `libdbus-1-dev` and `pkg-config`) and the install-script test on ubuntu-latest, macos-latest and windows-latest. The `scope` job selects the crates that the change touches plus their dependents, and the tests run for those only. The `scope-test` job runs the scope script tests (`python3 scripts/ci/scope_test.py`) on each run; the `fmt` job (ubuntu-latest) runs `cargo fmt --all --check` on each run. The `premises` job (ubuntu-latest, macos-latest) runs the premise script tests and `sh scripts/check-premises.sh` when a file that it reads changed. A branch gets CI through its pull request only. Changes to `docs/**`, `README.md`, `CLAUDE.md` or `LICENSE` alone start no CI, except the docs files that the tests read: `docs/passthrough.md`, `docs/premises.md`, `docs/live-checks.md`, `docs/conformance.md`, `docs/conformance.json`, `docs/conformance/**`, `docs/specs/2026-11-18-zygo-design.md`, `docs/specs/2026-11-20-workspaces-design.md`.

## Architecture

zygo is one binary that wraps a coding agent. The base spec is `docs/specs/2026-11-18-zygo-design.md`; later specs in `docs/specs/` extend it.

Launch (`zygo claude`, `zygo opencode`; spec §8.2): the launcher loads the config, starts the proxy in its own process on `127.0.0.1`, creates the session directory `~/.cache/zygo/sessions/<session>/`, syncs plugins, writes the agent's per-session config and starts the agent as a child. The agent calls zygo back: `zygo hook <name>` (hooks, status line) and `zygo mcp` (tools `compact`, `result_*`, `work_*`, `workspace_down`, `mail_*`). Each model request passes the proxy stages identity, resolution, meter, cache, provider, redaction (§7.3). `zygo serve` runs the proxy as a team server; hooks, MCP, results and plugins stay local. `zygo up` and `zygo down` drive tmux; there is no daemon.

Crates, in dependency order:

- `zygo-core`: ids, paths, session directory, hook payloads.
- `zygo-config`: config layers and built-in data; `zygo-usage`: usage store.
- `zygo-redact`, `zygo-results`, `zygo-plugins`, `zygo-work`: redaction, result store, marketplaces, work units.
- `zygo-proxy`: server, request pipeline, provider translation.
- `zygo-workspace`: workspace state, snapshot, loadouts, drain, tmux.
- `zygo-mail-sync`: mail sync between machines over a side branch of the remote.
- `zygo-mcp`, `zygo-hooks`: the two callback entry points.
- `zygo-launch`: launcher and agent adapters.
- `zygo`: the CLI; verbs in `src/cmd/`.

Configuration layers, lowest first (§6.1): built-in defaults, team config, user config `~/.config/zygo/config.toml`, repository `.zygo.toml`, profile, launch flags, session overrides.

- `fixtures/`: test data from the pinned agents (`claude-code`, `opencode`, `codex`), tmux, the `act101` marketplace and act-lite (`act-lite`: help, status and MCP tool output, language list); `shaping`: command output cases for output shaping; `mail-sync`: the record of the live run of mail sync premise SP1. `scripts/premises/run-all.sh` rewrites the agent fixtures.
- `tests/forbidden_content.rs`: a test target of `crates/zygo`; scans every file for forbidden words and credential-shaped strings.
- `tools/test-edits`: crate `zygo-test-edits`, the one workspace member outside `crates/`; the helper of the per-node test-edit check. Run: `sh scripts/check-test-edits.sh <parent> <node file>`; the script builds the helper from `<parent>`. Tests of the script: `sh scripts/test-check-test-edits.sh`.
- `docs/premises.md`, `docs/conformance.md`: results per agent premise and capability, with the pinned minimum versions. `docs/passthrough.md`: passthrough risk and limits.

## Releases

- Patch number: an odd number (for example 0.4.1, 0.4.3) is a release of the project's own changes. An even number (for example 0.4.2) is only for a release that corrects a defect that a person outside the project reported.

## Work graphs

- Work programs live in `docs/work/<program>/`.
- When a work graph is complete (every node `DONE` or `DROPPED`), the delivery pull request deletes `graph.md`, `history.md` and `nodes/`. `decisions.md` and `design.md` stay. A `backlog.md` stays only when it has open lines. Git history keeps the deleted files.
- A graph with an open node keeps all its files.
