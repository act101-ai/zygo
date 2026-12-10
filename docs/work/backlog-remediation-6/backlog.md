# Backlog

Findings of the backlog-remediation-6 program that it does not fix. The delivery moves the open lines into `docs/backlog.md`.

- G12 P1: no live premise proves the `.claude.json` key form that Claude Code reads for the trust answer; zygo writes every form (D15). Needs a live premise run in `scripts/premises/`. [backlog-remediation-6:G12]
- G12 P2: a running Claude Code that rewrites `.claude.json` from an old copy after zygo's rename drops zygo's trust entries; the re-read before the rename covers only writes during zygo's write (`crates/zygo-launch/src/client/claude_code/trust.rs`). [backlog-remediation-6:G12]
- G12 P3: the Windows key form of the trust entry (native path, `\\?\` prefix stripped) is not recorded and not tested on Windows. [backlog-remediation-6:G12]
- G12: the atomic rename of `.claude.json` gives the file the owner of the zygo process; a file owned by another user loses its owner (`trust.rs`). [backlog-remediation-6:G12]
- G7: team plugin sessions run with `NoLog`, so a team plugin that does not compile gives no server log line; the refusal is visible only through `SessionStages::refusals()` (`crates/zygo-proxy/src/plugin_stage.rs`). [backlog-remediation-6:G7]
- G10: the step where `SessionOpts` turns a `None` secret policy into the default has no test (`crates/zygo-plugin-host/src/session.rs:317`). [backlog-remediation-6:G10]
- `crates/zygo/src/cmd/hook.rs:14`: unused import `esc_lines` gives a build warning. [backlog-remediation-6:G2]
