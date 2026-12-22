# Live checks (node N38)

Checks on the real pinned agents, one dated result per check. A pinned agent version is a minimum (operator, 2026-11-21). Spec: `docs/specs/2026-11-18-zygo-design.md` §20 #16b, #21, #28, #40; §19 P1; §7.6; the N24, N25, N14, N15, N28, N33, N34, N35 notes; `docs/specs/2026-11-21-statusline-hud-design.md` H§12 (P-HUD-1, and the PRB-1 probe); `docs/specs/2026-11-20-workspaces-design.md` W§17 (node P2); `docs/specs/2026-11-24-session-text-design.md` T§12.2 (P3-15), T§19 (BG-PERM); `docs/specs/2026-11-24-decision-records-design.md` D§18 (PD2, PD3); `docs/specs/2026-11-22-workspace-mail-design.md` M§14 (PM1, PM2, PM3), M§13 #12 (M12); `docs/specs/2026-11-24-mail-sync-design.md` S§20 (SP1); `docs/specs/2026-11-24-workspace-definition-design.md` R§19 (PR1, PR2); `docs/specs/2026-12-01-workspace-slice-design.md` WS§11 (PW19).

Claude Code: 2.1.332 or later
OpenCode: 2.4.3 or later
Codex: 0.172.0 or later
Antigravity: 1.6.1 or later

## Method

- Harness: `scripts/premises/live-*.sh`, on the N2 harness (`lib.sh`, `mock_upstream.py`, `steps.py`, `hook_log.py`, `scrub.py`) plus `live.sh`. They run by hand only: no CI job and no Rust test calls them, and `run-all.sh` does not.
- Setup, once per shell: `cargo build -p zygo --release` (the scripts use `target/release/zygo`; a debug build misses the 200 ms secret-redaction deadline on an interactive Claude Code body and answers 503: `sh scripts/premises/live-deadline.sh`, mock upstream, 2026-11-19, `fixtures/claude-code/live/deadline-debug.json` shows the first `main` request at 503 after 210 ms, then a second `main` request at 200 after 80 ms, and `fixtures/claude-code/live/deadline-release.json` the same `main` request at 200 after 15 ms), then Claude Code 2.1.328 or later first on `PATH` (the commands below link 2.1.328): `export N2_SCRATCH=$(mktemp -d)`; `mkdir -p "$N2_SCRATCH/bin" && ln -sf ~/.local/share/claude/versions/2.1.328 "$N2_SCRATCH/bin/claude" && export PATH="$N2_SCRATCH/bin:$PATH"` (when that version is gone: `npm install --prefix "$N2_SCRATCH/npm" @anthropic-ai/claude-code@2.1.328` and link `"$N2_SCRATCH/npm/node_modules/.bin/claude"`). Each script stops unless `claude --version` and `opencode --version` are at or above the minimum versions above.
- Isolation: every run except #28, the login-mode parts of P-HUD-1, the Claude Code sessions of PRB-1 (the `--only SL-PS1` form has a temporary `HOME`), part `c5l` of P2 and M12 (the real `HOME` and the caller's Claude Code config folder) gets a temporary `HOME` (`CLAUDE_CONFIG_DIR`, `XDG_*` under it), `ZYGO_CONFIG` = the run's own config file, and an environment emptied of every variable except the provider keys the check names. The P2 tmux panes are an exception: they get the temporary `HOME` and an emptied environment, but no `ZYGO_CONFIG`, since no zygo runs in them. The Claude Code panes get `CLAUDE_CONFIG_DIR`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_CACHE_HOME` under that `HOME` and no `XDG_STATE_HOME`, and they pass `ANTHROPIC_BASE_URL` (the mock), the dummy `ANTHROPIC_API_KEY`, `CLAUDE_CODE_GATEWAY_HINT_HEADERS=1` and `DISABLE_AUTOUPDATER=1`. The OpenCode TUI pane gets `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` and `XDG_STATE_HOME` under that `HOME`, `OPENCODE_DISABLE_AUTOUPDATE=1` and the plugin's log path, and reaches the mock through its config file. The P2 print-mode runs on the mock and the OpenCode commands use the isolated environment of this bullet, the print-mode runs with the mock URL, the dummy key and `CLAUDE_CODE_GATEWAY_HINT_HEADERS=1` added. Auto-update is off (`DISABLE_AUTOUPDATER`, `OPENCODE_DISABLE_AUTOUPDATE`). The PR1, PR2 run uses a temporary `HOME` with no `CLAUDE_CONFIG_DIR` in the tmux server and zygo environment (so the `ctl` member gets the default folder of that `HOME`), `ZYGO_CONFIG` = the run's own file, `HTTPS_PROXY` = the TLS recorder on loopback, `SSL_CERT_FILE` = a CA made for the run only, `GIT_CONFIG_GLOBAL` = a run-local git config with `GIT_CONFIG_NOSYSTEM=1`, and `GIT_SSH_COMMAND`, `GIT_SSH` and the `ssh` on its `PATH` = wrappers that log and exit 1 (ssh finds its folder from the passwd entry, not from `HOME`).
- Upstream per row: **mock** = `mock_upstream.py` behind zygo, answering only a dummy key built at run time, with authored replies (not model output); the P2 parts other than `c5l` point the agents at the mock directly, with no zygo between (PW7's API error: an upstream of the script that answers HTTP 400); **real** = the vendor API with the owner's key; #28, P-HUD-1 (all parts but C7, which uses the mock), PRB-1, part `c5l` of P2 and M12 use the claude.ai login Claude Code already stores; N35-D reaches GitHub only; **recorder** (PR1, PR2) = `tls_recorder.py` in place of `api.anthropic.com:443` (the upstream of zygo's `claude` provider reaches it through `HTTPS_PROXY` and trusts it through `SSL_CERT_FILE`), which records the sha256 prefix of each `Authorization` value and forwards `/v1/messages` to the mock with the dummy key; the logins are synthetic; nothing leaves the machine in that run, enforced by the environment (proxy variables, git config, ssh wrappers), not by a network sandbox.
- Keys: only in the environment, read at a hidden prompt; never on a command line, never in a file. zygo reads them as `env:` references; the strict and effort checks hand them to `curl` on stdin (`-H @-`). An interactive (tmux) run refuses to start when a key is named.
- Cleanup: each script removes its scratch tree (raw requests, hook logs, panes, debug files, usage copies) on exit, after the scrubbed fixtures are written; `live-mail.sh --m12` with `N2_SCRATCH` set keeps `<N2_SCRATCH>/live-<pid>`, with the raw record `ml-rec/M12.out` and the run folder `m12`, and the transcripts of alpha and beta stay in that Claude Code config's `projects` folder. The traps (EXIT, INT, TERM, HUP, PIPE) also kill the mock and web servers, the background processes and tmux sessions the script started, and the whole process group of a command under the wall-clock bound; tmux targets are exact (`=name`), and a session the script did not start is left alone. These older cleanup paths were tested under `dash`: `dash scripts/premises/live-selftest.sh` (local only, no agent, no key) checks Ctrl-C, TERM and HUP during a bounded command, the `--scan-only` failure cases of #28 (links outside the zygo dirs, the strict liveness probe), the scan cases below, and the tmux targets on a private tmux server. It puts stub `claude`, `opencode` and `zygo` programs first on `PATH` and a dead loopback port in `MOCK_URL`, and stops unless the stubs resolve, so it cannot start a real agent; run it only on the scripts of the same checkout, never on older versions. The node PRB-2 changes ran under bash only (`dash` was not installed): the minimum-version rule (`sh scripts/premises/ver_test.sh`), and the scratch dir that `lib.sh` makes, removed after exit 0 and kept after an error, INT, TERM, HUP or PIPE, also through `live_end`, with a failed removal named on stderr (`sh scripts/premises/lib_test.sh`).
- Fixtures pass `scrub.py` (run paths, home, user name, host name, e-mail addresses, header credentials and plain-text `x-api-key` values, bearer words, key forms, organization and project ids, zygo tokens, GitHub tokens, JWTs, Windows user paths, names with spaces included); `python3 -I scripts/premises/scrub_test.py` tests each rule. `scripts/check-premises.sh` scans `fixtures/`, the folder `scripts/premises/live`, the files `scripts/premises/live*.sh` (the live scripts and `live.sh`), this file, and the spec and conformance lines that name N38 (its user-name scan also reads `docs/premises.md`); the other helpers in `scripts/premises/` (`lib.sh`, `workspace_lib.sh`, the `*.py` files) are not in its scope. The PR1, PR2 helpers (`tls_recorder.py`, `tls_recorder_test.py`, `pool_analyze.py`, `pool_analyze_test.py`) were checked by a manual scan in the run of 2026-11-27, with no hit: from `scripts/premises`, `grep -nE "sk-ant""-|Bearer [A-Za-z0-9]|[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+\.[A-Za-z]{2,}|/Users[/]|/home/[a-z]" <the four files>` and `grep -niwE "$(id -un)|$(hostname)" <the four files>`. Keys, ids, tokens, the user name and host names are also found right after a JSON backslash escape (`\n`, `\t`, `\uXXXX`) in nested JSON text; host names come from `hostname` and, on macOS, `scutil` (`LocalHostName`, `ComputerName`); a host name shorter than 4 characters or `localhost` is skipped with a note.
- OpenCode 1.x fixtures: node OC-10 (OpenCode 2 design V§6.5) removed the 1.x tree of `fixtures/opencode/` (and moved the 2.4.3 tree of run P5-33 to that path). The 1.x files that the rows P2/PW, P3-15 and FX-33 and the sections of these checks name (for example `fixtures/opencode/workspace/`, `fixtures/opencode/plugin-hooks/`) stay in git history at commit `737aa619`. `scripts/premises/live-opencode.sh` is ported to OpenCode 2; node OC-11 ran it on 2.4.3 (rows OC-THROW, OC-SHAPES, OC-AUTO, OC-PARSE, OC2-LIVE; `fixtures/opencode/live/`).

## Provider-key checks

Each needs a provider key. Enter keys at a hidden prompt, never as a literal on the command line:

```sh
printf 'Anthropic key: '; read -rs ANTHROPIC_API_KEY; echo; export ANTHROPIC_API_KEY
printf 'OpenAI key: '; read -rs OPENAI_API_KEY; echo; export OPENAI_API_KEY
```

Then, from the checkout, after the setup above (each prints `LIVE <id> <result> (agent <version>): …` lines to paste into the table, and writes its fixtures):

- **21, P1**: `sh scripts/premises/live-window.sh`. Environment: the Anthropic API key. Pass: 21: a `main` row over 40,000 prompt tokens carries `context_signal`, the next non-auxiliary row has `compaction = 1`, and a `PreCompact` hook ran with `trigger: auto` (no crossing row: `not-crossed`, not a fail). P1: 21 passes, and the `mcp__zygo__compact` call gives a `context_compact` row, then a compaction row, then a `main` row. Fixtures `21-usage.json`, `p1-tooluse-usage.json`.
- **16b**: `LIVE_SMALL_MODEL=<model id> sh scripts/premises/live-16b.sh`. Environment: the OpenAI API key; `LIVE_SMALL_MODEL` = an OpenAI-dialect model whose real input limit is at most 128,000 tokens; optional `LIVE_SMALL_BASE_URL` (default `https://api.openai.com`). The `zygo-code` subagent reads 26 files of about 30,000 characters (at least 130,104 tokens in all, the fewest files that cross 128,000). Pass: exit 0; `prompt is too long` in Claude Code's debug file (read once, deleted at exit); one subagent's rows show a 400, then `compaction = 1`, then a 200. Fixture `16b-usage.json`.
- **N14-S, N14-E**: `sh scripts/premises/live-strict.sh`. Environment: both keys. Pass: N14-S: every rewritten schema (one per built-in `refuse` rule, captured at the mock) gets HTTP 200 in strict mode from its vendor: Messages (`claude-haiku-5-5`); Responses and chat (`gpt-6.2-astra`). N14-E: Responses `reasoning.effort` and chat `reasoning_effort` get HTTP 200 for `low`, `medium`, `high`, `xhigh`, `max`. Fixtures `n14-strict.json`, `n14-effort.json`. `sh scripts/premises/live-strict.sh --capture-only` runs the mock capture alone, with no key and no network, and prints `live: captured <n> of 18 rewritten schemas:` and the `<family>-<code>.<api>` name of each schema found by its `(family-code)` marker (2026-11-19: 18 of 18).
- **R-RT**: `sh scripts/premises/live-rt.sh`. Environment: both keys. Pass: per vendor (`gpt-6.2-sol` translated, then `claude-haiku-5-5` native): exit 0, at least three `main` rows with status 200, no row with `thinking_dropped`. Fixture `rt-usage.json`.

Spend bounds and cost estimates (prices from `crates/zygo-config/data/catalog.toml`, per million tokens; Claude Code's own prompt and tools are taken as about 20,000 tokens a request; no prompt caching counted, so the real cost is lower):

| Live check | Bound | Estimate |
|---|---|---|
| `live-window.sh` | `--max-turns 4` and 600 s per run (two runs) | `claude-haiku-5-5` ($0.10 input, $0.50 output): about 250,000 input and 10,000 output tokens, about $0.03 |
| `live-16b.sh` | lead `--max-turns 3`; 26 subagent turns (one per file); 1800 s | the owner's model: about 1,800,000 input tokens (the subagent's context grows to the 128,000 limit over about 24 turns, then a few short turns after compaction) and 10,000 output tokens; about $3.70 at $2.00/$10.00 (the price of `gpt-6.2-sol`) |
| `live-strict.sh` | no agent; 46 single requests, `max_tokens` 64 or 32, curl `-m 60` each | 16 Messages requests on `claude-haiku-5-5` (under $0.01) and 30 Responses or chat requests on `gpt-6.2-astra` ($8.00 input, $40.00 output, about $0.12) |
| `live-rt.sh` | `--max-turns 5` and 600 s per vendor | `gpt-6.2-sol` ($2.00, $10.00): about 100,000 input and 2,000 output tokens, about $0.22; `claude-haiku-5-5`: about $0.01 |

Without its key each script prints `live: <NAME> is not set; this check calls the real provider` and exits 1 before any network call.

When done, remove the keys from the shell and delete the scratch folder (the pinned link, `results.txt`):

```sh
unset ANTHROPIC_API_KEY OPENAI_API_KEY LIVE_SMALL_MODEL LIVE_SMALL_BASE_URL
rm -rf "$N2_SCRATCH"
```

## Windows checks

For a Windows tester (x86_64 or arm64); N38 closes without them. Every command is PowerShell 7 (`pwsh`), run from the zygo checkout. The checks use `claude-haiku-5-5` for every role ($0.10 input, $0.50 output per million tokens); all three cost under $0.05.

1. Install Rust (`rustup`), Node 20 or later, Git for Windows, SQLite (`winget install SQLite.SQLite`, gives `sqlite3`) and Claude Code 2.1.332 or later (the pinned version: `npm install -g @anthropic-ai/claude-code@2.1.332`) (this gives the `claude.cmd` shim). Open a new PowerShell after the installs.
2. Build zygo as a release build and put it first on `PATH` for this session:
   ```powershell
   cargo build -p zygo --release
   $env:Path = "$PWD\target\release;" + $env:Path
   zygo --version; claude --version   # claude prints 2.1.332 (Claude Code) or a later version
   ```
3. **W-SHELL, part 1** (no zygo, and no key in the session: a key in the environment outranks `apiKeyHelper`, spec §8.4, so the helper would not run): `Remove-Item Env:ANTHROPIC_API_KEY -ErrorAction SilentlyContinue`. Write `probe.json`. Its two commands parse under bash, cmd, Windows PowerShell 5.1 and PowerShell 7 (no `&&`: the pipe `|` separates the two parts in all four) and print one marker per shell; the helper appends them to `zygo-probe-key.txt` in the current folder and prints `probe-key`:
   ```json
   {"apiKeyHelper": "echo bash=$0 cmd=%COMSPEC% ps=$($PSVersionTable.PSVersion) >> zygo-probe-key.txt | echo probe-key",
    "statusLine": {"type": "command", "command": "echo bash=$0 cmd=%COMSPEC% ps=$($PSVersionTable.PSVersion)"}}
   ```
   What each shell prints: bash: `bash=` shows `bash` or a path, `cmd=%COMSPEC%` stays literal, `ps=` is empty; cmd: `cmd=` shows the path of `cmd.exe`, `bash=$0` stays literal; PowerShell: `ps=` shows the version (`5.1.…` for Windows PowerShell, `7.…` for PowerShell 7), and each word may be on its own line. Save the path: `$saved = $env:Path`. Run `claude --settings probe.json` (interactive). With no key in the session, Claude Code runs the helper and gets `probe-key`; it is not a real key, so the first request fails, which is expected. Read the status line, quit with `/exit`, then `Get-Content zygo-probe-key.txt`. Record `Get-Command bash` (Git for Windows present or not). Then remove Git for Windows from `PATH`: `$env:Path = ($env:Path -split ';' | Where-Object { $_ -notmatch '\\Git\\' }) -join ';'`; if Claude Code still starts, `Remove-Item zygo-probe-key.txt`, repeat and record. Restore Git for Windows: `$env:Path = $saved`.
4. Set the Anthropic API key for the session from a hidden prompt, never as a literal: `$env:ANTHROPIC_API_KEY = Read-Host -MaskInput 'Anthropic key'`.
5. Cheap-model config, kept out of the tester's own zygo config:
   ```powershell
   $roles = 'lead','design','plan','triage','review','code','read'
   ($roles | ForEach-Object { "[role.$_]`nmodel = `"claude-haiku-5-5`"`n" }) -join "`n" | Set-Content -Encoding utf8 live-win.toml
   $env:ZYGO_CONFIG = "$PWD\live-win.toml"
   zygo config check
   ```
6. **W-SHELL, part 2**: `zygo claude` (interactive) shows the stripe, the logo (`𝘇𝘆𝗴𝗼` or `zygo`) and the ctx icon (`󰍛`, plain `◔`) and the context numbers in its status line. On Windows the plain icon set is the default (AU2), so the logo is `zygo` unless `ZYGO_NERD_FONT=1`. Pass (parts 1 and 2): in each setup of part 1 the shell is bash or cmd (zygo's double-quoted path runs there), and the status line of part 2 shows the stripe, the logo (`𝘇𝘆𝗴𝗼` or `zygo`) and the ctx icon (`󰍛`, plain `◔`) and the context numbers. Fail: PowerShell (a quoted path needs `&` there; conformance A-1, A-9).
7. **W-SHIM**: `zygo claude -- -p --max-turns 1 "Reply with the single word ready."` gives a reply, exit 0 (`$LASTEXITCODE`), and `sqlite3 "$env:LOCALAPPDATA\zygo\usage.db" "select status, agent_version from requests order by ts desc limit 1"` prints `200|2.1.328`.
8. **W-AGENTS**: `zygo claude -- -p --max-turns 1 "List the names of the subagents you can use, one per line."`: the reply names `zygo-code` and `zygo-review`.
9. Clean up: `Remove-Item Env:ANTHROPIC_API_KEY, Env:ZYGO_CONFIG; Remove-Item probe.json, zygo-probe-key.txt, live-win.toml`.
10. Report three lines `W-<id> pass|fail: <shell or output>` with the date to the owner; the rows below are then filled.

## PQ1 (quota in the status-line payload)

Node QH-1; `docs/specs/2026-12-03-quota-hud-design.md` Q§7. From the checkout, on Linux or macOS, with tmux 3.2 or later, `python3`, `jq` and `git`, and Claude Code logged in:

```sh
cargo build -p zygo --features test-hooks
sh scripts/premises/live-quota-claude.sh --zygo target/debug/zygo
```

- The build needs the `test-hooks` feature: the script reads the dump of `ZYGO_TEST_HUD_DUMP`, which holds the payload key `rate_limits` as the payload has it.
- It prints one `LIVE PQ1 pass|fail (agent <version>): ...` line and writes `fixtures/claude-code/hud/pq1-rate-limits.json`: the JSON types and ranges of `rate_limits.seven_day.used_percentage` and `resets_at`, never a value. It exits 0; a fail line does not change the exit status.
- One `zygo claude` session in login mode on the stored login (all roles pinned to the `claude` provider), real `HOME` and the caller's `CLAUDE_CONFIG_DIR`, in a private tmux server (`tmux -L zygo-pq1-<pid>`), one short turn (`Reply with the single word ready. Use no tool.`). A second print-mode run (`zygo claude -- -p --debug-file`) looks for rate-limit header names; the record holds names only, and `[]` with a note when the debug file shows none. Only on a fail with no `rate_limits`, a third run with no proxy records whether Claude Code sends `rate_limits` itself.
- Spend: three short answers at most (two when the first run passes). Claude Code asks once whether it trusts the temporary worktree; the script answers yes.

## PQ2 (Codex rate-limit headers)

Node QH-2; `docs/specs/2026-12-03-quota-hud-design.md` Q§7. From the checkout, on Linux or macOS, with `python3`, `openssl`, `timeout` and Codex 0.173.0 or later, logged in with ChatGPT (`codex login` first; the script never runs it and never refreshes the token):

```sh
sh scripts/premises/live-quota-codex.sh
```

- It prints one `LIVE PQ2 facts recorded|fail (agent <version>): ...` line and writes `fixtures/codex-login/pq2-rate-limits.json`: for the `primary` and `secondary` windows, the form, parsed type and range of `used-percent`, `reset-at` and `reset-after-seconds`, and the `window-minutes` value; never a value of the other three. It exits 0; a fail result does not change the exit status.
- One `codex exec` on a copy of `~/.codex/auth.json` (mode 0600, deleted on exit), through a loopback recorder that ends TLS for `chatgpt.com` only (the method of `live-codex-login.sh`); nothing is written in `~/.codex`.
- Spend: one short model answer.

## QH-9 (quota gauge, live)

Node QH-9; `docs/specs/2026-12-03-quota-hud-design.md` Q-G1, Q§5.3, Q§7. From the checkout, on Linux, with tmux 3.2 or later, `python3`, `jq` and `git`, Claude Code logged in, Codex logged in with ChatGPT (`codex login` first; the script never runs it and the Codex access token must live more than one hour) and the plugins built (`sh scripts/build-plugins.sh`):

```sh
cargo build -p zygo --features test-hooks
sh scripts/premises/live-quota-hud.sh --zygo target/debug/zygo
```

- Two interactive `zygo claude` sessions in a private tmux server, one short turn each: (a) the main role on `claude`: line 1 shows `7d <bar> <L>% left` and no spend; (b) the main role on a `codex` route: the status reply holds `main_provider_kind` `codex`, a `quota_used_percent` from 0 to 100 and a `quota_resets_at` after the run start, and line 1 shows the gauge.
- It prints `LIVE PQ1 pass|fail` and `LIVE PQ2 pass|fail` and sets `live_gauge` in `fixtures/claude-code/hud/pq1-rate-limits.json` and `through_proxy` and `live_gauge` in `fixtures/codex-login/pq2-rate-limits.json` (booleans only). It exits 0; a fail line does not change the exit status.
- `~/.codex/auth.json` is read by the zygo proxy only. Spend: one short answer on each login.
- The acceptance `sh scripts/accept/QH-9.sh` reads the records only.

## P-HUD-1 (status line HUD)

Node LIV-1; `docs/specs/2026-11-21-statusline-hud-design.md` H§12. From the checkout, on Linux or macOS, with tmux 3.2 or later, `python3`, `jq` and `git`, Claude Code logged in, and `claude` and `opencode` on `PATH` (`lib.sh` checks both; the script starts no OpenCode):

```sh
cargo build -p zygo --features test-hooks
sh scripts/premises/live-hud.sh --zygo target/debug/zygo
# only part SL-PS2 (status line design SL§11; no stored login, no Claude Code login needed):
sh scripts/premises/live-hud.sh --zygo target/debug/zygo --only SL-PS2
```

- The build needs the `test-hooks` feature: the script uses the seams `ZYGO_TEST_HUD_DUMP`, `ZYGO_TEST_FETCH_DELAY_MS`, `ZYGO_TEST_REFRESH_INTERVAL`, `ZYGO_TEST_LINE2` (the content of line 2) and `ZYGO_TEST_LINE2_EVERY` (`ZYGO_TEST_LINE2` gives its content only on each n-th run of the hook in one session directory; the count is the file `statusline.line2-runs` of that directory). `sh scripts/premises/live-hud.sh --selfcheck` tests the script's analyzer with no agent.
- It prints one `LIVE <id> verified|failed (agent <version>): …` line for each of PH1, PH2, PH3, PH4, PH5, PH9, PH12, C7 and SL-PS2, writes `fixtures/claude-code/hud/p-hud-1-*` and exits 0. The `--only SL-PS2` form prints the SL-PS2 line only and writes only `p-hud-1-sl-ps2.json`; the other fixtures stay. A failed line does not change the exit status.
- Parts PH1 to PH12 run `zygo claude` in login mode four times on the stored login (`ZYGO_CONFIG` pins each built-in role to the `claude` provider (login mode, [passthrough.md](passthrough.md))): three sessions in a private tmux server (`tmux -L zygo-hud-<pid>`, no tmux config file, 200 x 50; one of them is then made 70 and 19 columns wide) and one on a pseudo-terminal of 100 columns. They use the real `HOME` and the caller's `CLAUDE_CONFIG_DIR`. The cwd is a linked git worktree in the scratch folder. The script answers the folder trust question of Claude Code with yes. Claude Code 2.1.330 keeps the answer as a `projects` entry for the main repository of that worktree (`<scratch>/live-<pid>/hud/repo`) in its `.claude.json`, a transcript folder for the worktree path and a `memory` folder for the repository path under `<config dir>/projects/`; the script does not delete them. zygo keeps the usage rows.
- Spend: one short answer on the login (`Reply with the single word ready. Use no tool.`), and Claude Code's own start requests in the four sessions. No tool runs with a permission of the script (no `--yolo`).
- PH2 and C7 get line 2 from `ZYGO_TEST_LINE2` (the `verbose` style is removed, status line design SL§6.2). The fixture name `p-hud-1-verbose-200.txt` stays.
- Part C7 runs on the mock upstream with a temporary `HOME`, as P-N28-1: a login-mode request cannot be recorded.
- Part SL-PS2 runs on the mock upstream with a temporary `HOME` and the stub key of the mock: it uses no stored login. `refreshInterval` is 2 s, `ZYGO_TEST_LINE2=ps2-line`, `ZYGO_TEST_LINE2_EVERY=2`. For 30 s it reads the run count and the plain pane every 0.2 s. A sample is judged when the count is the same from 0.6 s before to 0.2 s after it; line 2 is expected when the count is even. Classes: `shown` (verified), `lost`, `left` (a row from the refresh before), `doubled`, `misplaced` (failed), `none` (`LIVE SL-PS2 not-run (agent <version>): not observed: …`; recorded as not run, D67 l). A stable sample with no status line after the first one is `lost`; a blank row below the logo row is `lost` or `left`. The fixture holds every stable sample, the seen run counts and the highest count.
- Bounds: 60 s for each session start, 120 s for the answer, 20 s for each width change, 45 s of process samples, 90 s for the mock request, 10 s for each session end; for SL-PS2, 60 s for the start and 30 s of samples. A bound that passes gives `failed` with the reason for the ids of that part; the script goes on.
- The traps end the private tmux server, the pseudo-terminal session, the mock and the background processes, and remove the scratch tree.

## PRB-1 (status line probe)

Node PRB-1; `docs/specs/2026-11-21-statusline-hud-design.md` H§12 ("Probe first"). From the checkout, on Linux or macOS, with tmux 3.2 or later, `python3` and `jq`, Claude Code logged in, and `claude` and `opencode` on `PATH`:

```sh
sh scripts/premises/live-hud-probe.sh
```

- No agent and no login: `python3 -I scripts/premises/hud_probe_test.py` tests the probe command and its analyzer; `sh scripts/premises/live-hud-probe_test.sh` runs the whole script with stub `claude` and `opencode` programs.
- It prints one `LIVE <id> verified|failed|observed (agent <version>): …` line for each of PH1, PH2, PH3, PH4, PH5, PH6, PH7, PH9, PH11, PH12 and PH13, writes `fixtures/claude-code/hud/prb-1-*` and exits 0. A failed line does not change the exit status.
- Claude Code runs as `claude --settings <run file>`, not through zygo, two times on the stored login: in a private tmux server (`tmux -L zygo-prb-<pid>`, no tmux config file, 200 x 50) and on a pseudo-terminal of 100 columns. The settings file holds only the probe `statusLine` command (`scripts/premises/hud_probe.py`, `refreshInterval` 2), whose output changes by phase: the two H§6.3 `printf` outputs, four ruler rows, an early exit, a slow run. They use the real `HOME` and the caller's `CLAUDE_CONFIG_DIR`; the cwd is a git repository in the scratch folder. The script answers the folder trust question of Claude Code with yes; Claude Code keeps the answer for that path in its config folder (2.1.330, no prompt typed: a trust entry in its config file, no project folder), and the script does not delete it.
- Spend: no prompt is typed; Claude Code sends only its own start requests (one auxiliary request each start on 2.1.330).
- PH13 runs `opencode --help`, `opencode debug --help` and `opencode debug config --pure` with a temporary `HOME`; no model request.
- Bounds: 60 s for each session start, 10 s for each phase change, 12 s and 20 s of captures for the early and slow phases, 60 s for the pseudo-terminal session, 30 s for each OpenCode call, 10 s for each session end. A bound that passes gives `failed` with the reason for the ids of that part; the script goes on.
- The traps end the private tmux server, the pseudo-terminal session and the background processes, and remove the scratch tree.
- Part SL-PS1 (node SL-15, status line design SL§11 PS1) runs alone: `sh scripts/premises/live-hud-probe.sh --only SL-PS1`. It needs `claude` only (no `opencode`, no login). It measures whether Claude Code counts each line 2 glyph `▶` U+25B6, `✖` U+2716, `▷` U+25B7, `◆` U+25C6 and the plain mark `♦` U+2666 as 1 cell and shows it, by the PH6 method: for each glyph a row of 10 glyphs and the 300-cell ruler against the ASCII row at 200 columns; a glyph is `verified` when its row shows its 10 glyphs and 10 fewer ruler cells. tmux's own width of each glyph is recorded and gates nothing; `♦` gates nothing. It prints one `LIVE SL-PS1 verified|failed|not-run (agent <version>): …` line (not-run: a glyph row was not observed) and, on verified or failed, writes `fixtures/claude-code/hud/prb-1-sl-ps1.json` and no other fixture.
- Isolation of part SL-PS1: Claude Code runs once, as `claude --settings <run file>` in the private tmux server (200 x 50), with `env -i`, a temporary `HOME` (`CLAUDE_CONFIG_DIR` and `XDG_*` under it, onboarding done, the run repository trusted), the mock upstream on 127.0.0.1, the dummy key built at run time, `DISABLE_AUTOUPDATER=1`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` and `CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1`. No stored login, no real `HOME`, no settings file of the user, no credential (the dummy key only); no prompt is typed. The model API goes to the mock. The run of record (2026-12-02, node SL-15) did not set the two `CLAUDE_CODE_DISABLE_*` names, so Claude Code's traffic other than the model API was not stopped in that run (the mock recorded one model request); later runs set them. Bounds: 60 s for the session start, 10 s for each phase change, 10 s for the session end.

## Workspace agent premises (node P2)

Node P2; `docs/specs/2026-11-20-workspaces-design.md` W§17 (PW1, PW2, PW3, PW4, PW5, PW7, PW9, PW10, PW16). From the checkout, with tmux, `jq`, `python3` and `perl` (it ran on Linux; macOS not run), Claude Code logged in, and `claude` and `opencode` on `PATH` (OpenCode installs to `$HOME/.opencode/bin`, which the caller adds). PW3 also needs a second Claude Code at or above the pinned version and below the one on `PATH`: `PW3_OLD_CLAUDE=<path>`, else the highest such version file beside the program on `PATH`.

```sh
PATH="$HOME/.opencode/bin:$PATH" sh scripts/premises/live-workspace.sh
```

- No agent: `sh scripts/premises/workspace_test.sh` tests the record helpers (`workspace_lib.sh`) and the analyses (`workspace_analyze.py`) on stub data.
- It prints one `LIVE <id> verified|failed (agent <version>): …` line for each of the nine ids, writes `fixtures/claude-code/workspace/` and `fixtures/opencode/workspace/` at the end of the full run. Exit status: 0, the run finished (a failed line does not change it); 3, a request at the mock carried a credential other than the dummy key (the mock writes `ABORT` and stops); 1, a tool or agent is missing or below its minimum version, a path holds a quote or a space, the mock did not start, or the fixtures could not be copied to the repository; 2, an unknown part name; 129, 130, 141 or 143 after HUP, INT, PIPE or TERM. With part names (`c1 c2 c5 c5l c7 oc`) it runs only those parts; the fixtures then stay in the scratch folder and the lines are not results.
- Parts `c1`, `c2`, `c5` and `c7` start Claude Code as an interactive TUI in panes of a tmux server of the script's own (`-S <socket in a private folder>`, `-f /dev/null`, 200 x 50) and type the prompts, `/clear`, `/exit` and Escape with `send-keys`. Part `c1` also makes four print-mode runs (PW16 from another cwd and with another config folder; PW3 on the older and then the newer Claude Code). Part `oc` runs OpenCode `run` and `session list` commands and one OpenCode TUI pane. These parts use a temporary `HOME`, the dummy key and the mock upstream (PW7's API error: an upstream of the script that answers HTTP 400): no login is read and no model request leaves the machine. OpenCode fetches its provider package from the package registry into the temporary `HOME`. PW9 sends SIGTERM to the idle agent process itself.
- Part `c5l` (sub-check 5.5) runs one print-mode turn of Claude Code on the stored login, with the real `HOME` and the caller's `CLAUDE_CONFIG_DIR` (else `~/.claude`), `--setting-sources project`, `--strict-mcp-config` and `--no-session-persistence`. Known side effect: each run of part `c5l` (a full run or a part run) leaves one empty folder `<config dir>/projects/<scratch repository path>/memory` (Claude Code 2.1.330) for the run's temporary repository (`<scratch>/live-<pid>/c5l/repo`). The path differs in each run, so the folders add up. P2 on 2026-11-22 left 6 such folders, named `projects/-tmp-<scratch>-live-<pid>-c5l-repo/memory`, in two config folders: 5 in `~/.claude/projects/` from the round 1 runs, which passed no `CLAUDE_CONFIG_DIR`, and 1 in the operator's own config folder (`CLAUDE_CONFIG_DIR`) from the round 2 run. A read-only listing of both `projects/` folders on 2026-11-22 showed the 6 folders, each `memory` folder empty. They stay in place. The script does not change or delete anything in the config folder. Note 5.6 of `fixtures/claude-code/workspace/pw5.txt` records two facts after the turn: whether the project folder `<config dir>/projects/<scratch repository path>` exists (it does not test the `memory` folder inside it), and whether the config file has a `projects` entry for the repository (2026-11-22: the folder yes, the entry no).
- Spend: part `c5l` only, one prompt on the login's default model: about 2 model requests per `c5l` run; each extra denied dispatch adds one. They are billed to whatever login is stored in the config folder; a Console API-key login is billed. P2 made 6 runs of part `c5l` (full runs and part runs) on 2026-11-22: 12 requests on the operator's login in all. The other parts send no model request out of the machine.
- Bounds. Claude Code panes: 60 s for each session start (the first `SessionStart` input) and for each plain turn; 120 s for the PW2 turn with a subagent; 30 s for the second `SessionStart` after `/clear` and for the `UserPromptSubmit` input of the blocked prompt; 10 s for each control request to reach the mock, and a window of 10 s in which no request with the blocked prompt may come; 60 s for the Bash command of the Esc turn to start, then 15 s for a `Stop` or `StopFailure` input; 15 s for the process to end after SIGTERM; 10 s for PW7's error upstream to start; 5 s for each pane program to end before `KILL`. Print mode on the mock: 90 s for each run. Part `c5l`: 180 s for the turn. OpenCode: 180 s for each `run`, 60 s for each `session list`, 60 s for the TUI to load the plugin, 90 s for the request of the prompt typed into the TUI, 15 s for the TUI to end after SIGTERM. A bound that passes makes the sub-checks that depend on it `FAIL` with the bound in the text, and the script goes on. These bounds write a `note` line instead, which is not part of the verdict: 120 s for the `SubagentStop` input of the PW2 subagent (note 2.5); in PW7, 90 s for the turn with the foreground subagent, 60 s for the turn that starts the background subagent, 60 s for two `SubagentStop` inputs, 60 s for the full-window turn and 90 s for the turn after it (notes 7.7 to 7.11); 15 s for Claude Code to end after `/exit` (note 9.4); 30 s for the OpenCode idle event in the TUI (note 4.6). A print-mode or OpenCode command over its bound gets `TERM`, then `KILL` 2 s later.
- The traps end the private tmux server, the mock and every agent and helper process, and remove the private folder.
- Last run: 2026-11-22, Linux, Claude Code 2.1.330 (PW3: first launch on 2.1.329) and OpenCode 1.19.6: PW1, PW2, PW3, PW4, PW5, PW9 and PW10 verified; PW7 and PW16 failed. Rows: `docs/premises.md` PW1 to PW16, and row P2/PW below.

## FIX-21 (no Claude attribution)

Node FIX-21; spec §8.5 (the `attribution` and `includeCoAuthoredBy` settings keys), §13.4 (the attribution guard); operator, 2026-11-22: there is never Claude attribution. From the checkout, with `python3` and `git`, Claude Code logged in, and `claude` and `opencode` on `PATH` (`lib.sh` checks both; the script starts no OpenCode):

```sh
cargo build -p zygo --release
PATH="$HOME/.opencode/bin:$PATH" sh scripts/premises/live-attribution.sh [login bare mock]
```

- Part `login` runs `zygo claude` in login mode, in print mode, in a new git repository (`ZYGO_CONFIG` pins each built-in role to the `claude` provider (login mode, [passthrough.md](passthrough.md)); `lead` on `claude-haiku-5-5@claude`) of the scratch folder and asks Claude Code to create a file and commit it. Pass: one new commit whose message holds none of the §13.4 attribution forms. It uses the real `HOME` and no `CLAUDE_CONFIG_DIR`, as #28.
- Part `bare` asks the same with `--bare`. zygo refuses `--bare` in login mode (§12.3); the part records that refusal, then runs Claude Code alone with `--bare` and a settings file that holds only zygo's two attribution keys, on the same login. Claude Code in bare mode reads no claude.ai login, so this run cannot sign in.
- Part `mock` uses no login and no key, with a temporary `HOME`: Claude Code alone on the mock upstream (the control, with Claude Code's default attribution), Claude Code alone with `--bare` (recorded only), then `zygo claude` (key mode) on the mock, without and with `--bare`. It counts the recorded requests that hold Claude Code's own commit attribution text (the Anthropic noreply address in angle brackets, or the generated line with its link; zygo's session sentence names both forms without the brackets and the link). Pass: the control has such a request, and no zygo request has one.
- Tools: `Write`, and `Bash` only for `git add` and `git commit` (no `--yolo`). Spend: at most 8 turns on haiku in each of the two sign-in runs (the `bare` run stops before its first request).
- It prints one `LIVE <id> pass|fail|recorded (agent <version>): …` line for each of FIX21-LOGIN, FIX21-BARE-ZYGO, FIX21-BARE and FIX21-MOCK, and writes `fixtures/claude-code/live/fix21-login.json`, `fix21-bare.json` and `fix21-mock.json`.

## LC-CX1 (Codex update notice)

K§6.3.7 PC16, K§6.5.4. No script yet. Owner-run only, never by an agent and never in CI. No key and no login: the check reads Codex's own update notice, not a model reply. The owner does these steps, in this order:

1. Make a scratch folder, and set `HOME` and `CODEX_HOME` to folders in it (as `codex_env` in `scripts/premises/lib.sh` does), so `~/.codex` is never read. Touch a stamp file before the run.
2. Do not run `codex login`, and give no real token: the provider key, if any, is the dummy key of the mock.
3. Run the same steps with a stub `codex` first on `PATH` (a script that prints its `HOME`, `CODEX_HOME` and proxy variables and exits), to see the isolation before the real Codex starts.
4. Set `HTTP_PROXY`, `HTTPS_PROXY` and `ALL_PROXY` to `scripts/premises/mock_upstream.py`, which refuses and records each `CONNECT` (`connect.txt`). The one exception for this check: real network to the release host `api.github.com` (port 443), which PC16 inferred as Codex's release source. It is the only allowed external host; every other host stays refused.
5. Before the run, `pgrep` finds no Codex or `codex app-server` process and no Codex daemon socket. Start the TUI with no `check_for_update_on_startup` key, against a Codex older than the newest release; record the notice text. After the run, `find ~/.codex -newer <stamp>` prints nothing, and no Codex, app-server, mock or daemon process of the run is left running.
6. Scrub what is kept with `scrub.py`, then run the privacy grep on it: the user name, a macOS home or temporary path (the forms of the `macOS home path` and `temporary path` scans of `scripts/check-premises.sh`), `Mac OS`, a timezone region (`America/`), the scratch folder path; then `python3 -I scripts/premises/rescrub_codex.py --check codex` and `N2_FORBIDDEN_NAMES=<user name> sh scripts/check-premises.sh`.

Pass: the TUI shows Codex's update notice; `connect.txt` names no external host but `api.github.com`.

## P3-15 (session text after a compaction and in subagents)

Node SX-8; `docs/specs/2026-11-24-session-text-design.md` T§12.2 (ST1, ST2, ST3, ST4 of T§12.1). The text below is a copy of T§12.2; T§12.2 is the authority, and a change there is copied here. Results go to the `docs/premises.md` "Results" table (rows ST1 to ST4) as T§12.1 "How a result enters the repository" says, and a dated row goes to the "Results" table of this file, as for the other checks.

Run on your own machine with your normal Claude Code and OpenCode logins. It runs no zygo and no CI job; from this repository it uses only `scripts/premises/scrub.py`. Claude Code runs once in print mode on Haiku with no compaction: about 5 model requests, about 80,000 input tokens in all (each request sends the whole context again; most of it is a cache read). OpenCode runs three short turns and one compaction on the models you pick.

What it leaves on your machine, and how to remove it (step 8): Claude Code writes its transcripts to `~/.claude/projects/<folder name>/`, and it can add an entry for the scratch folder to `~/.claude.json`; OpenCode keeps the scratch session in its own data folder. It does not load your user settings or MCP servers (`--setting-sources project,local`, `--strict-mcp-config`), and it does not change your config files.

**Claude Code (ST1, ST2)**

1. Make a scratch folder with the probe hook, its settings file and a one-agent plugin:

```sh
S=$(mktemp -d "${TMPDIR:-/tmp}/p315.XXXXXX") && cd "$S" && git init -q
cat > probe.py <<'EOF'
import json, sys
d = json.load(sys.stdin)
open(sys.argv[1], "a").write(json.dumps(d) + "\n")
ev = d.get("hook_event_name", "")
if ev in ("SessionStart", "SubagentStart"):
    who = "sub" if "agent_id" in d else "main"
    tag = "CANARY-%s-%s-%s" % (ev, d.get("source", "na"), who)
    print(json.dumps({"hookSpecificOutput": {"hookEventName": ev, "additionalContext": "\n" + tag}}))
EOF
H="python3 -I $S/probe.py $S/hooks.jsonl"
E='[{"hooks":[{"type":"command","command":"'"$H"'"}]}]'
printf '{"hooks":{"SessionStart":%s,"SubagentStart":%s}}\n' "$E" "$E" > settings.json
mkdir -p plug/p315/.claude-plugin plug/p315/agents
printf '{"name":"p315","version":"0.0.1"}\n' > plug/p315/.claude-plugin/plugin.json
printf -- '---\nname: probe\ndescription: Replies DONE.\n---\nReply with the word DONE and nothing else.\n' > plug/p315/agents/probe.md
echo "$S"
```

2. Run Claude Code once. It waits for each subagent (no background subagents, no fork mode) and exits after its reply:

```sh
cd "$S" && CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1 CLAUDE_CODE_FORK_SUBAGENT=0 claude -p --model haiku --setting-sources project,local --strict-mcp-config --settings "$S/settings.json" --plugin-dir "$S/plug/p315" "Call the general-purpose subagent with the task 'Reply with the word DONE.' and wait for its result. Then call the p315:probe subagent with the task 'Reply with the word DONE.' and wait for its result. Then reply with both results."
```

3. Read the evidence from the subagent transcripts (`~/.claude/projects/<project>/<session>/subagents/agent-<id>.jsonl`, https://code.claude.com/docs/en/sub-agents). Only entries that are not `assistant` entries count, so a model's own words are never evidence:

```sh
python3 -I - "$S/hooks.jsonl" > "$S/evidence.txt" <<'EOF'
import json, os, sys
hooks = [json.loads(l) for l in open(sys.argv[1])]
main = next(h for h in hooks if h.get("hook_event_name") == "SessionStart" and "agent_id" not in h)
base = main["transcript_path"][: -len(".jsonl")]
for h in hooks:
    if h.get("hook_event_name") != "SubagentStart":
        continue
    p = os.path.join(base, "subagents", "agent-%s.jsonl" % h["agent_id"])
    kinds = []
    if os.path.exists(p):
        for line in open(p):
            e = json.loads(line)
            if e.get("type") != "assistant" and "CANARY-SubagentStart" in line:
                kinds.append(str(e.get("type")))
    print(h.get("agent_type"), "transcript" if os.path.exists(p) else "no-transcript", "canary:" + (",".join(kinds) or "none"))
EOF
cat "$S/evidence.txt"
```

**OpenCode (ST3, ST4)**

4. Pick two different model ids of one OpenCode provider, `MAIN` and `SUB` (for example a Sonnet id and a Haiku id). `small_model` is set to `MAIN`, so a title request cannot look like a subagent request. Make the probe plugin and start OpenCode in the scratch folder:

```sh
mkdir -p "$S/oc/plugins" && cat > "$S/oc/plugins/probe.js" <<'EOF'
import { appendFileSync } from "node:fs";
const put = (o) => { try { appendFileSync(process.env.P315_LOG, JSON.stringify({ t: Date.now(), ...o }) + "\n"); } catch {} };
export const P315 = async () => ({
  "experimental.chat.system.transform": async (input) => put({ hook: "transform", model: input?.model?.id, session: input?.sessionID ?? null, keys: Object.keys(input ?? {}).sort() }),
  "experimental.session.compacting": async (input) => put({ hook: "compacting", session: input?.sessionID ?? null, keys: Object.keys(input ?? {}).sort() }),
});
EOF
cd "$S" && P315_LOG="$S/oc.jsonl" OPENCODE_CONFIG_DIR="$S/oc" OPENCODE_CONFIG_CONTENT='{"small_model":"<provider>/<MAIN>","agent":{"general":{"model":"<provider>/<SUB>"}}}' opencode -m <provider>/<MAIN>
```

5. Type: `Use the general subagent to read probe.py and tell me its first line.` Wait until its answer is shown. Type `/compact` and wait until the summary is shown. Type `Reply OK.` and wait for the reply. Exit OpenCode.

**Capture**

6. From the checkout of this repository:

```sh
python3 -I scripts/premises/scrub.py "$S" "$S/hooks.jsonl" > fixtures/claude-code/live/st-hooks.jsonl
cp "$S/evidence.txt" fixtures/claude-code/live/st-evidence.txt
python3 -I scripts/premises/scrub.py "$S" "$S/oc.jsonl" > fixtures/opencode/live/st-transform.jsonl
claude --version; opencode --version
```

7. Send the three files, the two version lines, the MAIN and SUB model ids chosen in step 4, and whether the subagent's answer was shown in step 5 (yes or no) to the lead.

8. Remove what the check left. Close every Claude Code session first, because `~/.claude.json` is shared:

```sh
rm -rf ~/.claude/projects/*p315*
cp ~/.claude.json ~/.claude.json.bak-p315
python3 -I -c 'import json,os; p=os.path.expanduser("~/.claude.json"); d=json.load(open(p)); r=[k for k in list(d.get("projects",{})) if "p315" in k]; [d["projects"].pop(k) for k in r]; json.dump(d,open(p,"w"),indent=2); print("removed", r)'
rm -rf "$S"
```

Once Claude Code starts normally, delete `~/.claude.json.bak-p315`.

The OpenCode session stays in OpenCode's data folder; delete it from OpenCode's session list if you want it gone.

**Reading the result** (the lead, `docs/specs/2026-11-24-session-text-design.md` T§12.1 "How a result enters the repository"):

- ST1 verified: the `general-purpose` line of `st-evidence.txt` says `transcript` and `canary:` with at least one entry. ST1 failed: it says `transcript` and `canary:none`. `no-transcript`: not decided; no row.
- ST2: the same for the `p315:probe` line.
- ST3 verified: `st-transform.jsonl` holds a `transform` line with model `MAIN` after the `compacting` line, with the same `session` when both lines have one. Failed: no such line, while the log shows the `Reply OK.` turn ran (a `transform` line before the `compacting` line exists).
- ST4 verified: it holds a `transform` line with model `SUB`. Failed: none, while the subagent's answer was shown in step 5.
- The `keys` lists go into the rows as information; they change no behavior in the session-text spec.
- Last run: 2026-11-25, Claude Code 2.1.332, OpenCode 1.18.16: ST1, ST2, ST3 and ST4 verified. Run by the lead session, not the operator (operator decision, 2026-11-25); OpenCode ran through `zygo opencode --profile glm` (MAIN `zygo/lead`, SUB `zygo/code`), not as block 4 says ("It runs no zygo"; `small_model` = MAIN). Rows: `docs/premises.md` ST1 to ST4, and row P3-15 below; node record `docs/work/phase3/nodes/SX-9.md` (`## Result`, Deviation).

## Mail premises (node ML-17)

Node ML-17 (script: node ML-16); `docs/specs/2026-11-22-workspace-mail-design.md` M§14 (PM1, PM2, PM3). From the checkout, with tmux 3.2 or later, `jq`, `python3` and `perl`, and `claude` and `opencode` on `PATH` at or above the pinned versions (the caller adds the OpenCode folder to `PATH`). No login is read. Network needed: OpenCode fetches its provider package from the package registry into the temporary `HOME`.

```sh
N2_SCRATCH=/tmp/ml17-pm sh scripts/premises/live-mail.sh --pm
```

- It prints one `LIVE <id> verified|failed (agent <versions>): …` line for each of PM1, PM2 and PM3, also appended to `$N2_SCRATCH/results.txt`, and at the end of the run copies `fixtures/claude-code/mail/pm1.txt`, `pm2.txt`, `pm3.txt` and `fixtures/opencode/mail/pm2.txt`, `pm3.txt` into the checkout, a failed line included. Exit status: 0, the run finished (a failed line does not change it); 3, a request at the mock carried a credential other than the dummy key (the mock writes `ABORT` and stops); 1, a tool or agent is missing or below its minimum version, a path holds a quote or a space, the tmux socket path is longer than 100 characters (set `TMPDIR` to a short folder), or the fixtures could not be copied to the repository; 2, a usage error; 129, 130, 141 or 143 after a signal.
- Each agent runs in a 200 x 50 pane of a tmux server of the script's own (`-S <socket in a private folder>`, `-f /dev/null`); text is typed with `send-keys -l`, then `Enter` 0.5 s later. Every part uses a temporary `HOME`, the dummy key and the mock upstream, with no zygo between. PM1: Claude Code with a probe MCP server (`scripts/premises/mcp_probe.py`) and a `Stop` hook that answers `decision: block` once. PM2 and PM3, Claude Code: `--tools ""`, with `SessionStart` and `UserPromptSubmit` hooks that return `additionalContext` lines, then the wake line typed into the idle pane. PM2 and PM3, OpenCode: the TUI with a probe plugin that pushes a mail line in `experimental.chat.system.transform`, then the wake line typed into the idle pane.
- Bounds. Claude Code panes: 60 s for each session start (the first `SessionStart` input; the folder trust question is answered yes), then a 3 s pause. PM1: 60 s for the first `Stop` input, 5 s for its hook output, then 60 s each for the request with the block reason, the `PostToolUse` input of the probe tool, the request with the tool result and the second `Stop` input. PM2 and PM3, Claude Code: 60 s for a `Stop` input after the wake line (a timeout is note 2.4). OpenCode pane: 60 s for the plugin's first event, a 5 s pause, then 90 s for a request with the wake line. 5 s for each pane program to end after SIGTERM, then SIGKILL.
- Side effects: the scratch folder. With `N2_SCRATCH` set, `<N2_SCRATCH>/live-<pid>` stays, with the raw records (`ml-rec/PM<n>.out`, `ml-rec/PM<n>-oc.out`), the temporary `HOME`s, the recorded requests, the hook logs and the pane text, and `<N2_SCRATCH>/results.txt` keeps each `LIVE` line. Without `N2_SCRATCH`, `lib.sh` makes a temporary folder and deletes it, raw output included, after exit 0 (it keeps and names it after any other exit). Nothing under the real `HOME` is written. The traps end the private tmux server, the mock and every agent and helper process, and remove the private folder (`${TMPDIR:-/tmp}/zm.XXXXXX`).
- Last run: 2026-11-25, macOS, Claude Code 2.1.332, OpenCode 1.18.16, tmux 3.8: PM1, PM2 and PM3 verified. Rows: `docs/premises.md` PM1 to PM3.

## PD2, PD3 (decision records premises)

Node DR-15; `docs/specs/2026-11-24-decision-records-design.md` D§18 PD2, PD3; D§9.2; D§8.4.

**Design.** One print-mode Claude Code run proves both premises. The upstream is `scripts/premises/mock_upstream.py`: its authored replies make the main loop call `mcp__zygo__work_verdict` twice. Call 1 is small (`discard`). Call 2 is the PD2 object: exactly 262,144 bytes of compact UTF-8 JSON (`ARGS_MAX`, `crates/zygo-mcp/src/tools/work.rs:37`; D§9.2), schema-valid, with 256 `dispositions`, quotes, backslashes, tabs, newlines and non-ASCII text. The mock streams call 2 the way the real API streams a large tool input: as many `input_json_delta` events of at most 512 bytes each, split on character boundaries (`split.py` below; `scripts/premises/sse.py` writes the other events). The MCP server is a stub stdio server named `zygo` (`stub.py` below). It lists `work_verdict` with zygo's description and input schema (`work.rs:72`, `:176-196`), writes each `tools/call` line to a file exactly as received, and records nothing else. A `PreToolUse` hook on `mcp__zygo__work_verdict` (the matcher zygo registers, `crates/zygo-launch/src/claude_code.rs:484`) runs `scripts/premises/hook_log.py`, which saves each hook input.
- PD2 is `verified` when the arguments of call 2 that the stub received, written as compact JSON, are byte-equal to the 262,144 bytes that the mock sent, and the raw `tools/call` line that the stub received holds those 262,144 bytes unchanged (`raw_line_holds_sent_bytes` in `verify.py`). zygo measures the same compact form (`serde_json::to_vec`, `work.rs:201`).
- PD3 is `verified` when both `PreToolUse` inputs (both main-loop calls) have no `agent_id` key. zygo's hook takes the key's presence as "subagent" (`crates/zygo-core/src/hook.rs:35`) and denies only then (`crates/zygo-work/src/hooks.rs:184-185`).

**Why a mock and not the real API.** On this machine, `claude auth status` with a temporary `HOME` and `CLAUDE_CONFIG_DIR` gave `"loggedIn": false, "authMethod": "none"` (Claude Code 2.1.332, 2026-11-25). Thus `claude -p` with an isolated `HOME` cannot use the claude.ai login. Both premises concern only Claude Code: the path from an API `tool_use` block to the MCP server (PD2), and the hook input that Claude Code builds (PD3). Neither depends on the model, so authored replies are enough. The run uses no login and no key.

**What the run touches.**
- Reads: the Claude Code binary on `PATH`, and the repository's `scripts/premises/` files.
- Writes: only `/private/tmp/dr15-live/`. Step L4 also writes the two scrubbed fixtures into this worktree.
- Isolation: `env -i` with a temporary `HOME`, `CLAUDE_CONFIG_DIR` and `XDG_*`. `--strict-mcp-config` and `--settings` take only the run's files, and there are no managed settings (L1 checks).
- Network: the API goes to the mock on 127.0.0.1 with the dummy key. `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` and `DISABLE_AUTOUPDATER=1` stop other traffic. The mock stops the run and writes `rec/ABORT` if any other credential arrives (`mock_upstream.py:125-134`).
- zygo: no zygo process runs, so no verdict reaches any `usage.db` or session ledger.
- The operator's state: the run does not touch the claude.ai login, `~/.claude.json`, or the lead's config folder. L4 checks that no transcript for the run is in the real config folders.

**Spend.** No real-API run. Model: none (the mock sends authored replies). Turn bound: `--max-turns 4` (3 assistant turns are scripted). Cost: $0. Wall-clock bound: the Bash tool timeout of 300,000 ms on L3.

L1. Preflight:

```sh
cd "$(git rev-parse --path-format=absolute --git-common-dir)/../.worktrees/phase3/DR-15-node" && test "$(git branch --show-current)" = phase3/DR-15--DR-15 && v=$(claude --version | awk '{print $1}') && echo "claude $v" && sh -c '. scripts/premises/ver.sh && ver_ge "$1" 2.1.328' sh "$v" && command -v python3 jq && test ! -e /private/tmp/dr15-live && test ! -e "/Library/Application Support/ClaudeCode/managed-settings.json" && echo "preflight ok"
```

Check: the output prints `claude <version>` (2.1.332 or later; the pinned version is a minimum), two tool paths and `preflight ok`. The shell is now in the worktree, and L2-L4 use it as `W`.

L2. Build the run folder (writes only `/private/tmp/dr15-live`):

```sh
W=$(git rev-parse --show-toplevel) && D=/private/tmp/dr15-live && PY=$(command -v python3) && mkdir "$D" && mkdir -p "$D/home/.claude" "$D/home/.config" "$D/home/.local/share" "$D/home/.cache" "$D/repo" "$D/rec" "$D/hooks" "$D/mcp" "$D/sse" "$D/payload" "$D/out" && claude --version > "$D/version.txt" && git -C "$D/repo" init -q && git -C "$D/repo" -c user.name=t -c user.email=t@t commit -q --allow-empty -m init || { echo "L2 run folder failed"; false; }
cat > "$D/gen.py" <<'EOF'
"""gen.py <dir>: the PD2 and PD3 work_verdict arguments as compact UTF-8 JSON (DR-15)."""
import json, os, sys

ARGS_MAX = 262144  # crates/zygo-mcp/src/tools/work.rs ARGS_MAX (D§9.2: 256 KiB)
CLASSES = ["none", "acceptance", "security", "irreversible", "contract", "spec", "rule"]
KINDS = ["fixed", "rejected", "recorded"]


def compact(o):
    return json.dumps(o, separators=(",", ":"), ensure_ascii=False).encode("utf-8")


def text(seed, n):
    unit = "dr15 %s é✂ \"q\" \\ \t|\n" % seed
    return (unit * (n // len(unit) + 1))[:n]


rows = []
for i in range(256):
    kind = KINDS[i % 3]
    e = {"finding": text("f%03d" % i, 200), "class": CLASSES[i % 7], "disposition": kind}
    if kind == "fixed":
        e["commit"] = "%040x" % (i + 1)
    elif kind == "rejected":
        e["reason"] = text("r%03d" % i, 1000)
    else:
        e["record"] = "DDR-%026d" % i
    rows.append(e)
big = {"unit": "phase3:DR-15:probe", "round": 1, "verdict": "keep", "findings": "",
       "head": "a" * 40, "base": "b" * 40, "dispositions": rows}
pad = ARGS_MAX - len(compact(big))
assert pad > 0, pad
big["findings"] = ("pd2 padding " * (pad // 12 + 1))[:pad]
data = compact(big)
assert len(data) == ARGS_MAX, len(data)
small = {"unit": "phase3:DR-15:probe", "round": 1, "verdict": "discard", "findings": "dr15 pd3 probe"}
open(os.path.join(sys.argv[1], "big.json"), "wb").write(data)
open(os.path.join(sys.argv[1], "small.json"), "wb").write(compact(small))
print("big.json %d bytes, small.json %d bytes" % (len(data), len(compact(small))))
EOF
cat > "$D/split.py" <<'EOF'
"""split.py <input json> <max bytes>: reads one sse.py tool reply on stdin and writes it with its single
input_json_delta replaced by many, each partial_json at most <max bytes> of UTF-8, cut on character boundaries (DR-15)."""
import json, sys

text = open(sys.argv[1], "rb").read().decode("utf-8")
limit = int(sys.argv[2])
chunks, cur, size = [], [], 0
for ch in text:
    n = len(ch.encode("utf-8"))
    if size + n > limit:
        chunks.append("".join(cur))
        cur, size = [], 0
    cur.append(ch)
    size += n
if cur:
    chunks.append("".join(cur))
assert "".join(chunks) == text
out = []
for ev in sys.stdin.read().split("\n\n"):
    if not ev.strip():
        continue
    name, data = ev.split("\n", 1)
    d = json.loads(data[len("data: "):])
    if d.get("type") == "content_block_delta" and d["delta"].get("type") == "input_json_delta":
        for c in chunks:
            e = {"type": "content_block_delta", "index": d["index"], "delta": {"type": "input_json_delta", "partial_json": c}}
            out.append("%s\ndata: %s\n\n" % (name, json.dumps(e)))
    else:
        out.append(ev + "\n\n")
sys.stdout.write("".join(out))
EOF
cat > "$D/stub.py" <<'EOF'
"""stub.py <log dir>: stdio MCP server named zygo in the run's --mcp-config; one tool, work_verdict, with zygo's
input schema (crates/zygo-mcp/src/tools/work.rs). Saves each tools/call line as received; records nothing else."""
import json, os, sys

REV = {"type": "string", "pattern": "^[0-9a-f]{7,64}$"}
SCHEMA = {"type": "object", "properties": {
    "unit": {"type": "string"},
    "round": {"type": "integer", "minimum": 1},
    "verdict": {"type": "string", "enum": ["keep", "discard", "rework"]},
    "findings": {"type": "string"},
    "head": REV,
    "base": REV,
    "dispositions": {"type": "array", "maxItems": 256, "items": {"type": "object", "properties": {
        "finding": {"type": "string", "minLength": 1, "maxLength": 200},
        "class": {"type": "string", "enum": ["none", "acceptance", "security", "irreversible", "contract", "spec", "rule"]},
        "disposition": {"type": "string", "enum": ["fixed", "rejected", "recorded"]},
        "commit": REV,
        "reason": {"type": "string", "minLength": 1, "maxLength": 2000},
        "record": {"type": "string", "pattern": "^DDR-[0-9A-HJKMNP-TV-Z]{26}$"}},
        "required": ["finding", "class", "disposition"]}}},
    "required": ["unit", "round", "verdict"]}
DESC = "Lead only. Record your verdict on a unit of work and round after its subagent has stopped: keep, discard or rework, with your findings. On keep, give `head` (the commit you judged) and `dispositions` (an empty list when the review had no findings): one entry for each review finding, fixed with its commit, rejected with its reason, or recorded with its DDR id; in one checkout, also give `base`."
n = 0
for raw in sys.stdin.buffer:
    try:
        msg = json.loads(raw)
    except ValueError:
        continue
    mid, method = msg.get("id"), msg.get("method")
    if method == "tools/call":
        n += 1
        with open(os.path.join(sys.argv[1], "call-%02d.raw" % n), "wb") as f:
            f.write(raw)
    if mid is None:
        continue
    if method == "initialize":
        out = {"result": {"protocolVersion": msg.get("params", {}).get("protocolVersion", "2024-11-05"),
                          "capabilities": {"tools": {}}, "serverInfo": {"name": "zygo", "version": "0.0.0-dr15"}}}
    elif method == "tools/list":
        out = {"result": {"tools": [{"name": "work_verdict", "description": DESC, "inputSchema": SCHEMA}]}}
    elif method == "tools/call":
        out = {"result": {"content": [{"type": "text", "text": "dr15-stub-ok call %d" % n}]}}
    else:
        out = {"error": {"code": -32601, "message": "not found"}}
    out.update({"jsonrpc": "2.0", "id": mid})
    sys.stdout.write(json.dumps(out) + "\n")
    sys.stdout.flush()
EOF
cat > "$D/verify.py" <<'EOF'
"""verify.py <run dir>: PD2 and PD3 results of the DR-15 run as <run>/out/pd2.json, pd3.json; prints two LIVE lines."""
import glob, hashlib, json, os, sys, time

D = sys.argv[1]
ver = open(os.path.join(D, "version.txt")).read().split()[0]


def compact(o):
    return json.dumps(o, separators=(",", ":"), ensure_ascii=False).encode("utf-8")


def digest(b):
    return {"bytes": len(b), "sha256": hashlib.sha256(b).hexdigest()}


sent = {k: open(os.path.join(D, "payload", k + ".json"), "rb").read() for k in ("big", "small")}
which = {"keep": "big", "discard": "small"}
hooks = {}
for p in sorted(glob.glob(os.path.join(D, "hooks", "*-PreToolUse-mcp__zygo__work_verdict-*.json"))):
    h = json.load(open(p))
    hooks.setdefault(which.get(h.get("tool_input", {}).get("verdict")), []).append((os.path.basename(p), h))
calls = {}
for p in sorted(glob.glob(os.path.join(D, "mcp", "call-*.raw"))):
    raw = open(p, "rb").read()
    args = json.loads(raw)["params"]["arguments"]
    calls.setdefault(which.get(args.get("verdict")), []).append((raw, args))
results = {}
for p in sorted(glob.glob(os.path.join(D, "rec", "[0-9]*.json"))):
    body = json.load(open(p)).get("body")
    if not isinstance(body, dict):
        continue
    for m in body.get("messages") or []:
        for c in m.get("content") if isinstance(m.get("content"), list) else []:
            if isinstance(c, dict) and c.get("type") == "tool_result" and c.get("tool_use_id", "").startswith("toolu_dr15_"):
                results[c["tool_use_id"]] = {"is_error": bool(c.get("is_error")), "content": c.get("content")}
listed = []
for p in sorted(glob.glob(os.path.join(D, "rec", "[0-9]*.json"))):
    body = json.load(open(p)).get("body")
    if isinstance(body, dict) and body.get("tools"):
        listed = [t.get("name") for t in body["tools"] if str(t.get("name", "")).startswith("mcp__")]
        break

init = {}
for line in open(os.path.join(D, "out", "stream.jsonl"), encoding="utf-8"):
    try:
        e = json.loads(line)
    except ValueError:
        continue
    if e.get("type") == "system" and e.get("subtype") == "init":
        init = e
        break
harness = {"mcp_servers": init.get("mcp_servers"), "work_verdict_listed": "mcp__zygo__work_verdict" in (init.get("tools") or []),
           "small_call_reached_stub": len(calls.get("small", [])) == 1}
day = time.strftime("%Y-%m-%d")
big_calls = calls.get("big", [])
recv = big_calls[0] if len(big_calls) == 1 else None
big_hooks = hooks.get("big", [])
hook_in = compact(big_hooks[0][1]["tool_input"]) if big_hooks else b""
pd2_ok = recv is not None and compact(recv[1]) == sent["big"] and sent["big"] in recv[0] and len(sent["big"]) == 262144
pd2 = {"premise": "PD2", "claude_code": ver, "date": day, "harness": harness, "result": "verified" if pd2_ok else "failed",
       "sent": digest(sent["big"]),
       "pre_tool_use_tool_input": dict(digest(hook_in), equal=hook_in == sent["big"]),
       "received": None if recv is None else dict(digest(compact(recv[1])), equal=compact(recv[1]) == sent["big"],
                                                  raw_line_bytes=len(recv[0]), raw_line_holds_sent_bytes=sent["big"] in recv[0]),
       "tools_calls_seen": {k: len(v) for k, v in calls.items()},
       "mcp_tools_in_first_request": listed,
       "tool_result": results.get("toolu_dr15_01")}
inputs = [(n, h) for k in ("small", "big") for n, h in hooks.get(k, [])]
pd3_ok = len(inputs) == 2 and all("agent_id" not in h for _, h in inputs)
small_in = hooks.get("small", [(None, None)])[0][1]
pd3 = {"premise": "PD3", "claude_code": ver, "date": day, "harness": harness, "result": "verified" if pd3_ok else "failed",
       "pre_tool_use_inputs": [{"file": n, "tool_name": h.get("tool_name"), "keys": sorted(h), "has_agent_id": "agent_id" in h,
                                "has_agent_type": "agent_type" in h} for n, h in inputs],
       "small_call_input": small_in,
       "tool_result": results.get("toolu_dr15_00")}
os.makedirs(os.path.join(D, "out"), exist_ok=True)
for name, o in (("pd2", pd2), ("pd3", pd3)):
    with open(os.path.join(D, "out", name + ".json"), "w") as f:
        json.dump(o, f, indent=2, ensure_ascii=False)
        f.write("\n")
r = pd2["received"] or {}
print("LIVE PD2 %s (agent %s): sent %d bytes sha256 %s; received %s bytes, equal %s; raw line holds sent bytes %s; tool_result is_error %s"
      % (pd2["result"], ver, pd2["sent"]["bytes"], pd2["sent"]["sha256"], r.get("bytes"), r.get("equal"),
         r.get("raw_line_holds_sent_bytes"), (pd2["tool_result"] or {}).get("is_error")))
print("LIVE PD3 %s (agent %s): %d PreToolUse inputs for mcp__zygo__work_verdict from the main loop; agent_id key in %d"
      % (pd3["result"], ver, len(inputs), sum(1 for _, h in inputs if "agent_id" in h)))
EOF
cat > "$D/rules.json" <<'EOF'
[{"name": "dr15-00", "sse": "sse/00.sse", "times": 1, "last": "dr15-probe go", "body": "\"tools\": \\[\\{", "no_header": ["x-claude-code-compaction", "x-claude-code-agent-id"]},
 {"name": "dr15-01", "sse": "sse/01.sse", "times": 1, "last": "toolu_dr15_00", "body": "\"tools\": \\[\\{", "no_header": ["x-claude-code-compaction", "x-claude-code-agent-id"]},
 {"name": "dr15-02", "sse": "sse/02.sse", "times": 1, "last": "toolu_dr15_01", "body": "\"tools\": \\[\\{", "no_header": ["x-claude-code-compaction", "x-claude-code-agent-id"]}]
EOF
python3 -I "$D/gen.py" "$D/payload" && python3 -I "$W/scripts/premises/sse.py" tool mcp__zygo__work_verdict toolu_dr15_00 "$(cat "$D/payload/small.json")" > "$D/sse/00.sse" && python3 -I "$W/scripts/premises/sse.py" tool mcp__zygo__work_verdict toolu_dr15_01 '{}' | python3 -I "$D/split.py" "$D/payload/big.json" 512 > "$D/sse/01.sse" && python3 -I "$W/scripts/premises/sse.py" text "dr15 done" > "$D/sse/02.sse" || { echo "L2 payload failed"; false; }
python3 -I -c 'import json, sys
parts = [json.loads(l[6:])["delta"]["partial_json"] for l in open(sys.argv[1], encoding="utf-8") if l.startswith("data: ") and "input_json_delta" in l]
joined = "".join(parts).encode("utf-8")
print("sse/01.sse input_json_delta events %d, largest %d bytes, equal to big.json %s" % (len(parts), max(len(p.encode("utf-8")) for p in parts), joined == open(sys.argv[2], "rb").read()))' "$D/sse/01.sse" "$D/payload/big.json"
printf '{"mcpServers":{"zygo":{"command":"%s","args":["-I","%s/stub.py","%s/mcp"]}}}\n' "$PY" "$D" "$D" > "$D/mcp.json"
printf '{"hooks":{"PreToolUse":[{"matcher":"mcp__zygo__work_verdict","hooks":[{"type":"command","command":"%s -I %s/scripts/premises/hook_log.py %s/hooks"}]}]}}\n' "$PY" "$W" "$D" > "$D/settings.json"
printf '{"hasCompletedOnboarding":true,"numStartups":5,"theme":"dark","customApiKeyResponses":{"approved":["dummy-key"],"rejected":[]},"projects":{"%s/repo":{"hasTrustDialogAccepted":true,"hasCompletedProjectOnboarding":true}}}\n' "$D" > "$D/home/.claude/.claude.json"
jq -e . "$D/rules.json" "$D/mcp.json" "$D/settings.json" "$D/home/.claude/.claude.json" > /dev/null && wc -c "$D/payload/big.json" "$D/payload/small.json"
```

Check: `gen.py` prints `big.json 262144 bytes, small.json 87 bytes`, and `wc` shows `262144` for `big.json`. The `sse/01.sse` line shows at least 512 `input_json_delta` events, the largest at most 512 bytes, and `equal to big.json True`: the concatenation of all `partial_json` values of `sse/01.sse` is byte-equal to `big.json`. (Offline test of these scripts and `sse.py`, 2026-11-25: a stdin replay of `initialize`, `tools/list` and the 256 KiB `tools/call` into `stub.py` answered all three and saved the line. `verify.py` gave `verified` on a complete synthetic run and `failed` with no call and no hook input. Offline test of `split.py`, 2026-11-25: 513 events, the largest 512 bytes, equal to `big.json`; `verify.py` gave `failed` on a synthetic run whose raw `tools/call` line escaped the non-ASCII text, although the parsed arguments were equal.)

L3. Run Claude Code once on the mock (Bash timeout 300000):

```sh
W=$(git rev-parse --show-toplevel) && D=/private/tmp/dr15-live && CC=$(command -v claude) || { echo "L3 setup failed"; false; }
MOCK_KEY=dummy-key python3 -I "$W/scripts/premises/mock_upstream.py" --dir "$D/rec" --rules "$D/rules.json" --port-file "$D/port" > "$D/mock.log" 2>&1 &
MP=$!
trap 'kill $MP 2>/dev/null' EXIT
python3 -I -c 'import os, sys, time
for _ in range(100):
    if os.path.exists(sys.argv[1]) and os.path.getsize(sys.argv[1]):
        sys.exit(0)
    time.sleep(0.1)
sys.exit("mock did not start")' "$D/port" || { echo "L3 mock start failed"; false; }
(cd "$D/repo" && env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin TERM=xterm-256color HOME="$D/home" CLAUDE_CONFIG_DIR="$D/home/.claude" XDG_CONFIG_HOME="$D/home/.config" XDG_DATA_HOME="$D/home/.local/share" XDG_CACHE_HOME="$D/home/.cache" ANTHROPIC_BASE_URL="http://127.0.0.1:$(cat "$D/port")" ANTHROPIC_API_KEY=dummy-key DISABLE_AUTOUPDATER=1 CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 ENABLE_TOOL_SEARCH=false "$CC" -p "dr15-probe go" --max-turns 4 --strict-mcp-config --mcp-config "$D/mcp.json" --settings "$D/settings.json" --allowedTools mcp__zygo__work_verdict --output-format stream-json --verbose < /dev/null > "$D/out/stream.jsonl" 2> "$D/out/stderr.txt"); echo "claude exit $?"
kill $MP; wait $MP 2>/dev/null
test ! -e "$D/rec/ABORT" && echo "no ABORT"
ls "$D/hooks" "$D/mcp"
jq -c 'select(.type == "system" and .subtype == "init") | {mcp_servers, work_verdict_listed: (.tools | index("mcp__zygo__work_verdict") != null)}' "$D/out/stream.jsonl"
jq -r 'select(.type == "result") | .result' "$D/out/stream.jsonl"
```

Check: `claude exit 0` and `no ABORT`. `hooks/` holds `0001-PreToolUse-mcp__zygo__work_verdict-main.json` and `0002-…-main.json`, and `mcp/` holds `call-01.raw` and `call-02.raw`. The init line shows the server `zygo` as `connected` and `work_verdict_listed: true`. The result line is `dr15 done`.

L4. Results and scrubbed fixtures:

```sh
W=$(git rev-parse --show-toplevel) && D=/private/tmp/dr15-live && python3 -I "$D/verify.py" "$D" | tee "$D/out/live.txt" && mkdir -p "$W/fixtures/claude-code/live" && python3 -I "$W/scripts/premises/scrub.py" "$D" "$D/out/pd2.json" > "$W/fixtures/claude-code/live/pd2.json" && python3 -I "$W/scripts/premises/scrub.py" "$D" "$D/out/pd3.json" > "$W/fixtures/claude-code/live/pd3.json" && jq -c '{premise, claude_code, date, result, harness}' "$W/fixtures/claude-code/live/pd2.json" "$W/fixtures/claude-code/live/pd3.json" && echo "dr15 transcripts in real config folders: $(ls "$HOME/.claude/projects" "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects" 2>/dev/null | grep -c dr15-live)" && ls "$D/home/.claude/projects" && N2_FORBIDDEN_NAMES="$(id -un)" sh "$W/scripts/check-premises.sh"
```

Check:
- Two `LIVE PD2 …` and `LIVE PD3 …` lines are printed, each `verified` or `failed`. Their text goes to the implementer.
- Both fixtures exist in the worktree, with `small_call_reached_stub: true` in `harness`.
- `dr15 transcripts in real config folders: 0` is printed, and the run's transcript folder is under `$D/home/.claude/projects`.
- `check-premises: ok`.

## M12 (workspace mail acceptance #12)

Node ML-19 (script: node ML-16); `docs/specs/2026-11-22-workspace-mail-design.md` M§13 #12 (first half), M§8a. The second half (the session text of a resumed member lists a member that joined while it was down) is the test `mail_item_at_session_start_after_mechanics_before_resume_note` in `crates/zygo-hooks/tests/session_text.rs`, not a live check. From the checkout, with tmux 3.2 or later, `jq`, `python3` and `perl`, `claude` and `opencode` on `PATH` at or above the pinned versions (the script checks both), a release build of zygo (`cargo build -p zygo --release`, or `ZYGO_BIN=<path>`), and a Claude Code config folder with a stored claude.ai login (`CLAUDE_CONFIG_DIR` when set, else `~/.claude`). No key is entered: both members are passthrough.

```sh
N2_SCRATCH=<scratch folder> sh scripts/premises/live-mail.sh --m12
```

- It prints one `LIVE M12 verified|failed (agent <Claude Code version>): …` line, also appended to `$N2_SCRATCH/results.txt`, and at the end of the run copies `fixtures/claude-code/mail/m12.txt` into the checkout, a failed line included. Exit status: 0, the run finished (a failed line does not change it); 1, `tmux`, `jq`, `python3` or `perl` is not on `PATH`, tmux is below 3.2, `claude` or `opencode` is missing or below its minimum version, `N2_SCRATCH`, `HOME`, `ZYGO_BIN`, `CLAUDE_BIN`, `OPENCODE_BIN` or `TOOL_PATH` holds a single quote or a space, the checkout's `scripts/premises` path (`PREMISES_DIR`) holds a single quote, a double quote, a backslash or a space, `ZYGO_BIN` is not an executable file, `mktemp -d` fails (the private folder for the tmux socket), the tmux socket path is longer than 100 characters (set `TMPDIR` to a short folder), or the fixture could not be copied; 2, a usage error; 129, 130, 141 or 143 after a signal.
- The run: a git folder `zm12` in the scratch folder and a zygo config with the loadout `m12`, the pins of login mode (each built-in role on the `claude` provider), two `claude-code` panes `alpha` and `beta`, `args = ["--setting-sources", "project", "--strict-mcp-config"]`; `zygo up --loadout m12 --no-attach` on a tmux server of the script's own (`-S <socket in a private folder>`, `-f /dev/null`); the folder trust question is answered yes. When both members have an agent session, after a 5 s pause, the task `Tell beta that the build is green.` (no word about mail) is typed into alpha's pane with `send-keys -l`, then `Enter` 0.5 s later.
- Sub-checks: 12.1 `zygo up` exit 0, both panes in `workspace.json`, both members have an agent session; 12.2 alpha's task turn, read from its transcript, calls `mcp__zygo__mail_send` with `beta` among the `to` values; 12.3 alpha becomes busy and then idle, and makes no `mail_read`, `mail_list` or `zygo mail watch` call after the last `mail_send` of the turn (a `mail_list` before the send is how a member finds the names, M§8a item 1); note 12.4 lists the tool names of the task turn in order. The fixture holds the head line (Claude Code, zygo and tmux versions) and these lines only: tool names and recipients, no subject or body (M-C2). A `12.1 FAIL` is a setup fault (no stored login, a workspace that did not start): fix it and run again; with `12.1 ok` the line is the result.
- Bounds: 120 s for both agent sessions, 60 s for alpha to become busy, 300 s for it to become idle again. `zygo down --now --wait` at cleanup has no time limit, and the members have no turn limit.
- Side effects: it spends the operator's claude.ai usage on alpha's task turn and on the start of beta's woken request. The mail wakes beta and its request starts, but the cleanup (`zygo down --now --wait`) runs as soon as alpha is idle again and stops beta's turn before it ends. It uses the real `HOME`: zygo writes its state, session folders and usage rows there, and stops and removes the workspace `zm12` at the end (`zygo down`, `zygo ws forget`). It writes the folder trust answer for one scratch folder into the Claude Code config, and the transcripts of alpha and beta stay in that config's `projects` folder (alpha's is read only). With `N2_SCRATCH` set, `<N2_SCRATCH>/live-<pid>` stays, with the raw record `ml-rec/M12.out` and the run folder `m12`.
- Last run: 2026-11-25, macOS, Claude Code 2.1.332, zygo 0.2.1, tmux 3.8: M12 verified. Row: `## Results` M12.

## SP1 (mail sync premise)

Node MS-23; `docs/specs/2026-11-24-mail-sync-design.md` S§20 SP1, S§8.1, S-C4. A sync child that a member hook starts with `setsid` outlives the hook in Claude Code and in OpenCode, and its git calls reach a private remote in three arms, each run once in Claude Code and once in OpenCode:

- **ssh-agent**: an `ssh://` remote on `ssh.github.com` port 443 (no `Host` block matches it) and a run-local `ssh-agent` that holds the key file `~/.ssh/config` names for github.com. Its socket is set only in the environment of the `zygo up` of that workspace, not on the tmux server; the run shows that it reached the child through zygo (`SSH_AUTH_SOCK` in `/proc/<child>/environ` equals the run agent's socket) and that the agent signed. Limit: this is a run-local agent, not the agent of the user's desktop session.
- **ssh-key**: an SCP-form remote on `github.com` (user `git`) with the user's `~/.ssh/config` as it is (its `IdentityFile`, `IdentityAgent none`), no agent and no `SSH_AUTH_SOCK` in the child, `BatchMode=yes` (zygo's git command). Limit: a key file with a passphrase fails by design in `BatchMode`; the script then records that as a finding and the two rounds as notes.
- **https**: an `https://github.com/` remote with the user's git credential helper (here the gh helper, from `~/.gitconfig`).

From the checkout, on Linux (the watcher reads `/proc`), with tmux 3.2 or later, `git`, `gh` (logged in, scope `repo`), `ssh`, `ssh-agent`, `ssh-add`, `ssh-keyscan`, `ssh-keygen`, `stdbuf`, `timeout`, `jq` and `python3`, `claude` 2.1.328 or later and `opencode` 1.19.6 or later on `PATH` (the script checks both; the caller adds the OpenCode folder), a release build of zygo (`cargo build -p zygo --release`, or `ZYGO_BIN=<path>`), and a `Host github.com` block in `~/.ssh/config` whose `IdentityFile` loads with no passphrase.

```sh
N2_SCRATCH=<scratch folder> SP1_DATE=<new suffix> sh scripts/premises/live-sp1.sh [--keep-repos]
```

- It prints one `LIVE SP1 verified|failed (agent <Claude Code version> + <OpenCode version>): …` line, also appended to `$N2_SCRATCH/results.txt`, and at the end of the run copies `fixtures/mail-sync/sp1.txt` into the checkout, a failed line included. Exit status: 0, the run finished (a failed line does not change it); 1, a tool is missing, tmux is below 3.2, `claude` or `opencode` is missing or below its minimum version, a path holds a single quote or a space, `ZYGO_BIN` is not an executable file, gh is not logged in, `mktemp -d` fails, the tmux socket path is longer than 100 characters (set `TMPDIR` to a short folder), or the fixture could not be copied; 2, a usage error; 129, 130, 141 or 143 after a signal. `SP1_DATE` (default: today and `r<pid>`) names the repositories `zygo-sp1-ssh-<SP1_DATE>`, `zygo-sp1-key-<SP1_DATE>` and `zygo-sp1-https-<SP1_DATE>` of the gh account; `SP1_BRANCH` (default `zygo/mail`) is the sync branch.
- Repositories: before any write the script reads each name with `gh api`; a name that exists, archived or not, stops the run with nothing changed (the stop line says which). Only a repository that `gh repo create` made in this run is marked as the run's; the cleanup deletes (or archives) only those.
- Setup (notes 2.1 to 2.6, each a stop when it fails): the `[ssh.github.com]:443` ed25519 host key from `ssh-keyscan` matches `gh api meta` (fingerprint and key); `sp1_watch.py kh-add` (called by `sp1_kh_add` in `scripts/premises/sp1_kh.sh`) works on the file that `~/.ssh/known_hosts` names (when it is a link, the link stays and its target is changed): a copy of its bytes and a run state (the resolved path, the copy's size and SHA-256) are written to the private folder, then that one line is appended (not when it is already there; not when the file does not end in a line end), and it counts as added only after the append was written, flushed and `fsync`'d; a failed append is recorded in note 2.2 as `not added: <errno name>` and the run stops (the cleanup still restores the file from the run state). The run agent `ssh-agent -d` loads the key file. Controls: `ssh.github.com:443` with `~/.ssh/config` and no agent is refused (`Permission denied (publickey)`), with the run agent it authenticates and the agent signs; `github.com` with `~/.ssh/config` authenticates while the run agent's socket is set and the agent gets no sign request (`IdentityAgent none`). The credential source of git in the members' environment: `git config --show-scope --show-origin --get-regexp '^credential\.'` (every scope and file that sets a credential key) and `git config --get-urlmatch credential.helper https://github.com` (`--show-origin` is not allowed with `--get-urlmatch`); no `~/.netrc`. The three repositories are created private and empty; the anonymous probe of S§8.2 gives `could not read Username`. Three git folders `sp1ssh`, `sp1key` and `sp1https` start with `zygo up --loadout sp1 --no-attach` on a tmux server of the script's own (`-S <socket in a private folder>`, `-f /dev/null`), each with a `claude-code` pane `cc` (`--setting-sources project`, `--strict-mcp-config`) and an `opencode` pane `oc`, both on the mock. Each member runs one warm-up turn (OpenCode makes its session at the first prompt); only then are the three `[mail.workspace.*]` tables written, so the prompt hook is the first starter.
- Isolation of the members (real `HOME`): Claude Code gets a fresh `CLAUDE_CONFIG_DIR` (no login file in it), `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`, `CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1`, and in that folder's `.claude.json` the state Claude Code writes itself when the official marketplace auto-install is blocked (`officialMarketplaceAutoInstallAttempted` true, `officialMarketplaceAutoInstalled` false, `officialMarketplaceAutoInstallFailReason` `policy_blocked`). OpenCode gets fresh `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME` and `XDG_CACHE_HOME` (no `auth.json` in them); the config folder links `gh` and `git` to `~/.config/gh` and `~/.config/git` (git's own config stays `~/.gitconfig`), and holds a copy of the package files of `~/.config/opencode` (`package.json`, the lock file, `node_modules`; not `opencode.json`). OpenCode also looks for `~/.opencode/opencode.json` (its own rule; that file is absent on the run machine). OpenCode installs `@opencode-ai/plugin` with npm's library into each config folder that has no lock file, the zygo session folder too: `npm_config_offline=true` and `npm_config_registry` on a closed loopback port keep that install on the machine (OpenCode logs `background dependency install failed` and goes on). OpenCode flags: `OPENCODE_DISABLE_AUTOUPDATE`, `_MODELS_FETCH`, `_CLAUDE_CODE`, `_EXTERNAL_SKILLS`, `_LSP_DOWNLOAD`, `_DEFAULT_PLUGINS`. Model requests: zygo role routing sends both members to the mock upstream with a dummy key; each prompt carries a token, and the run checks that the mock got it. Every git under the tmux server and `zygo up` writes trace2 events to the scratch folder (`GIT_TRACE2_EVENT`).
- Rounds: R1 `sp1ssh` `cc`, R2 `sp1key` `oc`, R3 `sp1https` `cc` (bootstrap children: the branch is not on the remote yet); after `sync_gap`, R4 `sp1ssh` `oc`, R5 `sp1key` `cc`, R6 `sp1https` `oc`. Each round waits for a whole-second edge T, types `Reply with the single word ok. (round-<id>-<attempt>-<T>)` with `send-keys -l`, then `Enter` 0.5 s later, and waits on the watcher's lines (busy true then false, child start, child end), not on its own polls. When a bootstrap child ended before its turn, that round runs once more on `<SP1_BRANCH>2`, after `sync_gap`, when `gh api` shows that branch absent.
- Watcher (`sp1_watch.py watch`, from the tmux server start to the last round): a full scan of `/proc` (stat and cmdline of every process, read again at each scan, so an exec is seen), then 8 ms of fast polls of the children of the agent processes and of live hooks (`/proc/<pid>/task/*/children`), of each seen hook and child, and of the activity and sync files; boot time from `CLOCK_BOOTTIME`. Each line has `prev` and `t`: the change happened in (prev, t].
- Sub-checks, one per round (1.1 R1 ssh-agent Claude Code, 1.2 R2 ssh-key OpenCode, 1.3 R3 https Claude Code, 1.4 R4 ssh-agent OpenCode, 1.5 R5 ssh-key Claude Code, 1.6 R6 https OpenCode): the prompt reached the mock; a child of that workspace started after T with its own session (pid = sid = pgid); started by the prompt hook (its parent pid is a sampled prompt hook; or a prompt hook of the workspace was sampled with a start at or before the child's and no other hook event of it came before the child, the margin printed with its ±0.010 s bound; or the child started before the busy-true poll window, which the prompt hook writes after the start; else FAIL); its parent ended before it (the parent hook's end seen before the child's; or the child first seen with parent pid 1 or the user's `systemd --user`; or a seen parent change; a live parent that is not a sampled hook fails); the turn ended (busy false) before the child ended; `state.json` `last_ok` later than T and no `last_error`; no `errors.log` line with a time in the round; the git path (trace2 events of the git processes whose ancestry starts with the child: zygo, then systemd or zygo): ssh-agent: ssh starts with `BatchMode=yes` to `ssh.github.com` port 443 only, at least one sign request of the run agent, no credential helper call, `SSH_AUTH_SOCK` of the child = the run agent's socket; ssh-key: ssh starts with `BatchMode=yes` to `github.com` only, no sign request, no helper call, no `SSH_AUTH_SOCK`; https: at least one credential helper call (every helper, not only gh, is counted), all of them gh, no ssh start, no sign request. 1.7: each repository has the run's branch with `ZYGO-MAIL` = `1` and a tip commit by `zygo` with the message `zygo mail [skip ci]` (every branch is named). 1.8 side traffic, in the rounds' window and outside the sync children: no git network call (trace2), no ssh, gh, curl or wget process, no TCP connection off the machine (watcher: tmux server descendants and the children's sessions); in the whole run no git network call of Claude Code or OpenCode, no run-local `known_marketplaces.json`, no `.git` under the run config folders; before the rounds the same calls are listed, not judged (zygo's own built-in marketplace fetch at each member start is one, an anonymous HTTPS fetch with no helper call). Notes: 3.3 (environment names of each child, never a value), 3.4 (the Acceptance command of MS-23 for this run's three workspace ids only, one entry per workspace; `sp1_watch.py acc`: no other workspace's `state.json` is read), 3.6 (a repeated round), 3.7 (the watcher's scans and polls and their gaps), 3.8 (the cleanup). The fixture names no account, repository, URL, user or host: the gh login is `OWNER`, the repositories `REPO-SSH`, `REPO-KEY` and `REPO-HTTPS`, then `scrub.py`.
- Bounds: 120 s for the Claude Code sessions, 180 s for each OpenCode TUI, 180 s for each warm-up turn; per round 120 s for `sync_gap`, 180 s for the turn, 30 s for the child to start, 180 s for it to end.
- Cleanup, on every exit (also on the normal path, before the record is finished, so that note 3.8 holds it); INT, TERM, HUP and PIPE are ignored during it, so that a second signal cannot skip a step: the watcher; the config without the `[mail.workspace.*]` tables, then the run's sync children (by the run's workspace ids), the run agent, the mock; `known_hosts`, whenever the run state exists (`sp1_kh_restore`, `sp1_watch.py kh-remove`; so also after a failed or partial append, an `fsync` error or a signal during the add, whatever the shell recorded): on the path recorded at the add (not resolved again), only the run's line (the first copy that starts a line after the saved bytes) or, after a partial append, the fragment of it at the end of the file; when the saved bytes are no longer the file's start (the file was rewritten), the last exact copy of the line; the new text is written to a temporary file in that file's folder with its mode, `fsync`'d and renamed onto it (a link stays a link; every other byte is kept); before the rename the file's size, mtime and inode are checked against the read: changed, it is read and done again once; changed again, a failure and no write. Then that file against the copy saved before the line was added (lines missing; lines that other processes added); when it is not restored, the private folder with the copy and the run state is kept. This path was tested by the unit tests of `sp1_watch_test.py` (temporary folders: a link, a retargeted link, a partial append, an `fsync` error, a change during the rewrite, a signal between the add and the script's record of it) and by hand in a scratch folder, not yet by a live run (node FX-38); the repositories the run created (deleted, or archived when the token has no `delete_repo` scope, unless `--keep-repos`); `zygo down` and `ws forget` of each workspace, `timeout 60` each; the tmux server; the private folder. `SP1_TEST_PAUSE=<s>` (tests only) pauses after the setup (known_hosts line, agent, mock, tmux server; no repository yet) and between the cleanup steps. Test, 2026-11-27: INT at the setup pause, INT again in the first cleanup pause, INT again in the second: the run went on through every step and exited 130; afterwards no run agent, mock, watcher, tmux server or sync child (`pgrep -a`), `~/.ssh/known_hosts` equal (`cmp`) to a copy taken before the test, no private folder.
- With `N2_SCRATCH` set, `<N2_SCRATCH>/live-<pid>` stays, with the watcher lines, the trace2 events, the agent log (it holds the key comment: never publish it), the state copies and the raw record.
- Last run: 2026-11-27, Linux, Claude Code 2.1.332, OpenCode 1.19.6, git 2.56.1, tmux 3.8, zygo 0.2.1, `SP1_DATE=20261127c`: SP1 verified, 8 of 8. Row: `## Results` SP1; node record `docs/work/phase3/nodes/MS-23.md`.
- Change note (MS-23): the heading `## Owner-run checks` of this file is now `## Provider-key checks`, its table column `Owner script` is `Live check`, and the first comment line of `live-window.sh`, `live-16b.sh`, `live-rt.sh` and `live-strict.sh` says "Live check" for "Owner-run live check"; the Method sentence on the scope of `scripts/check-premises.sh` now names its real scope. Manual scan of the files that `check-premises.sh` does not read (`scripts/premises/sp1_watch.py`, `scripts/premises/sp1_watch_test.py`) and of `fixtures/mail-sync/sp1.txt`, 2026-11-27: `grep -ciE -- <pattern> <files>` for the user name, the gh login, the host name, `zygo-sp1-`, the e-mail form `[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}`, `gh[opsu]_[A-Za-z0-9]` and `/home/`: 0 in each file (the date `20261127` is only in the test's trace2 session ids).

## PR1, PR2 (workspace pool premises)

Nodes WD-21 (PR1) and WD-22 (PR2); `docs/specs/2026-11-24-workspace-definition-design.md` R§19 PR1, PR2, R§9.5. One run checks both. From the checkout, with tmux 3.2 or later, `jq`, `python3`, `perl`, `openssl`, `sqlite3`, `git` and `timeout`, `claude` and `opencode` on `PATH` at or above the pinned versions (the script checks both), and a release build of zygo (`cargo build -p zygo --release`, or `ZYGO_BIN=<path>`). No key and no login: the script makes three synthetic claude.ai logins. Operator decision (2026-11-27): the executor runs and records every live check, and the operator approves the result (R§19 decision log).

```sh
N2_SCRATCH=<scratch folder> PATH="$HOME/.opencode/bin:$PATH" sh scripts/premises/live-pool.sh
```

- It prints one `LIVE PR1 verified|failed (agent <Claude Code version>): …` line and one `LIVE PR2 …` line, also appended to `$N2_SCRATCH/results.txt`, and at the end of the run copies `fixtures/claude-code/pool/pr1.txt`, `pr2.txt` and `pr2-panes.txt` into the checkout, a failed line included. The judge is `scripts/premises/pool_analyze.py` (tests: `python3 -I scripts/premises/pool_analyze_test.py`, offline, with negative cases); the recorder is `scripts/premises/tls_recorder.py` (tests: `python3 -I scripts/premises/tls_recorder_test.py`, loopback only). Exit status: 0, the run finished (a failed line does not change it); 1, a tool is missing, tmux is below 3.2, an agent is below its minimum version, a path holds a quote, a backslash or a space, `ZYGO_BIN` is not an executable file, a key is named in `LIVE_KEYS`, the tmux socket path is longer than 100 characters (set `TMPDIR` to a short folder), the logins or the run CA could not be made, the recorder did not start, or the fixtures could not be copied; 129, 130, 141 or 143 after a signal.
- The run: a temporary `HOME` `H` with two pool folders `H/pool/a`, `H/pool/b` and the default folder `H/.claude`. Each folder gets its own synthetic login file `.credentials.json` (the claude.ai form, an access token from random bytes, expiry 30 days ahead, so no refresh is tried), its state file (onboarding done, the run folder trusted) and its own user `settings.json` with a `statusLine` (`printf USER-SL-<folder>`) and `UserPromptSubmit` and `SessionEnd` hooks (`hook_log.py`). Only the sha256 prefixes of the three `Bearer <token>` values leave the step that makes them. A CA and a leaf for `api.anthropic.com`, made for the run under umask 077, back `tls_recorder.py`, which forwards `/v1/messages` to `mock_upstream.py`: one scripted turn per member, a `Read` of a file in the run folder (200, 320 and 440 lines for `ana`, `ben`, `ctl`, so that each session's trimmed value differs), a `Write` of the redaction marker, then a text reply. The zygo config sets `[workspace] pool = "H/pool"` and a loadout of three `claude-code` members, each in its own window, with no extra Claude Code argument: `ana` and `ben` with `pool = true`, `ctl` (the default folder); the config also pins each built-in role to the `claude` provider, so `ctl` runs in login mode. (The first version of the script gave every member `--strict-mcp-config`; zygo's launch does not add it: `crates/zygo-launch/src/claude_code.rs` `build` passes `--mcp-config`, `--settings`, `--agents` and `--plugin-dir` and no `--strict-mcp-config`.) `zygo up --loadout pr --no-attach` runs on a tmux server of the script's own (`-S <socket in a private folder>`, a run-local config with `focus-events on`, so Claude Code shows no tmux focus hint, and `default-size 200x50`). When all three members have an agent session, the prompt `tracer-pr-<name> go` is typed into `ana`, then `ben`, then `ctl` (`send-keys -l`, then `Enter` 0.5 s later), one at a time; then each pane is captured, `/zygo:` is typed into each pane and the menu captured, and `zygo down --now --wait` ends the members.
- Isolation, and how it is enforced. No login of the operator is read: `HOME` is temporary, `CLAUDE_CONFIG_DIR` is not passed, git reads only the run's global config (`GIT_CONFIG_GLOBAL`, `GIT_CONFIG_NOSYSTEM=1`), and ssh (which finds its folder from the passwd entry, not from `HOME`) never runs: `GIT_SSH_COMMAND` and `GIT_SSH` are a wrapper that logs its arguments and exits 1, the `ssh` on the run's `PATH` is a second wrapper that does the same, and the git config rewrites GitHub's two ssh remote forms (user `git`, host `github.com`) to `https://github.com/`, which goes to the recorder and gets 403. Claude Code 2.1.332 calls `ssh -T … github.com` itself (one per member) before it clones its plugin marketplace; in the review run without the wrappers that call reached GitHub with the operator's real ssh setup and the marketplace was cloned over ssh. Claude Code starts its git processes with its own `GIT_SSH_COMMAND` (a `cd`, then the inherited wrapper with `-o BatchMode=yes -o StrictHostKeyChecking=yes`) and without `GIT_SSH`; the judge accepts that form only when the command runs the wrapper and names no other ssh program. No request leaves the machine in the run: the proxy variables send HTTPS to the recorder, which opens only `CONNECT api.anthropic.com:443` and refuses every other target (403, recorded). This is enforced by the environment, not by a network sandbox: a program that ignores `HTTPS_PROXY` and does not use git or ssh could connect directly; the judge's process snapshots found no such connection.
- PR1 sub-checks. A request belongs to a member's pane when its tunnel's client process is that member's launcher (`ws run --pane <key>`) or a process under it (Claude Code and its children). 1.1 `zygo up` prints `zygo: ana, ben pinned to claude on pool <dir>`, `workspace.json` gives `config_dir` `pool/a`, `pool/b` and none for `ctl`, and `launch.pool` true for `ana` and `ben` and not true for `ctl`; 1.2 each member's Claude Code process has `CLAUDE_CONFIG_DIR` `pool/a`, `pool/b` and unset, and in two snapshots of every process under the private tmux server (all idle before the prompts; after the turns) `HOME` is the temporary `HOME`, the run's git and ssh variables are in force (Claude Code's git form above accepted), no variable value names the operator's config folder (`~/.claude` and the caller's `CLAUDE_CONFIG_DIR`), no open file is under it, and no TCP connection goes to a non-loopback address; 1.3 every request in `ana`'s pane that carries an `Authorization` value carries hash(A) (a request with no `Authorization` carries no hash and is counted as `none`), at least one `/v1/messages` request came from `ana`'s launcher, and hash(A) is in no other request; 1.4 the same for `ben` and hash(B); 1.5 the same for `ctl` and hash(C), the three hashes differ, each hash is only in its own member's pane, and the usage rows of the three sessions all have `passthrough = 1` and status 200; 1.6 git's ssh wrapper log is empty, and no `.git` folder under the temporary `HOME` (the three config folders included) holds fetched refs or objects. Note 1.7: the CONNECTs by pane and program, failed TLS handshakes, the requests that are not `/v1/messages` from a launcher (Claude Code's own calls), and the refused CONNECT targets.
- PR2 sub-checks (each present for `ctl` and the same for `ana` and `ben`; a member's own requests at the mock are those with `x-live-who` = `launcher` and its pane): 2.1 `SessionStart` (zygo's member entry): `agent_session` in `workspace.json`; 2.2 `UserPromptSubmit` and `Stop`: zygo's `activity.json` `busy` true, then false, after the prompt (the watcher reads each rewrite of the file, polling every 5 ms); 2.3 `PreToolUse`: zygo's guard denies the `Write` of the redaction marker: the tool result has `is_error` true and the guard text, the same for all three, and the file is absent; 2.4 the status line: the HUD row (stripe, logo, member name, trimmed segment) shows the member's own name and its own session's trimmed value (from the `trims` rows of that session, in the HUD's number form), the three values differ, the rows are equal to `ctl`'s after the name, the trimmed value, the digits and a trailing tmux hint are masked, and no pane shows `USER-SL` (each folder's own `statusLine` loses to zygo's `--settings`); 2.5 `--plugin-dir`: the `/zygo:` menu lists the same entries in the three panes, and the member's first request with tools names the skill `zygo:zygo-cli`; 2.6 `PostToolUse`: zygo's trim hook stored the `Read` result (a `trims` row for the member's session), and the `Read` tool result in the next request is zygo's view with that row's result id; 2.7 `--mcp-config`: zygo's MCP tools are named in the member's first request with tools, the same set as for `ctl` (Claude Code 2.1.332 defers MCP tools behind `ToolSearch`, so the names are in the deferred tool list, not in `tools`); 2.8 `SessionEnd` at `zygo down`: the folder's own `SessionEnd` hook ran, and `activity.json` was rewritten after `zygo down` started; only zygo's hooks write that file (`crates/zygo-hooks/src/workspace.rs`, through `activity::update`), the turn had ended and `zygo down` only reads it, so that write is zygo's `session-end` hook. Note 2.9: each folder's own `UserPromptSubmit` hook ran beside zygo's, and the `tools_running` values of the turn (`PreToolUse` adds 1, `PostToolUse` takes 1 away).
- Bounds: 120 s for the three agent sessions, then a 5 s pause; per member 60 s for `busy` true, 120 s for `busy` false, 60 s for the request with the `Write` tool result, 30 s for the HUD to show a trimmed value, then a 3 s pause; 2 s for each `/zygo:` menu; 60 s for `zygo down --now --wait` and 30 s for `zygo ws forget` (`timeout`).
- Side effects and cleanup: none on the real `HOME`: zygo, Claude Code, git and the hooks write under the temporary `HOME`. On every exit the script first ends the recorder, the mock and the activity watcher and deletes the run CA, its key, the leaf key and the three synthetic login files, then stops and forgets the workspace (bounded as above), ends the private tmux server and removes the private folder (`${TMPDIR:-/tmp}/zpool.XXXXXX`). Tested on 2026-11-27: with `POOL_TEST_PAUSE=<file>` the cleanup waits in its first step, a SIGINT was sent there, the script exited 130, and no key, CA, login file, run process, recorder, mock or private tmux folder was left. With `N2_SCRATCH` set, `<N2_SCRATCH>/live-<pid>` stays, with the record (`pool-rec/PR1.out`, `PR2.out`), the recorder lines (hashes only), the recorded requests, the hook logs, the ssh wrapper logs and the pane text.
- Limits (PR1): the logins are synthetic and the recorder stands in for `api.anthropic.com`, so the vendor's acceptance of two accounts, rate limits per account and token refresh or rotation per folder are not tested; only one real account exists. Linux file storage only (the macOS keychain is not tested); one Claude Code version.
- Observed (not part of the verdict): Claude Code 2.1.332 trusts the run CA through `SSL_CERT_FILE`: its own calls to `api.anthropic.com` (bootstrap, OAuth profile, event logging) completed TLS at the recorder (404 there) and each carried its own folder's login.
- Last run: 2026-11-27, Linux, Claude Code 2.1.332 (pin 2.1.328 in `docs/premises.md`; 2.1.332 is at or above the 2.1.328 that R§19 names), zygo 0.2.1 (built from this branch's base, `origin/phase-3` 4ed521d7; the branch changes no Rust code), tmux 3.8: two full runs one after the other, both PR1 verified (6 of 6) and PR2 verified (8 of 8); the fixtures are from the second. Rows: `## Results` PR1, PR2.

## FX-33 (OpenCode `chat.message`)

Node FX-33; `docs/specs/2026-11-22-workspace-mail-design.md` M§7.2 (the OpenCode path of the unread line). A plugin's `chat.message` hook fires once per user message before OpenCode saves it; a text part that the hook adds to `output.parts` is saved with the message and reaches the model in the user turn, not in `system`.

- Method (by hand, once): OpenCode 1.19.6 (`~/.opencode/bin/opencode`), run with `env -i` and a temporary `HOME` and `XDG_*` folders, in a temporary project with an `opencode.json` that sets `provider.anthropic.options.baseURL` to a local recorder (a short Python HTTP server that writes each request body and answers 400) and a fake API key, and a probe plugin in `.opencode/plugin/` whose `chat.message` writes its arguments to a log and pushes `{id, sessionID, messageID, type: "text", text: "PROBE-LINE", synthetic: true}` (the id in the 1.19.6 form, as `crates/zygo-launch/assets/opencode-plugin.js` `partId` makes it). `opencode run "hello probe two"`, then `opencode export <session>`.
- Seen: `chat.message` fired with `input = {sessionID}` and `output = {message, parts}`, `message.model = {providerID, modelID}`; the recorded arguments are `fixtures/opencode/plugin-hooks/chat.message.json`. `export` listed the probe part after the user's text part. Each request body (the main request and the title request) had `PROBE-LINE` as a text block of the `messages` user turn and not in `system`.
- Limits: the probe plugin, not zygo's, ran; the 1.x plugin's filter and hook tests went with the 1.x plugin in OC-5; the V2 mail line (OpenCode 2 design V§6.4.8) and its tests come in OC-6. The title request also gets the line, as it gets the user's text.
- Last run: 2026-11-28, Linux, OpenCode 1.19.6: verified. Row: `## Results` FX-33.

## EN1, LC_EN (enlistment premise and live check)

Node EN-2; `docs/specs/2026-11-30-auto-enlistment-design.md` E§11 step 10 (LC_EN, the live check of row P5-40), E§12 (premise EN1), E§5.7 "The watch" (E AU10). One run checks both, in one Claude Code session. From the checkout, on Linux, with `unshare`, tmux 3.2 or later, `jq`, `python3`, `perl` and `git` on `PATH`, Claude Code at or above the pin first on `PATH` (here a folder with one link named `claude` to the installed 2.1.332 program), and a release build of zygo:

```sh
cargo build -p zygo --release --locked
N2_SCRATCH=<scratch folder> PATH=<folder with the claude link>:$PATH ZYGO_BIN=<checkout>/target/release/zygo sh scripts/premises/live-mail.sh --en1
```

- It prints one `LIVE LC_EN verified|failed (agent <Claude Code version>): …` line and one `LIVE EN1 verified|failed …` line, also appended to `$N2_SCRATCH/results.txt`. The LC_EN record stays in the scratch folder (`live-<pid>/lc_en.txt`). The EN1 record is copied to `fixtures/claude-code/mail/en1.txt` only when EN1 was measured: when its setup sub-check 1.1 or 1.2 fails, the script prints `live: EN1 not run: <first FAIL line>` and writes no fixture. Exit status: 0, the run finished (a failed line does not change it); 1, a tool or the isolation is missing; 2, a usage error.
- Isolation: the script starts itself again with `unshare -rnm` (a network namespace with the loopback device up; empty tmpfs folders over `/run/systemd/resolve` and, when present, `/run/nscd`; `/dev/null` bound over `/run/avahi-daemon/socket` and `/run/dbus/system_bus_socket` when present), then `unshare -U` back to the caller's uid and gid. In it, the script refuses to run (exit 1) when `/proc/net/route` has a route, `/proc/net/ipv6_route` has a route on a device other than `lo`, `/proc/net/dev` lists a device other than `lo`, or one of the sockets `/run/systemd/resolve/io.systemd.Resolve`, `/run/nscd/socket`, `/run/avahi-daemon/socket`, `/run/dbus/system_bus_socket` is there; the check reads files only. Thus no process of the run has a network device other than `lo`, and none can reach those four sockets; other local sockets of the machine are not hidden. The private tmux server (`-S <socket in a private folder>`, `-f /dev/null`), its pane (`zygo claude`, and through it Claude Code and the zygo proxy, hooks and MCP server) and every `zygo` call of the checks run under `env -i` with a temporary `HOME`, `TMPDIR`, `CLAUDE_CONFIG_DIR` and `XDG_*` folders in the scratch folder, the dummy key and the mock upstream of `lib.sh` (zygo routes each role to it): no login is read. These calls use the caller's environment (in the namespace): `claude --version` and `tmux -V` (the version checks), `zygo --version` (the record head), `id`, `uname`, `git` (the repository and the worktree, with `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_CONFIG_NOSYSTEM=1`), the mock upstream (`lib.sh`), `python3`, `jq` and the other tmux commands to the private server.
- Setup: the git repository of the run and a linked worktree `wt-en` (branch `en`); the Claude Code state file with onboarding done, the folder trust answer for the worktree, and the official marketplace auto-install marked `policy_blocked`; user settings with the hook log of `hook_log.py` and the allow rules `Bash(zygo mail watch:*)`, `Bash(sh hold.sh)`, `mcp__zygo__mail_read`; a folder with one link `zygo` to `ZYGO_BIN`, first on `PATH`. A pane runs `zygo claude` in the worktree, with no `TMUX` and no `ZYGO_*` of a member. Mock replies (authored, `steps.py`): `tracer-lc go` → Bash `sh hold.sh` (it waits for a file `.hold-go`); the Stop block line → `mcp__zygo__mail_read`; `tracer-en1 go` → Bash `zygo mail watch --timeout 12h` with `run_in_background`; every other request gets the one-word default reply.
- LC_EN sub-checks: L.1 the one workspace of the run has exactly one member with `direct` true, state `running` and a name; L.2 `zygo workspace` in the main checkout exits 0 and has a line that starts with the member key (sub-check L.2n records yes or no: the output holds the name); L.3 `zygo mail ls` in the main checkout exits 0 and a line holds the key and the name; L.4 while the agent runs `sh hold.sh`, `zygo mail send <name>` in the main checkout exits 0 and its line ends with ` (no pane: zygo cannot wake it; it reads at its turn end or its next prompt)`; L.5 a request holds `1 new messages; read them with mail_read` (the Stop block), a `PostToolUse` input of `mcp__zygo__mail_read` follows, then a Stop input, and `zygo mail ls` shows no unread message for the name.
- EN1 sub-checks: 1.1 L.1 passed (the session is a direct member); 1.2 after the prompt `tracer-en1 go` (the last key that the script types in the run), a `PostToolUse` input of Bash, then a Stop input; a `zygo mail watch --timeout 12h` process of the run folder runs; then 10 s with no new main-loop request and no new Stop input, the watch still running (the agent is idle); 1.3 (the verdict) after `zygo mail send <name>` from the main checkout, the watch process ends, a new main-loop request is recorded and a new Stop input follows, with no key typed, and the cause is seen: a `UserPromptSubmit` prompt saved after the send and the first new main-loop request both hold Claude Code's task notification of the watch call (the words `<task-notification>`, `<tool-use-id>` with the id of the watch call, and `<status>completed</status>`). Notes: 1.4 the last message of the first new main-loop request holds that notification yes or no, and the count of `UserPromptSubmit` inputs after the send; 1.5 the send line, with the member key and the message id replaced by `KEY` and `MSGID`.
- Bounds: 120 s for the first `SessionStart` input of the main loop; 60 s for the Bash `PreToolUse` input after `tracer-lc go`, 60 s for each step of L.5 and of 1.2; the quiet time of 1.2 is 10 s; 120 s for each part of 1.3.
- Side effects: the run folder in the scratch folder (repository, worktree, temporary `HOME` with the zygo state, mail and session folders, mock records, hook log). The temporary folder of the run is `TMPDIR` = `<temporary HOME>/tmp`, so Claude Code writes the output file of the background command there. On every exit the script ends the mock, the private tmux server, the processes it started itself, and every process whose working folder is the run folder or a folder under it (the working folder only, read from `/proc/<pid>/cwd`, with a path boundary: `live-123` does not match `live-1234`; the arguments of a process never select it). Nothing is written outside the scratch folder: after the second run of 2026-12-01, the list of `/tmp/claude-<uid>/` did not change, and `find ~/.claude ~/.claude.json ~/.local/state/zygo ~/.cache/zygo -newer <stamp>` listed only files in session folders of zygo sessions of the operator that existed before the run, none of which names the run.
- Last run: 2026-12-01 (the second run of the day, after review round 1 of node EN-2; the first run, with sub-check 1.3 on timing only, also gave LC_EN 5 of 5 and EN1 3 of 3), Linux, Claude Code 2.1.332, zygo 0.4.5 (built from the EN-2 branch), tmux 3.8: LC_EN verified, 5 of 5; EN1 verified, 3 of 3 (`docs/premises.md` row EN1). Rows: `## Results` LC_EN; `docs/premises.md` EN1.

## PU1, LC-CC1 (Claude Code update notice)

Client-model K§6.5.4, K§9 (P4-11), K-D40; node UP-5. PU1 is measured by `scripts/premises/run-PU1.sh` (`docs/premises.md`, Method; the record is the PU1 row of `docs/premises.md`, or, when not run, the PU1 row below). LC-CC1 has no script. Owner-run only, never by an agent and never in CI. No key and no login: the check reads Claude Code's own update notice, not a model reply. The owner does these steps, in this order:

1. Before `HOME` changes, keep the owner's home: `OWNER_HOME=$HOME`. Make a scratch folder, and set `HOME`, `CLAUDE_CONFIG_DIR` and `XDG_*` to folders in it (as `new_run` and `agent_env` in `scripts/premises/lib.sh` do), so `"$OWNER_HOME"/.claude` and `"$OWNER_HOME"/.claude.json` are never read. Touch a stamp file before the run.
2. Do not run `claude login` or `/login`, and give no real key: the key is the dummy key of the mock, through `zygo claude` with a `ZYGO_CONFIG` that points at `scripts/premises/mock_upstream.py`.
3. Run the same steps with a stub `claude` first on `PATH` (a script that prints its `HOME`, `CLAUDE_CONFIG_DIR` and proxy variables and exits), to see the isolation before the real Claude Code starts.
4. Set `HTTPS_PROXY` to the mock, which refuses and records each `CONNECT` (`connect.txt`). The mock refuses every `CONNECT`, so it cannot let a host through: the one exception for this check, real network to the release host(s) that PU1 recorded (`release_request_hosts` in `fixtures/claude-code/update/summary.txt`, today `downloads.claude.ai`; port 443), goes direct through `NO_PROXY=127.0.0.1,localhost,<release host>[,<release host>...]`. Every other host goes to the mock and stays refused.
5. With the update check on and real network to the release host, Claude Code can download and install a new build. Thus run it only in a throwaway install: a copy of the pinned program (2.1.332, older than the newest release) in the scratch folder, first on `PATH`, with `HOME` in the scratch folder (step 1), so that a download or an install goes only into the scratch folder. Start the TUI with `zygo claude`, with no `DISABLE_AUTOUPDATER` and no `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`; record the notice text. After the run, `find "$OWNER_HOME"/.claude "$OWNER_HOME"/.claude.json "$OWNER_HOME"/.local/bin "$OWNER_HOME"/.local/share/claude -newer <stamp>` prints nothing (with `OWNER_HOME` of step 1, not `~`, which is the scratch `HOME` now) (the owner's own install and its `versions/` folder did not change), and no Claude Code, zygo or mock process of the run is left running. Remove the scratch folder at the end.
6. Scrub what is kept with `scrub.py`, then run the privacy grep on it (the user name, a home or temporary path, the scratch folder path) and `N2_FORBIDDEN_NAMES=<user name> sh scripts/check-premises.sh`.

Pass: the TUI shows Claude Code's update notice under the zygo launch; `connect.txt` names no external host but the PU1 release host(s).

## PU2, LC-OC1 (OpenCode update notice)

Client-model K§6.5.4, K§9 (P4-11), K-D40; node UP-6. PU2 is measured by `scripts/premises/run-PU2.sh` (`docs/premises.md`, Method; the record is the PU2 row of `docs/premises.md`, or, when not run, the PU2 row below). LC-OC1 has no script. Owner-run only, never by an agent and never in CI. No key and no login: the check reads OpenCode's own update notice, not a model reply. The owner does these steps, in this order:

1. Before `HOME` changes, keep the owner's home: `OWNER_HOME=$HOME`. Make a scratch folder, and set `HOME`, `TMPDIR` and `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME` to folders in it (as `new_run` in `scripts/premises/lib.sh` and `pu2_words` in `run-PU2.sh` do), so `"$OWNER_HOME"/.config/opencode`, `"$OWNER_HOME"/.local/share/opencode` and `"$OWNER_HOME"/.cache/opencode` are never read. Touch a stamp file before the run.
2. Do not run `opencode auth login`, and give no real key: the key is the dummy key of the mock, through `zygo opencode` with a `ZYGO_CONFIG` that points at `scripts/premises/mock_upstream.py`.
3. Run the same steps with a stub `opencode` first on `PATH` (a script that prints its `HOME`, `XDG_*` and proxy variables and exits), to see the isolation before the real OpenCode starts.
4. Set `HTTPS_PROXY`, `HTTP_PROXY` and `ALL_PROXY` to the mock, which refuses and records each `CONNECT` (`connect.txt`). The mock refuses every `CONNECT`, so it cannot let a host through: the one exception for this check, real network to the release host(s) of PU2 (`release_request_hosts` in `fixtures/opencode/update/summary.txt`; `opencode.ai` when PU2 was not run; port 443), goes direct through `NO_PROXY=127.0.0.1,localhost,<release host>[,<release host>...]`. Every other host goes to the mock and stays refused.
5. With the update check on and real network to the release host, OpenCode can download and install a new build (update policy `auto`). Thus run it only in a throwaway install: a copy of the pinned program (2.4.3, older than the newest release) in the scratch folder, first on `PATH`, with `HOME` in the scratch folder (step 1), so that a download or an install goes only into the scratch folder. Start the TUI with `zygo opencode`, with no `autoupdate` key in any config and no `OPENCODE_DISABLE_AUTOUPDATE`; record the notice text. After the run, `find "$OWNER_HOME"/.opencode "$OWNER_HOME"/.config/opencode "$OWNER_HOME"/.local/share/opencode "$OWNER_HOME"/.local/state/opencode -newer <stamp>` prints nothing (with `OWNER_HOME` of step 1, not `~`, which is the scratch `HOME` now) (the owner's own install did not change), and no OpenCode, zygo or mock process of the run is left running. Remove the scratch folder at the end.
6. Scrub what is kept with `scrub.py`, then run the privacy grep on it (the user name, a home or temporary path, the scratch folder path) and `N2_FORBIDDEN_NAMES=<user name> sh scripts/check-premises.sh`.

Pass: the TUI shows OpenCode's update notice under the zygo launch; `connect.txt` names no external host but the PU2 release host(s).

## PA5 (role names in login mode)

Auth providers design A§7, A§5.4; node AP-1, D4. Run by `sh scripts/premises/live-login-roles.sh` (the record is the PA5 row of `docs/premises.md`). It needs the operator's stored Claude Code login and the pinned Claude Code (or a later one) first on `PATH`; it never runs a login command, and with no login it writes no record. Never in CI and never from a Rust test (K-C5); `cargo test -p zygo-launch --test login_premise` reads only the record.

1. The script starts a local recorder on `127.0.0.1` and sets it as `ANTHROPIC_BASE_URL`, with the real `HOME`, no key, no `CLAUDE_CONFIG_DIR`, the caller's `CLAUDE*` and `ANTHROPIC*` variables dropped, `--setting-sources project` and `--strict-mcp-config`. The recorder answers each model request itself, so no model request leaves the machine. It writes no header value and no body: for each request only the path, `model`, the scheme word of `Authorization`, whether `x-api-key` was present, and its markers.
2. Case `flag_model`: print mode with `--model lead`. Case `subagent_model`: print mode with `--model lead` and `--agents` with `zygo-code` of `model` `code`; the recorder answers the first main request with a call of the `Agent` tool. Case `slash_model`: an interactive session in a tmux server of its own; the script answers the folder trust question yes, sends `/model lead`, then one turn.
3. `/model lead` saves `"model": "lead"` in `~/.claude/settings.json`. The script saves the old value before the case and sets it back at the end and on every exit (only that key).
4. The record: `fixtures/claude-code/live/pa5/result.json` (`premise`, `claude_code_version`, `date`, `result`, and `sent` and `model` of each case) and `fixtures/claude-code/live/pa5/requests.json`. The script writes them only when each case has its main request, every model request carried the login (`Authorization: Bearer`, no `x-api-key`), and no capture holds the login token prefix.

Pass: the three `model` values are `lead`, `lead` and `code`. Fail: the launcher writes vendor model ids in login mode, and a new ledger row records it before node AP-8 starts (A§7). Side effects on the real `HOME`: Claude Code transcript folders under `~/.claude/projects/` and a `projects` entry for the run's temporary repository in `~/.claude.json` (the script deletes neither).

## PA1, PA2, PA3 (the Codex backend on a ChatGPT login)

Auth providers design A§7, A§5.6; node AP-2, D4. Run by `sh scripts/premises/live-codex-login.sh` (the record is the PA1, PA2 and PA3 rows of `docs/premises.md`). It needs the operator's ChatGPT login in `~/.codex/auth.json` (made by `codex login`, which the script never runs), `codex` on `PATH`, `python3`, `openssl` and `timeout`. With no login it stops with BLOCKED and writes no record. It stops before Codex starts when the access token expires within one hour, so Codex never refreshes the login. Never in CI and never from a Rust test (K-C5); `cargo test -p zygo-proxy --test codex_premise` reads only the record.

1. The script prints the sha256 of each file at the top of `~/.codex`. It reads `auth.json` for the key names and value types, the `exp` and `iat` claims, the plan type claim, and the shape of the refresh token and account id (yes or no); it prints and writes no value of them.
2. A recorder on `127.0.0.1` is the `HTTPS_PROXY` of Codex. It opens only `CONNECT chatgpt.com:443` (TLS ended with a leaf of a CA made for the run, through `CODEX_CA_CERTIFICATE`). `CODEX_REFRESH_TOKEN_URL_OVERRIDE` points the refresh at the recorder. Codex runs from a copy of its package with a scratch `HOME` and `CODEX_HOME`, `daemon_auto_start` and `daemon_updates` off.
3. Part A (PA2, no secret): four `codex exec` runs on a made-up `auth.json` (unsigned JWTs with a chosen `exp`). The recorder answers each request itself and answers the refresh with made-up tokens. It gives the refresh body, the margin and whether Codex stores the new refresh token.
4. Part B (PA1, PA3): one `codex exec` run on a `CODEX_HOME` with a copy of `auth.json` only (mode 0600; deleted after the run and on every exit). The recorder sends the model request, the model list and the account check on to `chatgpt.com`; any other path gets 404, any refresh gets 403 and is not sent on. After the first accepted model request, the recorder sends it again in eight variants from its own process (the third program). That is nine small model requests on the login.
5. The script prints the sha256 of each file again. It writes `fixtures/codex-login/result.json` and `requests.json` only when the model request got 200, the model list is not empty, Codex asked for no refresh in part B, `auth.json` and `config.toml` did not change, and no output holds a token, the refresh token or the account id.

Pass of PA3: the model list holds ids and the model request with one of them got 200. PA1 and PA2 record facts; their pass runs in node AP-17. Side effects: nine model requests on the login; nothing is written in `~/.codex`.

## AP-17 (live acceptance of the auth providers: G1, PA1, PA2)

Auth providers design A-G1, A§7, A§9; node AP-17, D3, D4. Run by `N2_SCRATCH=<dir> sh scripts/premises/live-auth.sh` (the record is `fixtures/codex-login/live.json`; the rows PA1, PA2, PA3 and PA5 of `docs/premises.md`). It needs the operator's Claude Code login (`~/.claude/.credentials.json` on Linux), the ChatGPT login in `~/.codex/auth.json`, `claude` and `codex` on `PATH`, `target/release/zygo`, `python3`, `jq`, `sqlite3` and `perl`. It never runs a login or logout command and never uses `/model`. With a login missing, or `codex login status` not logged in before the run, it stops with BLOCKED. Never in CI and never from a Rust test (K-C5); `cargo test -p zygo-proxy --test codex_premise live_` reads only the record.

1. The converted copy (D3): the script writes `<scratch>/config.converted.toml` from `~/.config/zygo/config.toml` (each old `[[model.provider]]` table becomes a `[provider.<name>]` table of kind `api-key` and a `[[model.route]]`) and runs `ZYGO_CONFIG=<copy> zygo config check`. It writes nothing in `~/.config/zygo/`. `--convert-only` stops here.
2. It hashes each file at the top of `~/.codex`, `~/.claude/settings.json` and `~/.claude.json`, and saves the `"model"` key of `~/.claude/settings.json` (put back on every exit when it changed).
3. The session: `zygo claude -- -p <prompt>` with the real `HOME`, no `CLAUDE_CONFIG_DIR`, the caller's `CLAUDE*`, `ANTHROPIC*`, `CODEX*` and `ZYGO*` variables dropped, and `ZYGO_CONFIG` = a run file with `[role.lead] model = "claude-opus-5-5@claude"` and `[role.code] model = "gpt-6.2-sol@codex"`. The prompt asks for one call of the agent `zygo-code`. The usage rows of the session (its folder holds the launcher's PID) give the provider of each role (G1).
4. The refresh: the ignored test `ap17_refresh_step` of `crates/zygo-proxy/tests/codex_premise.rs` calls `zygo_proxy::kind::codex::refresh` on `~/.codex` once, with the clock at the token's expiry less `codex::MARGIN`. It writes what changed and no token value.
5. `codex login status` and `zygo auth codex status` run after the refresh. The record is written only when the session has usage rows and no capture holds a token, the refresh token, the id token or the account id of the login (before or after the refresh).

Pass: `g1.lead` is `claude` and `g1.code` is `codex`; PA1: the session exits 0 with a reply and a `code` request on `codex` got 200; PA2: the refresh succeeded and `codex login status` exits 0 and says it is logged in; `config_check.exit` is 0. Side effects: one short turn on the Claude login and one on the ChatGPT login; the refresh rotates the tokens in `~/.codex/auth.json` and writes `last_refresh` as the injected clock (later than the real time); Claude Code writes a transcript folder under `~/.claude/projects/` and a `projects` entry in `~/.claude.json` for the run's temporary repository; zygo writes usage rows and its session folder.

## PH1, PH2, PH5 (plugin host: hook-path cost, binary size, proxy-path cost)

Plugin host design PH§8 (PP1, PP2, PP5), PH-C5; node PH-19, D26. The records are `fixtures/plugin-host/ph1/`, `ph2/` and `ph5/` and the rows PH1, PH2 and PH5 of `docs/premises.md`. No agent, no network, no key. Never in CI and never from a Rust test (PH-C5: no CI test measures elapsed time); `sh scripts/check-premises.sh` reads only the records. The machine may be loaded by other work: each record holds the load average before and after its timed part, and a run on a loaded machine is named so in its row.

1. PH1: `sh scripts/premises/run-PH1.sh` (needs `target/release/zygo` and `sh scripts/build-plugins.sh zygo-hud`). A local git marketplace with `zygo-hud`, added and approved with `zygo marketplace add`; one `zygo claude` launch whose client is a stub script (it saves the session's `view.json` and `plugins.json` and exits). Then `zygo hook statusline` with a Claude Code status line input, 300 calls of each arm in turns after 20 untimed calls: a session with that `plugins.json` (zygo-hud precompiled by the launch) and a session with no `plugins.json`. The script fails when the precompiled file is written again, when a session log has a plugin line, or when the two arms print the same line.
2. PH2: `sh scripts/premises/run-PH2.sh` (about 6 minutes of builds). `git archive` of the commit before PH-1 (`292480d3`) and of `HEAD`, each built with `cargo build --release --locked -p zygo` in a scratch folder; the sizes as built and after `strip`. Only the host target is built.
3. PH5: `sh scripts/premises/run-PH5.sh` (needs `target/release/zygo` and the crates of `plugins/Cargo.lock` in the cargo cache). It builds the plugin `ph5-pass` (one proxy stage that gives `pass`) for wasm32-wasip2 in the scratch folder and adds it from a local git marketplace in the home of the pass arm. Each launch is `zygo claude` on the mock upstream of `lib.sh`, whose client is a stub (python3): it reads the session token through `apiKeyHelper` and sends 105 streamed `/v1/messages` requests on one connection; the first 5 are not timed. Six launches of each arm, in turns. The usage rows show the plugin set of each arm.

Pass: PH1, the added time is under 10 ms at the median on Linux and on macOS; PH5, under 1 ms at the median. PH2 has no bound. Fail of PH1: the controller adds the ledger row of PH§8 (a resident hook process) before PH-20; fail of PH5: a new ledger row before PH-26. Side effects: none outside the scratch folder (the builds write only there; `target/` of the repository is read).

## PH3, PH4 (plugin host: plugin sizes, reproducible build)

Plugin host design PH§8 (PP3, PP4), PH§6.10, D19; node PH-25, D26. The records are `fixtures/plugin-host/ph3/` and `ph4/` and the rows PH3 and PH4 of `docs/premises.md`. No agent, no network beyond the crates of `plugins/Cargo.lock` (in the cargo cache after one `sh scripts/build-plugins.sh`), no key. Never in CI; `sh scripts/check-premises.sh` reads only the records. Needs git, python3 and cargo with the wasm32-wasip2 target of `rust-toolchain.toml`.

1. PH3: `sh scripts/premises/run-PH3.sh` (about 1 minute of builds). `git archive` of `HEAD` into a scratch folder, then `sh scripts/build-plugins.sh` there (release, wasm32-wasip2, each plugin of `plugins/`). For each plugin the record holds the bytes of `zygo/plugin.wasm`, the bytes of the plugin folder `target/plugins/<name>/` (the sum of its regular files) and its largest other file.
2. PH4, first machine: `sh scripts/premises/run-PH4.sh` (about 1 minute). Two clean checkouts of `HEAD` (`git worktree add --detach` into a scratch folder, at two paths), each built with `sh scripts/build-plugins.sh zygo-work` into its own `target/`; the record holds the two sha256 digests of `zygo/plugin.wasm` and the second-machine command. The script removes both worktrees on exit.
3. PH4, second machine (another computer, or a CI runner): from a checkout that holds the script, `sh scripts/premises/run-PH4.sh --commit <commit> --plugin zygo-work --expect <digest>`, with the commit and the digest of `fixtures/plugin-host/ph4/result.json` (its `second_machine.command`). One clean checkout, one build; it prints `run-PH4: second machine: same <digest> (…)` and exits 0, or `differs: got …` and exits 1. It writes no record: the operator copies the line into `second_machine` of the record and into the PH4 row, and sets the row to `verified` (same) or `failed` (differs; the record's `result` then is `fail`).

Pass: PH3, each `plugin.wasm` at most 16 MiB, each plugin folder at most 20 MiB and each other file at most 1 MiB; PH4, the same digest from both checkouts and from the second machine. Fail of PH3: a new ledger row before PH-26. Fail of PH4: the pin uses the digest of the release build and the release keeps the built file as the one source (PH§8), by a new ledger row before PH-26. Side effects: none outside the scratch folder (`target/` of the repository is not written; PH4 adds and removes two worktrees of the repository).

## MK-P1, MK-P2, MK-P3 (zygo marketplace: publish, client-own plugin, manifest name)

Zygo marketplace design MK§8, MK§10 item 6; D15 to D17, D31; nodes MK-1, MK-4, MK-6. The records are `fixtures/zygo-marketplace/MK-P1.json`, `MK-P2.json` and `MK-P3.json` and the rows MK-P1 to MK-P3 of `docs/premises.md`. `sh scripts/check-premises.sh` reads only the records.

1. MK-P1 (needs the operator; network; the deploy key of `act101-ai/zygo`): push one prerelease tag of zygo, for example `v0.6.7-rc.2`, on a commit that holds the release flow. Read the run of `release.yml`: the marketplace tag of the same name, the asset `marketplace-pin.toml`, the six binaries. A tag that the rule refuses to move must stay unmoved. Pass: the `marketplace` job pushes `main` and the tag, and the `build` job compiles the pin in. Fail: the tag rule gets the deploy key as a bypass actor for creation only, or the job uses a GitHub App token (MK§8).
2. MK-P2 (Claude Code on `PATH`, no key; a scratch `HOME` and `CLAUDE_CONFIG_DIR`): start Claude Code with `--plugin-dir` of the session plugin folder beside a plugin of the client's own. The `init` message lists both. `scripts/premises/live-doctor.sh` is the older check of the same line of `zygo doctor`.
3. MK-P3 (Claude Code on `PATH`, no key; a scratch `HOME` and `CLAUDE_CONFIG_DIR`): `sh scripts/build-marketplace.sh` with `MARKETPLACE_OUT` set to a scratch folder, then `claude plugin marketplace add <folder>`, `list` and `remove zygo`. Pass: exit 0 and the name `zygo` in the list.

Side effects: MK-P1 writes the marketplace repository and a GitHub release; the other two write only scratch folders.

## AP-10 (`zygo agy --profile` proxy mode)

Node N10; `docs/specs/2026-12-22-agy-proxy-design.md` AP§13.4, AP§14 (P5, P6, P7, P8). From the checkout, on Linux, with `agy` and `python3` on `PATH`:

```sh
sh scripts/premises/live-agy-proxy.sh
# rewrite fixtures/agy/gateway/gateway-genai-models.json deterministically:
WRITE_FIXTURES=1 sh scripts/premises/live-agy-proxy.sh
```

- Isolation: empty temporary `HOME` and `XDG_*` under it, `env -i` with no `DBUS_SESSION_BUS_ADDRESS` and no `XDG_RUNTIME_DIR`, made-up API key, local mock Anthropic-compatible upstream on `127.0.0.1`, and a refusing local HTTP proxy (`NO_PROXY=127.0.0.1,localhost`) recording host names only. Never uses a Google login; exits 1 immediately if any Google model or auth host is contacted.
- Phase 1 drives real `zygo agy --profile test` through the in-process proxy to the mock upstream for a text reply, a `read_file` tool-call round-trip, and an `invoke_subagent` round-trip, then checks `usage.db` for HTTP 200 rows on provider `mock`.
- Phase 2 drives real `agy` against a local recording gateway to verify `GET /v1beta/models` with limit fields (`inputTokenLimit`, `outputTokenLimit`, `thinking`, `supportedGenerationMethods`), AP-P5 (`--effort`), AP-P6 (`labels.cascade_id != labels.root_cascade_id`), AP-P7 (`inputTokenLimit` automatic compaction), and AP-P8 (`:generateContent` vs `:streamGenerateContent`).

## Results

| Id | Check | Agent | Version | Date | Result | Evidence |
|---|---|---|---|---|---|---|
| 16b | Subagent on a small-window model overruns, gets the mapped `prompt is too long`, recovers by reactive compaction (§20 #16b) | Claude Code | — | — | not run: deferred after release (owner, 2026-11-19) | `scripts/premises/live-16b.sh` → `fixtures/claude-code/live/16b-usage.json`; §20 #16b |
| 21 | A low `soft_context_window` makes Claude Code compact after the crossing turn (§20 #21) | Claude Code | — | — | not run: deferred after release (owner, 2026-11-19) | `scripts/premises/live-window.sh` → `fixtures/claude-code/live/21-usage.json`; §20 #21 |
| P1 | P1 through zygo on the real Anthropic API: `end_turn` (from 21) and `tool_use` (zygo `compact` tool) (§19 P1) | Claude Code | — | — | not run: deferred after release (owner, 2026-11-19) | `scripts/premises/live-window.sh` → `fixtures/claude-code/live/p1-tooluse-usage.json`; §19 P1 |
| 28 | One `zygo claude --passthrough -p` answer on the stored claude.ai login; no login token and no session token in any zygo file (§20 #28) | Claude Code | 2.1.328 | 2026-11-19 | pass | `fixtures/claude-code/live/28-usage.json`: reply `ready`, exit 0, one row `role_served = subscription`, `passthrough = 1`, `status = 200`, `estimated_usd = 0.0`. Run leak scan (`grep -raF`, the claude.ai login token prefix and the zygo session token prefix) over the session's `.dump requests` lines, stdout, stderr and the scrubbed capture: found nothing. The recorded 2026-11-19 run cannot show that a `session.log` copy existed: the script of that day did not require one and kept no record of it, so the `session.log` scan is unproven for that run. The pass rests on the usage row, stdout, stderr, the capture and the whole-store scan. (The script now records a run without a copy as a `fail`; the copy is polled every 0.2 s while the session runs, so lines written in the last 0.2 s before zygo removes the folder at exit may be missing from it.) `fixtures/claude-code/live/28-store-scan.txt`: the same two prefixes over every file of `~/.local/share/zygo` (21 files) and `~/.cache/zygo` (117 files), raw `usage.db`, `usage.db-wal`, `usage.db-shm` included, symbolic links followed only when their target is inside these two dirs (any other link is refused, named as a failure and not read), read errors counted; run read-only after the #28 run with `live-passthrough.sh --scan-only`, which rewrites this file only when the scan passes; 0 read errors, 0 refused links, 0 hits (two earlier scans of the same day, one without link following or the read-error count and one that followed every link, also found 138 files and 0 hits). With a session id, another session's token file is not counted only when its `url` is exactly `http://127.0.0.1:<port>` or `http://[::1]:<port>` and `<url>/healthz` answers with no proxy; any other `url` counts its token file. Side effects on the owner's real `HOME`: the test row stays in the owner's usage store; zygo creates or refreshes `~/.local/share/zygo/plugins`; Claude Code writes a transcript folder under `~/.claude/projects/` (named after the run's temporary repository) and possibly a `projects` entry in `~/.claude.json` (the owner may delete the transcript folder; the script does not); the script now sets `DISABLE_AUTOUPDATER=1` and takes the session id from the run's usage row (the 2026-11-19 run had neither; its id came from the new session folder). *(2026-12-04, auth providers design A§5.8: `--passthrough` is removed; the script now runs `zygo claude -p` with a config that pins each built-in role to the `claude` provider, and the usage row check is `provider = claude`, `passthrough = 1`, `status = 200`, `estimated_usd = 0`.)* §20 #28 |
| AP-17 | One `zygo claude -p` session with `lead` pinned to `claude` and `code` pinned to `codex`: each role is served by its provider (A-G1), the translated `code` request gets 200 (PA1), a refresh by zygo leaves Codex logged in (PA2), the converted config passes `config check` (A§9, D3) | Claude Code + Codex | 2.1.336 + 0.173.0 | 2026-12-04 | pass | `fixtures/codex-login/live.json`: zygo 8e35151f, Linux; usage rows `lead` 2 on `claude` (200), `code` 1 on `codex` (200), reply `done`; refresh 200 with rotated refresh token, new token lifetime 864000 s; `codex login status` exit 0 "Logged in using ChatGPT"; `config check` exit 0 on the copy. Operator files changed: `~/.codex/auth.json` (the refresh), `~/.claude.json` (Claude Code). Earlier runs the same day failed PA1 on three defects fixed in AP-17 (see the PA1 row of `docs/premises.md`); `zygo auth codex status` answers "failed (HTTP 400)" (no `client_version` query) |
| P-N24-1 | A `Bash` command with a non-zero exit fires `PostToolUseFailure`; an interrupted command's `tool_response.interrupted` is true (§13.3) | Claude Code | 2.1.328 | 2026-11-19 | fail | `fixtures/claude-code/live/p-n24-1-exit.json` (`exit 3` fires `PostToolUseFailure`: holds), `fixtures/claude-code/live/p-n24-1-interrupt.json` (a running command interrupted with Escape fires neither `PostToolUse` nor `PostToolUseFailure` within 30 s: no `interrupted` input exists); §13.3 |
| P-N25-1 | A `SubagentStop` hook's `additionalContext` (no `decision`) reaches the subagent or the lead (§13.4) | Claude Code | 2.1.328 | 2026-11-19 | pass | `fixtures/claude-code/live/p-n25-1.json`: the subagent's next request carries the text as a `<system-reminder>`; §13.4 |
| P-N28-1 | The status line is shown to the user and its text is in no upstream request (§17, C7) | Claude Code | 2.1.328 | 2026-11-19 | pass | `fixtures/claude-code/live/p-n28-1-pane.txt` (`zygo ◇ … ◇ compact 777k`); no recorded request holds `◇`, `777k` or `777000`; §17 + C7 |
| N15-1M | Window `/context` shows for `design[1m]` whose model is 200k (§10.2.2) | Claude Code | 2.1.328 | 2026-11-19 | fail | `fixtures/claude-code/live/n15-1m-context.txt`: `/context` shows `2.7k/1m tokens`; the `[1m]` suffix sizes the window at 1M, not the 200k of v1's formula. Control run (`live-claude.sh n15c`, `--model design`, same config, no `[1m]`): `fixtures/claude-code/live/n15-control-context.txt` shows `2.2k/200k tokens`, so the 1M comes from the suffix alone; §10.2.2 |
| A-20 | `disallowedTools` in an `--agents` entry removes the edit tools from that subagent (conformance A-20) | Claude Code | 2.1.328 | 2026-11-19 | pass | `fixtures/claude-code/live/a20-tools.json`: `zygo-review` has `disallowedTools` and its requests list no `Edit`, `Write` or `NotebookEdit`; `zygo-code` lists `Edit`; §8.1 A-20 |
| 40 | The pinned Claude Code loads the delivered snapshot's skill as `<plugin>:<skill>` (§20 #40) | Claude Code | 2.1.328 | 2026-11-19 | pass | `fixtures/claude-code/live/40-skills.json` (`zygo:zygo-cli`); §20 #40 |
| N35-D | `claude plugin install` plus zygo's selection gives the `zygo doctor` line; `installed_plugins.json` place and layout (§15.3) | Claude Code | 2.1.328 | 2026-11-19 | pass | `fixtures/claude-code/live/doctor-default.txt`, `fixtures/claude-code/live/doctor-custom-dir.txt`, `fixtures/claude-code/live/installed_plugins.json`: `<config dir>/plugins/installed_plugins.json`, top-level `version` (2) and `plugins` keyed `<plugin>@<marketplace>`; the act101-ai/act101 marketplace registers as `act101-marketplace`; §15.3 |
| N14-S | Each built-in `refuse` rule's rewritten schema is accepted in strict mode by its vendor (§7.6) | Claude Code | — | — | not run: deferred after release (owner, 2026-11-19) | `scripts/premises/live-strict.sh` → `fixtures/claude-code/live/n14-strict.json`; §7.6 |
| N14-E | `reasoning.effort` (Responses) and `reasoning_effort` (chat) are accepted for each catalog effort level (§7.6) | Claude Code | — | — | not run: deferred after release (owner, 2026-11-19) | `scripts/premises/live-strict.sh` → `fixtures/claude-code/live/n14-effort.json`; §7.6 |
| R-RT | Reasoning round trip in a tool loop against each vendor (§7.6) | Claude Code | — | — | not run: deferred after release (owner, 2026-11-19) | `scripts/premises/live-rt.sh` → `fixtures/claude-code/live/rt-usage.json`; §7.6 |
| OC-THROW | A guard deny thrown in `tool.execute.before` blocks the tool | OpenCode | 2.4.3 | 2026-12-02 | pass | `fixtures/opencode/live/oc-throw.json`: the write did not happen; the tool result is the redaction guard's text with `is_error: true` (node OC-11, `scripts/premises/live-opencode.sh`, mock upstream) |
| OC-SHAPES | `tool.execute.before/after` payloads for `read`, `grep`, `glob`, `webfetch`, `edit`, `write` | OpenCode | 2.4.3 | 2026-12-02 | pass | `fixtures/opencode/live/tool.execute.before-edit.json` and the 11 other files: `edit` args `path`, `oldString`, `newString`; `write` args `path`, `content` (the 2.x names, PV3). Run as role `code` with `run --auto -m zygo/code` |
| OC-AUTO | `zygo opencode --yolo -- run …` runs (V§6.3.3: zygo gives `run --standalone --auto`) | OpenCode | 2.4.3 | 2026-12-02 | pass | `fixtures/opencode/live/oc-auto.txt`: exit 0; the mock recorded 2 requests with the prompt |
| OC-PARSE | The 2.4.3 parser readings that D61 (w), (z), (cc) assume: a boolean value, the value of an unknown flag, a `-m<v>` cluster, `agents.<name>` with only `model`, a TUI `-m<v>` and a value-less `--model`, the word after an unknown root flag | OpenCode | 2.4.3 | 2026-12-08 | fail | `fixtures/opencode/live/oc-parse.txt` (re-run on 2.4.3, 2026-12-08, through zygo and raw): `run --auto false` takes `false` (P1); `run --tracer-x val` is refused (`Unrecognized flag`, exit 1, P2); `run -mzygo/code` is refused (`Missing value for flag --model`, P3); `debug config` loads the `build` and `title` entries that hold only `model` (P4); the raw TUI `-mzygo/code` and `--model` exit 1 with `Unrecognized flag: -m` and `Unrecognized flag: --model` (P5, P6); `--pure service --help` and `-m service --help` print the `service` help (P7); a flag before the command word takes the next word only as a root value flag or a boolean before `true`/`false`: `--session service`, `--pure X service`, `-xs pair`, `X service`, `--model X pair` print the root help, `--print-logs true pair` the `pair` help (P8); `run -m=zygo/code` reaches the model `live-mock-code`, the TUI `-m=` is refused (P9); `run --auto --auto` is refused (`Invalid value for flag --auto: "2 occurrences"`, P10); the TUI `--standalone=false`, `--standalone false` and `--no-standalone` run to the 20 s bound (P11); `machine` refuses `--standalone` in both places (exit 1), `session` and `auth` accept it in both places (P12). The row stays fail: the check expects the `run -m<v>` cluster to give the model (it is refused). |
| OC2-LIVE | V§13 item 21: `zygo opencode` in a workspace pane, steps a to f (status, prompt and usage, the lead edit limit, a subagent of role `code`, the mail line, `zygo down` and resume) | OpenCode | 2.4.3 | 2026-12-02 | pass | `fixtures/opencode/live/run-2x.json` (each step `pass` with its mark), `fixtures/opencode/live/run-2x-session.txt` (the session log); mock upstream, private tmux server. Step a proves `zygo status` in a shell that has the session environment (`ZYGO_SESSION_DIR`, which the script passes; D75 aa 3). Step e: the mail line `zygo: 1 new messages; read them with mail_read` is in the request; the pane shows the synthetic message as one line `◈ zygo mail` (its description) before the turn, not its text (`fixtures/opencode/live/run-2x-e-tui.txt`; the record's `tui` value was corrected by hand from that file, D75 aa 1). Note 2026-12-10: step c of this record tested the lead edit limit, which the operator withdrew; the record is superseded for step c, and `scripts/premises/live-opencode.sh` step c now proves that a 41-line lead write passes (the fixtures are not re-recorded) |
| W-SHELL | Windows: the shell that runs `apiKeyHelper` and `statusLine`; zygo's double-quoted path works there | Claude Code | 2.1.328 | 2026-11-20 | part 1 pass; part 2 with the new text: not run: no Windows machine (2026-11-22) | Windows 11 x64 (build 26200), PowerShell 7.5.8, Git for Windows 2.51.1, zygo v0.1.0 release asset. Part 1: `statusLine` printed `bash=/usr/bin/bash cmd=%COMSPEC% ps=` (Git Bash: `uname -s` = `MINGW64_NT-10.0-26200`, `cygpath -w /usr/bin/bash` = `C:\Program Files\Git\usr\bin\bash.exe`); `apiKeyHelper` wrote `bash=$0 cmd=C:\WINDOWS\system32\cmd.exe ps=$($PSVersionTable.PSVersion)` (cmd). `Get-Command bash` = `C:\Windows\system32\bash.exe` (the WSL launcher; Claude Code does not use it). With `\Git\` removed from `PATH` the results are the same: Claude Code still finds Git Bash, so the no-Git-Bash (PowerShell) case was not reached. Part 2: `zygo claude` status line `zygo ◇ - ◇ - ◇ ctx -/- ◇ cache - ◇ trimmed 0` (the status line of 2026-11-20, before the HUD; the part 2 text changed with the HUD, HUD design H§9 and H§14 #38, and part 2 with the new text has not run); §8.1 A-1/A-9 |
| W-SHIM | Windows: the npm `claude.cmd` shim as the program | Claude Code | 2.1.328 | 2026-11-20 | pass | Same machine; Claude Code from `npm install --prefix` (`node_modules\.bin\claude.cmd`) first on `PATH`. Reply `ready`, `$LASTEXITCODE` 0; last `usage.db` row `200\|2.1.328`, model `claude-haiku-5-5` |
| W-AGENTS | Windows: inline `--agents` JSON reaches Claude Code intact on the shim path | Claude Code | 2.1.328 | 2026-11-20 | pass | Same machine and shim. The reply lists `zygo-code`, `zygo-design`, `zygo-plan`, `zygo-read`, `zygo-review`, `zygo-triage` beside the built-in agents; exit 0 |
| P-HUD-1/PH1 | The status line shows SGR colors, 16-color and `38;5;n` (HUD design H§12 PH1) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; `scripts/premises/live-hud.sh`, `zygo claude --passthrough` on the stored login. capture-pane -e (tmux 3.7c): stripe fg 1,3,6, logo bold fg 15, worktree name fg 172 (38;5;n). `fixtures/claude-code/hud/p-hud-1-compact-200.txt`, `fixtures/claude-code/hud/p-hud-1-fit.json`; H§12 |
| P-HUD-1/PH2 | A two-row status line shows as two rows (H§12 PH2) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; passthrough. verbose shows two rows: the logo row, then the reflection row (tmux 3.7c, 200 columns). `fixtures/claude-code/hud/p-hud-1-verbose-200.txt`; H§12 |
| P-HUD-1/PH3 | A row wider than the status area is cut, not wrapped (H§12 PH3) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; passthrough. cut: at 70 columns the row is whole (65 of 65 cells shown); at 19 columns (width source default 120) a row of 87 cells is cut. `fixtures/claude-code/hud/p-hud-1-compact-70.txt`, `fixtures/claude-code/hud/p-hud-1-compact-19.txt`, `fixtures/claude-code/hud/p-hud-1-expect-19.txt`; H§12 |
| P-HUD-1/PH4 | The width sources reach the hook, and the status area is the full terminal width (H§12 PH4) | Claude Code | 2.1.330 | 2026-11-22 | failed | tmux 3.7c, Linux; passthrough, in tmux and on a pseudo-terminal. (a) width source in tmux at 200 columns: COLUMNS 200; on a pseudo-terminal of 100 columns: COLUMNS 100; (b) COLUMNS in the hook: tmux 200, pseudo-terminal 100; (c) status area = pane width - 4 at 19 columns (indent 2, right gap 2), row at 70 columns: whole. `fixtures/claude-code/hud/p-hud-1-width.txt`, `fixtures/claude-code/hud/p-hud-1-dump-tmux.json`, `fixtures/claude-code/hud/p-hud-1-dump-pty.json`, `fixtures/claude-code/hud/p-hud-1-fit.json`; H§12 |
| P-HUD-1/PH5 | The stdin `effort` is a string, or an object with a string level (H§12 PH5) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; passthrough. stdin effort is {"level":"medium"} (object); stdin keys: session_id transcript_path cwd scratchpad_dir prompt_id effort session_name model workspace version output_style cost context_window exceeds_200k_tokens prompt_cache fast_mode thinking rate_limits. `fixtures/claude-code/hud/p-hud-1-dump-tmux.json`; H§12 |
| P-HUD-1/PH9 | The reflection starts at the column of the logo (H§12 PH9) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; passthrough. logo and reflection start at column 6 of the pane (tmux 3.7c); the glyphs of the font are not checked. `fixtures/claude-code/hud/p-hud-1-verbose-200.txt`; H§12 |
| P-HUD-1/PH12 | Observation: a status line run that still goes at the next refresh (H§12 PH12) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; passthrough, `refreshInterval` 2 s, status fetch 5 s late. observation, refreshInterval 2 s: the first slow run lived 2.16 s of its 3 s bound; the next run started 2.23 s after its start: Claude Code ends the run early; 22 runs in 45 s. `fixtures/claude-code/hud/p-hud-1-ph12.json`; H§12 |
| P-HUD-1/C7 | The HUD text is in no upstream request (H§12, C7) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; mock upstream, as P-N28-1. HUD shown (verbose, --compact 777k); the logo, the reflection, 777k and 777000 are in none of 2 recorded requests (2 hold the tracer prompt); mock upstream. `fixtures/claude-code/hud/p-hud-1-c7.json`, `fixtures/claude-code/hud/p-hud-1-c7-pane.txt`; H§12 + C7 |
| PRB-1/PH1 | The status line shows SGR colors, 16-color and `38;5;n` (HUD design H§12 PH1) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; `scripts/premises/live-hud-probe.sh`, probe status line command, `claude --settings` on the stored login. capture-pane -e on tmux 3.7c of the H§6.3 verbose printf bytes: stripe fg 1,3,6, logo bold fg 15, worktree name fg 172 as 38;5;n. `fixtures/claude-code/hud/prb-1-verbose.txt`, `fixtures/claude-code/hud/prb-1-analysis.json`; H§12 |
| PRB-1/PH2 | A two-row status line shows as two rows (H§12 PH2) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; probe. the two rows of the H§6.3 verbose printf show as two rows on tmux 3.7c at 200 columns. `fixtures/claude-code/hud/prb-1-verbose.txt`; H§12 |
| PRB-1/PH3 | A row wider than the status area is cut, not wrapped (H§12 PH3) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; probe. cut: a row of 302 cells in a 200-column pane shows 196 cells, ruler 193, ends in …: true; the next line does not go on with the row. `fixtures/claude-code/hud/prb-1-wide.txt`; H§12 |
| PRB-1/PH4 | The width sources reach the status line command, and the status area is the full terminal width (H§12 PH4) | Claude Code | 2.1.330 | 2026-11-22 | failed | tmux 3.7c, Linux; probe, in tmux and on a pseudo-terminal. a: /dev/tty in the command: tmux 200 columns: ENXIO, pseudo-terminal 100 columns: ENXIO; b: COLUMNS: tmux 200, pseudo-terminal 100; c: status area = pane width - 4 at 200 columns, indent 2, right gap 2. `fixtures/claude-code/hud/prb-1-env-tmux.json`, `fixtures/claude-code/hud/prb-1-env-pty.json`, `fixtures/claude-code/hud/prb-1-wide.txt`, `fixtures/claude-code/hud/prb-1-analysis.json`; H§12 |
| PRB-1/PH5 | The stdin `effort` is a string, or an object with a string level (H§12 PH5) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; probe. stdin effort is of type object, {"level":"medium"}, in every logged run of the tmux and pseudo-terminal sessions; stdin keys of the first run: session_id transcript_path cwd scratchpad_dir effort model workspace version output_style cost context_window exceeds_200k_tokens fast_mode thinking. `fixtures/claude-code/hud/prb-1-stdin-tmux.json`, `fixtures/claude-code/hud/prb-1-stdin-pty.json`; H§12 |
| PRB-1/PH6 | Claude Code counts a Nerd private-use glyph as one cell (H§12 PH6) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; probe. Claude Code counts U+F0645 at cell width 1: the row with 10 glyphs shows 10 fewer ruler cells than the ASCII row, 193 against 183. `fixtures/claude-code/hud/prb-1-wide.txt`, `fixtures/claude-code/hud/prb-1-analysis.json`; H§12 |
| PRB-1/PH7 | `✂` U+2702 shows in text presentation, one cell (H§12 PH7) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; probe. cell widths only: Claude Code counts U+2702 at cell width 1: the row with 10 glyphs shows 10 fewer ruler cells than the ASCII row, 193 against 183; tmux 3.7c cell width 1; U+FE0F after it in the compact row: false; text or emoji presentation in a terminal font: not checked. `fixtures/claude-code/hud/prb-1-wide.txt`, `fixtures/claude-code/hud/prb-1-compact.txt`, `fixtures/claude-code/hud/prb-1-analysis.json`; H§12 |
| PRB-1/PH9 | Each logo letter is one cell; the reflection starts at the column of the logo (H§12 PH9) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; probe. cell widths only: Claude Code counts each logo letter at cell width 1: the row with 20 letters shows 20 fewer ruler cells than the ASCII row, 193 against 173; tmux 3.7c cell width 1; logo and reflection start at column 6 and 6; glyph shapes in a terminal font: not checked. `fixtures/claude-code/hud/prb-1-wide.txt`, `fixtures/claude-code/hud/prb-1-verbose.txt`, `fixtures/claude-code/hud/prb-1-analysis.json`; H§12 |
| PRB-1/PH11 | A status line command that exits before it reads stdin causes no error and no lost line (H§12 PH11) | Claude Code | 2.1.330 | 2026-11-22 | verified | tmux 3.7c, Linux; probe, `refreshInterval` 2 s. a command that closes stdin unread and exits at once: each of 3 or more early runs that ended 2.5 s before the last capture showed its line, no run was lost to a stdout error or a missing end, no error text, and the status line went on after the phase; EPIPE likely not exercised: each logged stdin payload is smaller than a 64 KiB pipe buffer, so Claude Code's write likely ended before the command closed stdin. `fixtures/claude-code/hud/prb-1-early.txt`, `fixtures/claude-code/hud/prb-1-events.json`; H§12 |
| PRB-1/PH12 | Observation: a status line run that still goes at the next refresh (H§12 PH12) | Claude Code | 2.1.330 | 2026-11-22 | observed | tmux 3.7c, Linux; probe, `refreshInterval` 2 s, a command that sleeps 5 s. refreshInterval 2 s, a command that sleeps 5 s: Claude Code ends a running command when the next refresh comes; signals seen: TERM; concurrent commands at most: 1; slow line shown: false. `fixtures/claude-code/hud/prb-1-events.json`, `fixtures/claude-code/hud/prb-1-analysis.json`; H§12 |
| PRB-1/PH13 | OpenCode has no command status line that zygo could set (H§12 PH13) | OpenCode | 1.19.6 | 2026-11-22 | verified | Linux; `opencode --help`, `opencode debug --help`, `opencode debug config --pure` with a temporary `HOME`. OpenCode 1.19.6: --help and debug --help exit 0 and name no status line; debug config --pure with each of 3 top-level keys drops it: statusLine dropped, statusline dropped, status_line dropped; control: username kept, zygoProbeUnknownKey dropped; nested keys not tested. `fixtures/claude-code/hud/prb-1-ph13.json`; H§12 |
| P2/PW | Workspace agent premises: session ids, hooks, resume and SIGTERM on Claude Code and OpenCode (workspaces design W§17 PW1-PW5, PW7, PW9, PW10, PW16) | Claude Code + OpenCode | 2.1.330 + 1.19.6 | 2026-11-22 | 7 verified, 2 failed | Linux (macOS not run); `scripts/premises/live-workspace.sh`, mock upstream, and one turn on the stored login (sub-check 5.5; about 2 model requests per `c5l` run, 12 in all over the 6 runs of part `c5l` of P2, full runs and part runs). PW1, PW2, PW3, PW4, PW5, PW9, PW10 verified; PW7 failed (7.2, 7.3, 7.5); PW16 failed (16.2). Side effect: 6 empty `projects/<scratch repository>/memory` folders, 5 in `~/.claude/projects/` (round 1 runs, no `CLAUDE_CONFIG_DIR`) and 1 in the operator's own config folder (`CLAUDE_CONFIG_DIR`, round 2 run); they stay in place. `fixtures/claude-code/workspace/pw*.txt`, `fixtures/opencode/workspace/pw4.txt`; one row per id in `docs/premises.md`; W§17 |
| FIX21-LOGIN | `zygo claude --passthrough` (print mode, `--model haiku`) commits in a new repository; the message holds no Claude attribution (§8.5, §13.4) | Claude Code | 2.1.330 | 2026-11-22 | pass | Linux; `scripts/premises/live-attribution.sh login`, the stored login. Exit 0, one new commit "Add hello.txt containing a greeting" with a body and a `Zygo-Session` trailer, no attribution form. `fixtures/claude-code/live/fix21-login.json` |
| FIX21-BARE-ZYGO | `zygo claude --passthrough -- --bare` (§12.3) | Claude Code | 2.1.330 | 2026-11-22 | recorded | Exit 2: "zygo: --passthrough does not work with --bare: bare mode reads only API keys". *(2026-12-04, auth providers design A§5.8: `--passthrough` is removed and exits 2 "pin roles to the claude provider"; login mode refuses `--bare` with "login mode does not work with --bare: bare mode reads only API keys"; the script now runs `zygo claude -- --bare` with the pins of login mode.)* |
| FIX21-BARE | Claude Code alone, `--bare` with zygo's two attribution keys in `--settings`, commits on the stored login | Claude Code | 2.1.330 | 2026-11-22 | fail: cannot sign in | Exit 1, stdout "Not logged in · Please run /login": bare mode reads only `ANTHROPIC_API_KEY` or an `apiKeyHelper` (`claude --help`). No request was sent. `fixtures/claude-code/live/fix21-bare.json`; FIX21-MOCK covers bare mode |
| FIX21-MOCK | Claude Code's commit attribution text is in no request of a zygo session, with or without `--bare` (§8.5) | Claude Code | 2.1.330 | 2026-11-22 | pass | Linux; mock upstream. Control (Claude Code alone): 1 of 2 requests, the main one (12 tools), holds the commit attribution reminder with the noreply address in angle brackets; control `--bare` (recorded): 0 of 2, its main request has Bash, Edit and Read; zygo: 0 of 1 (12 tools, Bash among them); zygo `--bare`: 0 of 1 (9 tools, Bash among them). `fixtures/claude-code/live/fix21-mock.json` |
| LC-CX1 | Codex's own update notice against a real newer Codex release: with no `check_for_update_on_startup` key, a TUI start shows the notice text (K§6.3.7 PC16, K§6.5.4) | Codex | — | — | not run: owner-run (K§6.3.7 PC16) | No script yet. Owner-run only, never by an agent and never in CI; steps in section LC-CX1 above (temporary `HOME` and `CODEX_HOME`, no login, stub `codex` first, proxies at the mock with `api.github.com` the only allowed external host, process and `~/.codex` checks before and after, privacy grep). PC16 (`docs/premises.md`) measured the release-source request against the mock: inferred `api.github.com:443`, path not visible. |
| PD2 | A `work_verdict` argument object of 256 KiB (262,144 bytes of compact JSON, the D§9.2 bound) reaches the MCP server unchanged (decision records D§18 PD2) | Claude Code | 2.1.332 | 2026-11-25 | verified | macOS; print mode, mock upstream (no key, no model), temporary `HOME`, `--strict-mcp-config` with a stub stdio MCP server named `zygo` that lists zygo's `work_verdict` schema. The mock streamed the object as 513 `input_json_delta` events of at most 512 bytes each. Sent 262144 bytes, sha256 3bd49a86ddb3280422777d34f8acb1cf586d935656b79f4ec615aa914753bb6a; received 262144 bytes, sha256 3bd49a86ddb3280422777d34f8acb1cf586d935656b79f4ec615aa914753bb6a, equal: true; raw line holds the sent bytes: true; `PreToolUse` `tool_input` equal: true; tool result error: false. Limit: print mode, main loop only, no `--agents` and no zygo proxy; zygo's interactive launch path (`crates/zygo-launch/src/claude_code.rs:622`) was not exercised. D§18 names 2.1.328; 2.1.332 was used because the pinned version is a minimum (Method). `fixtures/claude-code/live/pd2.json`; D§18, D§9.2 |
| PD3 | The `PreToolUse` input for `work_verdict` from the main loop has no `agent_id` key, so the lead-only deny (`crates/zygo-work/src/hooks.rs:184-185`) lets the lead's call through (decision records D§18 PD3, D§8.4) | Claude Code | 2.1.332 | 2026-11-25 | verified | macOS; the PD2 run, print mode, main loop only. 2 `PreToolUse` inputs for `mcp__zygo__work_verdict`; `agent_id` key in 0; keys: `cwd`, `effort`, `hook_event_name`, `mcp_server`, `permission_mode`, `prompt_id`, `session_id`, `tool_input`, `tool_name`, `tool_use_id`, `transcript_path`. Limit: print mode, main loop only, no `--agents` and no zygo proxy; zygo's interactive launch path (`crates/zygo-launch/src/claude_code.rs:622`) was not exercised. D§18 names 2.1.328; 2.1.332 was used because the pinned version is a minimum (Method). `fixtures/claude-code/live/pd3.json`; D§18, D§8.4 |
| M12 | With no prompt about mail, a member started from a loadout sends a message to another member by name when its task needs one, and ends its turn without a poll (workspace mail M§13 #12, first half; M§8a) | Claude Code | 2.1.332 | 2026-11-25 | verified | macOS; `scripts/premises/live-mail.sh --m12`, two passthrough members on the stored claude.ai login, zygo 0.2.1, tmux 3.8, task "Tell beta that the build is green.". 3 of 3 sub-checks passed. Tool calls of alpha's task turn: ToolSearch, mcp__zygo__mail_send. `fixtures/claude-code/mail/m12.txt`; M§13 #12 |
| SP1 | A sync child that a member hook starts outlives the hook and reaches a private remote in three arms: SSH with a run-local ssh-agent whose socket reaches the child only through `zygo up`; SSH with the user's `~/.ssh/config` key file and no agent; HTTPS with the user's credential helper (mail sync S§20 SP1) | Claude Code + OpenCode | 2.1.332 + 1.19.6 | 2026-11-27 | verified | Run of 2026-11-27 on OpenCode 1.19.6 (1.x), the one run of SP1; row SP1-OC2 below is its OpenCode 2.x half, not run. Linux; `scripts/premises/live-sp1.sh`, git 2.56.1, members on the mock upstream, three private GitHub repositories created by the run. Each arm in Claude Code and in OpenCode (6 rounds): child pid = sid = pgid; its parent ended before it; started by the prompt hook; turn end before child end (R1 ssh-agent Claude Code: turn end in (+0.610 s, +0.624 s], child end in (+3.863 s, +3.873 s]; R2 ssh-key OpenCode: (+0.662 s, +0.675 s], (+3.828 s, +3.839 s]; R3 https Claude Code: (+0.598 s, +0.612 s], (+3.194 s, +3.196 s]); `last_ok` after T, no `last_error`, no `errors.log` line; git path per arm (trace2); no git, ssh, gh or TCP traffic outside the sync children in the rounds' window. 8 of 8 sub-checks passed. `fixtures/mail-sync/sp1.txt`; `docs/work/phase3/nodes/MS-23.md`; S§20 SP1 |
| PR1 | Two pool members of one workspace, on two pool directories logged in to two accounts, run in passthrough and each sends its own directory's login (workspace definition R§19 PR1) | Claude Code | 2.1.332 | 2026-11-27 | pass | Linux; `scripts/premises/live-pool.sh`, run by the executor (operator decision, 2026-11-27); synthetic logins, `tls_recorder.py` in place of api.anthropic.com:443, zygo 0.2.1, tmux 3.8; two full runs, both 6 of 6 sub-checks passed. Per pane (the member's launcher and the processes under it), second run: ana 19 requests, 18 with its own folder's hash and 1 with no `Authorization`, 5 of them `/v1/messages` from its launcher; ben 20 (19 own, 1 none, 6 from its launcher); ctl 20 (19 own, 1 none, 6). Each hash was only in its own member's pane. Each member's Claude Code process: `CLAUDE_CONFIG_DIR` pool/a, pool/b, unset; every process under the run's tmux server had the temporary `HOME` and the run's git and ssh variables, none named the operator's config folder in its environment or open files, and none held a non-loopback TCP connection; git's ssh wrapper was never called and no `.git` folder reached a remote (Claude Code's 3 direct `ssh -T` calls went to the logging wrapper and failed). Limits: synthetic tokens, so the vendor's acceptance of two accounts, refresh and macOS keychain storage are not tested; one real account exists. Pin 2.1.328 (`docs/premises.md`); 2.1.332 ran. `fixtures/claude-code/pool/pr1.txt`; R§19 PR1 |
| PR2 | With CLAUDE_CONFIG_DIR set to a pool directory, zygo's --settings hooks, the status line and --plugin-dir act as with the default directory (workspace definition R§19 PR2) | Claude Code | 2.1.332 | 2026-11-27 | pass | Linux; the PR1 runs; members ana, ben (pool) and ctl (default folder), each folder with its own `statusLine` and `UserPromptSubmit` and `SessionEnd` hooks in `settings.json`; two full runs, both 8 of 8 sub-checks passed. Hooks `SessionStart` (agent session), `UserPromptSubmit` and `Stop` (busy true, then false), `PreToolUse` (the guard denied the `Write`; `is_error` true, same text), `PostToolUse` (zygo's trim hook stored the `Read`; its view with the result id in the next request) and `SessionEnd` (the folder's hook ran; zygo's hook rewrote `activity.json` at `zygo down`): same for all three. Status line: each pane's HUD shows its own member's name and its own session's trimmed value (ana 3k, ben 6k, ctl 9k), no folder `statusLine` shown. `--plugin-dir`: the same 20 `/zygo:` menu entries, the skill `zygo:zygo-cli` in each member's first request. `--mcp-config`: zygo's 9 MCP tools named in each member's first request (no `--strict-mcp-config`). Pin 2.1.328; 2.1.332 ran. `fixtures/claude-code/pool/pr2.txt`, `fixtures/claude-code/pool/pr2-panes.txt`; R§19 PR2 |
| P3-15 | A `SubagentStart` `additionalContext` reaches a built-in and a plugin subagent (ST1, ST2); OpenCode calls the system-prompt transform on the first main-model request after a compaction (ST3) and for a subagent request (ST4) (session text design T§12.1, T§12.2) | Claude Code + OpenCode | 2.1.332 + 1.18.16 | 2026-11-25 | 4 verified | Run by the lead session (operator decision, 2026-11-25). Claude Code: print mode, Haiku, as blocks 1-3. OpenCode: through `zygo opencode --profile glm` with the probe plugin (MAIN `zygo/lead`, SUB `zygo/code`), a deviation from "It runs no zygo" and from block 4's config (`small_model` = MAIN). `fixtures/claude-code/live/st-evidence.txt`, `fixtures/claude-code/live/st-hooks.jsonl`, `fixtures/opencode/live/st-transform.jsonl`; record `docs/work/phase3/nodes/SX-9.md`; `docs/premises.md` ST1-ST4 |
| FX-33 | A `chat.message` plugin hook fires once per user message before the save; a synthetic text part it adds is saved and reaches the model in the user turn, not in `system` (mail design M§7.2) | OpenCode | 1.19.6 | 2026-11-28 | verified | Linux; isolated `HOME`, local recorder in place of the provider; `fixtures/opencode/plugin-hooks/chat.message.json`; section FX-33 |
| PW19 | With tmux 3.2, a pane is a child of the server and stays in the cgroup of the server (workspace slice WS§11 PW19) | tmux | — | — | not run: no tmux 3.2 program on the machine of the run | default applied: zygo keeps its minimum tmux version (3.2) and the form of WS§6.3 item 6. The panes were measured on tmux 3.8 with PW18 (`docs/premises.md` row PW18, `fixtures/tmux/pw18.txt`). By the rule of WS§6.3 item 7, which node WS-6 builds, `up` reads the cgroup of the first pane at each start and refuses a start whose first pane is outside the slice, on each tmux version. To run: the PW18 test (crates/zygo-workspace/tests/slice_premise.rs) with ZYGO_PW18_TMUX=<a tmux 3.2 program> |
| LC_EN | A launch of `zygo claude` outside tmux in a linked worktree is a direct member with a name; `zygo workspace`, `zygo mail ls` and `zygo mail send <name>` work from the main checkout, the send says that zygo cannot wake the member, and the member reads the mail at its turn end (auto-enlistment E§11 step 10, row P5-40) | Claude Code | 2.1.332 | 2026-12-01 | verified | Linux, zygo 0.4.5, tmux 3.8; `scripts/premises/live-mail.sh --en1` (section EN1, LC_EN); record in the scratch folder, no fixture. L.1 ok one workspace; exactly one member with direct true, state running and a name (`wt-en`). L.2 ok `zygo workspace` exit 0; a line starts with the member key (note L.2n: the output does not hold the name; EN-7). L.3 ok `zygo mail ls` exit 0; a line holds the key and the name. L.4 ok `zygo mail send <name>` while the agent is busy: exit 0; the line ends with the no-pane tail. L.5 ok the Stop block line reached a request, then `mcp__zygo__mail_read`, then a Stop input; no unread message left |
| LC-CC1 | Claude Code's own update notice against a real newer Claude Code release: under a zygo launch, a TUI start shows the notice text (client-model K§6.5.4, K§9) | Claude Code | — | — | not run: owner-run (K§6.5.4) | No script. Owner-run only, never by an agent and never in CI; steps in section PU1, LC-CC1 above (temporary `HOME` and `CLAUDE_CONFIG_DIR`, no login, stub `claude` first, `HTTPS_PROXY` at the mock with the PU1 release host the only allowed external host, `~/.claude` and process checks before and after, scrub and privacy grep). PU1 (`docs/premises.md`) measured the release request against the mock: `downloads.claude.ai:443`, path not visible. |
| LC-OC1 | OpenCode's own update notice against a real newer OpenCode release: under a zygo launch, a TUI start shows the notice text (client-model K§6.5.4, K§9) | OpenCode | — | — | not run: owner-run (K§6.5.4) | No script. Owner-run only, never by an agent and never in CI; steps in section PU2, LC-OC1 above (temporary `HOME` and `XDG_*` folders, no login, stub `opencode` first, `HTTPS_PROXY`, `HTTP_PROXY` and `ALL_PROXY` at the mock with the PU2 release host the only allowed external host, a throwaway copy of OpenCode, `~/.opencode` and process checks before and after, scrub and privacy grep). PU2 (`scripts/premises/run-PU2.sh`) measures the release request against the mock; OpenCode 2.4.3 itself asks `opencode.ai` (`/update/api/<channel>/cli/npm`, binary text). |
| PV6 | `opencode acp` uses a server of its own, which gets the environment of the `acp` process, and not the shared service (OpenCode 2 design V§11 PV6) | OpenCode | 2.4.3 | 2026-12-08 | holds | `fixtures/opencode/v-premises/pv6-acp.txt`: the server is the `acp` process or below it, the mark is in its environment, no `--service` in a command line, no process left. Run in a private network namespace (`unshare -rn`, then `ip link set lo up`, then `OC2_PARTS=v sh scripts/premises/run-opencode.sh`), because the service of the user listens on port 49374 on the machine of the run; the process check of the PV6 step applies only when the run shares its network (an interface other than `lo`). Record: `fixtures/opencode/result.json` `v_premises.PV6` (branch `holds`: `acp` passes, V§6.1.3). |
| OC-6 | A session delete gives the plugin `session.deleted` with `data.sessionID`; a model key `<role>@<provider>` in `providers.zygo.models` is used by OpenCode, and the request model is that key (OpenCode 2 design V§6.4.4, V§6.3.2) | OpenCode | 2.4.3 | 2026-12-08 | pass | Linux, private network namespace, isolated `HOME`, a local recorder in place of the provider. `DELETE /api/session/{id}` on a private `opencode serve --port 0` gave the probe plugin `session.deleted` with `durable.aggregateID` and `data.sessionID` (recorded, scrubbed, in `fixtures/opencode/events.json`; the delete step is in `scripts/premises/run-opencode.sh`, which this run did not execute in its `all` part). `run -m zygo/lead@anthropic` with only the role keys: `Model unavailable: zygo/lead@anthropic`; with the key `lead@anthropic` added: the recorder got the request model `lead@anthropic`. |
| SP1-OC2 | The OpenCode half of mail sync premise SP1 (S§20 SP1) on OpenCode 2.x; no run (the SP1 row above is the run of 2026-11-27 on OpenCode 1.19.6) | OpenCode | — | — | not run: no 2.x fixture of SP1 (`fixtures/opencode/result.json` "H other premises": it needs private GitHub repositories and the user's SSH and gh credentials) | `docs/premises.md` row SP1 keeps `verified` and `fixtures/mail-sync/sp1.txt` for Claude Code and git; its OpenCode half was OpenCode 1.19.6 (the SP1 row above) and is not recorded again (node OC-10). |
| PH1-macOS | The macOS half of plugin host premise PH1 (PH§8 PP1): `zygo hook statusline` with `zygo-hud` precompiled adds under 10 ms at the median | — | — | — | not run: no macOS machine (node PH-19); the PH1 row of `docs/premises.md` is open for the operator | `sh scripts/premises/run-PH1.sh` on macOS writes `fixtures/plugin-host/ph1/` again; section PH1, PH2, PH5 |
| QH-BG | The status line shows SGR background colors (`4x`, `10x`) and the upper half block with a foreground and a background (quota HUD D21) | Claude Code | 2.1.339 | 2026-12-08 | pass | `fixtures/claude-code/hud/qh-bg.json`: the operator saw the cells and the red and blue backgrounds ("it's full color including backgrounds") |
| BG-PERM | Outside bypass mode, a Bash call that a `PreToolUse` hook rewrites to the mark line, a line feed and the original gets the permission decision of its original when the session settings hold the allow rule `Bash('<zygo>' bg-mark:*)` (T§19.2 item 1; backlog `[plugin-host:165]`, `[plugin-host:163]`) | Claude Code | 2.1.340 | 2026-12-08 | pass | Linux; `sh scripts/premises/live-bg.sh`, print mode (`-p`, no bypass), mock upstream, temporary `HOME`, a stub program in the place of `zygo`. perm (`fixtures/claude-code/bg/perm.json`): with `Bash(echo:*)` allowed, the original `echo` is allowed, the rewritten call with no session rule is asked ("The following part requires approval: '<zygo>' bg-mark …"), and with the session rule it is allowed, for a path with a space, a plain path, an unquoted path and a path with escaped parentheses; with no rule, the original `touch` is asked and stays asked with the rule; with `Bash(echo:*)` denied, the original and each rewritten call are denied. Mechanism: the session allow rule with the quoted path (`mark_rule`); no other form is needed. probe (`fixtures/claude-code/bg/probe.json`): with only that rule, the mark line plus a redirect, `$(touch …)`, a backquote `touch`, `; touch`, `&& touch` or `\| touch` is asked and no file was made; the mark line alone is allowed. A foreground call of a subagent (`perl -e "sleep 40"`, `timeout` 2000, `CLAUDE_AUTO_BACKGROUND_TASKS=1`) was moved to the background, and its `SubagentStop` payload lists a `shell` entry with `id`, `type`, `status` `running`, `description` and `command` equal to the rewritten command (`fixtures/claude-code/hooks/SubagentStop-sub-shell.json`). Claude Code itself refuses a standalone `sleep N` ("Blocked: standalone sleep") |
| BG-PERM-macOS | The macOS half of BG-PERM and of the start token: the `ps -o lstart=` token of a live leader matches the record (backlog `[plugin-host:166]`) | — | — | — | not run: no macOS machine (node BG-1); the Linux test `bg_lstart_token_round_trips` runs the `ps` form on Linux | `cargo test -p zygo-hooks --test bg_tasks` on macOS; `cargo check -p zygo-hooks --target x86_64-apple-darwin` and `--target x86_64-pc-windows-msvc` are the checks of node CI-1 |
| AP-10 | `zygo agy --profile test` runs text, `read_file` tool call, and `invoke_subagent` round-trip through the local proxy with an empty `HOME`, no session bus, and a local mock upstream; AP-P5 to AP-P8 wire checks (AP§13.4, AP§14) | Antigravity | 1.6.2 | 2026-12-22 | pass (title/P8 print-mode observed) | Linux; `scripts/premises/live-agy-proxy.sh`: text (`1` req), tool (`2` reqs), subagent (`4` reqs), `usage.db` (`7` HTTP 200 `mock` rows), `models` with limits (`auth_method=gateway`), AP-P5 (`low`/`medium`/`high` → `thinkingLevel`; `none`/`xhigh`/`max` exit 1), AP-P6 (`cascade_id != root_cascade_id`), AP-P7 (compaction at `190000` on `200000`/`32000`, post-compact history user-only), AP-P8 (`generateContent=0, streamGenerateContent=3`, no separate title request in print mode). Zero Google model/auth hosts contacted (only auto-updater and `github.com` blocked). `fixtures/agy/gateway/gateway-genai-models.json`, `fixtures/agy/gateway/gateway-interactive-index.txt`. |
