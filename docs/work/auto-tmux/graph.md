# Auto-tmux Work Graph

<!-- work-graph -->

**Goal:** Interactive `zygo claude`, `zygo agy`, and `zygo opencode` launches outside tmux auto-wrap into tmux by default on Unix via ephemeral grouped views, with scoped `auto_tmux` opt-out, grouped-session workspace compatibility, clean-vs-error exit handling, updated specs, and a v1.5.1 release bump.
**Authority:** design.md
**Run:** parallel=3 · worktrees=.worktrees/auto-tmux/ · disk-per-node=10G

## Global constraints

- Interactive `zygo claude`, `zygo agy`, and `zygo opencode` launches outside tmux auto-wrap by default on Unix, reversing W§14 and E AU3 — D2
- Repository launches share one `zygo-<name>` workspace tmux session and attach via ephemeral grouped views (`destroy-unattached on`) pointed at the new window; `down`, `ls`, `snapshot`, and `hand_start` stay group-aware — D3
- Auto-wrapped sessions use tmux's default server unless workspace state has a saved `tmux_socket` or a systemd slice is configured; AU54 and AU62 checks apply before calling tmux — D4
- Non-repository launches wrap under `zygo-<folder>` on the default server without creating `workspace.json`; `auto_tmux` (default `true`) is resolved in one function across team, user, repository, profile, and `--no-tmux`/`--tmux` layers — D5, CLAUDE.md
- Non-interactive/nested launches (`-p`/`--print`, `opencode run`, non-TTY stdin/stdout, `ZYGO_SESSION` set), `$TMUX` launches, and native Windows (OP5) never wrap or nest tmux — D6, D7
- Auto-wrapping in a `down` workspace creates only the launched window and never expands a loadout; clean exit closes the window while non-clean exit keeps `$SHELL` open with error/resume output — D8, D9
- Missing/old tmux (< 3.2) or foreign `zygo-<name>` without matching `@zygo-ws` warns once and falls back to direct launch by default, or exits 1 with explicit `--tmux` — D10
- Release this work as `v1.5.1` in this PR (`Cargo.toml` and `Cargo.lock`) — D11
- Keep `crates/zygo-workspace` and `plugins/zygo-workspace` aligned on workspace config and grouped-session behavior, and format both workspaces — CLAUDE.md

## Verification floor

- Format (main): `cargo fmt --all --check`
- Format (plugins): `cargo fmt --manifest-path plugins/Cargo.toml --all --check`
- Binary check: `cargo check --locked -p zygo --bin zygo`
- Plugin build: `sh scripts/build-plugins.sh zygo-workspace`
- Premise records: `sh scripts/check-premises.sh`
- Full tests: `cargo test --workspace --locked --no-fail-fast`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| N1 | Scoped `auto_tmux` config resolution across all layers and `zygo config check` validation (3 🥟) | — | DONE | implementation | ead7aa835; acceptance pass |
| N2 | Grouped-session multiplexer operations, D4 server selection, and group-aware `down`, `ls`, and `snapshot` in core and plugin (8 🥟) | — | DONE | judgment | 40b98a9fe; acceptance pass |
| N3 | Group-aware `hand_start` and auto-wrapped window exit lifecycle (`ws wrap`) (5 🥟) | N2 | DONE | judgment | b9ce245d8; acceptance pass |
| N4 | Launch eligibility, `--no-tmux`/`--tmux` flags, and end-to-end auto-tmux wrapping for repo and non-repo launches (13 🥟) | N1, N2, N3 | DONE | judgment | 29b62e731; acceptance pass |
| N5 | Update specifications (W§14, E OP1/AU1/AU3/§5.1, base §18.1/§18.3) and bump workspace version to `1.5.1` (2 🥟) | N4 | DONE | mechanical | 79df2ce38; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-23 | Graph created from design.md (with D11 v1.5.1 release scope). |
| 2026-12-23 | N1 finding for the completion fix pass: team [workspace] auto_tmux does not reach zygo serve clients (TEAM_SECTIONS, crates/zygo-proxy/src/team.rs:155; serve_client.rs:273) |
| 2026-12-23 | N2 finding for the completion fix pass: stuck-build repair kills only the base session, attached views keep its panes alive (crates/zygo-workspace/src/repair.rs:134) |
| 2026-12-23 | N3 findings to check in the completion review: a cleanly closed last pane stays in the saved layout, so a later zygo up may rebuild it; zygo down during a clean exit is untested; detach-on-destroy off moves the terminal to another session (crates/zygo/src/cmd/ws.rs close_views) |
| 2026-12-23 | N4 findings for the fix pass: a wrap into a down workspace lets the next snapshot replace the saved panes (snapshot.rs:362); claude -- --version or mcp list wraps and its output vanishes (auto_tmux.rs:134) |
| 2026-12-23 | N4 finding for the fix pass: profile auto_tmux defined only in .zygo.toml is not read (auto_tmux.rs:161) |
| 2026-12-24 | completion review: 80925251f |
