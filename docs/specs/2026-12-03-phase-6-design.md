# Zygo Phase 6 design

**Status:** draft, 2026-12-03. This specification records the operator’s product decisions and proposes the swarm mechanics. It does not assign a release version.

## 1. Intent

The operator should be able to start an approved work graph and return to useful progress. The lead continues when the next action is clear, changes course when an attempt repeats, and brings the operator in when a decision is needed. Independent nodes can run in separate tmux panes. The HUD shows how much subscription capacity remains before the operator starts a long run.

The phase also sharpens two inputs to the agent. Build output keeps the information needed to act, and dependency lookups use the code the project actually resolves.

| Item | First release |
|---|---|
| P6-1 Output shaping | One built-in `cargo build` filter experiment |
| P6-2 Dependency docs | Offline, caller-aware Rust dependency lookup |
| P6-3 Continuation at Stop | Deterministic continuation for an active Claude Code execute run |
| P6-4 Loop detection | Notify by default. At enforce, deny the repeated attempt and give the lead the evidence |
| P6-5 Swarm | A controller and one Claude Code pane per scheduled node in that node’s worktree |
| P6-6 Quota HUD | Remaining seven-day quota on the first HUD line in Claude Code passthrough |

P6-5 depends on P6-3 and P6-4. P6-3 can ship before P6-4 by treating the loop signal as absent. The other items can proceed independently. The first integrated execute and swarm target is Claude Code. Grade each new client-visible capability against the supported clients when it lands, including clients that deliver only part of it. Use the existing [feature-module](2026-12-01-feature-modules-design.md) and [client contracts](2026-11-25-client-model-design.md).

The operator declined the Codex adapter. The passthrough probe and the **65%** projection under the current rubric belong to the [Codex conformance assessment](../conformance.md#codex-passthrough-assessment). The existing Responses API proxy work remains available.

Pi remains a candidate for a later phase. Its projected conformance is **83%** through the Zygo gateway and **68%** in direct ChatGPT subscription mode. [Pi conformance assessment](../conformance.md#pi-conformance-assessment)

## 2. Output shaping

Use the existing Zygo shaping pipeline. Its dedup step already collapses runs of at least three identical consecutive nonblank lines to one line followed by `[repeated N times]`. Retain its existing eligibility and text-reuse rules. The first new command filter targets a recognized noisy `cargo build` transcript. [Output shaping design](2026-11-24-output-shaping-design.md)

- Match with Zygo’s existing shell-command parser. Require recognizable build output before applying the filter. Leave uncertain command forms to the existing pipeline.
- Collapse known progress lines such as routine `Compiling` and `Fresh` entries. Keep diagnostics, compiler codes, source excerpts, the exit status when provided, and the final summary. Unmatched lines pass through. A keep rule takes precedence over a strip rule. Any line cap applies only to recognized noise.
- Run once when the tool result arrives. Save the original under the usual result ID before replacing the tool result, and include the ID in the shortened view. On a shaping error, return the original and retain its result ID when storage succeeded. If storage fails, return the original inline. Reading the result ID returns the saved original. Previous tool results remain stable across later requests.

The noisy success fixture must save at least 20% of the bytes in the view Zygo would already send, including the result marker in the new view. A failing-build fixture must preserve the complete diagnostic needed for the next action, even if the saving is zero. Capture an actual failure event on the target client to establish whether its hook can replace that output.

The existing `cargo test`, `pytest` and `go test` shapers carry forward. Consider `npm test` once there is a fixture for an identifiable underlying runner. Revisit a TOML filter format when a second new filter gives concrete evidence about which rules to share.

## 3. Dependency docs

The lookup takes the calling file and a dependency name or alias as input. It identifies the caller’s package and dependency edge, resolves that edge against its lockfile, and returns the package identity, version, source and local path. For path or patched dependencies, report the actual local source and its provenance. The same package name and version can refer to different sources. Use package identity and source as well as version to distinguish them.

The first resolver covers Rust. Use the workspace’s Cargo resolution in offline, locked mode and locate an already available registry, Git or path source. Resolve from the caller’s package, including renamed dependencies. If the caller, resolution or source is unavailable, ambiguous or inconsistent, report the specific condition. The lookup can run with network access denied. It never installs a package or refreshes the lockfile.

Give the path to the session’s existing navigation tools for definitions, symbols and outlines. Verify that they can open a resolved dependency path outside the repository under the client’s normal permissions. Search bundled README files, examples and doc comments for prose. Cite the resolved version and source path in the answer so the operator can verify it.

Acceptance uses an offline fixture with two workspace packages that depend on different versions of the same crate. Each caller must reach its own definition. Cover a renamed or patched dependency and a missing local source. Node and Python are follow-on resolvers with the same caller-aware contract. Node resolves from the importing package and its installation. Python resolves from the selected environment and its lock data.

Local lookup sends no documentation query to a third-party service. Excerpts used by the agent enter its model context and follow the session’s model route. For teams that need more prose, Grounded Docs is an optional follow-on deployment. Start with company-hosted full-text search, telemetry disabled, and documentation indexed from an identified release tag or versioned URL. If embeddings are later enabled, configure them through the team’s approved gateway. An offline miss has no automatic hosted fallback. [Grounded Docs](https://github.com/arabold/docs-mcp-server#features)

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

## 5. Loop detection

Extend work-unit tool-call recording. Scope the detector to the attributed agent and unit attempt. In a short rolling window, fingerprint the tool and normalized input. Use the exit status and result fingerprint when available to distinguish a retry that changes the outcome. Preserve meaningful differences in inputs. Keep fingerprints and safe outcome metadata in detector state. A notification can show the safe command name or check ID and the repeat count. The detector does not add raw tool inputs or outputs to the work log.

An edit or other verified progress in the relevant checkout starts a fresh observation window. A repeated failing check alternating with an uninformative read should still count when there is no progress. Exclude explicit waits and status polls from the first detector. Count and report one event per episode.

Use the existing guard levels. `monitor` records the event. `notify`, the default, also surfaces the evidence. `enforce` denies the next known repeated call before it runs and permits a different action. If attribution or the evidence needed for a denial is missing, observe without denying. Item P6-3 uses an active enforce event to ask the lead to redirect, escalate or hand back. The lead or graph controller owns the verdict and may mark the node `BLOCKED`.

Acceptance pairs repeated tests with intervening edits against a failing test that alternates with the same read. The first trace runs quietly. The second produces one actionable event and, at enforce, the next identical attempt is refused even if the agent never reaches Stop. A different attempt still runs.

## 6. Swarm

`zygo swarm <program>` starts or reattaches to an execute run of the named graph in the repository’s tmux workspace. It selects independent nodes using the same graph scheduler as P6-3. For each selected node, the controller uses the normal `execute-work` planning and checkout preparation, records the assignment, and starts a `zygo claude` pane in the node’s `<work-branch>--<id>` worktree. Each pane leads one node and may delegate within its own conversation. It stops taking work when that node is handed back. [Execute-work skill](../../fixtures/act101-marketplace/tree/plugin-act-lite/skills/execute-work/SKILL.md)

### Controller and handback

- The graph controller is the sole writer of `graph.md` during the run. It claims controller ownership for the repository and program before reserving nodes. A second invocation attaches or reports the active run. It cannot create a second controller or schedule the same node twice.
- Persist an assignment before starting its pane. Bind it to the graph run, node, attempt, checkout and stable workspace member identity. Reconcile the assignment and live member before retrying a partial launch or restore. A stale or duplicate handback cannot free another assignment or advance the graph.
- The pane reports the outcome for its assigned checkout with the revision, acceptance result and verification evidence through the existing work-unit and workspace facilities. The controller verifies that the handback matches the current assignment and follows `execute-work` keep, retry and block rules. Acceptance and verification still run at the points required by the existing keep path. A pane’s success report alone cannot complete a row. The controller applies terminal graph state and schedules work unlocked by a kept node.
- The controller distinguishes waiting for a live pane from work requiring an operator decision. P6-3 keeps a pane moving on its assigned node, and P6-4 interrupts a repeated attempt. The swarm reports remaining blocked nodes when there is no further schedulable work.

### Workspace and cache

Reuse Zygo’s drain, snapshot and restore through the existing `zygo down` and `zygo up` lifecycle. Drain stops new assignments, waits for active turns and workers under the workspace’s existing rules, and retains the graph and assignment state. Restore matches each unfinished node to its saved worktree and conversation. If a saved node cannot be resumed or its checkout is missing, show the problem and preserve the assignment for the controller to resolve. A restart must not silently run a second copy. [Workspace design](2026-11-20-workspaces-design.md)

Panes in the same swarm use one pinned launch bundle. Put the node brief, node ID and worktree details in the initial user message. Keep reusable system instructions and tool schemas byte-identical across panes. Client-injected worktree or repository context can shorten the actually reusable prefix, so verify the serialized requests with a test provider. On a real gateway run, report cache reads for an eligible same-provider, same-model pair of panes. Cache reuse also depends on the upstream’s cache scope and policy.

Acceptance runs A and B concurrently in separate worktrees while C waits on A. Completing A unlocks C. The controller alone advances the graph. A second invocation creates no duplicate. Stop and restore the workspace mid-run and verify that each pane resumes its assigned conversation. Also exercise an overlapping file scope, a stale handback and an enforced loop in a single pane.

## 7. Seven-day quota HUD

Add a default quota segment to line 1 in Claude Code subscription passthrough. Read `rate_limits.seven_day.used_percentage` and `rate_limits.seven_day.resets_at` from the client status-line payload. Display percentage remaining and, when available, time to reset.

`7d ██████░░░░ 60% left · resets in 2d 4h`

The bar drains as quota is used. In a narrow pane, drop the reset countdown first and keep the percentage labeled `left`. Use the existing HUD layout and plain-text fallbacks. An absent or invalid percentage hides the segment. An absent or expired reset time still permits a bar with the supplied percentage. Refresh it with the regular HUD input. The segment adds no polling, local token estimate or quota enforcement.

Acceptance covers 0%, 40% and 100% used, missing inputs, a narrow pane, and absence outside passthrough. Record a signed-in Claude Code fixture with the payload fields when verifying the client integration.

## 8. Decisions and proposed details

| ID | Decision | Status |
|---|---|---|
| P6-D1 | Start with a built-in build filter and defer the filter framework until a second use case warrants it. | Operator accepted |
| P6-D2 | Resolve dependency source offline from the caller. Rust first. Team-hosted prose search can follow. | Operator accepted |
| P6-D3 | Gate continuation to an explicit execute run and continue in the lead’s current conversation with deterministic reasons. | Operator accepted |
| P6-D4 | Detect repetition with progress evidence. Notify by default and block a repeated call only at enforce. | Operator accepted |
| P6-D5 | Use one tmux pane per independent scheduled node, one graph writer, workspace recovery and a shared prompt prefix. | Operator direction |
| P6-D6 | Use existing scheduling and keep rules, bind each pane to one assignment, and use the proposed handback and recovery mechanics in §6. Target Claude Code first. | Proposed |
| P6-D7 | Show remaining seven-day quota in the first HUD line in Claude Code passthrough. | Operator accepted |
| P6-D8 | Leave Codex out of Phase 6. | Operator decided 2026-12-03 |
| P6-D9 | Use four occurrences of the same failing attempt within eight eligible calls as the first loop threshold. Compare that threshold against the acceptance traces before enabling enforcement in a live run. | Proposed |
| P6-D10 | Keep Pi as a later-phase candidate. | Operator decided 2026-12-03 |
