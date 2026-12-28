# Auto-tmux wrapping for direct launches: design

Program `auto-tmux`. Decisions: `decisions.md` in this folder.
Base specs: `docs/specs/2026-11-18-zygo-design.md` (`§n`), `docs/specs/2026-11-20-workspaces-design.md` (`W§n`), `docs/specs/2026-11-30-auto-enlistment-design.md` (`E§n`), `docs/work/zygo-restore/design.md`.

## 1. Intent

On 2026-11-30 the operator requested automatic enlistment into tmux so interactive agent sessions survive terminal closes, disconnects, and desktop compositor crashes. The specs instead recorded auto-enlistment without tmux (E AU3) and rejected auto-tmux on direct launches (W§14). As a result, `zygo claude`, `zygo agy`, and `zygo opencode` launched outside tmux run directly on the calling terminal's PTY and die with the terminal.

This design reverses W§14 (*Auto-tmux on `zygo claude`*) and E AU3 (*no tmux on auto-enlistment*). Interactive launches outside tmux wrap into tmux by default on Unix, making repository launches real pane members of their workspace session and protecting non-repository launches in a folder session.

## 2. Goals

- G1 (D2): Interactive `zygo claude`, `zygo agy`, and `zygo opencode` launches outside tmux auto-wrap into tmux by default on Unix so sessions survive terminal closes and crashes.
- G2 (D3): Multiple terminals in the same repository share one `zygo-<name>` workspace tmux session as pane members. Each terminal attaches through an ephemeral grouped view session (`destroy-unattached on`) pointed at its own window so tabs view independent windows without resizing or stealing focus from each other.
- G3 (D4): Auto-wrapped sessions use tmux's default server (so plain `tmux ls` and `tmux attach` see them) unless the workspace already has a saved `tmux_socket` or a configured systemd slice.
- G4 (D5): Launches outside a git repository also auto-wrap in tmux under `zygo-<folder>` on the default server without creating a workspace state record.
- G5 (D5): A scoped `auto_tmux` setting (default `true`) and `--no-tmux` / `--tmux` launch flags control opt-out following `CLAUDE.md`'s configuration scope rule.
- G6 (D6–D10): Safe boundaries for non-interactive and nested launches, existing `$TMUX`, clean vs non-clean exits, missing/old/foreign tmux, and native Windows (OP5).

## 3. Non-goals

- Expanding workspace loadouts when starting `zygo claude`, `zygo agy`, or `zygo opencode` in a `down` workspace (D8; `zygo up` owns loadouts).
- Nesting tmux when `$TMUX` is already set (D7).
- Wrapping non-interactive, print/piped, or agent-nested (`ZYGO_SESSION` set) launches (D6).
- Native Windows tmux support (D7, OP5).
- Changing `zygo restore` or `zygo up` slice behaviour beyond grouped-session compatibility.

## 4. Behaviour

### 4.1 Launch eligibility and fallback (D2, D5, D6, D7, D10)

- Auto-wrap applies when all of these hold: Unix, `auto_tmux` resolves to `true`, stdin and stdout are terminals (TTY), launch arguments are interactive (not Claude Code `-p` / `--print`, not OpenCode `run`), `ZYGO_SESSION` is unset, and `$TMUX` is unset.
- When `$TMUX` is already set: existing pane-member detection (`hand_start`) runs first; if inside a non-zygo tmux session, zygo never nests tmux and enlists directly in that pane.
- When tmux is missing or below the minimum version 3.2 (W§4 C1):
  - With default `auto_tmux = true`: print one warning line to stderr and fall back to a direct launch.
  - With explicit `--tmux`: exit 1 with an error line on stderr and start nothing.
- When `zygo-<name>` already exists on the target server without a matching `@zygo-ws` option (a foreign session): zygo never modifies or hijacks it.
  - With default `auto_tmux = true`: print one warning line to stderr and fall back to a direct launch.
  - With explicit `--tmux`: exit 1 with an error line on stderr and start nothing.

### 4.2 Inside a git repository (D2, D3, D4, D8)

- Locate the checkout and workspace id; create workspace state if absent (`tmux_session = zygo-<name>`, empty `loadout`, no loadout expansion).
- Server selection (D4):
  1. Saved `tmux_socket` if present in workspace state.
  2. Otherwise, the workspace's own socket if a systemd slice is configured for the workspace.
  3. Otherwise, tmux's default server (no `-S` flag).
- Apply the existing AU54 and AU62 socket path and privacy checks before calling tmux. Record the resolved `tmux_socket` in `workspace.json`.
- If `zygo-<name>` does not exist on the target server: create it with `@zygo-ws = <id>`, set `ZYGO_WORKSPACE=<id>` in the session environment, install workspace snapshot hooks, set `phase = up`, and launch the agent in the first window (working directory = caller's cwd, pane key assigned and recorded as a pane member in `workspace.json`).
- If `zygo-<name>` exists and `@zygo-ws == <id>`: add a new window in the caller's cwd and launch the agent as a new pane member (no loadout panes added).
- Window name: `--name` if given, else the derived member or checkout slug.
- Recursion prevention: the command running inside the tmux pane has `$TMUX` set (and `ZYGO_WORKSPACE` in a repository), so the inner launch enters `hand_start` (pane member) and never re-wraps.

### 4.3 Grouped attach and workspace command compatibility (D3)

- To attach the calling terminal without fighting other tabs attached to `zygo-<name>`:
  1. Create an ephemeral grouped session (`new-session -d -t =zygo-<name> -s <view>`).
  2. Set `destroy-unattached on` on `<view>` only (never on `zygo-<name>`).
     *(2026-12-27: the view now has `destroy-unattached off`, and zygo kills the view when its terminal leaves. The view still goes away with its terminal. With `on`, tmux before 3.8 can stop with a segmentation fault at a detach, and each agent stops with it. This applies to each `destroy-unattached on` of a view in this document and in D3.)*
  3. Select the newly created window in `<view>`.
  4. Attach the calling terminal to `<view>`.
- When the terminal detaches or closes, tmux destroys `<view>` automatically while `zygo-<name>` and all its windows and agents stay alive.
- Workspace commands remain group-aware:
  - `zygo down`: recognizes `$TMUX_PANE` as inside the workspace when either `#{session_name}` or `#{session_group}` matches `ws.tmux_session`. When stopping the workspace, kills all sessions in the session group (`#{session_group_list}`) as well as `zygo-<name>` so attached grouped views cannot keep windows alive.
  - Hand starts inside a grouped view (`hand_start`): resolve workspace session membership via `#{session_group}` as well as `#{session_name}`, verifying `@zygo-ws` on the base session `zygo-<name>`.
  - `zygo ls`: counts attached clients across the session group (`#{session_group_attached}`, falling back to `#{session_attached}` if ungrouped).
  - `ws snapshot`: continues targeting `=zygo-<name>` directly, capturing all windows in the group and ignoring ephemeral view sessions.

### 4.4 Window exit lifecycle (D9)

- Clean exit (agent exits with code 0 and launcher received no hangup or kill signal): close the tmux window (do not `exec $SHELL`), mark the member `ended`, and update the snapshot / transition the workspace to `down` if no panes remain. The grouped view exits cleanly and returns the calling terminal to its shell prompt.
- Non-clean exit (non-zero exit code, crash, or failed preflight before spawn): print the error or resume line and drop to `$SHELL` (matching `ws run`) so errors remain visible instead of vanishing with a closed window. Member exit classification stays unchanged (`resumable` / `ended`).
- Terminal close, detach, or desktop compositor crash: the grouped view detaches and destroys itself; the agent continues running inside `zygo-<name>`.
- Tmux server crash or reboot: repository pane members recover via `zygo up` (from the `workspace.json` snapshot, pre-assigned session ids, saved launch flags, and overrides); non-repository sessions recover via `zygo restore` (from `RestoreRecord`).

### 4.5 Outside a git repository (D5)

- Compute `zygo-<folder>` from the cwd folder slug (matching `zygo restore` D7) on tmux's default server, creating no `workspace.json`.
- If `zygo-<folder>` exists, add a window; otherwise create it. Attach via an ephemeral grouped view (`destroy-unattached on`) pointed at the new window.
- Clean exit closes the window; non-clean exit prints the error and drops to `$SHELL`. Existing `RestoreRecord` persistence stays active.

### 4.6 Configuration and CLI interfaces (D5)

- Scoped boolean setting `auto_tmux` (default `true`), resolved in one function following `CLAUDE.md`'s configuration scope rule. Precedence, lowest to highest:
  1. Built-in default (`true`)
  2. Team config `[workspace] auto_tmux`
  3. User config `[workspace] auto_tmux`
  4. Repository `.zygo.toml` `[workspace] auto_tmux`
  5. Profile `[profile.<name>] auto_tmux`
  6. Launch flags `--no-tmux` / `--tmux` (mutually exclusive) on `zygo claude`, `zygo agy`, and `zygo opencode`
- Loadout pane and session verb layers do not apply because wrapping is a launch-time decision made outside any pane or session.
- `zygo config check` refuses non-boolean values at each layer. At launch, an invalid value warns once on stderr and falls back to the next lower layer.

### 4.7 Spec updates

Update these specifications to record auto-tmux as the default behaviour and direct-without-tmux enlistment as the opt-out/fallback path:

- `docs/specs/2026-11-20-workspaces-design.md` (W§14 *Alternatives rejected*: remove or mark reversed *Auto-tmux on `zygo claude`*).
- `docs/specs/2026-11-30-auto-enlistment-design.md` (E OP1, E AU1, E AU3, E§5.1).
- `docs/specs/2026-11-18-zygo-design.md` (§18.1 OP9, §18.3).

## 5. Test seams

- Config resolution and precedence across all layers (default, team, user, repository, profile, `--no-tmux` / `--tmux`), plus `zygo config check` refusals and invalid-value fallback warnings.
- Pure eligibility decision function over Unix/non-Unix, TTY/non-TTY, print/run arguments per client, `ZYGO_SESSION`, `$TMUX`, resolved `auto_tmux` flag/config, and tmux availability/version.
- Auto-tmux wrap planner and runner against a stub `Multiplexer` and a real headless tmux server: session creation with `@zygo-ws` and hooks, second window addition, grouped view with `destroy-unattached on`, foreign session refusal/fallback, non-repo `zygo-<folder>` without `workspace.json`, and saved socket/slice selection.
- Grouped-session compatibility in `down`, `ls`, `snapshot`, and `hand_start` against a stub `Multiplexer` and a real tmux server.
- Clean exit (code 0, no hangup/kill) window close vs non-zero exit / preflight failure shell retention in the pane wrapper.

## 6. Rejected alternatives

- Plain `tmux attach` without grouped views: multiple terminals attached to one workspace session fight over the active window and shrink to the smallest terminal size.
- Always using private per-workspace sockets under `$XDG_RUNTIME_DIR/zygo/`: hides sessions from plain `tmux ls` and `tmux attach`.
- One tmux session per launch: breaks the one-session-per-workspace model (`zygo attach`, `zygo up`, `zygo down`, pane wake).
- Expanding full loadouts on `zygo claude` / `zygo agy` / `zygo opencode`: causes unexpected multi-pane fan-out on a single-agent launch (`zygo up` owns loadouts).
- Nesting tmux when `$TMUX` is already set: introduces double prefix keys; the outer tmux session already protects the process.
- Keeping unwrapped direct enlistment as the default: leaves interactive sessions unprotected against terminal closes and compositor crashes.

## 7. Acceptance

- `cargo test --locked -p zygo-config` passes config precedence, fallback warning, and `config check` tests for `auto_tmux`.
- `cargo test --locked -p zygo-workspace` passes grouped-session `down`, `ls`, `snapshot`, and socket-selection tests (including real tmux integration tests on Unix).
- `cargo test --locked -p zygo` passes launch eligibility, auto-tmux wrap/grouped-attach, foreign-session/missing-tmux fallback, non-repo `zygo-<folder>`, clean-vs-error exit, and `hand_start` inside grouped-view tests.
- `cargo check --locked -p zygo --bin zygo`, `cargo fmt --all --check`, and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` pass.
- `cargo test --workspace --locked --no-fail-fast` passes with no regressions.
