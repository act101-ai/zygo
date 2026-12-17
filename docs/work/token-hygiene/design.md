# token-hygiene: clean-room output shaping, missed-savings analytics, friction learning, and runtime hygiene — design

Program `token-hygiene`. Decisions: `decisions.md` in this folder.

## 1. Intent

Coding agents waste context tokens and wall-clock time across five recurring seams:

1. Noisy build, package-install, linter, and CI status commands below the raw size-trim threshold still enter the conversation in full because output shaping covers only three test runners and line deduplication today.
2. When tool output passes through unshaped, usage accounting records nothing, leaving the operator unable to see which commands consume carried context spend or which filters trigger excessive read-backs over time.
3. Static Linux `musl` builds run a fresh hook process on every tool call and status-line refresh using `musl`'s system allocator, paying avoidable page-fault and memory-mapping overhead on the hot hook path.
4. Recurring session friction—CLI commands that fail and are immediately corrected, content-redaction profanity false positives on technical terms, repeated guard denials, and immediate read-backs after over-eager shaping—vanishes across sessions instead of turning into repository rules or allow-list entries.
5. On native Windows, child processes that write localized OEM or ANSI console code-page bytes degrade into Unicode replacement characters when decoded strictly as UTF-8.

This program addresses all five seams in one clean-room specification (D2) while preserving `zygo`'s core invariants: `PostToolUse` shaping without command rewriting, positive-noise-only removal with raw output recovery, zero raw command inputs or outputs in `usage.db`, fail-closed secret redaction before any text reaches a provider or learning store, and zero host filesystem or git rights on the shaping WebAssembly plugin.

## 2. Goals

- **G1.** Expand `zygo-shaping` in the default plugin set with a stateful JavaScript test-runner view (`vitest` and `jest`) and a declarative TOML filter engine covering common build, package-install, linter, infrastructure, and CI commands, on by default under `results.shape = true` (D3, D9).
- **G2.** Support user-defined and `zygo workspace approve`-gated repository declarative TOML filter files alongside build-time embedded filters, without granting filesystem or git rights to `zygo-shaping` (D6, D10).
- **G3.** Guarantee by schema and pipeline rules that no declarative or custom filter alters reusable patches or structured machine output, drops an unrecognized diagnostic line, or grows output size (D7, D8).
- **G4.** Record closed-list untrimmed tool output observations in `usage.db` and extend `zygo usage` with carried missed-savings rankings and `--daily` temporal rollups (D11).
- **G5.** Provide `zygo learn` to distill recurring friction into secret-redacted repository rules and configuration hints—scanning existing local client transcripts on demand by default (D4), and optionally reading live `0600` friction captures (`cli_correction`, `content_redaction`, `guard_friction`, `shaper_readback`) when enabled via the scoped `learn.capture` setting (D5, D12).
- **G6.** Use `mimalloc` (`no_thp`) as the global allocator on Linux `musl` builds while keeping stack unwinding intact for fail-open `catch_unwind` guards (D13).
- **G7.** Decode non-UTF-8 subprocess and stored-result text using the active Windows OEM/ANSI console code pages, backed by a pure cross-platform decoder unit-tested on every OS (D13).

## 3. Non-goals

- `PreToolUse` command rewriting or wrapping child commands in a CLI proxy binary. Shaping stays strictly in `PostToolUse` on finished `Bash` output.
- Shaping `Read`, `Grep`, `Glob`, `WebFetch`, or `Bash` file-printer pipelines. Structural code reads stay with `act-lite` / `act101` so `Edit` `old_string` copies never drift from disk.
- Separate on-request shaping plugins per ecosystem (`zygo-cargo-build` in the earlier Phase 6 note is superseded by shipping first-party filters inside `zygo-shaping`, D3). External marketplace plugins may still export `zygo:host/filter@1.0.0`.
- Storing raw command arguments, file paths, or tool outputs in `usage.db` or work-unit logs.
- Automatic mutation of project instruction files (`CLAUDE.md`) or user `config.toml` by `zygo learn` without an explicit `--output` flag.
- Changing raw byte payloads returned over `zygo:host/process` (`list<u8>`) or stored in the raw result store; code-page decoding applies only when converting bytes to text views.

## 4. Behaviour

### 4.1 Output shaping expansion & declarative TOML filters (D3, D6, D7, D8, D9, D10)

#### Pipeline guards and structured-output exclusions
- Non-placed filters (`Point::Filter`) execute after runner views and before kind views, **only when the text-reuse condition is false** (D8). Whenever the command or sniffed kind marks the output as reusable (`diff`, `json`, `jsonl`, or diff-producing commands), non-placed filters do not run; failure prevented: a custom or declarative filter stripping lines from a patch or JSON document that the model applies. Cost: one boolean check already computed by the pipeline.
- The command parser marks a stage ineligible for runner views and declarative filters when any argument outside quotes requests structured machine output: `--json`, `--porcelain`, `--jq`, `--template`, `--message-format` (or `--message-format=*`), `--format=json`, `--format` followed by `json`, `-o` followed by `json`, `--output=json`, or `--output` followed by `json` (D8). Failure prevented: reshaping machine-readable output when `stderr` warnings keep whole-output JSON sniffing from triggering. Cost: one linear scan of parsed stage words.
- Dynamic stage words (`$…`, `${…}`, `$(…)`, backticks), uncertain shell parses, and file printers continue to bypass runner and declarative shaping under the existing eligibility rules.

#### Declarative TOML filter schema (`O-C9` positive-noise model)
Each declarative filter rule defines (D7):
- `name`: filter identifier (`^[a-z0-9][a-z0-9-]{0,31}$`), recorded in `trims.shaper` and the shaped marker.
- `description`: human-readable summary shown in diagnostics.
- `commands`: one or more `(program, optional subcommands)` entries matched against parsed pipeline stages after wrapper and environment-assignment stripping. When `subcommands` is present, only listed subcommands match (for example `cargo` with `["build", "check", "clippy"]` excludes `cargo run`).
- `exclude_flags`: optional stage flag prefixes that skip this filter.
- `confirm_summary`: one or more whole-line regular expressions. At least one line of the cleaned output must match before the filter hides anything. Without a match, the filter returns no change. Failure prevented: hiding output from an unrelated tool or aborted invocation that happens to share a binary name. Cost: one linear line check.
- `keep_sections`: zero or more block rules `{ start, end }`, where `end` is `"blank_line"`, `"eof"`, or `{ pattern = "…" }`. Every line from a `start` match through its `end` boundary is marked kept and can never be hidden by `hide_lines`. Keep rules take strict precedence over hide rules. Failure prevented: hiding compiler notes, source excerpts, or stack traces that contain words matching a progress pattern. Cost: boolean section tracking during the single line pass.
- `hide_lines`: one or more whole-line regular expressions matching positively recognized noise only. A line ending in `\r` or ending in the deduplication suffix ` [repeated <n> times]` never matches `hide_lines`. Every unmatched line passes through in its original order.
- `note_label`: short noun phrase (`^[a-z][a-z0-9 -]{0,31}$`) used in the single replacement count line `[zygo: <n> <note_label> lines hidden]`, placed at the position of the first hidden line.
- **No-growth invariant**: when the total byte length of hidden lines is less than or equal to the count line's byte length, the filter returns no change. The core pipeline's minimum-saving threshold and `0600` raw result storage continue to apply unchanged.
- The schema intentionally omits `keep_only`, line-count truncation, regex text substitution, and empty-output replacement strings so no filter can silently discard unrecognized error text (D7).

#### First-party filter set in `zygo-shaping`
`zygo-shaping` remains in the default plugin set with zero host rights and ships (D3, D9):
1. **Stateful runner views**: existing `cargo-test`, `pytest`, `go-test`, plus a new `js-test` runner view covering `vitest` and `jest` (including invocations through `npx`, `pnpm`, `yarn`, and `bunx` when the runner is named explicitly). `js-test` requires the runner's test-file/test-count summary line, hides passing suite and passing test lines into a count note, and preserves all failed suite blocks, assertion diffs, stack traces, console output attached to failures, and the summary block.
2. **Built-in declarative TOML filters** embedded at build time and validated in tests:
   - `cargo-build`: `cargo build`, `cargo check`, `cargo clippy` (`cargo run` and aliases excluded; `Finished` or `error: could not compile` confirms; diagnostic blocks `^(error|warning)(\[[A-Za-z0-9:_]+\])?:` to blank line and `^error: could not compile` to EOF kept; routine `Compiling`/`Checking`/`Fresh`/`Downloaded`/`Downloading`/`Locking`/`Updating`/`Blocking` progress lines hidden).
   - `js-install`: `npm install`/`ci`, `pnpm install`, `yarn install` fetch/resolution progress noise hidden; warnings, peer-dependency errors, lifecycle errors, and summary kept.
   - `py-install`: `pip install` and `uv sync`/`uv pip install` download/cached/preparing progress lines hidden; conflict errors, warnings, and installed summary kept.
   - `tsc`, `eslint`, `biome`, `ruff`, `mypy`, `golangci-lint`: startup banners and clean/progress lines hidden when summary confirms; every file diagnostic, code excerpt, rule violation, and summary line kept.
   - `docker-build`: `docker build` and `docker buildx build` layer transfer and cached-step progress noise hidden when build summary or `ERROR:` confirms; error stages and build output kept.
   - `terraform-plan`: `terraform` and `tofu` `init` and `plan` provider-download and state-refresh progress lines hidden when summary confirms; resource diff blocks, warnings, and errors kept.
   - `gh-checks`: `gh pr checks` and `gh run list` decorative header/blank noise hidden when status rows confirm; every failing and pending check row kept in full.
- In a compound command containing both a test runner and a build/lint filter (`cargo build && cargo test`), stateful test-runner views run first; if a placed runner view confirms and changes the text, declarative build progress filters for the same toolchain do not double-count hidden progress.
- Every built-in filter carries real captured command fixtures: a noisy success case that must save at least 20% of bytes relative to the view `zygo` produces without that filter (marker included), and a failing/diagnostic case where every diagnostic line in `must_keep` stays present (D9).

#### Custom user and repository TOML filters
- **User layer**: optional `filters.toml` in the user config folder (`schema_version = 1`, `[filters.<name>]` tables using the exact schema above) (D6).
- **Repository layer**: optional `.zygo/filters.toml`, read **only from git objects on the default branch** under the existing workspace-files reader, included in the `zygo workspace approve` digest and line-by-line review, and inactive until approved on that machine (D6). Working-tree edits and unmerged branch commits never take effect unapproved.
- **Precedence**: user `filters.toml` overrides approved `.zygo/filters.toml`, which overrides a built-in declarative filter of the same `name` (D10). `disabled = true` on a user or repository `[filters.<name>]` entry disables a lower-layer declarative filter of that name without replacing it. Stateful placed steps (`cargo-test`, `pytest`, `go-test`, `js-test`, `dedup`) are not shadowable by TOML filter names.
- **Validation**: `zygo config check` validates user `filters.toml` and `.zygo/` filter definitions (TOML syntax, allowed keys, identifier format, regex syntax and compiled NFA size). Invalid repository workspace files fail as a whole under the existing workspace-files invalidity rule; at launch, an invalid user `filters.toml` is skipped with one warning line so launch never breaks (`C6`).
- **Sandbox-preserving delivery**: at session launch, the launcher merges the active custom declarative filter definitions and snapshots them into the session's `[plugin.zygo-shaping]` config table (D10). `zygo-shaping` reads them through its existing `zygo:host/config` import, requiring zero filesystem rights, zero git rights, and zero git subprocess calls during `PostToolUse`. Edits apply at the next session launch, matching plugin reload semantics.

### 4.2 Missed-savings accounting & `--daily` rollups in `zygo usage` (D11)

- **Closed-list untrimmed observations**: when a `PostToolUse` call on a hooked tool (`Bash`, `Read`, `Grep`, `Glob`, `WebFetch`) passes eligibility inspection without producing a replacement view (output below threshold with no shaping savings, shaping turned off, file printer, or savings below the minimum threshold), the trim hook writes one row to an additive `untrimmed` table in `usage.db` using the existing bounded non-blocking database open:
  - Columns: `ts`, `session`, `agent_id`, `tool`, `kind`, `command` (strictly from the closed command-name list or `other` for `Bash`, null for non-`Bash`), and `bytes`.
  - **Privacy (`O-C2`)**: no command arguments, flags, paths, or output bytes are ever stored.
  - **Compatibility (`O-C8`)**: created via `CREATE TABLE IF NOT EXISTS` with no `SCHEMA_VERSION` bump; older binaries ignore the table, and `zygo usage` on older databases treats a missing `untrimmed` table as zero rows. `Store::prune` and `zygo gc` prune `untrimmed` rows at the same cutoff as `trims` and `readbacks`.
- **Carried missed-savings report**: `zygo usage` prices `untrimmed` rows using the existing per-context carry formula (`Q_C` and `R_e`, respecting half-prompt cuts, compactions, and cache expiries) to report **unshaped context volume**:
  - Top `(tool, command)` entries ranked by carried spend (`≈$…`) and total bytes passed into context, with call counts.
  - Per-shaper calibration in the existing `by tool and command` breakdown continues to show views, read-backs, bytes kept out, and negative net figures when read-backs exceed views.
- **`--daily` temporal breakdown**: `zygo usage --daily` (combinable with `--since <YYYY-MM-DD>`, `--session <id>`, and `--json`; mutually exclusive with `--sync`, `--modules`, and `--plugins`) aggregates activity by UTC calendar day `YYYY-MM-DD`: requests, model spend, bytes trimmed, bytes read back, net tokens kept out, estimated spend avoided, and unshaped tool bytes.

### 4.3 Linux `musl` allocator hygiene (D13)

- On `cfg(target_env = "musl")` targets only, the `zygo` binary installs `mimalloc` configured with `no_thp` (disabling `madvise(MADV_HUGEPAGE)` on arenas) as `#[global_allocator]`.
- Failure prevented: `musl`'s built-in allocator performs heavy per-process `mmap`/`munmap` churn and page faults on short-lived `zygo hook` calls, while `mimalloc`'s default huge-page `madvise` triggers kernel memory-compaction stalls on Linux hosts with `transparent_hugepage=madvise`.
- Cost: one small MIT-licensed allocator crate compiled only into static Linux `musl` binaries. Release builds keep default stack unwinding (never `panic = "abort"` on the host binary) so `catch_unwind` around shaping filters and redaction stages stays live.

### 4.4 Session friction capture & `zygo learn` (D4, D5, D12)

#### Scoped configuration for live capture
`learn.capture` is a scoped boolean setting (built-in default `false`) governed by the project's configuration scope rule (D5, D12):
- **Layers (lowest to highest)**: built-in default (`false`), team config (`[learn] capture`), user config (`[learn] capture`), repository `.zygo.toml` (`[learn] capture`), profile (`[profile.<name>] learn_capture`), loadout pane (`learn_capture`), launch flag (`--learn-capture <on|off>`), and session verb (`zygo learn capture <on|off|reset>`, `/zygo:learn` in Claude Code; `--save` writes to user config). If team config locks `learn.capture = false`, no higher layer can turn it on.
- Resolved in one function at session launch and persisted across session/workspace restore. `zygo config check` refuses non-boolean values at every layer; at launch, an invalid layer value is skipped to the next lower layer with one warning line.

#### Mandatory secret redaction & `0600` storage
- When effective `learn.capture` is `false`, hooks, MCP tools, and the proxy write **zero** learning files.
- When effective `learn.capture` is `true`, friction events are appended to per-session `0600` JSONL files inside a `0700` `learn/` directory under `zygo`'s cache folder.
- **Secret gate**: every text field in a captured event must first pass `zygo-redact`'s secret pass (built-in secret patterns plus the local `act-lite` secret store). If the secret pass blocks, times out, or errors, the learning record is **dropped** (fail-closed on secret persistence, fail-open on the user's hook or proxy call).
- `zygo gc` prunes stale `learn/` files alongside expired results and scratch folders, and `zygo learn clear` deletes all local `learn/` capture files immediately.

#### Captured live friction event kinds
When `learn.capture` is `true`, four zygo-visible friction scenarios are recorded (D5, D12):
1. **`cli_correction`**: in one `(session, agent_id)` context, a failed `Bash` command (`PostToolUseFailure`, or non-zero exit where reported) followed by a succeeding `Bash` command targeting the same base program with no intervening file edit (`Edit`, `Write`, `NotebookEdit`, or checkout tree change). Records the base program, secret-redacted failed command, secret-redacted succeeding command, and classified error kind (`unknown_flag`, `wrong_subcommand`, `missing_arg`, `wrong_path`, `command_not_found`, `other`).
2. **`content_redaction`**: in the proxy's `RedactStage`, when the secret pass has already cleared the request and the content/profanity pass (`rustrict`) alters user-typed text (`content_profane`, `content_offensive`, `content_sexual`), records the finding category, the secret-cleared matched token (single word, bounded length, never the full prompt), and whether an active loop or guard episode exists in the session. Failure addressed: operators cannot tell whether a content-pass trigger was a false positive on a technical identifier (needing `[redaction.content] allow`) or genuine operator frustration during an agent stall. Cost: writing only on rare content-pass hits when `learn.capture = true`.
3. **`guard_friction`**: when a `zygo` guard fires at `notify` or `enforce`, records the guard name, level, tool name, safe summary, and the next accepted tool/command category in that agent scope.
4. **`shaper_readback`**: when `result_view` or `result_search` reads back a `result_id` created by a shaped `Bash` view in the same session, records the closed-list command name, `shaper` name, read-back tool, and secret-redacted search pattern (or line-range kind: head/middle/tail), identifying filters that hide needed lines.

#### `zygo learn` CLI analysis
- `zygo learn [--all] [--since <YYYY-MM-DD>] [--min-occurrences <n>] [--output <path>] [--json]` (and `zygo learn clear`, `zygo learn capture <on|off|reset> [--save]`):
  - **Default on-demand scan (works even when `learn.capture` was always `false`, D4)**: discovers local Claude Code and OpenCode transcripts matching the current repository root (or all local projects with `--all`), extracts chronological `cli_correction` pairs using the same no-intervening-edit rule, passes all extracted command and error strings through `zygo-redact`'s secret pass (dropping any pair that hits a `block` rule or secret-pass timeout), and merges them with any local `learn/` capture records matching the repository and `--since` filter.
  - Deduplicates recurring findings (default `--min-occurrences 2`) into four actionable sections:
    1. **CLI corrections** → ready-to-paste Markdown bullets for project instructions (wrong pattern → working pattern, count).
    2. **Content-redaction false-positive candidates** → tokens flagged by the content pass with a suggested `[redaction.content] allow = [...]` snippet, separated from tokens correlated with repeated loop/guard failures.
    3. **Guard friction** → recurring guard triggers and the workflow step that resolved them.
    4. **Shaper calibration** → shapers/commands with recurring immediate read-backs and the searched patterns they hid.
  - Prints human-readable Markdown (or JSON with `--json`) to `stdout`; writes the Markdown rules block to disk only when `--output <path>` is explicitly given (atomic tempfile + rename).

### 4.5 Windows console code-page decoding (D13)

- A shared console-decoding helper in `zygo-core` converts raw subprocess or stored-result byte slices into UTF-8 text:
  1. **UTF-8 fast path**: if `std::str::from_utf8(bytes)` succeeds, return the borrowed `&str` unchanged with zero allocation on every OS.
  2. **Code-page fallback (`decode_with_codepages(bytes, oem_cp, ansi_cp)`)**: compiled and unit-tested on Linux, macOS, and Windows. Maps single-byte OEM/DOS code pages (including 437, 850, 852, 858, 866) and Windows ANSI/DBCS code pages (including 1250–1258, 932, 936, 949, 950) without unsafe code, preferring `oem_cp` for console subprocess streams and falling back to `ansi_cp`, then UTF-8 lossy replacement if neither code page maps cleanly.
  3. **OS lookup**: only the active code-page query (`GetOEMCP` and `GetACP`) is gated on `cfg(windows)`; non-Windows targets pass UTF-8 lossy fallback when bytes are invalid UTF-8.
- Applied where `zygo` converts host child-process `stdout`/`stderr` bytes (`git`, process/ping probes, plugin check/sync helpers) or `zygo-results` `Stored::text()` views to `String`. Raw byte buffers (`Stored::data` and `zygo:host/process` `list<u8>`) remain untouched byte-for-byte.

## 5. Interfaces

- **CLI verbs**:
  - `zygo usage [--session <id> | --since <YYYY-MM-DD>] [--daily] [--sync] [--modules] [--plugins] [--json]`
  - `zygo learn [--all] [--since <YYYY-MM-DD>] [--min-occurrences <n>] [--output <path>] [--json]`
  - `zygo learn clear`
  - `zygo learn capture [<on|off|reset>] [--save]` (and `/zygo:learn` in Claude Code)
- **Launch flags**:
  - `--learn-capture <on|off>` on `zygo claude` and `zygo opencode`
- **Configuration keys**:
  - `[learn] capture = false` (team, user, repository `.zygo.toml`)
  - `[profile.<name>] learn_capture = true|false` (user config and approved `.zygo/profiles/<name>.toml`)
  - `[[loadout.<name>.window.pane]] learn_capture = true|false` (user config) and `[members.<name>] learn_capture = true|false` (approved `.zygo/workspace.toml`)
  - User custom filters file: `filters.toml` in the user config folder (`schema_version = 1`, `[filters.<name>]`)
  - Repository custom filters file: `.zygo/filters.toml` on the default branch, included in `zygo workspace approve` and checked by `zygo config check`
- **Plugin manifest**:
  - `zygo-shaping` manifest `filters` list expands to include `js-test` and the built-in declarative filter names; `zygo-shaping` continues to declare `interface = [1]`, `toggle = "results"`, and zero rights.

## 6. Test seams

- **Declarative filter engine**: pure Rust evaluation function `(rule, command, cleaned_output) -> Option<String>`, driven directly in unit tests with synthetic edge lines (`\r`, `[repeated <n> times]`, overlapping `keep_sections`, missing `confirm_summary`, no-growth cases) and in hook integration tests with real command fixtures.
- **Structured-flag & reuse exclusions**: command-parser unit tests feeding structured flags (`--json`, `--porcelain`, `-o json`, `--format json`, `--jq`, `--template`, `--message-format`) and hook shaping tests feeding diff/JSON outputs alongside custom TOML filters.
- **Custom TOML filter resolution & approval**: workspace-files reader and `zygo workspace approve` tests against local temporary git repositories (default branch vs unapproved working-tree edit vs invalid schema/regex), plus launcher snapshot tests verifying `zygo-shaping` receives merged user > repo > built-in rules through its plugin config table with no filesystem rights.
- **Missed-savings & `--daily` usage**: `zygo-usage` store tests on old-schema and new-schema SQLite databases (verifying additive `untrimmed` table creation, `O-C2` closed-list command names, carry-formula pricing across cache reads/writes/expiries/cuts, and `--daily` UTC bucketing in text and `--json` modes).
- **Allocator safety**: `zygo-hooks` panic-recovery tests confirming `catch_unwind` still catches a forced filter panic and falls open, plus `musl` target build verification in `check` / release build steps.
- **Friction capture & `zygo learn`**:
  - Precedence tests across all eight configuration layers for `learn.capture`, `zygo config check` invalid-value refusals, launch skip-with-warning, and restore preservation.
  - Secret-redaction gate tests proving credential-bearing commands, errors, search patterns, and content-pass strings are redacted (or dropped on a `block` secret pattern) before any `learn/` file write or `zygo learn` stdout/file output.
  - Transcript-scanner unit tests over fixture Claude Code JSONL and OpenCode session files (distinguishing CLI syntax/flag corrections from test failures separated by a code edit).
  - Proxy `RedactStage` capture test with a test `Trie` verifying `content_redaction` records only the secret-cleared matched token when `learn.capture = true` and writes nothing when `learn.capture = false`.
- **Windows code-page decoder**: cross-platform unit tests feeding raw byte vectors in CP437, CP850, CP866, Windows-1252, and CP932/CP936 alongside valid UTF-8 into `decode_with_codepages`, executed on Linux CI as well as Windows checks.

## 7. Alternatives rejected

- **PreToolUse command rewriting (`git status` → `zygo run git status`)**: alters process trees, breaks TTY and `stdbuf` line buffering, complicates signal forwarding under `timeout`, and creates permission-rule mismatches around `sh -c` wrappers. `PostToolUse` shaping achieves the context reduction without touching command execution.
- **Permissive TOML filter actions (`keep_lines_matching`, `max_lines`, `on_empty`)**: any whitelist-only or blind line-cap rule eventually drops an unfamiliar compiler error or linker note. Requiring `confirm_summary`, `keep_sections` precedence, and positive-noise `hide_lines` preserves `O-C9` by construction (D7).
- **Separate on-request shaping plugins per toolchain (`zygo-cargo-build`, `zygo-js`, …)**: `zygo-shaping` is already outside the `zygo` binary as a zero-rights `.wasm` component; splitting filters across multiple plugins multiplies `.cwasm` loads on every `Bash` hook call and hides savings behind manual enablement (D3).
- **Reading `.zygo/filters.toml` directly from disk or git inside `PostToolUse`**: running `git` on every `Bash` hook adds latency and would require granting `zygo-shaping` host rights. Resolving approved workspace and user filters once at launch into the session's plugin config snapshot keeps `PostToolUse` fast and `zygo-shaping` unprivileged (D10).
- **Storing raw commands or error snippets in `usage.db`**: violates `§14` and `O-C2`, complicates team usage sync, and mixes raw session content into long-lived accounting tables. Keeping `usage.db` strictly on closed-list command names (D11) and gating raw redacted friction capture behind `0600` `learn/` files with `learn.capture = false` by default (D5, D12) preserves both invariants.
- **Setting `panic = "abort"` on the host release binary**: shrinks binary size slightly but turns `catch_unwind` in `trim` and `RedactStage` into dead code, breaking fail-open hook guarantees (`C6`).

## 8. Acceptance

- **A1.** `cargo test --manifest-path plugins/Cargo.toml --all` → pass: `js-test`, `cargo-build`, and every built-in declarative TOML filter pass unit tests covering summary confirmation, keep-section precedence, no-growth, `\r` and `[repeated <n> times]` exclusions, and custom TOML override/disable merging.
- **A2.** `cargo test -p zygo-results` and `cargo test -p zygo-hooks` → pass: each new built-in filter saves at least 20% against today's view on its noisy fixture, preserves every `must_keep` diagnostic line on its failing/warning fixture, skips non-placed filters when text-reuse or structured-output flags apply, and records `untrimmed` closed-list observations when no view replaces output.
- **A3.** `cargo test -p zygo-config` and `cargo test -p zygo-workspace` → pass: `zygo config check` validates user `filters.toml`, `.zygo/filters.toml`, and `learn.capture` across all layers; `zygo workspace approve` includes `.zygo/filters.toml` from default-branch git objects in its digest and ignores unapproved working-tree edits.
- **A4.** `cargo test -p zygo-usage` and `cargo test -p zygo` → pass: carried missed-savings calculations, backward-compatible reads on databases without `untrimmed`, and `zygo usage --daily` (text and `--json`) produce exact expected figures.
- **A5.** `cargo test -p zygo-redact` and `cargo test -p zygo-proxy` → pass: `learn.capture = false` writes no learning files; `learn.capture = true` writes `0600` `content_redaction` and hook/MCP friction entries only after passing secret redaction and drops entries on a secret `block` match; `zygo learn` scans fixture Claude Code and OpenCode transcripts, redacts secrets, deduplicates rules, and writes files only with `--output`.
- **A6.** `cargo test -p zygo-core` → pass: `decode_with_codepages` passes valid UTF-8 unchanged and decodes OEM and ANSI/DBCS byte fixtures across code pages; conformance tests pass.
- **A7.** `cargo test -p zygo-scan --test forbidden_content` and `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` → pass.
