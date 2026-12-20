# Portable agent capabilities

## Intent and scope

Let a person use zygo's local tools without sending the client's model requests through zygo. Let a repository select content for those tools without choosing how its contributors connect to a model. Deliver both changes in one program for 1.3.0.

**Authority (operator, 2026-12-20; program decisions):** Local-only mode for all supported clients (D2), including Antigravity as the new local-only client; delivery tag `v1.3.0` (D3); repository plugin selection only (D4); explicit repository opt-in for sizing, with zygo selecting dumplings and no default (D5). The exact operator replies are in `decisions.md`. Author's calls: keep the selected style active in the main conversation at startup, resume and after compaction; preserve coding instructions and existing plugin approvals. The configuration scope rule in `CLAUDE.md` applies. This design adds no work approval, sizing requirement or cost rule.

**Non-goals:** A Codex client (the Codex provider stays), an AGY proxy or provider, changes to team-server routing, a new marketplace or trust system, and identical feature grades for different clients. *Local-only* describes zygo's part in model transport. It does not mean that the client runs a model offline.

## Launch and resume

| Client command | No transport selected | Other supported choice |
|---|---|---|
| `zygo claude` | `proxy` | `local-only` |
| `zygo opencode` | `proxy` | `local-only` |
| `zygo agy` (Antigravity CLI) | `local-only` | None. A resolved `proxy` selection is an error before the child starts. |

Expose `--transport proxy\|local-only` on launch. Resolve once per launch or resume, from lowest to highest: client default, team and user config (`[user] transport`), named team or user profile (`transport`), operator-configured loadout pane (`transport`), launch flag, session override. `zygo transport <value>` records the choice for that session's **next** start or resume and says so; the running client does not switch. Neither `.zygo.toml` nor a repository profile or pane may supply transport. `zygo config check` rejects bad values. At launch, warn once for a malformed config value and use the next valid layer, per the scope rule. Reject a bad flag or session command. Never retry a valid but unsupported or failed transport on the other path. Resolve local-only before any remote team-config lookup; it does not contact a configured server. A launch that explicitly requests both a server and local-only reports the conflicting choices before starting the client.

Today every launch requests a proxy grant, and the session directory carries a proxy URL and token. Keep that contract for `proxy`. For `local-only`, allocate a local session identity and directory **without** requesting a grant, starting or contacting a proxy, or writing a zygo routing URL, key helper or proxy token. Keep local callbacks bound to that session. On resume, rebuild the client configuration for the resolved transport; do not reuse a stale proxy endpoint or credential. Leave native model, provider, endpoint and authentication choices alone. Do not remove the user's own provider settings. The existing AGY terms decision (Antigravity assessment, terms §§6(a)–(b)) still applies: use the native client, not a relay; do not read login stores or scrape credentials.

`zygo status` and `zygo status --json` identify the active transport. Local-only is a normal state, not “proxy down.” Report session, client and known local state; omit unavailable request counts, spend, tokens and quota rather than printing zero or estimating them. A failed proxy session still reports a proxy error. No proxy routing, metering, model-traffic redaction or request-stage plugins are promised on the native path.

### Local features follow the client, not the provider

| Feature | What makes it available in local-only |
|---|---|
| Tools and results | Register the session's local Model Context Protocol (MCP) server through the client's native config. Keep existing tool selection and rights. Result search/readback needs the local store; automatic capture also needs a proven tool-result event. |
| Work and workspace | Work tools use the local session identity and work store. Workspace tools also use actual workspace membership and existing feature settings. Neither needs a proxy grant. |
| Hooks and status line | Map each callback to a native event with the required timing and session identity. Render only known fields. A status command does not prove a native status line. |
| Mail | Reading and sending need the local mailbox and member identity. Automatic delivery at a turn boundary and waking an idle member each need their own native event or operation. Listing the mail tool proves neither. |

AGY 1.6.1 is installed; its status line and MCP configuration are documented. That is not a live integration result. Record versioned live examples for isolated per-session configuration, launch/resume/exit identity (including two simultaneous sessions), an MCP tool call, status-line invocation, and the lifecycle events used for style or mail. Show that one session cannot pick up the other's callbacks and that user-wide settings stay unchanged. Grade each capability from that evidence, not from the older projected assessment. If a native event cannot be demonstrated, name the unverified behavior; do not substitute a proxy, a global config edit or a claimed pass. If this prevents a required behavior such as style retention, the requirement remains unmet.

## Repository content and output style

Read `.zygo.toml` from the default branch, as today. Its allowlist currently recognizes singular `[plugin]`, not the plural selection table. Keep the singular table's meaning. Admit `[plugins] enable` and `disable` lists of `<marketplace>:<plugin>` IDs, and the content selectors below. A repository may name an entry from a configured marketplace; it cannot add a marketplace, URL, path, pin, credential, approval or transport. Check unknown names, report their source and do not fetch from a source supplied by the repository. Repository profiles retain their existing restricted shape.

Apply repository choices at the repository layer, above team/user lists and below the selected profile and pane. Use the existing plugin selection rules, including disable within a layer, exact profile selection and required plugins. Selection is not delivery: use the same source resolution, pin, approval and session snapshot as a user selection. A selected plugin awaiting approval contributes **no** code, style or size definition. Keep the existing interactive approval and non-interactive diagnostic.

Resolve one `output_style` using the existing `output-styles/` Markdown format and qualified selector (`<marketplace>:<plugin>[:<style>]`). With no selection, use `zygo:structured-dialog` only when delivered with an eligible single style. `none` selects no style without disabling its plugin. Keep the existing forced-style exclusion and missing-style diagnostics. Retain `[plugins] output_style` and profile settings; accept repository selection, `[user] output_style`, pane `output_style`, `--output-style` and `zygo output-style` as scoped choices. At the same user layer the explicit `[user]` key wins over its older `[plugins]` spelling. Resolve for the session at launch/resume.

Keep Claude's native named style and retain its coding instructions in the session copy. For OpenCode and AGY, add the selected body to native **main-conversation** instructions, alongside coding and project instructions, never instead of them. OpenCode's context hook currently checks for the zygo provider: keep request-routing logic provider-specific, but not this local context operation. Use one style source per client. On startup, resume and after context compaction (replacement of earlier conversation by a summary), retain an existing active copy or restore it if absent. Do not append again on every event, inject into subagents, or count a file on disk as an active style.

## Optional work sizing

A delivered plugin can publish `work-sizes/<name>.md`. The shared interface is data: a qualified definition ID (`<marketplace>:<plugin>:<name>`), a name, display symbol, scale and Markdown body explaining the unit. No executable sizing hook. For example, zygo's repository selects `[plugins] work_size = "zygo:zygo:dumpling"`; the delivered definition uses the existing project sizing text and scale. Merely installing the plugin selects nothing. A repository with no explicit selector gets no sizing instruction, tag request or total. In an opted-in repository, `[user]`/profile/pane `work_size`, `--work-size` and `zygo work-size` use normal scoped precedence (including repository above user); `none` turns sizing off. These overrides cannot opt another repository in. Unknown or undelivered definitions supply no instructions. Expose the resolved body to the work skills, not as a compulsory graph field.

A graph writer may record the definition ID and its unit/scale alongside optional size tags. The reader need not load a plugin to read old work. Sum only compatible tagged values: same definition and unit/scale; leave untagged work uncounted, not zero. Preserve old `N 🥟` tags and their legacy dumpling close total without adding tags or retroactively opting the repository in. Do not combine legacy dumplings with a different definition, even if its symbol matches. External act-lite currently hardcodes dumplings at close. Its writer, reader and close report must agree on this optional data before claiming other units work end to end. Coordinate the compatible act-lite version and marketplace entry used by the release; verify the delivered versions together. No external release is assumed here.

## Test seams and acceptance examples

These are observable checks for delivery, not results from this design stage. Use a recording child for arguments, environment and session files; a recording grant service for transport; separate default-branch and working-tree config fixtures for selection; and a native session for claims about client behavior. Check individual layers and that the winning value reaches the child, not just the config display.

| Command or exercise | Passing observation |
|---|---|
| Launch `zygo claude` and `zygo opencode` with no selection, then each with `--transport local-only`; launch `zygo agy` with each transport. | Defaults match the table. Proxy gets a grant. Each native launch preserves fixture native provider/auth settings, makes zero grant calls and leaves no zygo proxy URL/token. AGY with `proxy` exits nonzero without starting either process. |
| In a proxy session run `zygo transport local-only`, query `zygo status --json`, resume, and query again. | `transport` changes only after resume; no stale routing settings, proxy error or unknown usage fields. A selected but unavailable proxy does not launch a native client. |
| Run `zygo config check`, `zygo config show --layer repository` and `zygo plugins list` against known, unknown and conflicting IDs; launch before and after ordinary approval. | Checking an unknown ID fails. Only default-branch selections apply. Higher profile/pane choices win. A repository transport or source does not take effect. Only approved content that is eligible for delivery appears in the session. |
| On each supported client launch with a fixture style, resume and compact; inspect native main and child context at each event, then repeat with `none`. | Exactly one active style marker in the main context, none in child context; coding instructions remain. `none` gives zero markers. Use native evidence, not intercepted AGY traffic. |
| In two AGY 1.6.1 sessions call a local MCP tool, trigger status and turn callbacks, resume one and exercise addressed mail and idle wake. | Compare recorded session/member IDs, tool replies and events to the capability claims. A mail read alone is not a passing wake check. |
| Run the work skills and act-lite `check`/`close` on disposable graphs: no selector, zygo opt-in, a second unit, mixed units and a legacy graph. | No implicit sizing; selected definition body and unit match; two compatible tags of 3 and 5 total 8; no mixed total. Old graphs still read and close, and an unsized graph needs no new fields. |

## Alternatives rejected

A proxy with an empty token would still change the client's route. A repository-wide transport switch or marketplace declaration would let a content choice change a contributor's connection or trust settings. A second style format or a prompt appended on each turn would diverge from Claude's selector or duplicate instructions. A universal dumpling default would change unrelated repositories and mislabel old totals. Revisit native delivery mechanisms only with versioned evidence for the same observable behavior.

## Relative size and delivery

Standard work. Estimates use `docs/sizing.md`: a dumpling measures relative change, not time. Transport resolution 8 🥟; launch/resume isolation 13 🥟; local status and callbacks 8 🥟; AGY launch and identity 13 🥟 (native isolation premise); AGY tools and mail 13 🥟 (turn/wake premises); repository selection 8 🥟; Claude/OpenCode style retention 13 🥟; AGY style retention 8 🥟 (native context premise); definition selection and zygo opt-in 8 🥟; graph compatibility and external integration 8 🥟; release 3 🥟. Re-rate at planning; split any item above 20 per the project scale.

**Release instruction for the later graph:** Bump the workspace version and lockfile to **1.3.0** in the delivery pull request (PR). Follow the delivery skill's merge gate: release authorization is recorded, not permission to merge without that gate. After the approved PR merges, fetch `main`, obtain the merged PR's commit ID, and verify that commit is on remote `main` and contains version 1.3.0. Verify that the tag is unused locally and remotely, then tag **that commit** `v1.3.0` and push that tag. Do not move an existing release tag. Never tag the work branch or tag before merge. The tag push, not the merge, triggers the release workflow.

Verify the remote tag resolves to the verified commit and the tag-triggered workflow succeeds. Use `gh release view v1.3.0` and `gh release download v1.3.0` in an empty directory: require a published non-prerelease, all six platform binaries (Intel and Arm on Linux, macOS and Windows), `marketplace-pin.toml`, `SHA256SUMS` and `VERSION`. Check that `VERSION` reads `1.3.0`, that `sha256sum -c SHA256SUMS` verifies all six downloaded binaries, and that the pin names the delivered marketplace revision. A local build, a pushed tag or a green PR alone is not a verified release.
