## Pi conformance assessment

On 2026-12-03 the operator kept Pi as a candidate for a later phase. Phase 6 has no Pi adapter work. This assessment uses Pi 1.7.0 and the 27-capability Zygo rubric at commit `a6cfb8ef`. The scores project what a Zygo adapter could deliver based on Pi’s documentation and source. No live Pi probe was run. [Pi 1.7.0 release](https://github.com/earendil-works/pi/releases/tag/v1.7.0)

| Projected scenario | Total | Core | Standard | Extra | Criteria met / applicable | Release bar |
|---|---:|---:|---:|---:|---:|---|
| Through the Zygo gateway | **83%** | 93% | 77% | 66% | 67 / 82 | Below bar |
| Gateway with both remaining transport criteria met | **86%** | 100% | 77% | 66% | 69 / 82 | Meets bar |
| Direct ChatGPT subscription | **68%** | 75% | 60% | 65% | 56 / 82 | Below bar |
| Direct subscription with the two Claude passthrough authentication carve-outs | **71%** | 81% | 60% | 65% | 58 / 82 | Below bar |

The projection applies the existing 3:2:1 tier weights and rounds down at the end. The gateway scenario assumes a Zygo-owned extension and worker dispatcher. It credits gateway routing and attribution, isolated config, MCP, session context, environment hygiene, version reporting and adapter tests. Its two remaining core criteria require disabling Pi’s native login and provider selection (A-1.3) and proving the credential helper across Linux, macOS and Windows (A-1.4). Pi supports custom provider endpoints, headers and command-based credentials. The gateway result depends on verifying the actual request path, including model changes and resume. [Pi model configuration](https://docs.pi.dev/latest/models#configure-a-compatible-endpoint)

Direct mode uses Pi’s documented ChatGPT sign-in. Compared with the gateway projection, it loses credit for proxy routing, the credential helper, all four request-attribution headers, the Zygo role list and default role, worker model routing, model profiles and the session savings HUD field. The authentication carve-out scenario adds A-1.2 and A-1.3. Routing and attribution still fall short. [Pi subscriptions](https://docs.pi.dev/latest/subscriptions)

| Tier | Gateway projection |
|---|---|
| Core, 18/20 | A-1.1 and A-1.2. All of A-2, A-5, A-6, A-8, A-10, A-13 and A-21. |
| Standard, 34/43 | A-3.1–2, A-4.2, A-7.1 and A-7.5–8, A-11.1, A-16.1 and A-20.1. All of A-12, A-14, A-15, A-19 and WA-1–3. |
| Extra, 15/19 | All of A-9’s applicable criteria, A-22, A-23 and WA-4. |

The two inapplicable criteria are built-in web-fetch shaping (A-7.4) and portability of a shell status command (A-9.6), because the projection uses Pi’s in-process footer. Uncredited work includes the built-in worker mapping, model aliases, full plugin translation, file-read and search shaping, per-role turn caps, live compaction control, model-triggered compaction and Zygo’s compaction instructions.

- **Shaping and lifecycle.** Pi can replace a tool result before it reaches the model. Bash supplies an exit code and provides a saved-output path when needed. `agent_before_settle` supports same-session continuation and skips aborted runs. `agent_settled` signals final idle. These APIs support a future port of result shaping, the continuation judge and loop detection. [Pi extension API](https://docs.pi.dev/latest/extensions) · [Pi 1.7.0 Bash source](https://github.com/earendil-works/pi/blob/v1.7.0/packages/coding-agent/src/core/tools/bash.ts)
- **Worker ownership.** Pi’s upstream subagent example launches separate Pi processes. The projection assumes Zygo assigns worker IDs and role tools, records handbacks and waits for workers during drain. Pi has no built-in OS sandbox. Its tool list and Zygo’s lead guard provide workflow controls. [Pi subagent example](https://github.com/earendil-works/pi/tree/v1.7.0/packages/coding-agent/examples/extensions/subagent) · [Pi security model](https://docs.pi.dev/latest/security)
- **HUD and local tools.** Pi supports a custom footer and stdio MCP. The seven-day quota bar depends on usage and reset data from the chosen subscription transport. The projection assigns no quota credit. [Pi footer API](https://docs.pi.dev/latest/extensions#widgets-status-and-footer) · [Pi MCP](https://docs.pi.dev/latest/mcp)
