# Backlog remediation 8 design

## 1. Purpose and scope

This program completes the five Medium items of the global backlog `docs/backlog.md` and releases zygo v0.9.7.

Source of scope, from the operator:

- 2026-12-10: "you're going to complete these 5 and release v0.9.7. write the specification" (D2).
- 2026-12-10: "A", for the build that the live check LC_EN measures (D3).
- 2026-12-10: "A", for the opt-in instance pool of 4 (D4).

A source is cited by its backlog tag. The evidence comes from read-only code checks of 2026-12-10 at `c04e8546` (the merge of PR #418).

Terms:

- **Stage plugin:** a plugin with a proxy stage; the proxy calls it on each model request.
- **Instance:** one WebAssembly instance of a plugin, with its own guest memory.
- **First-party:** the plugin identity that gets the extra host rights (`work_units`, session files, calls by name).
- **Wake:** zygo types keys into the pane of an idle workspace member after mail arrives (M§7.3).
- **Walk:** a test that drives a list of scenarios end to end, then scans every output for a forbidden value.

## 2. Goals and non-goals

Goals: the five items of §3 and the release of §4, each with a check that a command decides (§6).

Non-goals:

- **An instance pool for the MCP server.** The plugin host design §6.2 names one; the backlog item PH-15 covers the proxy stage only. It gets a backlog line.
- **A runtime seam for first-party rights** (an environment variable or a config key). It would give first-party rights to any plugin from any source (D3).
- **Release notes in the repository.** The release uses the notes that GitHub generates, as v0.9.5 did.
- Backlog edits inside a node. The delivery removes the closed lines from `docs/backlog.md` and adds the line of D7 (CLAUDE.md, Work graphs).
- Other backlog lines, Low or Live, except the ones that §3 closes as a side effect.

## 3. Items

### 3.1 P1 Opt-in instance pool for stage plugins (PH-15)

Source: `[plugin-host:57]`; backlog-remediation-6 D8; plugin host design §6.2 ("each keeps a pool of instances for each plugin and session") and §10 (pool size left to the builder).

Today: each session holds one instance per plugin behind one lock for the whole plugin chain of a request. Two requests of one session wait for each other. Two sessions do not.

Behaviour (D4):

- A stage plugin whose manifest declares `concurrent = true` gets a pool of at most 4 instances for each session. A request takes a free instance, or makes a new one while the pool holds fewer than 4, or waits for a free one.
- Each other plugin keeps one instance per session, as today. No current plugin changes behaviour.
- The lock covers one plugin's instance for one call, not the whole chain of a request. The stage order of one request stays fixed. Line-mode response calls take an instance the same way.
- The 64 MiB memory cap and the call deadlines apply to each instance, unchanged.
- The pool ends with its session. Instances above the first are not kept after the session ends.
- A fault drops the instance that faulted, as today; the rest of the pool stays.
- `zygo plugin` (the check of a manifest) refuses a `concurrent` value that is not a boolean.

Seams: the proxy plugin stage with a test plugin that blocks in its stage call; the manifest parser.

Size limit source: the pool size 4 comes from the operator's "A" to the 4-instance option (D4).

### 3.2 M1 Mail moves out of the core (PH-21, both lines)

Source: `[plugin-host:81]`, `[plugin-host:82]`.

Today the plugin `zygo-mail` sends, reads, lists and syncs. The core still holds: the `zygo mail` command-line parser and its forwarders, the `watch` loop, the idle check of the wake (reached by `exec` of the hidden verb `zygo mail wake`), the MCP mail shim with a second copy of the tool texts, a second copy of the remote-address list and of the sync gate, and an unused core send function.

Behaviour (D5, D6):

- The plugin owns the verb `zygo mail` through the plugin verb fallback. The core command-line parser defines no `mail` verb. `zygo mail <sub>` keeps each subcommand, flag, output line and exit code that it has today.
- With the plugin off or absent, `zygo mail` exits non-zero with the plugin verb fallback's line that names the plugin.
- `zygo mail watch` runs in the plugin, in command-line mode with no call deadline (plugin host design, Changes, 2026-12-04: "a CLI mode for `zygo <verb>` with zygo's stdio and no time limit").
- The wake runs in the plugin. The idle check is one host call, `probe.idle(session, timeout)`, which returns idle, quiet (with the time left in the quiet window), busy or an error, the three answers of today's wake check (`crates/zygo-workspace/src/mail/wake.rs:40-44`) (D8). The host implements it with the core idle rules that `zygo down` uses, so one copy of the rules exists. The hidden verb `zygo mail wake` is removed. The host interface version gets a minor step, `zygo:host@1.2.0` to `1.3.0`.
- The MCP mail tools are the plugin's tools only. The core shim row and the core copy of the tool texts are removed. With no plugin session, the server lists no mail tool, as today.
- The session-start text and the status line take the remote addresses and the sync gate from one source. The core copy of each is removed.
- The unused core send function is removed.
- The mail content rule holds (mail sync design S-C2): no subject, body, address, host name or member name goes into a log, a usage row, a commit message or a ref name.

Seams: the binary `zygo mail …` with a test workspace; the host call `probe.idle` with a test session folder and a test proxy status; the MCP server tool list.

### 3.3 M2 The four mail scenario walks are back (PH-22)

Source: `[plugin-host:92]`; backlog-remediation-6 D11; backlog-remediation-7 D2 (13 🥟).

Today the file of the walks keeps only the scanners. The four walks `no_mail_content_after_*` (the 28 scenarios of mail sync design §19, the branch scenarios, the import and prune scenarios, and the hook, wake and text scenarios) were removed with the crate `zygo-mail-sync`.

Behaviour:

- The four walks run again as host tests against today's seams: the binary with the plugin `zygo-mail`, three machines as scratch homes on one `file://` bare repository, and the existing scanners.
- After each walk, no subject, body, address, host name or member name appears in `errors.log`, `session.log`, the usage store, a commit message or a ref name (mail sync design §19 #24).
- Each walk fails when one forbidden value is planted in one of those outputs.
- A walk depends on M1: it drives the mail paths that M1 leaves.

Seams: the existing harness of the walk file and its scanners.

### 3.4 L1 The live check LC_EN passes (phase11)

Source: `[phase11:28]`; the Live line `[phase5:21]`.

Today `scripts/premises/live-mail.sh --en1` installs the default plugin set from a local marketplace in a network-less namespace. Only the pinned marketplace `zygo` gets first-party rights, so `zygo-work` and `zygo-workspace` stay off, and 1 of 5 sub-checks fails (fixture of 2026-12-08). The two causes that the Live line names are already fixed.

Behaviour (D3):

- The live check runs a binary built with the test-only marketplace seam (`zygo-default-set`, compiled only with the `test-hooks` feature of the crate `zygo`, which enables `test-support` of `zygo-plugin-host`) and installs the default set from that marketplace. All five sub-checks pass in the namespace.
- The script refuses to start when the binary it runs has no test seam, with one line that names the build command.
- The release workflow refuses a release binary that contains the seam name `zygo-default-set`, next to the existing test-seam check.
- The run rewrites its fixture. The premise record of EN1 and the two backlog lines are updated by the result.

Seams: the script itself (a run by hand, recorded in its fixture); the release workflow step.

## 4. Release v0.9.7

Source: D2; CLAUDE.md "Releases" (an odd patch number is a release of the project's own changes).

- The workspace version becomes 0.9.7, and the lock file follows.
- After the delivery PR merges into `main`, the tag `v0.9.7` is pushed at that merge. The release workflow builds, publishes the marketplace and creates the GitHub release with the generated notes.
- The release includes every change on `main` since v0.9.5, among them `zygo restore` (PR #418).

## 5. Alternatives rejected

- **A pool for every stage plugin, with an opt-out** (operator option B, D4): a plugin that keeps state in its memory would change behaviour without warning.
- **A networked live run with the release binary** (operator option B, D3): it leaves the network-less namespace that EN1 requires.
- **A thin mail core** (the parser and the texts stay in the core): it keeps two copies of the texts and of the remote-address list, which is the defect PH-21 names.
- **The idle rules ported into the plugin**: two copies of the rules, one in the plugin and one for `zygo down`, that can drift.
- **The walks as plugin tests**: the walks drive the binary, the hooks and the MCP server, which a plugin test cannot reach.

## 6. Acceptance

Each check is decided by one command. The node contracts give the exact test names.

- P1: a proxy stage test with a blocking test plugin: two requests of one session with `concurrent = true` overlap; without it they run one at a time; a fifth concurrent request waits until one of four instances is free.
- P1: the manifest check refuses `concurrent = "yes"`.
- M1: `zygo mail send`, `read`, `ls`, `sync` and `watch` keep their output and exit codes (the existing mail command tests pass unchanged); the core parser has no `mail` verb; `zygo mail wake` is gone; `probe.idle` returns idle for an idle test session and busy for one with an open turn.
- M1: the MCP tool list with the plugin on holds the mail tools once; with it off it holds none.
- M2: the four walks pass; a planted forbidden value fails each one.
- L1: `scripts/premises/live-mail.sh --en1` with a `test-hooks` build: 5 of 5 pass, recorded in its fixture.
- L1: the release seam check fails on a binary that holds `zygo-default-set` and passes on one that does not.
- Release: `gh release view v0.9.7` shows the release with its assets; the marketplace repository has the matching tag.

## Changes

- 2026-12-10 (F7, D18): `live-mail.sh --en1` records 1.4 and 1.5 as notes by design, as facts of the run and not as sub-checks. EN1 passes with 1.1 to 1.3 `ok` and the two notes.
