# Portable agent capabilities work graph

<!-- work-graph -->

**Goal:** Deliver local-only client sessions, repository-selected approved content, portable output styles, opt-in work sizes, compatible plugin updates independent of binary releases, and role-specific effort defaults in release 1.3.0.
**Authority:** design.md
**Run:** parallel=3 · worktrees=.worktrees/portable-agent-capabilities/ · disk-per-node=—
**Workflows:** Scoped checks and cascading continuous integration (CI) — CLAUDE.md.

## Global constraints

- Resolve scoped user choices at launch/resume; keep session overrides highest; validate each applicable layer — CLAUDE.md, design.md.
- Keep proxy as the default for Claude and OpenCode; Antigravity (AGY) is native/local-only. Do not relay AGY model traffic, read login stores, or scrape credentials — design.md, D2.
- Repository config selects content from configured marketplaces only, not sources, trust, credentials or transport; keep existing approvals and the default-branch read — design.md, D4.
- Sizing requires explicit repository opt-in, is optional, and preserves old graphs; zygo selects dumplings — design.md, D5, CLAUDE.md.
- A shipped plugin semantic-version pin is an inclusive minimum within its major release. Resolve the latest compatible version for all content types without a zygo release, preserve revision and approval evidence, and validate major upgrades — design.md, D12.
- Grade native client behavior from versioned live examples; do not claim a pass for an absent event or a static configuration file — design.md.
- Scope tests to changed behavior; no full-suite, package-wide, repeated or exploratory tests; at most 5 minutes of testing per node and 10 seconds per test; at most 25 minutes per PR CI run — operator's global CLAUDE.md.

## Verification floor

- Main workspace formatting: `cargo fmt --all --check`
- Plugin workspace formatting: `cargo fmt --manifest-path plugins/Cargo.toml --all --check`
- Client executable and its dependencies: `cargo check --locked -p zygo --bin zygo`
- Premise records: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| T1 | Resolve and check transport settings (8 🥟) | — | DONE | implementation | 2c297579; acceptance pass |
| T2 | Start Claude and OpenCode on the selected transport (20 🥟) | T1 | DONE | judgment | adabe53a; acceptance pass |
| T3 | Save next-start transport and resolve it on resume (20 🥟) | T2 | DONE | judgment | dd9bc53c; acceptance pass |
| T4 | Report and use local session state without a proxy (13 🥟) | T3 | DONE | judgment | 38efbbcc; acceptance pass |
| C1 | Repository selection uses the existing approval gate (13 🥟) | T1 | DONE | judgment | 6379e1b9; acceptance pass |
| C2 | Resolve scoped output-style choices (8 🥟) | C1, T3 | DONE | implementation | 8ce091ed; acceptance pass |
| C3 | Carry style selection through launch and resume (13 🥟) | C2, T4 | DONE | judgment | bd49e891; acceptance pass |
| C4 | Deliver a single approved style body and name (8 🥟) | C3 | DONE | judgment | 41f0dfc5; acceptance pass |
| C5 | Retain style and coding instructions in Claude (8 🥟) | C4 | DONE | judgment | 1747e638; acceptance pass |
| C6 | Retain style in OpenCode main context (13 🥟) | C5 | DONE | judgment | 1b61446a; acceptance pass |
| A1 | Launch and resume isolated Antigravity sessions (20 🥟) | T4, C3 | DONE | judgment | 7ea70457; acceptance pass |
| A2 | Invoke AGY local tools and status callbacks (13 🥟) | A1 | DONE | judgment | 8836703b; acceptance pass |
| A3 | Deliver AGY mail with proven turn and wake behavior (8 🥟) | A2 | DONE | judgment | 56cc0be6; acceptance pass |
| A4 | Retain selected style in AGY main conversation (8 🥟) | A3, C4 | DONE | judgment | d4c101da; acceptance pass |
| A5 | Publish versioned native conformance evidence (5 🥟) | A4, C6 | DONE | judgment | 585a5585; acceptance pass |
| S1 | Deliver work-size definitions as plugin data (5 🥟) | — | DONE | implementation | c26d59b2; acceptance pass |
| S2 | Resolve optional sizing at the config layers (8 🥟) | C2 | DONE | implementation | b4c91c1e; acceptance pass |
| E2 | Resolve and check scoped role effort (8 🥟) | A5, S2 | DONE | implementation | 530316ee; acceptance pass |
| E3 | Carry scoped role effort through launch and resume (20 🥟) | E2 | DONE | implementation | f62c2d0d; acceptance pass |
| E1 | Apply role-specific default effort (20 🥟) | E3 | DONE | implementation | 8d0aba96; acceptance pass |
| S3 | Make the selected definition available in the session (13 🥟) | S1, S2, C6, A4, E1 | DONE | judgment | e2796f59; acceptance pass |
| S4 | Carry work-size choices through launch, session and resume (20 🥟) | S3 | DONE | judgment | 17889bae; acceptance pass |
| P1 | Synchronize compatible plugin releases independently of zygo (20 🥟) | S4 | BLOCKED(Trust conflict: first_party::is_first_party (first_party.rs:84-96) pins SESSION_FILES/WORK_UNITS/IDLE/hook_owner rights to compiled-in digests from marketplace_pin::builtin(); independently updated compatible WASM plugins lose those rights without a zygo release.) | judgment | wt .worktrees/portable-agent-capabilities/P1; attempts=0 |
| S5 | Verify compatible act-lite and establish its minimum version (13 🥟) | P1 | TODO | judgment | companion act-lite compatibility premise |

## Delivery

D3 and design.md §Relative size and delivery apply after execution. The delivery PR includes the workspace version and lockfile at 1.3.0. Obtain the operator's merge approval through the delivery skill; the release authorization is not merge approval. After merge, fetch `main`, identify the merged PR commit, and verify that it is on remote `main` and contains version 1.3.0. Verify that `v1.3.0` is unused locally and remotely. Tag that commit and push only that tag to trigger the release workflow. Never move a tag or tag the work branch.

Verify that the remote tag resolves to the verified commit and that the tag-triggered release workflow succeeds. Run `gh release view v1.3.0` and `gh release download v1.3.0` in an empty directory. Require a published non-prerelease with all six binaries (Intel and Arm for Linux, macOS and Windows), `marketplace-pin.toml`, `SHA256SUMS` and `VERSION`. Check `VERSION` equals `1.3.0`, `sha256sum -c SHA256SUMS` verifies all six binaries, and the pin records the validated minimum marketplace version and its baseline revision evidence. Verify the eligible version and actual resolved commit/digest delivered on sync, including compatible delivered act-lite and zygo versions together. Do not report a verified release based only on PR CI, a local build or a tag push.

## Log

| Date | Event |
|------|-------|
| 2026-12-20 | Graph created from design.md. |
| 2026-12-20 | T1 attempt 1: implement resolver against supplied local tables; previous attempt treated future launch routing order as a blocker for configuration-only acceptance; D6 already decides remote routing precedence. |
| 2026-12-20 | T1 attempt 2: resolver and raw fields partially implemented; implementer stopped before check integration and complete acceptance cases; continue from partial edits. |
| 2026-12-20 | S1 attempt 1: use typed TOML metadata via existing parser (D9); YAML text extractor accepted malformed values, despite passing fixture acceptance. |
| 2026-12-20 | C1 attempt 1: use a code-writing implementer; design-only role could not write tests or implementation. |
| 2026-12-20 | T2 attempt 1: use code-writing implementer and migrate existing context constructors and adapter callers (D10); original file list would break existing test compilation and design-only role could not implement. |
| 2026-12-20 | C1 attempt 2: keep red/green selector allowlist and complete layer selection, validation, list and approval tests; cold compile consumed most command duration, and CLI list lacked repository context (D11). |
| 2026-12-20 | T2 attempt 2: retain draft recording-child tests; prepare dependencies before scoped test run because cold compilation was stopped before any test executed. |
| 2026-12-20 | C1 attempt 3: retain failed layer test (missing m:builtin); complete the already-triaged list preservation and resolver before running acceptance again. Implementer stopped after red test. |
| 2026-12-20 | T2 attempt 3: preserve compile-red transport tests (missing LaunchOpts.transport); next implement the launch interfaces and routing, then client builders and acceptance. Agent stopped after red output without code changes. |
| 2026-12-20 | C1 attempt 4: layer precedence fixed and both tests passed; complete source-aware validation and remaining CLI acceptance cases before keep. |
| 2026-12-20 | T2 attempt 4: transport fields, early resolution and optional directory connection implemented partially; local-only path still refuses. Finish common lifecycle and optional connection before adapter migration. |
| 2026-12-20 | C1 attempt 5: source-aware local validation implemented and four tests pass; remaining default-branch, profile, list/config commands and approval delivery acceptance cases require proof. |
| 2026-12-20 | T2 attempt 5: migrate optional LaunchCtx proxy and six fixtures; remaining local-only lifecycle, native environment and flags, full acceptance. Current edits unverified. |
| 2026-12-20 | T2 attempt 6: local session lifecycle implemented; acceptance 2 passed 1 failed because native API key removed by proxy environment filter. Implement native environment filtering and complete missing transport field and flags. |
| 2026-12-20 | T2 attempt 7: native environment branch, explicit transport field and client flags added; first filter was too broad for recording child and narrowed after 2 failures. Verify amended filter, complete actual adapter fixture cases. |
| 2026-12-20 | T2 attempt 8: seven real-adapter transport tests pass; remaining recorded proxy grant rejection/no native retry, cleanup, OpenCode native settings preservation and final compatibility review. |
| 2026-12-20 | T3 attempt 1: clean exit deletes native conversation mapping; ID-less continuation identifies conversation too late. Triage: durable private override mapping and explicit-ID resume when identity cannot be known; D13 requires operator approval. |
| 2026-12-20 | T3 attempt 2: drafted command test, stopped in cold dependency compilation before test execution. Prepare binary build prerequisites once; retain test and continue implementation. |
| 2026-12-20 | T3 attempt 3: command red then green (1 test), invalid input unchanged; partial member propagation. Finish direct/hand restore, separate flag/pane fields, pre-resolution overrides, then durable native mapping and acceptance. |
| 2026-12-20 | T3 attempt 4: saved flag and pane round-trip, legacy and client tests pass (3); hand-start member reads override. Finish loadout pane transfer, crash record mirror and pre-resolution restore, then D13 clean resume. |
| 2026-12-20 | T3 attempt 5: PlanPane field needs constructor migrations in two tests; D14 proposes file extension, no implementation or tests this round. |
| 2026-12-20 | T3 attempt 6: crash override record, command mirror and pane propagation implemented; 5 transport and 3 focused tests pass. Implement D13 durable native mapping and remaining launch-path acceptance. |
| 2026-12-20 | T3 attempt 7: private durable store with separate keys, lock/atomic updates and stale-write markers; 2 focused tests pass. Integrate launcher lookup/classification/clean save and recorder acceptance. |
| 2026-12-20 | T3 attempt 8: store generation reservation test passes. Late proxy-profile account selection complicates native store identity; require explicit config dir when store remains ambiguous, emit actual store in resume command, and resolve before server contact. |
| 2026-12-20 | T3 attempt 9: launcher pre-routing lookup and clean exit save implemented; compile, classification and 6 transport tests pass. Need recorder proof of clean resumes, native store/ID separation, direct/member resumes and reversal. |
| 2026-12-20 | T3 attempt 10: 7 pass/1 fail, OpenCode native ID missing. Triage confirmed spawn precedes restore write, allowing early callback to discard ID; hold existing per-session record lock across spawn and creation, release before waiting for child. |
| 2026-12-20 | T3 attempt 11: restore lock spans spawn and record creation; OpenCode failing test passes, full existing acceptance 10/10. Reverse and store checks added. Complete changed config/flag, store/ID and direct/member recorder proof. |
| 2026-12-20 | T3 attempt 12: plan mode prevented edits/checks; operator resumed execution. T3 attempt 13: added config/flag and native store/ID cases, 9 pass/2 fail due fixture config path; path corrected unverified. Complete direct/member recorder cases then verify. |
| 2026-12-21 | P1: BLOCKED: Trust conflict: first_party::is_first_party (first_party.rs:84-96) pins SESSION_FILES/WORK_UNITS/IDLE/hook_owner rights to compiled-in digests from marketplace_pin::builtin(); independently updated compatible WASM plugins lose those rights without a zygo release. |
| 2026-12-21 | completion review: a0ee2826 |
