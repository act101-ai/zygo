# Zygo Phase 6 design

**Status:** draft, 2026-12-03. This specification records the operator’s product decisions and proposes the swarm mechanics. It does not assign a release version.

## 1. Intent

The operator should be able to start an approved work graph and return to useful progress. The lead continues when the next action is clear, changes course when an attempt repeats, and brings the operator in when a decision is needed. Independent nodes can run in separate tmux panes. The HUD shows how much subscription capacity remains before the operator starts a long run.

The phase also sharpens two inputs to the agent. Build output keeps the information needed to act, and dependency lookups use the code the project actually resolves.

| Item | First release |
|---|---|
| P6-1 Output shaping | One built-in `cargo build` filter experiment |
| P6-3 Continuation at Stop | Deterministic continuation for an active Claude Code execute run |
| P6-4 Loop detection | Notify by default. At enforce, deny the repeated attempt and give the lead the evidence |
| P6-6 Quota HUD | Remaining seven-day quota on the first HUD line in a Claude Code session in login mode |
| P6-7 Auth providers | Provider kinds (`api-key`, `claude`, `codex`), role pins, `zygo auth`, and the end of `--passthrough`, as in the [auth providers design](2026-12-03-auth-providers-design.md); the `grok` kind is Phase 7 |

P6-3 can ship before P6-4 by treating the loop signal as absent. Swarm (P6-5) and dependency docs (P6-2) moved to Phase 7 (`docs/roadmap/phase-7.md`). P6-6 depends on P6-7. The other items can proceed independently. The first integrated execute and swarm target is Claude Code. Grade each new client-visible capability against the supported clients when it lands, including clients that deliver only part of it. Use the existing [feature-module](2026-12-01-feature-modules-design.md) and [client contracts](2026-11-25-client-model-design.md).

The operator declined the Codex adapter. P6-D8 is about the Codex client adapter. The `codex` provider kind of P6-7 is separate: it lets Claude Code call GPT models on a ChatGPT login. The passthrough probe and the **65%** projection under the current rubric belong to the [Codex conformance assessment](../conformance.md#codex-passthrough-assessment). The existing Responses API proxy work remains available.

Pi remains a candidate for a later phase. Its projected conformance is **83%** through the Zygo gateway and **68%** in direct ChatGPT subscription mode. [Pi conformance assessment](../conformance.md#pi-conformance-assessment)

## 2. Output shaping

Use the existing Zygo shaping pipeline. Its dedup step already collapses runs of at least three identical consecutive nonblank lines to one line followed by `[repeated N times]`. Retain its existing eligibility and text-reuse rules. The first new command filter targets a recognized noisy `cargo build` transcript. [Output shaping design](2026-11-24-output-shaping-design.md)

- Match with Zygo’s existing shell-command parser. Require recognizable build output before applying the filter. Leave uncertain command forms to the existing pipeline.
- Collapse known progress lines such as routine `Compiling` and `Fresh` entries. Keep diagnostics, compiler codes, source excerpts, the exit status when provided, and the final summary. Unmatched lines pass through. A keep rule takes precedence over a strip rule. Any line cap applies only to recognized noise.
- Run once when the tool result arrives. Save the original under the usual result ID before replacing the tool result, and include the ID in the shortened view. On a shaping error, return the original and retain its result ID when storage succeeded. If storage fails, return the original inline. Reading the result ID returns the saved original. Previous tool results remain stable across later requests.

The noisy success fixture must save at least 20% of the bytes in the view Zygo would already send, including the result marker in the new view. A failing-build fixture must preserve the complete diagnostic needed for the next action, even if the saving is zero. Capture an actual failure event on the target client to establish whether its hook can replace that output.

The existing `cargo test`, `pytest` and `go test` shapers carry forward. Consider `npm test` once there is a fixture for an identifiable underlying runner. Revisit a TOML filter format when a second new filter gives concrete evidence about which rules to share.

**Change 2026-12-05 (plugin host design PH§12, PH§6.1, D5, D17; node PH-27).** This feature is the on-request plugin `zygo-cargo-build` (PH§6.1): it is not in the `zygo` binary and not in the default set, and a user adds it with `zygo plugins enable act101:zygo-cargo-build`. It contributes a shaping filter to the core shaping pipeline, which keeps the eligibility rules, the result marker and the store call (PH§6.1, PH§6.3). The dedup step and the `cargo test`, `pytest` and `go test` shapers named above are now filters of the default-set plugin `zygo-shaping`. The text of this section is not rewritten here: its rewrite as a plugin spec against `zygo:host@1` comes first (D17). Where this text says built-in or default, read it as the history text.

## 3. Dependency docs

Moved to Phase 7 (`docs/roadmap/phase-7.md`, P7-3).

## 4. Continuation at Stop

Arm continuation when the operator starts or resumes an execute run. Bind the run to its lead session and graph. A standalone session, a planning session, or an open worker work unit cannot arm it. An armed run can span the interval between nodes when the graph has no `IN-PROGRESS` row.

On normal main-thread Stop, read the graph and relevant node contract. Use the existing work-graph readiness and scheduling rules, including dependency states, work already assigned, the graph’s parallel setting, and conflicting file scopes. Use the latest recorded acceptance outcome only when it belongs to the applicable checkout revision and working-tree state. The hook reads the outcome and leaves check execution to the lead or worker.

| Result | Condition and reason |
|---|---|
| **Fix** | The assigned node’s current acceptance check is missing or failed. Name the node and check, and give the last applicable exit result when available. If there is no applicable result, ask the lead to run the check. |
| **Continue** | Execution has an actionable step. Name the node, its acceptance check and the relevant `execute-work` step. This includes starting a ready node or handing back an accepted node. |
| **Allow** | The run is complete, paused, draining, waiting for a worker or operator, or blocked. Also allow when the hook cannot establish an actionable step, or when it has already nudged the same node in this run. |

Honor an operator interruption or drain request ahead of any automatic continuation. Coordinate with workspace-mail Stop handling so one Stop produces at most one continuation response. The lead stays in its current conversation when the hook blocks. A delegated worker receives the normal separate brief. Format the reason from vetted graph state and recorded outcome fields. Do no model review on the Stop path.

Keep a durable record of the node named by each continuation, scoped to the execute run. Claude Code’s `stop_hook_active` signals that the turn was already continued, but names no node. Use the run record to prevent a second nudge for the same node and to allow an eligible new node its own nudge. A worker pane can be nudged only for its assigned node.

Acceptance runs a graph in which completing A is what makes B ready. After the lead tries to stop, it must start B without operator input or a duplicate assignment. Additional traces cover a stale acceptance result, a repeated stop with no progress, a new node after progress, a stop outside execution, and a drain with unread mail.

**Change 2026-12-05 (plugin host design PH§12, PH§6.1, D5, D17; node PH-27).** This feature is the on-request plugin `zygo-continue` (PH§6.1): it is not in the `zygo` binary and not in the default set, and a user adds it with `zygo plugins enable act101:zygo-continue`. It contributes a hook on the `Stop` event, with the `execute-work` skill as its client part (PH§6.1, PH§6.3). The text of this section is not rewritten here: its rewrite as a plugin spec against `zygo:host@1` comes first (D17). Where this text says built-in or default, read it as the history text.

## 5. Loop detection

Extend work-unit tool-call recording. Scope the detector to the attributed agent and unit attempt. In a short rolling window, fingerprint the tool and normalized input. Use the exit status and result fingerprint when available to distinguish a retry that changes the outcome. Preserve meaningful differences in inputs. Keep fingerprints and safe outcome metadata in detector state. A notification can show the safe command name or check ID and the repeat count. The detector does not add raw tool inputs or outputs to the work log.

An edit or other verified progress in the relevant checkout starts a fresh observation window. A repeated failing check alternating with an uninformative read should still count when there is no progress. Exclude explicit waits and status polls from the first detector. Count and report one event per episode.

Use the existing guard levels. `monitor` records the event. `notify`, the default, also surfaces the evidence. `enforce` denies the next known repeated call before it runs and permits a different action. If attribution or the evidence needed for a denial is missing, observe without denying. Item P6-3 uses an active enforce event to ask the lead to redirect, escalate or hand back. The lead or graph controller owns the verdict and may mark the node `BLOCKED`.

Acceptance pairs repeated tests with intervening edits against a failing test that alternates with the same read. The first trace runs quietly. The second produces one actionable event and, at enforce, the next identical attempt is refused even if the agent never reaches Stop. A different attempt still runs.

**Change 2026-12-05 (plugin host design PH§12, PH§6.1, D5, D17; node PH-27).** This feature is the on-request plugin `zygo-loop` (PH§6.1): it is not in the `zygo` binary and not in the default set, and a user adds it with `zygo plugins enable act101:zygo-loop`. It contributes a guard and a `PostToolUse` hook (PH§6.3). The text of this section is not rewritten here: its rewrite as a plugin spec against `zygo:host@1` comes first (D17). Where this text says built-in or default, read it as the history text.

## 6. Swarm

Moved to Phase 7 (`docs/roadmap/phase-7.md`, P7-1).

## 7. Seven-day quota HUD

Add a default quota segment to line 1 in a Claude Code session in login mode (a role resolves to the `claude` provider, auth providers design A§5.4). Read `rate_limits.seven_day.used_percentage` and `rate_limits.seven_day.resets_at` from the client status-line payload. Display percentage remaining and, when available, time to reset.

`7d ██████░░░░ 60% left · resets in 2d 4h`

The bar drains as quota is used. In a narrow pane, drop the reset countdown first and keep the percentage labeled `left`. Use the existing HUD layout and plain-text fallbacks. An absent or invalid percentage hides the segment. An absent or expired reset time still permits a bar with the supplied percentage. Refresh it with the regular HUD input. The segment adds no polling, local token estimate or quota enforcement.

Acceptance covers 0%, 40% and 100% used, missing inputs, a narrow pane, and absence outside login mode. Record a signed-in Claude Code fixture with the payload fields when verifying the client integration.

**Change 2026-12-05 (plugin host design PH§12, PH§6.1, D5, D17; node PH-27).** This feature is the on-request plugin `zygo-quota` (PH§6.1): it is not in the `zygo` binary and not in the default set, and a user adds it with `zygo plugins enable act101:zygo-quota`. It contributes a HUD segment to the core HUD frame (PH§6.1, PH§6.3). The text of this section is not rewritten here: its rewrite as a plugin spec against `zygo:host@1` comes first (D17). Where this text says built-in or default, read it as the history text.

**Change 2026-12-06 (quota HUD design; node QH-8).** The quota HUD design (`docs/specs/2026-12-03-quota-hud-design.md`) replaces this section. Its Q§5 gives the segments `quota` and `quota.reset`, the data for `claude` and `codex`, the bar and the countdown. Where this section differs, the quota HUD design decides.

## 8. Decisions and proposed details

| ID | Decision | Status |
|---|---|---|
| P6-D1 | Start with a built-in build filter and defer the filter framework until a second use case warrants it. | Operator accepted |
| P6-D2 | Resolve dependency source offline from the caller. Rust first. Team-hosted prose search can follow. | Operator accepted |
| P6-D3 | Gate continuation to an explicit execute run and continue in the lead’s current conversation with deterministic reasons. | Operator accepted |
| P6-D4 | Detect repetition with progress evidence. Notify by default and block a repeated call only at enforce. | Operator accepted |
| P6-D5 | Use one tmux pane per independent scheduled node, one graph writer, workspace recovery and a shared prompt prefix. | Operator direction |
| P6-D6 | Use existing scheduling and keep rules, bind each pane to one assignment, and use the proposed handback and recovery mechanics in §6. Target Claude Code first. | Proposed |
| P6-D7 | Show remaining seven-day quota in the first HUD line in a Claude Code session in login mode. | Operator accepted |
| P6-D8 | Leave Codex out of Phase 6. | Operator decided 2026-12-03 |
| P6-D9 | Use four occurrences of the same failing attempt within eight eligible calls as the first loop threshold. Compare that threshold against the acceptance traces before enabling enforcement in a live run. | Proposed |
| P6-D10 | Keep Pi as a later-phase candidate. | Operator decided 2026-12-03 |
| P6-D11 | Add auth providers (P6-7) to Phase 6. | Operator decided 2026-12-03 |
| P6-D12 | Move swarm (P6-5), the `grok` kind and dependency docs (P6-2) to Phase 7. | Operator decided 2026-12-03 |

## 9. Auth providers (P6-7)

The design is `docs/specs/2026-12-03-auth-providers-design.md`, approved 2026-12-03, with its ledger `docs/work/auth-providers/decisions.md`. The `grok` kind (A§5.6a) is Phase 7 (P7-2).

## Changes

- 2026-12-05 (PH-27; plugin host design PH§12, D17): P6§2, P6§4, P6§5 and P6§7 each get a note that the feature is an on-request plugin (`zygo-cargo-build`, `zygo-continue`, `zygo-loop`, `zygo-quota`). The sections are not rewritten (D17).
