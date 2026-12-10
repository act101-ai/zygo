# Backlog

Findings of the backlog-remediation-6 program that it does not fix. The delivery moves the open lines into `docs/backlog.md`.

- G12 P1: no live premise proves the `.claude.json` key form that Claude Code reads for the trust answer; zygo writes every form (D15). Needs a live premise run in `scripts/premises/`. [backlog-remediation-6:G12]
- G12 P2: a running Claude Code that rewrites `.claude.json` from an old copy after zygo's rename drops zygo's trust entries; the re-read before the rename covers only writes during zygo's write (`crates/zygo-launch/src/client/claude_code/trust.rs`). [backlog-remediation-6:G12]
- G12 P3: the Windows key form of the trust entry (native path, `\\?\` prefix stripped) is not recorded and not tested on Windows. [backlog-remediation-6:G12]
- G12: the atomic rename of `.claude.json` gives the file the owner of the zygo process; a file owned by another user loses its owner (`trust.rs`). [backlog-remediation-6:G12]
- G7: team plugin sessions run with `NoLog`, so a team plugin that does not compile gives no server log line; the refusal is visible only through `SessionStages::refusals()` (`crates/zygo-proxy/src/plugin_stage.rs`). [backlog-remediation-6:G7]
- G10: the step where `SessionOpts` turns a `None` secret policy into the default has no test (`crates/zygo-plugin-host/src/session.rs:317`). [backlog-remediation-6:G10]
- `crates/zygo/src/cmd/hook.rs:14`: unused import `esc_lines` gives a build warning. [backlog-remediation-6:G2]
- Review 4 (low): in a session, `zygo status` calls `current::resolve`, which runs the source lookups (up to 2 s) for a value it only needs `.unit()` of; `resolve_unit` (`crates/zygo-work/src/current.rs:99`) fits. The live value prints the unit form (`branch:feat-x`), the fallback the raw form (`branch:feat/x`) (`crates/zygo/src/cmd/status.rs:86-87`). [backlog-remediation-6:review]
- Review 5 (low): the OpenCode preflight does not refuse a V1 permission object with a `*` key (`{"*": "allow"}`) or a native rule with a glob action other than `*` (`ed*`); both can lift zygo's edit deny (`crates/zygo-launch/src/client/opencode/mod.rs:948-955`). [backlog-remediation-6:review]
- Review 6 (low): `TeamStages` holds one mutex across each compile, so a session with cached components waits on another plugin's compile; a compile `Err` (also one not caused by the bytes) is cached until the next reload (`crates/zygo-proxy/src/plugin_stage.rs:160-170`). [backlog-remediation-6:review]
- Review 8 (low): `EN1_PROC` comes from the caller's environment, so a leftover value points the `--en1` isolation check at a made-up tree (`scripts/premises/live-mail_lib.sh:4`); `live-mail_test.sh` is not run by CI (`.github/workflows/ci.yml:243`). [backlog-remediation-6:review]
- Review 9 (low): the `trust_*` tests do not cover a rename or temp-file failure, the `PWD` key, a missing file in a folder that does not exist yet, or a `zygo up` pane path (`crates/zygo-launch/tests/claude_code.rs`). [backlog-remediation-6:review]
