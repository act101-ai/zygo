# Backlog remediation 2 design

## 1. Intent

This program fixes a batch of defects from the global backlog `docs/backlog.md`: safety and data correctness first, then defects that users see, then tests that fail on CI or on the operator's machine. It also adds the path form of the status-line program pick.

Sources of scope, all from the operator:

- 2026-12-08: "take a look at the backlog and give me the top ~25 🥟 to address". The proposal: 17 items, 25 🥟.
- 2026-12-08: "let's add this: The status-line program pick".
- 2026-12-08: "A" (the path form `docs/<dir>/<program>` for a pick), then "yes" (the agent's report takes the path form too).
- 2026-12-09: "yes" (plan the list as a work graph in `docs/work/backlog-remediation-2/`).

A source line is cited by its backlog tag (for example `[phase6:59]`), or by its first words when it has no tag. Each section below cites the evidence of the read-only code check of 2026-12-09 at HEAD `5fdba180`.

## 2. Non-goals

- **Closed before this program.** Three proposed items are already fixed in the code; the delivery removes their backlog lines (D5):
  - A3, review 2026-12-07 `embedded.rs:12`: the source guard covers the user and the team layer (`crates/zygo-config/src/layers.rs:333-345`). A team entry with the built-in name and another source is ignored with a warning.
  - A4, review 2026-12-07 `builtin.rs:169`: no code reads a `.wasm.pin` record; `crates/zygo-plugins/tests/trust.rs` `render_approved_fails_on_a_record_with_no_wasm` covers it.
  - A5, review 2026-12-07 `publish-marketplace.sh:57`: the script pins the GitHub host keys and uses `StrictHostKeyChecking=yes` (`scripts/publish-marketplace.sh:57-63`).
- **`zygo restore`.** It is a High line of `docs/backlog.md` for a program of its own (D8).
- Every other backlog line.

## 3. Tasks

Each task gives the defect, its evidence and the outcome. Each node contract cites its task.

### 3.1 A1 Account names

Sources: `[phase6:59]`, `[phase6:75]`.

- `zygo config check` refuses only an empty provider `account` (`crates/zygo-config/src/check.rs:255-258`), so `account = "../x"` passes.
- `valid_account_name` (`crates/zygo-core/src/paths.rs:104-109`) accepts a name that ends in `.`, the Windows device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`, in any case) and two names that differ only in case.
- The proxy side is already safe (`crates/zygo-proxy/src/kind/codex.rs:115-117`).

**Outcome.** `valid_account_name` refuses a trailing `.` and the device names. `config check` refuses an `account` that `valid_account_name` refuses, at each layer. `zygo auth <provider> add <name>` refuses a name that equals an existing account folder of that provider under ASCII case folding (D6).

### 3.2 A2 Marketplace source owner and repo

Source: `[phase11:32]`. The `part` check of `clone_url` (`crates/zygo-plugins/src/sync.rs:103-108`) accepts `.` and `..`.

**Outcome.** A `github:` source with `.` or `..` as the owner or the repo is refused, with the error of any other bad source.

### 3.3 A6 Codex login through a symbolic link

Source: review (low) `codex.rs:337-363` `[phase6:73]`. `write_back` (`crates/zygo-proxy/src/kind/codex.rs:498-524`) renames a temp file over `auth.json`. A symbolic link at `auth.json` becomes a regular file, and the link target keeps the spent refresh token. `read_login` (`:172-180`) reads through the link.

**Outcome.** When `auth.json` is a symbolic link, the refresh writes the new login to the link target, by a temp file and a rename in the target's folder. The link stays.

### 3.4 A7 Process groups whose leader is gone

Source: review F7 `[phase11:40]`. `target` (`crates/zygo-hooks/src/bg.rs:382-397`) kills a group whose leader is gone when the group is alive, with no proof that it is the group that the Bash call left. A pid and a group id can be used again after the whole group ends.

**Outcome.** A group whose leader is gone is killed only when at least one live member started no later than the time the `.pgid` record was written. Such a member proves the group id was not used again: the id stays in use while any member of the group lives. With no such member, the record is removed and nothing is killed (D9). A group whose leader lives keeps the existing check.

### 3.5 B1 A provider table with no `kind`

Source: `[phase11:15]`. A user `[provider.claude.flags]` table replaces the built-in `claude` entry whole (`crates/zygo-config/src/layers.rs:260-273`). The entry has no `kind`, so it loads as `ApiKey` (`crates/zygo-config/src/schema.rs:328`) and its route is dropped.

**Outcome.** A higher-layer `[provider.<name>]` entry with no `kind` keeps the `kind` of the lower entry of that name. An entry that sets `kind` replaces the lower entry as today.

### 3.6 B2 A missing key reported as unavailable

Source: review F6 `[phase11:39]`. In `crates/zygo-proxy/src/provider.rs`, `enabled` counts each enabled candidate (`:93`). The `require_zdr` skip and the refused base URL skip (`:119-121`) do not count as missing, so the key-missing rule (`:153-154`, `missing == enabled`) never holds when such a candidate exists.

**Outcome.** When no candidate is served and each enabled candidate that was not skipped by `require_zdr` or a refused URL lacks its key, the reply is `zygo_provider_key_missing`. A skipped candidate counts toward neither number.

### 3.7 B3 A large collected Codex answer

Source: AP-13 `[phase6:43]`. A non-streaming client of the `codex` kind gets a collected answer (`crates/zygo-proxy/src/forward.rs:611-615`). `read_capped` (`:672-674`) reads the whole upstream stream under `COPY_MAX` (4 MiB, `crates/zygo-proxy/src/tee.rs:24`), so a long answer gives `upstream_too_large`. The stream repeats the answer text in its delta events, so it is much larger than the answer.

**Outcome.** The collect path reads the stream event by event and keeps only the events that `codex::collect` needs. `COPY_MAX` bounds the kept data, not the stream. An answer whose kept data passes `COPY_MAX` still gives `upstream_too_large`.

### 3.8 B4 The OS key store on each status poll

Source: AP-11 `[phase6:47]`. The status reply (`crates/zygo-proxy/src/session.rs:390-392`) calls `main_provider` (`:379-386`), which calls `kind::usable` (`crates/zygo-proxy/src/kind/mod.rs:128-134`). That resolves the key (`kind/api_key.rs:13-18`), so a `keychain:` key is read from the OS key store at each status-line poll.

**Outcome.** The status path reads a provider key from the key store at most once in 60 seconds per key reference; between reads it uses the last result (D10). Stage 5 of a model request reads the key as today.

### 3.9 B5 A default style plugin with two or more styles

Source: `[phase11:34]`. The launch returns `Choice::None` with no line (`crates/zygo-plugins/src/style.rs:151-155`); `zygo doctor` prints a fault (`crates/zygo/src/cmd/doctor.rs:649-672`).

**Outcome.** The launch prints the same reason that `zygo doctor` gives, as one warning line, and applies no style.

### 3.10 B6 A failed team read in the migration

Source: `[phase11:5]`. `migrate.rs:337-341` turns a failed team read into `Ok(false)`, so `crates/zygo/src/cmd/mod.rs:696-703` prints nothing.

**Outcome.** A failed team read gives a `MigrateError`, and the caller prints its one warning line. The migration is skipped, as today.

### 3.11 B7 The hook-call wait end of the workspace plugin

Source: review F5 `[phase11:38]`. `start_call` sets `CALL_END` (`plugins/zygo-workspace/src/mail/wake.rs:35-47`), and nothing clears it. A later call in a reused plugin instance gets a zero wait from `bound`.

**Outcome.** The end of a hook call clears `CALL_END`, so each call gets its own wait.

### 3.12 C1 The `work_hook` binary tests

Source: fix pass 2 `[plugin-host:146]`. The three binary tests of `crates/zygo/tests/work_hook.rs` write no `plugins.json`, so `run_in` (`crates/zygo-work/src/hooks.rs:225-227`) returns early.

**Outcome.** The tests write the `plugins.json` of the default set and pass. No production code changes.

### 3.13 C2 `bg_hook` with `TMPDIR=/tmp`

Source: `[phase11:25]`. The test home is a temp folder (`crates/zygo/tests/bg_hook.rs:39-41`), and the hook's marker walk (`crates/zygo-work/src/hooks.rs:291-300`) reaches its ancestors. The helper sets no `GIT_CEILING_DIRECTORIES`. The cause is from the code only, not yet run.

**Outcome.** `bg_hook` passes with `TMPDIR=/tmp` on the operator's machine. The fix is in the test helper unless the run shows a product defect.

### 3.14 C3 The signal test in parallel

Source: MK-2 `signals.rs:228`. `nested_installs_restore_and_ignored_stays_ignored` (`crates/zygo-launch/src/signals.rs:219-241`) changes the process signal state with no lock.

**Outcome.** The tests of `signals.rs` that change the process signal state hold one lock, and pass in a parallel run.

### 3.15 C4 Copies of the test binary

Sources: MK-2 `nav_bin`, `[plugin-host:31]`. These tests copy a test binary of hundreds of MB into the temp folder: `crates/zygo-plugins/tests/snapshot.rs:816-826` (`nav_bin`, hard link else copy), `crates/zygo-launch/tests/plugin_delivery_store.rs:142,146`, `crates/zygo-launch/tests/opencode.rs:3942`, `crates/zygo-launch/tests/launcher.rs:404-406`.

**Outcome.** No test copies a test binary. Each uses a symbolic link or a small stub script.

### 3.16 C5 Stale text and the ignore file

Sources: `[quota-hud:4]`, `[phase11:7]`, `[phase11:17]`, `[phase11:18]`, `[phase11:33]`, `[phase11:35]`.

- `.gitignore` ignores `plugins/target/`.
- `docs/install.md:53,57,61` name the plugin `zygo:structured-dialog` (the zygo marketplace lists `structured-dialog`, `marketplace/marketplace.head.json:20`).
- The `set-env` doc comment of `git-ext.run` (`crates/zygo-plugin-host/wit/host.wit:368`) names the allow-list of `crates/zygo-plugin-host/src/imports/process.rs:467-478`.
- `docs/specs/2026-12-07-zygo-marketplace-design.md` gets one dated note that MP-5 removed the act-lite copy, its pin and `scripts/vendor-act-lite.sh`. The old text stays.

Already fixed: `CLAUDE.md`, the base spec and `marketplace/act-lite.pin` no longer name the script.

### 3.17 S1 The path form of the program pick

Source: the backlog line "Status-line program pick". Spec: the 2026-12-09 change-log row of `docs/specs/2026-11-30-status-line-design.md` (D3, D4).

- `check_program` (`crates/zygo-core/src/statusline.rs:316`) accepts a program name or the path form `docs/<dir>/<program>[/graph.md]`, with the grammar of `zygo_work::plan::graph_text` (`crates/zygo-work/src/plan.rs:365`). Its callers (`crates/zygo-launch/src/launcher.rs:1208`, `crates/zygo/src/cmd/statusline.rs:205`, `crates/zygo/src/cmd/config.rs:148,178`, `crates/zygo-config/src/check.rs:430`, `crates/zygo-config/src/schema.rs:834`) take the new rule with no change of their own.
- Rule 2 of `select_with` (`plan.rs:479-495`) resolves a path-form pick with `run_plan` and a bare name with `by_name`.

### 3.18 S2 The path form in the agent's report and the warning

Same source and spec as §3.17.

- The `program` of the `plan_status` report takes the same two forms: `crates/zygo-work/src/plan_report.rs:121,164` and the plugin copy `plugins/zygo-work/src/plan_report.rs:42,97`. Rule 1 of `select_with` resolves it as rule 2 does.
- The `plan_status` tool description (`plugins/zygo-work/src/tool.rs`) names the path form.
- The line 2 warning (`crates/zygo-hooks/src/statusline/render.rs:136-145`) does not change: it carries a count, not names.

## Changes
