# zygo: output shaping, the cargo build view (P6-1) — design

**Status:** proposed 2026-12-03 (D1)
**Date:** 2026-12-03
**Ledger:** `docs/work/output-shaping/decisions.md` (rows `D<n>`)
**Frame:** the Phase 6 design `docs/specs/2026-12-03-phase-6-design.md` (`P6§n`): P6§2 and the decision P6-D1. This document expands P6§2 and replaces it as the authority for P6-1.
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`), the output shaping design `docs/specs/2026-11-24-output-shaping-design.md` (`O§n`), `docs/specs/2026-12-01-feature-modules-design.md` (`FM§n`). `OB§n` is a section of this document; `PB1` is its premise.

Each decision cites its ledger row. Rows `By operator` are the operator's decisions; rows `By author` are recommendations for the gate. Code references are `file:line` at commit `5c2f1ef6` (`design/auth-providers`, 2026-12-03).

This document does not plan work nodes. A later planning step adds them to `docs/work/phase6/graph.md`.

---

## 1. Intent

An agent runs `cargo build`, `cargo check` or `cargo clippy` many times in a session. Most of the output is progress: one `Compiling` or `Checking` line for each crate of the dependency tree. The model needs the diagnostics and the final summary, not the progress.

Today zygo shapes this output with clean and dedup only (O§7.4, O§7.5). The cargo progress form is hidden only inside the `cargo test` view (O§7.6, `crates/zygo-results/src/shape/runner.rs:25-26`). So a build with 200 dependencies sends 200 progress lines to the model.

P6-1 adds one built-in view, the **cargo build view**. It hides the cargo progress lines of a recognized build and keeps every other line. It is the first built-in build filter of P6-D1; a filter framework waits for a second filter.

## 2. Goals

- **OB-G1.** A noisy successful build of each of the three commands saves at least 20% of the bytes of the view that zygo sends today, the result marker included (P6§2).
- **OB-G2.** A failed build keeps each diagnostic in full: its header, its compiler code, its source excerpt, its notes and help lines, and the final summary. The saving can be zero (P6§2).
- **OB-G3.** The view hides only lines that match a cargo progress form. Every other line stays, in its order.
- **OB-G4.** The view is on by default for each user. `[results] shape = false` turns it off with the rest of shaping (D2).
- **OB-G5.** The view covers `cargo build`, `cargo check` and `cargo clippy` with one rule set (D3).

## 3. Non-goals

- `cargo run`. Its program output follows the build part, and the view must never touch it (D3).
- Other cargo commands: `cargo test` keeps its libtest view (O§7.6); `cargo doc`, `cargo bench`, `cargo nextest`, `cargo install` and the aliases `cargo b`, `cargo c` stay out.
- Wrapper commands such as `make build` or `just check`. Their script is not in the command, so the view cannot know what runs.
- A new configuration key (D2).
- A filter framework or a TOML filter format (P6-D1, P6§2).
- An `npm test` view (P6§2: it waits for a fixture of an identified runner).
- Shaping of a failed Bash call on Claude Code. That needs PO1, which failed on 2.1.332 (OB§6, D10).
- The `-v` lines ``Running `rustc …` ``. They are not in the rule set and pass through.

## 4. Terms

- **Build command:** a stage whose program is `cargo` and whose subcommand is `build`, `check` or `clippy` (OB§5.2).
- **Progress line:** a line that matches the cargo progress form of OB§5.3 as a whole line.
- **Diagnostic block:** the lines from a diagnostic header line to the next blank line (OB§5.4).
- **Build summary:** a line that confirms a build (OB§5.3).
- **Today's view:** the view that the hook gives for the same input with the cargo build view off (OB§7).

## 5. Behaviour

### 5.1 Place in the pipeline (D4)

The cargo build view is a new row of the runner table (`RUNNERS`, `crates/zygo-results/src/shape/runner.rs:120-148`). It runs in step 3 of the pipeline (O§7.3), after clean and dedup, as each runner view does.

- It uses the existing row fields: `hidden_by`, `has_summary`, `section`, `may_have_section` and `view` (`runner.rs:102-117`).
- Its `Runner` variant is `Cargo` (`crates/zygo-results/src/shape/command.rs:402-406`).
- Its `Shaper` is new: `Shaper::Cargo`, recorded as `cargo` in the `trims.shaper` column (`crates/zygo-results/src/shape/mod.rs:128-162`, O§7.9).
- Its marker step is the existing `build progress hidden` (`Step::BuildProgressHidden`, `mod.rs:93`).
- All the rest of the pipeline stays: eligibility (O§7.1), the input composition (O§7.2), the reuse rule (O§7.3), the kind view and the size view (O§7.7), the marker and the use rule (O§7.8), store and row (O§7.9), and fail open (O§7.10).

### 5.2 Command match (D3, D5)

The existing command parser (`command::parse`) decides. The `runners_of` match (`command.rs:1106-1123`) gets one arm:

- `cargo` with the subcommand `build`, `check` or `clippy` (`sub(rest, CARGO)`, `command.rs:1060`) gives `[Runner::Cargo]`. A toolchain word such as `+nightly` is skipped as for `cargo test`.
- `cargo run` gives no runner. Its output gets clean and dedup only, as today.

The view is not tried in these cases. The output then gets the pipeline of today:

- a word of the stage starts with `--message-format`. JSON messages are text that a tool may read again, and a short form is not the human form that the rule set knows;
- a word of the stage is dynamic (`$…`, `${…}`, `$( )`, a backtick), as for pytest (`pytest_live`, `command.rs:1130`);
- a wrapper (`make`, `just`, `npm`, `pnpm`, `yarn`). `ALL_RUNNERS` (`command.rs:420`) stays libtest, pytest and go test. The `Cargo` row is not in it;
- an unsure parse or a file printer (O§7.1), as today.

**Order.** In a command with a test runner and a build command (`cargo build && cargo test`), the test runners are tried first and `Cargo` last. The libtest view already hides the progress lines, and it also hides the passed test lines. So `Cargo` goes at the end of `Parsed::runners`, whatever its segment order.

### 5.3 Rule set (D3, D6)

One rule set covers the three commands.

**Summary that confirms.** The view runs only when the text has a build summary: at least one line that matches `^[ \t]+Finished \S` or `^error: could not compile `. Without it the view gives "no change" (P6§2: "Require recognizable build output").

**Hidden form.** The existing cargo progress form of the libtest row, as one shared constant (`PROGRESS`, `runner.rs:25-26`):

`^[ \t]+(Compiling|Checking|Fresh|Downloaded|Downloading|Locking|Updating|Blocking) \S.*$`

- The form must match the whole line. A line that ends in `\r` matches no form.
- A line in the dedup counted form (` [repeated <n> times]`, O§7.5) is not hidden.
- Every other line passes through, in its order: `Finished`, `warning:`, `error:`, `-->`, the `|` gutter lines, `= note:`, `= help:`, `help:`, `cargo:warning` lines, the `generated <n> warnings` lines, `Running`, and lines that the rule set does not know.

**Count line.** The hidden lines are replaced by one line at the place of the first hidden line:

`[zygo: <n> build progress lines hidden]`

This is the count line of the libtest row (O§7.6). It is the only line that the view adds. P6§2 allows a line cap on recognized noise only: here the cap is one count line for all of it.

**No growth.** When the hidden lines hold fewer bytes than the count line, the view gives "no change". A build of one crate thus keeps its one `Compiling` line. So the existing case `dedup/build-repeated-warning` keeps its view byte for byte (OB§7).

### 5.4 Keep rule (D6)

A keep rule takes precedence over the hidden form (P6§2). The `section` function of the row marks the lines that the view never hides:

- each **diagnostic block**: a header line that matches `^(error|warning)(\[[A-Za-z0-9]+\])?: `, and each line after it up to the next blank line. The code in brackets (`E0425`, `clippy::needless_return`) is part of the header;
- each line from `^error: could not compile ` to the end of the text.

Rustc writes source excerpts behind a `|` gutter, so an excerpt line does not match the hidden form. The keep rule covers the rare case: for example a `= note:` with linker output that holds an indented `Compiling` word.

The section is also a failure section for `other_sections` (`runner.rs:249-260`). So no other runner view hides a line of a diagnostic block.

### 5.5 Result ID and stability

These come from the existing pipeline. This design does not change them. They are listed here because P6§2 requires them:

- The hook runs once, when the tool result arrives (`PostToolUse`, O§7.1).
- The hook stores the raw text with `Store::put` before it replaces the tool output, and the shaped marker names the result ID (O§7.8, O§7.9).
- `result_view`, `result_search` and `result_tree` of that ID give the raw text, byte for byte (O§8.3 item 3).
- A panic in the view gives the raw text to the size view (O§7.10). A `Store::put` error gives "no change": the original stays inline (O§7.10).
- The view replaces the tool result in the transcript of the client. A later request sends the same view, so earlier tool results stay stable.

### 5.6 Exit status

P6§2 keeps the exit status "when provided".

- **Claude Code, success.** `PostToolUse` carries no exit status. Nothing to keep.
- **Claude Code, failure.** A build that fails exits with 101 and fires `PostToolUseFailure`. PO1 failed on 2.1.332 (`docs/premises.md` PO1, `PO1_HOLDS = false`, `crates/zygo-hooks/src/trim.rs:113`). So zygo does not shape it: the model gets the full output with its `Exit code 101` line. OB-G2 holds with a saving of zero.
- **OpenCode.** A failed command reaches `tool.execute.after` (O§7.12) and gets the view. The normalized input has no exit code, so there is no exit line to keep. The build summary `error: could not compile` tells the failure.

### 5.7 Configuration (D2)

No new key. The view is in the default pipeline.

- `[results] shape = true` (the default): the view applies.
- `[results] shape = false`, or the session override `results off`: no shaping at all, as at `97d8767` (O§9).

### 5.8 Clients (D7)

| Client | First release | Conformance |
|---|---|---|
| Claude Code | Successful builds get the view. A failed build passes unchanged (OB§5.6). | A-7.6 full, as today; A-7.7 as today (PO1) |
| OpenCode | Successful and failed builds get the view through the existing plugin. No new OpenCode work. | A-7.6 and A-7.7, as today |
| Antigravity | No change | As today |

No new criterion. The view is a new case of A-7.6 ("Bash tool output reaches the model through output shaping as … O§7.3 … define it"). The tests of OB§9 are added to the test links of A-7.6, and `docs/conformance.md` and `docs/conformance.json` are written again.

## 6. Premise

P6§2 requires an actual failure event on the target client.

- **PB1. A failed cargo build on Claude Code.** The `po1` part of `scripts/premises/live-shaping.sh` gets one more call: `cargo build` of a scratch crate with one compile error and at least 20 dependencies. The capture is `fixtures/claude-code/hooks/PostToolUseFailure-Bash-cargo-build.json`. The run uses the installed Claude Code at or above the 2.1.332 minimum.
  - **Pass:** the `error` field holds the full build output after `Exit code 101`, and a hook output replaces the text that the model sees. A new ledger row then decides on the O§7.13 "If PO1 holds" path. That path changes every shaper, so it is not part of P6-1 (D10).
  - **Fail (expected):** the PO1 row is confirmed on the new version, and the PB1 row of `docs/premises.md` records it. A failed build on Claude Code passes unchanged (OB§5.6).

## 7. Fixtures and the saving check (D3, D8, D9)

Each case is the output of a real run, captured with `scripts/fixtures/capture-shaping.sh cargo <case> -- <command>` (O§8.1). The scratch project has at least 20 dependencies, so the progress lines are many. The cases go in `fixtures/shaping/cargo/`:

| Case | Command | Exit | Event | Check |
|---|---|---|---|---|
| `build-noisy` | `cargo build` | 0 | `PostToolUse` | OB-G1 |
| `check-noisy` | `cargo check` | 0 | `PostToolUse` | OB-G1 |
| `clippy-noisy` | `cargo clippy` (the scratch crate has at least 2 clippy warnings) | 0 | `PostToolUse` | OB-G1; each warning block in `must_keep` |
| `build-failing` | `cargo build` (2 compile errors, one with a `help:` line) | 101 | `PostToolUseFailure` | OB-G2 |
| `run-passthrough` | `cargo run` (the program prints a line that matches the hidden form) | 0 | `PostToolUse` | the cargo view is not used: `trims.shaper` is not `cargo` |

**The 20% check (OB-G1).** P6§2 measures the saving against "the view Zygo would already send". So the floor is relative to today's view, not to the raw text:

`1 − view_bytes ÷ today_view_bytes ≥ 20 %`

- `view_bytes` is the new view with its shaped marker.
- `today_view_bytes` is the hook's view for the same input with the cargo row off; it is the raw text when that hook makes no change.
- The test gets today's view from a test-only switch of `TrimOpts` (`trim.rs:117`) that leaves `Runner::Cargo` out of `Parsed::runners`.
- The use rule (`MIN_SAVING_BYTES`, O§7.8) must also hold, so each noisy case must save at least 256 bytes.

**The failing check (OB-G2).** `must_keep` of `build-failing` holds each line of each diagnostic block and the `error: could not compile` line. PO1 failed, so the hook makes no change for this case (the `none` row of O§8.2). As in O§8.2 for the other failed Claude Code cases, the `must_keep` lines are also checked on the runner view: the view that `runner::view` gives for the same text. There each line must be present, and the saving can be zero.

**Existing cases.** `dedup/build-repeated-warning` (`cargo build`, one crate) keeps its `view` byte for byte, by the no-growth rule (OB§5.3). `libtest/compile-error` (`cargo test`) is not changed: `cargo test` does not name the `Cargo` row.

**Never-worse.** The new cases join the O§8.3 checks with no change to them. Item 5 of O§8.3 checks each hidden line against the hidden form of the `Cargo` row.

## 8. Seams

- **Rule set:** `runner.rs` gets the `Cargo` row, its `has_summary`, `section` and `may_have_section` functions, and a view function. The view shares the `PROGRESS` constant and the count line with the libtest row.
- **Command match:** `command.rs` gets `Runner::Cargo`, the `runners_of` arm, the `--message-format` and dynamic-word exclusions, and the order rule (OB§5.2). `ALL_RUNNERS` stays the three test runners.
- **Shaper name:** `mod.rs` gets `Shaper::Cargo` and the `SHAPERS` row `cargo`. The registry tests `registry_shapers_are_the_names_of_today` and `registry_each_runner_has_one_row` change with it. `zygo usage` shows the new name with no code change (`crates/zygo/src/cmd/usage.rs:142`).
- **Unit tests:** a new test target `crates/zygo-results/tests/shape_runner_cargo.rs`: the command match, the summary, the hidden form, the keep rule, the count line and the no-growth rule.
- **Hook tests:** `crates/zygo-hooks/tests/shaping.rs` gets the five cases in `CASES`, a floor `CargoNoisy` for OB-G1, and the today's-view switch.
- **Premise:** `scripts/premises/live-shaping.sh` part `po1` and the PB1 row.
- **Base spec:** the §10.1 item **Shaping** names the cargo build view beside the three runner views, with a dated change-log line. O§7.6 gets a dated note that points here.

## 9. Acceptance

- `cargo test -p zygo-results --test shape_runner_cargo` → pass. It covers:
  - `cargo build`, `cargo check`, `cargo clippy` and `cargo +nightly check` try the view; `cargo run`, `cargo test`, `cargo b`, `make build` and `cargo build --message-format json` do not;
  - no build summary gives "no change";
  - each hidden line matches the progress form as a whole line;
  - a line in a diagnostic block is never hidden, also when it matches the progress form;
  - one count line at the place of the first hidden line;
  - a build of one crate gives "no change" (no growth);
  - `cargo build && cargo test` gives the libtest view.
- `cargo test -p zygo-results` → pass: the registry tests with `Shaper::Cargo` and `Runner::Cargo`.
- `cargo test -p zygo-hooks --test shaping` → pass:
  - `build-noisy`, `check-noisy` and `clippy-noisy` each save at least 20% against today's view, marker included;
  - `build-failing`: each `must_keep` line is in the hook output (no change) and in the runner view;
  - `run-passthrough`: no `cargo` shaper in the row;
  - `dedup/build-repeated-warning`: the view is byte-equal to its stored `view`.
- `cargo test -p zygo-hooks --test shaping_off` → pass: `[results] shape = false` gives the output of today for the new cases.
- `cargo test -p zygo-core --test conformance` → pass, with the new test links of A-7.6.
- `cargo test -p zygo-scan --test forbidden_content` → pass, with the new fixtures.
- The PB1 record exists in `fixtures/claude-code/hooks/`, and `docs/premises.md` has its row.
- The latency budget (O§8.5) holds: `cargo test -p zygo-hooks --release --test shaping_latency -- --ignored` on the largest new case, run on demand.

## 10. Alternatives rejected

- **Off by default, with a separate setting.** An experiment that nobody runs gives no evidence, and the view removes only recognized progress (D2).
- **`cargo build` only.** Agents run `cargo check` and `cargo clippy` more often, and the rule set is the same (D3).
- **`cargo run` in the view.** Its program output follows the build part. A program line in the progress form would be hidden (D3).
- **A filter framework or a TOML rule file now.** P6-D1 waits for a second filter.
- **A new pipeline step before step 3.** A step that hides progress before the runner views would take the progress lines from the libtest count and change the existing `cargo test` views. A runner row reuses the table and its failure-section logic.
- **The 20% floor against the raw text.** P6§2 measures against today's view. Clean and dedup already save part of the bytes, so a floor against the raw text would overstate the view's saving.
- **A cap of N progress lines kept.** Progress has no value for the next action. One count line is enough.
