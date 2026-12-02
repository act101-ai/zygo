# zygo status line HUD — design

**Status:** approved by the operator 2026-11-21
**Date:** 2026-11-21
**Base spec:** `docs/specs/2026-11-18-zygo-design.md`.
**Related:** `docs/specs/2026-11-20-workspaces-design.md` (phase 2, workspaces).

**Citation rule.** A bare `§n` is a section of the base spec. `WS§n` is a section of the workspaces design (that document calls its own sections `W§n`; `WS§n` here and `W§n` there are the same section). Its decision ids are cited as `WS AUn` and its constraint ids by their own names (`W-C4`). `H§n` is a section of this document. `SL§n` is a section of the status line design `docs/specs/2026-11-30-status-line-design.md`, and `SL-Dn` is one of its decisions. This document changes the base spec only where H§9 says so.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author of this document made the decision; the operator can change it before approval. Code references are `file:line` at commit `48f9583` (the later commit `20cfbbe` changes documents only).

---

## 1. Intent

The zygo status line today is one plain text line (`crates/zygo-hooks/src/statusline.rs:121-141`):

```
▌▌▌ zygo ◇ branch:main ◇ - ◇ ctx -/777k ◇ compact 777k ◇ cache - ◇ trimmed 0
```

(live capture: `fixtures/claude-code/live/p-n28-1-pane.txt:17`; the capture has no stripe because it is older than the stripe.)

The line has four problems:

1. `trimmed` shows bytes. The user thinks in tokens.
2. The second ctx number is §10.2.1 `effective` (`SessionState::status` in `crates/zygo-proxy/src/session.rs`). `effective_for` (`crates/zygo-proxy/src/window.rs`) returns `None`, and the line prints `-`, in two cases: the model has no `context_window`; or there is no soft threshold (no numeric override and no `soft_context_window`, or the override is `off`) and no safety window (the safety window exists only when the agent's assumed window is larger than the model window). This is the usual case: the built-in catalog sets no `soft_context_window` (`crates/zygo-config/data/catalog.toml`), so with no override and no safety window the user sees `-` and not the model window.
3. The work item prints as `source:id` text (`launcher.rs:230`). `branch:main` is noisy.
4. The line shows no model, no token totals, no spend, no git state and no worktree.

This document replaces the line with a HUD (heads-up display) of two lines (SL§6.2). Line 1 holds the segments of H§6.2. Line 2 holds the plan report of SL§6.8, and it prints only when it has content. The verbose style is removed (SL§6.2). The HUD shows what the session costs and how full its context is, with color and icons.

## 2. Goals

- **H-G1** One look at the HUD tells the user: the work item and worktree, the served model, the profile, the context use against the model window and the compaction threshold, the session tokens, the session spend, the cache share and the trimmed tokens.
- **H-G2** Spend is a list-price estimate that stays correct when a role routes to a provider other than Anthropic. zygo computes it from its own usage and catalog list prices, not from Claude Code's numbers.
- **H-G3** The HUD never breaks the agent (C6) and finishes within the 3 s deadline.
- **H-G4** The HUD reads well with and without a Nerd Font, with and without color, on Linux, macOS and Windows.
- **H-G5** One config table (`[statusline]`) and one session verb (`zygo statusline`) hold the status line settings (SL§6.5).

## 3. Non-goals

- **A format string.** SL-D1 replaces the earlier non-goal "user-customizable segments" (OP4): line 1 has a layout config (SL§6.3 to SL§6.5). The logo and the stripe stay fixed. A format string, a named preset and a custom glyph stay non-goals (SL§3).
- **Budgets, limits, alerts.** Spend is display only. zygo never refuses, warns or throttles on spend. This keeps §3 ("Quotas, budgets, cost tiers, credits, boosters, spend limits") a non-goal **(operator, OP5)**.
- **Claude Code's `cost` field.** The HUD never shows the `cost` value from the status line stdin. Claude Code prices every request as an Anthropic model, which is wrong when a role routes to another provider **(operator, OP5)**.
- **Per-person or per-team spend reports.** The HUD shows one session only.
- **OpenCode.** zygo sets no OpenCode status surface. The conformance row meets A-9 ("Status", §8.1: "on the agent's status surface, else `zygo status`") through the CLI (the A-9.1 to A-9.5 grades, all met, and the A-9 cell `https://opencode.ai/docs/cli/` in `docs/conformance/opencode.toml`). That OpenCode 1.18.16 has no command status line is an assumption (PH13). So no zygo surface shows a HUD in an OpenCode session; the HUD is Claude Code only, as today. The `zygo statusline` verb works the same in an OpenCode session as in a Claude Code session **(operator, 2026-11-21)**: a session form stores the setting in `overrides.json` and gives the same reply, `--save` also writes user config, and the form with no argument prints the settings and their source. The verb does not read `ZYGO_AGENT` (H§8). *(Note 2026-12-02, SL-18: the OpenCode A-9 cell is partial: A-9.10, the user's line 1 layout, icons and colors, is not met, because zygo writes no status surface for OpenCode.)*
- **A change to the usage store schema (§14).** The HUD adds no column.

## 4. Constraints

- **H-C1** The base constraints C1-C10 (§4) apply.
- **H-C2** The whole hook run has a 3 s deadline (`statusline.rs:15-16`, §17).
- **H-C3** C6: on any internal error the hook prints nothing that changes a decision, writes one line to stderr and exits 0. `guarded` does this today (`crates/zygo-core/src/hook.rs:76-92`).
- **H-C4** C7 and the §17.1 note (N28): the status line reaches only the user, so it may show the window and the compaction threshold. `zygo status` and `zygo help` run in the agent's shell must still hide the window number (`crates/zygo/src/cmd/status.rs:51-53`). The HUD changes nothing in that rule. Live check P-N28-1 verified that the status line text is in no upstream request (`docs/live-checks.md`, Results row P-N28-1). Residual risk (author, accepted): the agent can run `zygo hook statusline` in its own shell (it has `ZYGO_SESSION_DIR`) or read the cache files in the session directory, and so learn the window and the threshold. C7 forbids zygo to tell the agent; it does not stop an agent that looks. To keep the exposure small, the cache file holds only the numbers that rendering needs (H§7.7), not the named window fields of the status reply. Residual limit: those numbers still include the printed window, the `⇣` value and the bar denominator, so an agent that reads the cache can still infer the compaction point.
- **H-C5** Serve mode: provider names and prices never leave the server (§7.2 "Team config"; §14 N16 note; `crates/zygo-proxy/src/routes.rs:160-162`, `:187`).
- **H-C6** Every string from outside zygo's own code (work item, profile, model, effort, branch, worktree name, serve host, stdin values) goes through `zygo_core::esc` (`crates/zygo-core/src/text.rs:4-18`) before it is printed. The HUD prints no team label and no error text; a failure shows only a fixed marker (`offline`, `suspended`, `ended`).

## 5. Glossary

| Term | Meaning |
|---|---|
| HUD | The status line that this document defines. |
| Segment | One item of the HUD, for example `ctx 196k/1m ▰▱▱▱▱`. |
| Line 1, line 2 | The two output rows of the HUD (SL§5). Line 1 holds the segments of H§6.2. Line 2 holds the plan report (SL§6.8). |
| Stripe | The three half-block mark `▌▌▌` (U+258C; red, yellow, cyan) that starts each HUD line (`statusline.rs:53-57`). |
| Logo | `𝘇𝘆𝗴𝗼` (Mathematical Sans-Serif Bold small z, y, g, o) after the stripe; on line 2 its reflection `zʎƃo`. |
| Model window | `facts.context_window` of the catalog model (`crates/zygo-config/data/catalog.toml:8`). |
| Threshold | The status field `threshold` (H§7.2): the soft or override compaction point, clamped by the safety window. `⇣` shows it (AU28). |
| Effective window | §10.2.1 `effective`, the status field `effective_window` (`SessionState::status` in `crates/zygo-proxy/src/session.rs`, AU29): the threshold, else the safety window. The bar and the percent segment use it as their denominator (AU17). |
| Spend | Session tokens × catalog list price, summed by the proxy (H§7.3). |
| Notional spend | Spend that is a comparison only, shown with `≈`: on a subscription login (passthrough, §12), where the user pays no per-token price; and in a team session, where the team server prices the tokens with the public list prices of the built-in catalog compiled into its binary, not with the team's own prices (AU14). |
| Linked worktree | A git worktree that is not the main worktree: its git dir differs from the common git dir. |
| Estimated tokens | `ceil(bytes ÷ 4)`, the same rule as the proxy's `count_tokens` estimate (both estimates in `run`, `crates/zygo-proxy/src/forward.rs`). |

## 6. Decided approach

### 6.1 Decisions

| Id | Decision | Mark |
|---|---|---|
| OP1 | The trimmed segment shows estimated tokens (bytes ÷ 4), not bytes. One shared constant serves the HUD and the proxy estimate. | operator |
| OP2 | ctx shows `used/window`. With no threshold, the second number is the model window (`ctx 196k/1m`). With a threshold, the HUD also shows it (`⇣600k`). The HUD never prints `-` for the window when the model window is known. | operator |
| OP3 | The work item has no `branch:` text label. A branch shows as `<branch icon> main` in bold blue. Other sources keep a short marker: `#123` for GitHub, `◆ program/node` for a work graph, the bead id for Beads. | operator |
| OP4 | Replaced by SL-D1 (operator, 2026-11-25): line 1 has a layout config (SL§6.3 to SL§6.5). The logo and the stripe stay fixed. | operator |
| OP5 | The HUD shows session tokens in and out and session spend = usage × catalog price per route, computed by the proxy, not Claude Code's stdin `cost`. Display only. On a subscription login the spend is notional and shows as `≈$1.84` (the `≈` dim). | operator |
| OP6 | Nerd Font icons by default; a plain Unicode fallback. | operator |
| OP7 | The style is removed (SL-D1, SL§6.2): the HUD has two lines. `[statusline]` has the keys of SL§6.5 (H§8). | operator |
| OP8 | The segment table and the mockups of H§6.2 and H§6.3 are approved ("perfect"). This document adds the stripe (OP10) and the worktree segment (OP9) to them. | operator |
| OP9 | A worktree segment, shown only when the session cwd is in a linked worktree. It shows only the final directory name of that worktree's top-level path, never the full path. Color: deep amber, 256-color 172 (OP13). | operator |
| OP10 | The stripe leads line 1 and line 2 at the same column, so that it reads as one continuous stripe. | operator |
| OP11 | Logo `𝘇𝘆𝗴𝗼` (U+1D607 U+1D606 U+1D5F4 U+1D5FC, Mathematical Sans-Serif Bold small letters) in bold bright white (SGR `1;97`), right after the stripe on line 1. Line 2 shows its reflection `zʎƃo` (U+007A U+028E U+0183 U+006F) in dim white (SGR `2;37`) under the logo, at the same column. | operator |
| OP12 | The stripe is three half blocks `▌` (U+258C) in red, yellow, cyan (SGR `31`, `33`, `36`), as the current code (`statusline.rs:56`). It leads the compact row and both verbose rows at the same column. *(Note 2026-12-02, SL-2: the styles are removed (SL§6.2); the stripe leads line 1 and line 2 at the same column.)* | operator |
| OP13 | The reference mockups of H§6.3 (the two `printf` commands) are approved. The HUD's text, spacing and SGR codes match them exactly. Consequences: worktree 256-color 172 (16-color fallback 33); ahead `↑N` cyan `36`; model and effort in one magenta span (`opus-4.7 · high`); profile as icon and name in both styles; the window number of `ctx` dim. *(Note 2026-12-02, SL-2: the verbose style is removed (SL§6.2). Line 1 matches the compact `printf` command exactly (SL-G1). Effort is its own magenta segment, not joined to the model, and shows only when the layout holds it (SL§6.1 rule 3).)* | operator |
| OP14 | (2026-11-21) Drop the git dirty count `●N`. The OP13 verbose reference is amended: its `\e[33m●3\e[0m ` run is removed; `↑1` stays cyan. Git runs only `rev-parse` and `rev-list` (H§7.5). | operator |
| AU1 | The style is removed (SL§6.2). `[statusline]` has the keys of SL§6.5. `/zygo:statusline` and `zygo statusline [--save]` show and change the settings (O14, §17.1 one rule; H§8) with the forms of SL§6.5; the files below hold the keys `line1`, `drop`, `icons`, `line2` and `colors`. The session settings are kept in `overrides.json` like other hook-side session settings. A `statusline` value in `overrides.json` that is a string is ignored, and a key with a bad value is ignored alone, and the other overrides of the file stay in effect (SL§6.2); the hook then uses `view.json`, then the default. `--save` outside a session writes user config, which affects sessions launched after it only (a running session reads its settings from `view.json` and `overrides.json`). | author |
| AU2 | Icon set. `ZYGO_NERD_FONT=1` forces the Nerd set; it overrides the `TERM` and Windows rules below. `ZYGO_NERD_FONT=0` forces the plain set. With any other value, or unset, the `[statusline] icons` key applies next when it is `nerd` or `plain` (SL-D7). Else the HUD selects automatically: plain when `TERM` is `linux` or `dumb`, or on Windows (the PH8 and PH10 fallback, applied by default 2026-11-22: `WT_SESSION` and `TERM_PROGRAM` do not select the Nerd set on Windows); else Nerd. `NO_COLOR` removes color only; it does not select plain icons (https://no-color.org defines color only). `zygo doctor` prints an icon test line; its set follows the same rule, with the `icons` key of user config. `ZYGO_NERD_FONT` wins over the `icons` key, because the environment is a fact of one terminal (SL-D7). | author |
| AU3 | Width: the HUD fits each line into an assumed width (H§6.7) and drops low-priority segments first, in the drop order of the layout (SL§6.3). Line 2 is fitted by the width steps of SL§6.8. | author |
| AU4 | Refresh and cache (H§7.7). One cache file holds the status part, the git part, the fetch `outcome`, `retry_at` and the last status latency. One lease file, taken with `create_new`, lets one run at a time fetch and write; the holder writes the whole cache file. A part is fetched again when its `at` is 30 s old or more and `retry_at` has passed. With a status part 90 s old or less, the status fetch waits `clamp(1.5 × last latency, 1 s, deadline)`; otherwise it gets the full deadline. The hook prints, then exits; a result that is not in by the print is lost. The trimmed count is not cached: one indexed query per call (`Store::bytes_trimmed`, H§7.4). The stdin values, the session view, `overrides.json`, the workspace phase and the mail directory `mail/<pane key>/new/` (M§9a) are read fresh on each call; for a passthrough switch only, the config (the catalog of AU10) is read fresh too and never cached. The cache holds data, not a rendered line. | author |
| AU5 | Spend is computed in the proxy, per request, by one price function (`Prices::cost`, H§7.3) that also writes the usage row's `estimated_usd`. The function applies a long-context price tier when the catalog row has one. The session keeps running sums. The status reply carries them (H§7.2). | author |
| AU6 | Git: one bounded worker in the session cwd, in parallel with the status fetch, after the stdin parse (AU24). It runs two commands that run no repository-configured program: `git rev-parse` (worktree, branch) and `git rev-list --left-right --count` (ahead/behind against the upstream) (H§7.5). Every HUD git call has `GIT_NO_LAZY_FETCH=1` (a partial clone could otherwise fetch missing commits through `remote.<n>.uploadpack`), `GIT_OPTIONAL_LOCKS=0` and `GIT_TERMINAL_PROMPT=0`. `rev-parse` has its own 150 ms budget, so the worktree and the branch show when `rev-list` is slow; the worker has 400 ms in all. A timeout counts as a failed try. The worktree segment uses the worktree result; the optional segment `git` (SL§6.1) shows the ahead/behind marks. | author |
| AU7 | ctx bar: 5 cells. Each segment has one text form (SL§6.1 rule 5). The percent is the optional segment `percent` (SL§6.1). The bar and the percent need both `used` and a known model window: with `used` unknown the segment is `ctx -/1m`; with the window unknown it is `ctx 196k/-`; in both cases there is no bar and no percent. A numeric `⇣<n>` also needs the known window (it shows only when below it); `⇣off` does not (AU28). | author |
| AU8 | Line start: stripe, one space, logo on line 1 or reflection on line 2 (OP11, OP12, SL-D3). With `NO_COLOR` the stripe is omitted on each line (as the 2026-11-20 §17 note says today); the logo and its reflection stay, with no SGR. Plain icon set: the logo is plain `zygo` in SGR `1;97`, and line 2 has four spaces in place of the reflection, so that the next segment keeps its column; `ʎ` and `ƃ` are not in the plain glyph set (H§6.5 rule). With the plain set and color on, the stripe stays (`▌` is in every console font that zygo targets). If PH9 fails, the logo is plain `zygo` in every icon set; the reflection stays. | author |
| AU9 | The segment order (H§6.2), the groups and the drop order (H§6.7) are the defaults of the line 1 layout (SL§6.1, SL§6.3); the user can change them with `line1` and `drop` (SL§6.3). The gaps are fixed, as OP13 shows (SL§6.2): one space after the stripe; after the logo, one space when the first group of the layout shows, two when a later group is first; one space inside a group; two spaces between groups. Default groups: [logo, workspace phase, member name, mail, work item, worktree], [model, profile], [ctx, bar, threshold], [tokens], [spend], [cache], [trimmed], [run time], [stale/offline/suspended/ended], [update]. The logo is not a segment and is in no layout (SL§6.1 rule 7). The optional segments `git`, `effort`, `mode` and `percent` are not in the default layout. `update` is first in the default drop order. No `◇`. Line 2 has the head of SL-D3 and the content of SL§6.8. | author |
| AU10 | The model segment shows the served model from the proxy (H§7.2), except after a model switch in passthrough. The display name drops one leading `claude-`. Outside passthrough, Claude Code's model is a role name (`ANTHROPIC_MODEL` = main role, `crates/zygo-launch/src/client/claude_code/mod.rs:189`; settings `model` and the role picker, `:598`-`:600`), and the hook has no role-to-model map (the map is in the proxy). So the hook never shows the stdin `model`, and after `/model` the segment follows only when the proxy has served a main-loop request with the new role and the status part is fetched again (AU4). This lag is a known limit (author's call, CC-21; H§10). In passthrough, the launch sets no model (`client/claude_code/mod.rs:183`, `:579`), so the stdin `model.id` (H§7.1) is the model id that Claude Code sends. This is a premise: the stdin `model.id` is taken to equal the request `body.model` of each main-loop request. If Claude Code ever sends another model on main-loop requests, for example a fallback model, the served model differs from the stdin id on every run, so the HUD shows a switch on every run, drops the numeric `⇣<n>`, and loads the config on each run (author's call, CC-21 re-plan 2). The hook compares it with the status `model` in the proxy's terms (`PassthroughStage::on_request`, `crates/zygo-proxy/src/passthrough.rs`; `Session::set_main_loop`, `crates/zygo-proxy/src/session.rs`). Its name is that id without `[1m]` (`strip_1m`, `crates/zygo-proxy/src/forward.rs`). The proxy stores the `id` of the first catalog row with a provider on the client's dialect whose `upstream_model` is the name, else (also when that `id` is the name) the requested name after the secret pass (H§7.2), cut to `MODEL_NAME_MAX` (128) bytes on a character boundary. The hook takes the same served form, except that it does not run the secret pass: the pass uses the patterns that the session compiled at launch with the act-lite store values read from the repository top (`crates/zygo-proxy/src/session.rs` `create_session`; `crates/zygo-launch/src/launcher.rs` `read_with`). Those values need git and hold secrets, and the hook must not run git or hold secrets. What the proxy stores for a name that a secret pattern changes or blocks depends on the catalog match and on `redaction.secrets` (`crates/zygo-proxy/src/forward.rs` `requested_name`, `row_name`, `passthrough_names`). `passthrough_names` replaces the resolved model with the secret pass's output (with `redaction.secrets` on, `body.model` after the pipeline; with it off, `row_name`, the pass on the name alone, which gives none on a block match, a panic or another error of the pass) only when the resolved model is the requested name: an unmatched name, or a matched row whose `id` is the name, as every built-in row is. The cases: (1) With `redaction.secrets` on, a block (`zygo_redaction_block`) or a pass that cannot finish (`zygo_redaction_unavailable`: a panic or the deadline of the pass; `requested_name` treats both alike) is an error of the request pipeline, for an unmatched name and a matched row alike: the request is refused before it is served, `set_main_loop` does not run, and the status keeps the old model. The hook shows the served form of the name as a switch and loads the catalog on each run. (2) An unmatched name, or a matched row whose `id` is the name, that the pass changes: the proxy stores the changed name, so the hook shows the raw name as a switch and loads the catalog on each run; with `redaction.secrets` off, a block, a panic or another error of the pass gives an empty stored name, the status has no `model`, and the hook shows the name as a switch and loads the catalog on each run. (3) A matched row whose `id` differs from the name, with a change, or with a block, a panic or another error of the pass while `redaction.secrets` is off: the proxy stores the row `id`, which the pass does not touch, and the hook resolves the same `id`, so it shows no switch (the alias steady state, one catalog load per run). Cases (1) and (2) are a known limit (author's call, CC-21 review round 2; the cases corrected by the CC-21 re-plan 2). Both sides are compared without one leading `claude-`, and an empty display name (`claude-`, `claude-[1m]`) is no switch. When the name is at most 128 bytes and its cut already equals the status `model`, the hook reads no catalog. A longer name always reads the catalog, because two such names with the same first 128 bytes can be served as different rows; when both are row ids, the proxy stores the same cut name for both, so the hook sees no switch and the old window stays until the next status fetch (known limit, author's call, CC-21b review round 1). So a name of at most 128 bytes that equals the status `model` in display form, but that the proxy serves as another row, is no switch: a crossover catalog (row `claude-a` with the upstream `claude-a-up`, row `claude-b` with the upstream `claude-a`) or a name that equals another row's `id` without `claude-` (row `x` and the name `claude-x`). The old model and window then stay until the next status fetch. This is a known limit (author's call, CC-21 re-plan after review round 3). Else it reads the catalog of the launcher's local proxy, the only passthrough proxy (`zygo_proxy::routes` refuses a passthrough session on a server): `zygo_config::load` with no repository and no team layer. The launcher loads with the repository top, but the repository layer keeps only `[guards]`, `[navigation]`, `[limits]` and `[work]` (`crates/zygo-config/src/layers.rs:513`-`:533`), so the catalog is the same and the hook runs no git. A config that does not load gives the built-in catalog. The cost is one config load per run while the stdin name differs from the served name in display form. After any switch, every run loads the config until a status fetch names the new model: the refresh gap (the status part is fetched again only when it is 30 s old, AU4) and the `offline`, `suspended` and `ended` states with a cached status, in which no status fetch runs until `retry_at` (AU4, AU20; H§7.7), included. It is also so for an alias row (its steady state), no served model yet, a model whose requests fail, and the secret-pass cases (1) and (2) above; and on each run with a stdin name longer than 128 bytes. One config load is the read of the user file (its size is not limited; its time is bounded by the deadline), the merge with the built-in layer, and the compile of the redaction patterns (`zygo_config::load`). There is no git and no network. The load runs on a worker under the deadline (C6); a load that is not in by the deadline leaves the served model, and the next run tries again. The worker starts after the status fetch, so that a run with no switch loads no config; when the status fetch runs until the deadline, the load gets no time, and the switch shows on the next run (known limit, author's call, CC-21b review round 1). When the served form differs from the status `model`, also when the status has no `model`, the segment shows the served form (an alias row shows its `id`, as the proxy reports it), and `context_window` is then `facts.context_window` of the catalog row whose `id` is the full resolved name, before the 128-byte cut (the row id, else the name without `[1m]`; `Catalog::get`, as the proxy takes the windows in `crates/zygo-proxy/src/forward.rs`), also when no `upstream_model` matched; with no such row the window is unknown (H§6.8). The hook reads the config file on each run that loads, while the proxy keeps the catalog of its launch, so a config edit made in the session can give another row or window until the next launch. This is a known limit (author's call, CC-21 review round 1). The status `threshold` and `effective_window` belong to the old model, and the cache holds no numeric override (H§7.7), so after a switch both are dropped until the status reply names the new model: the bar and the percent measure against the new window, no numeric `⇣<n>` shows, and `⇣off` still shows (AU28). The stdin is read fresh on each call and never cached (AU4), so the segments follow `/model` at the next status line run. After a switch the model segment is still a proxy-derived segment: it takes the same stale dimming as the rest of the status part, and `stale` comes from the age of the cached status part (AU20), not from the stdin. With no switch and no status `model` (no fetch yet, offline with no cache, or an old server), the model segment is dropped. The OP13 mockup lost the model glyph in transit; the author keeps `` U+F4BC (H§6.5). The branch glyph was lost too; the author keeps `` U+E0A0. | author |
| AU11 | Work item source. The value comes from `ZYGO_WORK` (set by the launcher, `launcher.rs:517`); the status `work` field is the fallback. An empty `ZYGO_WORK` counts as absent (the launcher writes an empty value when there is no item, `launcher.rs:517` `unwrap_or_default`). When the source is `branch`, the HUD shows the live branch `branch.head` from the git worker in place of the launch-time id, so a checkout shows at the next refresh; with no git result, or with no branch from H§7.5 call 1, it shows the launch-time id. Call 1 gives no branch for every fourth line not under `refs/heads/`: a detached head (`rev-parse --symbolic-full-name HEAD` prints `HEAD`), a HEAD on `refs/remotes/…` or `refs/tags/…`, an empty line, or any other line. With SIGCHLD ignored by the hook's parent, the exit status of git is lost, so an unborn HEAD also gives the worktree with no branch (H§7.5) and the launch-time id. With no work item at all, the HUD shows the live branch in plain blue `34` (not bold), with the same branch icon as the `branch` source (Nerd `` U+E0A0; the plain set has no branch glyph, H§6.5, so the name stands alone). Other sources show the launch-time id. Limits: `/zygo:work` and `zygo work` change the repository setting only (§17.1 scope "repository; session text at next launch"); they write neither `ZYGO_WORK` nor `view.json` (`crates/zygo/src/cmd/work.rs:99-104`), so the HUD shows the new item only after a relaunch. With the `branch` source, the live branch can differ from the unit that the session's usage is attributed to (the launch-time id); this is accepted. The marker rule per source is in H§6.2. | author |
| AU12 | The profile comes from `view.json` (`SessionView.profile`, `crates/zygo-core/src/session_view.rs:14`); the status `profile` field is the fallback. | author |
| AU13 | Mode (the optional segment `mode`, SL§6.1), first match wins: `passthrough` when the status data has `passthrough = true`; `serve <host>` (host of `ZYGO_URL`, whatever it is, a loopback tunnel included) when the status data has `team_session = true`; `local` when both are `false`. A **team session** is a session created with a team token on a team server (`SessionState.team_label` is set, `crates/zygo-proxy/src/session.rs`); the status reply carries only the flag `team_session`, never the label. The mode segment is omitted when the status data lacks `passthrough` or `team_session` (an old server) or when there is no status data (offline, no cache). In a team session `ZYGO_URL` is the server URL (`launcher.rs:236-262` uses the local proxy URL only on the local branch; `:342`, `:515`). | author |
| AU14 | Team session spend (lead decision): the team server prices each request of a team session with `Prices::cost` and the built-in catalog compiled into its own binary (public list prices; the first provider of the served model's row that has a price; exact per-request tier test), sums it, and sends `spend_usd` with `spend_notional = true`. The team's configured prices stay on the server, as its rows' `estimated_usd` (H-C5; §7.2 unchanged). The HUD shows `≈`. The operator checks this call (it resolves the former Q1). | author |
| AU15 | Spend display. `spend_usd` present → spend; absent (an old server) → no spend segment. Counts: `requests_total` (requests whose usage has at least one token) and `requests_priced`. For a local proxy, a request is priced when its route had a price (or notional prices in passthrough); for a team session, when the built-in catalog of the server binary prices the served model. Forms: `requests_total = 0` → `$0.00`; `requests_priced = 0` → `$?`; `requests_priced < requests_total` → `$X+`; else `$X`. **Notional prefix.** The hook reads `spend_notional` (absent → `false`); when `true`, `≈` goes in front of whichever form applies: `≈$1.84`, `≈$1.84+`, `≈$?`, `≈<$0.01`, `≈$0.00`, `≈$123`. The `≈` is one run in style `2`; the rest of the form is in style `32` (`$?` too). | author |
| AU16 | Tokens in = input + cache read + cache write of every request of the session (subagents included); tokens out = output tokens. This differs from `zygo usage`: its `tokens:` line (`crates/zygo/src/cmd/usage.rs:100`) prints input, output, cache read and cache write as four numbers, and its `in` is input only. HUD `↑` = the sum of `zygo usage` in + cache read + cache write. HUD spend and `zygo usage` spend also differ: passthrough rows hold `estimated_usd = 0` (§14), and a team session's rows reach the local store only at session end and with `estimated_usd = 0` (§14 N16 note), while the HUD shows the live notional value. | author |
| AU17 | The bar and the percent segment measure `used ÷ D`, where D = `effective_window` (H§7.2; it includes the safety window) when it is below the model window, else the model window. The bar shows pressure toward compaction, which is the event the user cares about. D can differ from the window number printed after `/`: with model window 1m and threshold 600k, used 300k prints `ctx 300k/1m` with a half bar and `50%`, not `30%`. This is by design; `⇣600k` (AU28) shows the user the denominator. With a safety-only D, no `⇣` shows, and the bar still uses D. | author |
| AU18 | Bar fill: `cells = round_half_up(fraction × N)`, at least 1 when used > 0, at most N. N is 5 (AU7). At 20 % this gives 1.0 → 1 of 5, as the OP13 compact mockup shows. | author |
| AU19 | Truncation: each text segment has a maximum width in terminal cells (H§6.6). Text longer than that keeps its first cells and ends in `…` (U+2026). Escape first, then truncate on a character boundary. | author |
| AU20 | Failure display (H§6.8): local segments (stripe, logo, phase, member name, unread mail, work item, worktree, git, trimmed, run time, update, profile from `view.json`) always render from their own sources; proxy-derived segments (model, profile fallback from status, mode, ctx with its numbers and percent, bar, threshold, tokens, spend, cache) use cached status data of any age. Stale (status data older than 90 s): every run of every proxy-derived segment gets the style `2` alone (dim, default foreground), whatever its normal style (bar `32`/`33`/`31`, red cache `31`, green `serve` `32`, plain `ctx 196k/` and percent all become `2`); then `stale` (style `2`) is added. Local segments keep their styles. Exact bytes: H§6.4 example 3. With no status data the HUD shows `offline` (red); a suspended team session shows `suspended` (yellow; the server resumes it on the next heartbeat, `liveness` and `Sessions::heartbeat` in `session.rs`). A session that is gone, the reply `401` with code `zygo_session_unknown` or `zygo_token_invalid` (`crates/zygo-proxy/src/errors.rs:22-27`), shows `ended` (red, style `31`). The cache stores the fetch `outcome` (`ok`, `offline`, `suspended`, `ended`) and `retry_at`; the marker is rendered from `outcome`. With `ended` the cached data is ignored (every proxy-derived segment is dropped) and `retry_at` = now + 300 s. | author |
| AU21 | Worktree segment: right after the work item in the default layout; Nerd icon `󰙅` U+F0645 (nf-md-file_tree, as the OP13 mockup), plain icon `⌂` U+2302; color 256-color 172 with a 16-color fallback of yellow `33` (OP13); name at most 24 cells (AU19). In a bare repository with worktrees, every worktree is linked by git's rule and shows; the "main worktree" of WS AU77 is a workspace naming rule and does not apply here. | author |
| AU22 | Withdrawn: the git dirty mark `●N` is dropped (OP14). | author |
| AU23 | 256 colors are used when `COLORTERM` is `truecolor` or `24bit`, or `TERM` contains `256color`, or `WT_SESSION` is set. Else the 16-color fallback of H§6.4 applies. | author |
| AU24 | Stdin: a worker parses the JSON value as soon as it is complete, or at 64 KiB, end of file or 200 ms, whichever comes first. A detached thread reads and discards the rest; the hook never waits for it (PH11). A value that is not a JSON object counts as empty input. Unknown keys are ignored; a missing or mistyped key drops only the segment that needs it. | author |
| AU25 | Workspace phase (phase 2): shown right after the logo (default layout; segment order: stripe, logo, phase, member name, unread mail, work item, …), only when the session is a workspace member and `phase` is `building`, `draining`, `stopping` or `down`; `up` and any other value hide it. Read fresh on each call, never cached. Never dropped for width (pinned, SL§6.1). It is in the first group of the default layout (one space after the logo). The file is `paths.workspaces_dir()/<ws_id>/workspace.json` (WS§7.1; `workspaces_dir` is a `Paths` method added by WS node C1, not a field). The id comes from `view.workspace.member.ws_id` (`SessionView.workspace: Option<ViewWorkspace>`, WS C1). The hook parses only `version` and `phase` with its own small serde struct; it does not depend on `zygo-workspace`. The hook checks `ws_id` against `^[0-9a-f]{16}$` (WS AU84) before it builds the path, and hides the segment when the id fails, the file is missing or does not parse, or `version` is not 1 (WS AU29: a newer version is not read). | author |
| AU26 | `zygo status` switches its trimmed text to tokens: `savings: cache 92%, trimmed 23k tok`, and adds `spend: $3.41` (AU15 forms, with `≈` when notional; no line outside a session). `zygo usage` keeps the exact `bytes trimmed: N` line and adds `tokens trimmed (estimate): M`. | author |
| AU27 | The trimmed segment uses `✂` U+2702 in the Nerd set (the approved mockup) and the word `trim` in the plain set (U+2702 is not in the console fonts of H§6.5). | author |
| AU28 | The `compact <n>` / `compact off` segment of §10.2.4 is removed. The proxy sends `threshold` only when a numeric override or a soft window is set; its value is that number clamped by the safety window (`min`), as trigger 1 uses it (`soft_threshold` in `crates/zygo-proxy/src/window.rs`). Example: soft 190k and safety 180k → `threshold` 180k → `⇣180k` (180k is below a 200k model window). A safety window alone gives no `threshold` field, so no `⇣`; the bar still uses `effective_window` (AU17). `⇣<n>` shows when `threshold` is present and below the model window. An override of `off` (status `compact = off`) shows `⇣off` whenever that value is known, also with an unknown model window. A numeric `threshold` with an unknown model window shows no `⇣`. | author |
| AU29 | The proxy's status `effective_window`, `threshold` and `context_window` follow the last main-loop request. At request time, after resolution, the proxy looks up the catalog row of `resolved.model` in that request's serving config (`ctx.cfg`) and keeps in `Pending` what the status needs of it: `soft_context_window`, `facts.context_window` and the request's agent window, computed with the rule of the window stage, `if one_m(resolved.one_m, &headers) { ONE_M_WINDOW } else { agent_window(row) }` (`crates/zygo-proxy/src/window.rs`, `agent_window_for`). `Pending::drop` stores these values with the served model in the session under the existing `used_context` condition (route `/anthropic/v1/messages`, 2xx, class `main` or absent, prompt > 0), also when the stream ends before `message_delta`. `status()` computes `context_window`, `threshold` and `effective_window` from the stored values and the current override each time; it does not read the session's config snapshot for them, so after a serve-mode reload they stay those of the row that served the request. So a non-streamed main-loop request stores them too (the condition does not test streaming), and an OpenCode request on the Anthropic route stores its model with `agent_window(row)` (OpenCode sends no `[1m]` name and no `context-1m-` beta); requests on other routes, non-2xx replies, subagent and compaction requests store nothing, and the status keeps the previous values. A served model with no row in the serving config (an unmatched passthrough name) gives `model` and no windows. Before the first main-loop request, also after a serve-mode reload, it uses the main role's model and row from the session's config snapshot and `agent_window(row)` (today's rule, which ignores `[1m]`). In passthrough it sends no `model` (and no windows) until a request is served, because the main role does not apply. After `/model` picks another role, the HUD shows that role's window. | author |
| AU30 | Windows: the HUD has the same output on Windows. Claude Code runs the status line through Git Bash there (`docs/live-checks.md`, Results row W-SHELL). Nerd icons follow AU2. ANSI color is on unless `NO_COLOR` is set and non-empty. | author |
| AU31 | Withdrawn: client-side pricing of per-model token sums; replaced by AU14. | author |
| AU32 | Price sanity. `config check` rejects a price that is negative, NaN or infinite, and a `long_context.above` of 0. `Prices::cost` counts a non-finite result as not priced. A value above $99999 shows `>$99999`. | author |
| AU33 | Cache-write TTL. Today the tee reads only `cache_creation_input_tokens` (`crates/zygo-proxy/src/tee.rs:60`, `:71`), and the catalog `cache_write` is the 1-hour rate (`catalog.toml:27`). Anthropic usage also carries `cache_creation.ephemeral_5m_input_tokens` and `ephemeral_1h_input_tokens` (seen in `fixtures/claude-code/tool-output/Agent.json:42-44`). The tee also reads them when present; `Prices` gains an optional `cache_write_5m` rate; `Prices::cost` prices 5-minute writes at `cache_write_5m` (else `cache_write`), 1-hour writes at `cache_write`, and writes with no split at `cache_write`. Each Anthropic row of the built-in catalog gets `cache_write_5m` = 1.25 × its `input` rate (H§7.3). Without the split, 5-minute writes are overpriced at the 1-hour rate; this is accepted for an estimate. The usage row keeps one `cache_write_tokens` total (no schema change). | author |

### 6.2 Segments

The order is that of the default layout of line 1 (AU9); the user can change it (SL§6.3). Each segment has one text form (SL§6.1 rule 5). The column "Line 1" tells when the segment shows in the default layout; "opt" = an optional segment: declared, and not in the default layout (SL§6.1). The registry ids are those of SL§6.1.

| # | Segment | Source | Color | Line 1 |
|---|---|---|---|---|
| 0 | Stripe `▌▌▌` | constant (OP12) | `31`, `33`, `36` | lines 1 and 2 (SL-D3) |
| 1 | Logo `𝘇𝘆𝗴𝗼`; reflection `zʎƃo` | constant (OP11) | `1;97`; reflection `2;37` | logo on line 1, reflection on line 2 (SL-D3) |
| 2 | Workspace phase `ws draining` (phase 2) | `workspace.json` (WS§7.2) | H§6.4 | yes, when not `up` |
| 2a | Member name `<name>` (M§9a) | the member's `name` in the session view's workspace marker (`view.workspace.member.name`), checked with the M§6 grammar at each read; hidden when the worktree segment is shown and the linked worktree's name equals the member name, compared before escaping and before the cut (M§9a, M§13 #11) | bold `1` | yes, for a named member |
| 2b | Unread mail `✉ <n>`; plain `mail <n>` (M§9a) | the store's unread count of `mail/<pane key>/new/` (M§5, M§9a); `99+` above 99 | yellow `33` | yes, when n ≥ 1 |
| 3 | Work item | `ZYGO_WORK`, else status `work`; else live branch (AU11) | bold blue `1;34` | yes |
| 4 | Worktree `<icon> name` | git worker (AU6, AU21) | `38;5;172` | yes, when linked |
| 5 | Git ahead `↑N`, behind `↓N` | git worker (AU6) | `36` | opt (`git`) |
| 6 | Model; effort (its own segment `effort`, SL§6.1 rule 3) | status `model`; in passthrough, the served form of the stdin `model.id` (the catalog row `id`, else the id without `[1m]`, cut to 128 bytes) when it differs (AU10); stdin `effort` | `35` (each) | model; `effort` is opt, at most 8 cells (`high`) |
| 7 | Profile `<icon> name` | `view.json`, else status (AU12) | `36` | yes |
| 8 | Mode | `ZYGO_URL`, status `passthrough` (AU13) | `2`; `serve` green | opt (`mode`) |
| 9 | ctx `used/window` + bar | status `used_context`, `context_window` (OP2); no bar and no percent when either is unknown (AU7) | used default, window `2`; bar H§6.4 | 5 cells; the percent is opt (`percent`) |
| 10 | Threshold `⇣N` | status `threshold`, `compact` (AU28) | `2` | yes, when shown (AU28) |
| 11 | Tokens | status `tokens_in`, `tokens_out` | `2` | `↑1.2m ↓48k` |
| 12 | Spend `$X` / `≈$X` | status `spend_usd`, `spend_notional`, `requests_total`, `requests_priced` (AU15) | `32`; `≈` `2` | yes |
| 13 | Cache | status `cache_read_share` | `2`; `31` below 50 % | `󰆼 92%` |
| 14 | Trimmed | usage store, bytes ÷ 4 (OP1), session id from `view.json` (H§7.4) | `2` | `✂ 23k` |
| 14a | Run time | `workspace.json` `members.<pane>.first_started_at`, else `pending.started_at`, else the ULID time of `view.session` (session run time design T§2.2) | `2` | yes, `󰅐 5h12m` |
| 15 | `stale` / `offline` / `suspended` / `ended` | cache `outcome` and status age (AU20) | `2` / `31` / `33` / `31` | yes, when it applies |
| 16 | Update `update <new>` (client model design K§6.5.5) | `update.json` `latest` through `zygo_core::update_state`, compared by the caller with the view's `zygo_version`; not the `skip` version | `33` | yes, last group, when pending |

Segment 16 (UP-3) is a local segment: `stale` does not dim it and `ended` does not drop it. The version passes `zygo_core::esc` (H-C6) and is not cut. It is read on each call and never cached. The client part of K§6.5.5 is added later (UP-8). The segment has one text form, `update <new>` (SL§6.1 rule 2).

Member name and unread mail (M§9a) follow the workspace phase rules (AU25): shown only for a workspace member, read fresh on each call, never cached, hidden on any read error, and never removed for width. The member name passes `zygo_core::esc` (H-C6) and is cut at 32 cells (AU19). The hook never opens a message and reads no message text (M-C2).

Work item markers (OP3). The hook splits `ZYGO_WORK` at the first `:` into source and id (source names hold no `:`, `crates/zygo-work/src/sources.rs:34-37`). An empty value counts as absent (AU11).

| Source | Id form (where it is built) | Rule | Example | Nerd | Plain |
|---|---|---|---|---|---|
| `branch` | branch name (`sources.rs:306-316`) | the id as it is | `branch:main` | `<U+E0A0> main` | `main` |
| `github` | `owner/name#N` (`sources.rs:267`, `:280`) | the text from the last `#` to the end | `github:o/n#123` | `<U+F408> #123` | `#123` |
| `work-graph` | `program/node` (`sources.rs:156`) | `◆` + the id | `work-graph:hud/N3` | `◆ hud/N3` | `♦ hud/N3` |
| `beads` | `prefix-hash[.n]` (`sources.rs:220`) | the id as it is | `beads:zy-a1b2` | `<U+F41B> zy-a1b2` | `○ zy-a1b2` |
| any other source, a `github` id with no `#`, or a value with no `:` | — | the whole value | `x:y` | `x:y` | `x:y` |

Every form is escaped (H-C6), then truncated (AU19).

### 6.3 Mockups

**Reference mockup (OP13, approved).** Run the command in a terminal with a Nerd Font. Line 1 equals these bytes for the same data (acceptance 3). The verbose style is removed (SL§6.2). The OP13 text the author received had lost the branch and model glyphs; the author put back U+E0A0 and U+F4BC (AU10).

Line 1:

```sh
printf '\e[31m▌\e[33m▌\e[36m▌\e[0m \e[1;97m𝘇𝘆𝗴𝗼\e[0m \e[1;34m main\e[0m \e[38;5;172m󰙅 hud-work\e[0m  \e[35m opus-4.7\e[0m \e[36m󰘦 fast\e[0m  ctx 196k/\e[2m1m\e[0m \e[32m▰\e[2m▱▱▱▱\e[0m  \e[2m↑1.2m ↓48k\e[0m  \e[32m$3.41\e[0m  \e[2m󰆼 92%%  ✂ 23k\e[0m\n'
```

The same mockup and more cases as plain text (the stripe is colored in a real terminal; a viewer without a Nerd Font shows boxes for some icons; H§6.5 lists each code point). Model names follow AU10 (`opus-4.7` is an example name).

**Line 1, Nerd, linked worktree (OP13):**

```
▌▌▌ 𝘇𝘆𝗴𝗼  main 󰙅 hud-work   opus-4.7 󰘦 fast  ctx 196k/1m ▰▱▱▱▱  ↑1.2m ↓48k  $3.41  󰆼 92%  ✂ 23k
```

**Line 1, Nerd, threshold set, main worktree:**

```
▌▌▌ 𝘇𝘆𝗴𝗼  main   opus-4.7 󰘦 fast  ctx 196k/1m ▰▰▱▱▱ ⇣600k  ↑1.2m ↓48k  $3.41  󰆼 92%  ✂ 23k
```

**Line 1, plain icons, passthrough:**

```
▌▌▌ zygo main ⌂ hud-work  opus-4.7 ≡ fast  ctx 196k/1m ■□□□□  ↑1.2m ↓48k  ≈$1.84  cache 92%  trim 23k
```

**Line 1, `NO_COLOR` set:** the same text with no stripe and no escape bytes.

```
𝘇𝘆𝗴𝗼  main 󰙅 hud-work   opus-4.7 󰘦 fast  ctx 196k/1m ▰▱▱▱▱  ↑1.2m ↓48k  $3.41  󰆼 92%  ✂ 23k
```

### 6.4 Colors

SGR codes. The colors of the table below are the defaults of the color slots of SL§6.1; the user can change a slot with `[statusline.colors]` (SL§6.4). A value that is not valid leaves its slot at the default; `zygo config check` gives the error with the path `statusline.colors.<slot>`. The stripe, the logo, the reflection, the bar levels, the cache level and the dim empty bar cells are fixed. **Emission algorithm (author).** It reproduces the OP13 mockup byte for byte (checked by hand against each escape of the `printf` command; acceptance 3, 4).

1. **Style.** A style is a pair (intensity, foreground). Intensity is `normal`, `bold` (`1`) or `dim` (`2`). Foreground is `default`, a 16-color code (`31`-`37`, `97`) or a 256-color code (`38;5;n`). Two styles are identical when both parts are equal. The empty style is (normal, default).
2. **Runs.** The renderer builds each line as a list of runs (style, text): each segment gives one or more runs (the stripe gives three; the ctx segment gives `ctx 196k/` empty, `1m` (dim, default), a gap, the filled cells, the empty cells; a model segment gives one run of icon and name). An icon and the space after it are in the run of their text. Separators between segments, and spaces inside a segment that have no style of their own, are **gap** runs: text of spaces only, empty style.
3. **Gap absorption.** A gap run whose previous and next non-gap runs have identical styles takes that style. Every other gap keeps the empty style.
4. **Merge.** Consecutive runs with identical styles become one run.
5. **Bar empty cells.** The empty cells have the style (dim, fg of the filled cells) when filled cells exist, else (dim, default). This is what `\e[32m▰▰\e[2m▱▱▱▱▱▱` means: the `2` adds dim to the green.
6. **Transition.** The emitter keeps the current style, first the empty style. For each run, from current C to next N:
   - N = C: emit nothing.
   - Nothing must be turned off (C intensity is `normal` or equals N intensity, and C foreground is `default` or N foreground is not `default`): emit one escape with the parts that change, intensity code first, then foreground code, joined by `;` (`\e[1;97m`, `\e[33m`, `\e[2m`).
   - Else (intensity must go back to normal, or to another non-normal value, or the foreground must go back to default): emit `\e[0m`, then, when N is not empty, one escape with all non-default parts of N.
   Then emit the run's text.
7. **Line end.** When the current style is not empty, emit `\e[0m`. Then `\n` after line 1 when line 2 has content (SL§6.2); no newline after the last line (as today, `statusline.rs:50` prints the text as it is).
8. **No color.** With `NO_COLOR` set and non-empty, the emitter emits no escape at all, and it leaves out the three stripe runs and the gap run that follows them, so each line starts with the logo (or, on line 2, the reflection or its four spaces) (AU8; the `NO_COLOR` mockup in H§6.3).
9. **16 colors.** Before emission, `38;5;172` becomes `33` when AU23 selects 16 colors.

Examples (Nerd set, color, 256 colors):

1. Line 1, threshold 600k, used 196k, model window 1m (bar fraction 0.33 → 2 of 5 cells; AU17):
```sh
printf '\e[31m▌\e[33m▌\e[36m▌\e[0m \e[1;97m𝘇𝘆𝗴𝗼\e[0m \e[1;34m main\e[0m  \e[35m opus-4.7\e[0m \e[36m󰘦 fast\e[0m  ctx 196k/\e[2m1m\e[0m \e[32m▰▰\e[2m▱▱▱\e[0m \e[2m⇣600k  ↑1.2m ↓48k\e[0m  \e[32m$3.41\e[0m  \e[2m󰆼 92%%  ✂ 23k\e[0m'
```
   The `⇣600k` run and the tokens run are both (dim, default), so the two-space gap between them is absorbed and they share one escape.
2. Line 1, OP13 data: the OP13 `printf` of H§6.3 without its final `\n`.
3. Line 1, stale (OP13 data, status data 100 s old; the worktree and the profile from `view.json` are local and keep their styles; the trimmed run is already `2` and merges with the dim proxy runs and `stale`):
```sh
printf '\e[31m▌\e[33m▌\e[36m▌\e[0m \e[1;97m𝘇𝘆𝗴𝗼\e[0m \e[1;34m main\e[0m \e[38;5;172m󰙅 hud-work\e[0m  \e[2m opus-4.7\e[0m \e[36m󰘦 fast\e[0m  \e[2mctx 196k/1m ▰▱▱▱▱  ↑1.2m ↓48k  $3.41  󰆼 92%%  ✂ 23k  stale\e[0m'
```

Run time (session run time design T§3.1): the reference bytes of H§6.3 and of these examples are those of a HUD without the run time. With a run time of `5h12m`, OP13 line 1 gets `  󰅐 5h12m` after `✂ 23k` and before the last `\e[0m` (the dim gap is absorbed, step 3); example 3 (stale) gets `  󰅐 5h12m` before `  stale` in the same dim run.

| Use | SGR (256-color) | SGR (16-color fallback) |
|---|---|---|
| Stripe bars | `31`, `33`, `36` (`statusline.rs:56`) | same |
| Logo `𝘇𝘆𝗴𝗼` (plain set: `zygo`) | `1;97` (bold bright white) | same |
| Reflection `zʎƃo` (line 2) | `2;37` (dim white) | same |
| Member name (M§9a) | `1` (bold, terminal default foreground) | same |
| Unread mail `✉ <n>` (M§9a) | `33` | same |
| Work item, branch | `1;34` (bold blue) | same |
| Live branch with no work item (AU11) | `34` | same |
| Git ahead/behind | `36` | same |
| Worktree, icon and name (OP9, OP13) | `38;5;172` (deep amber, #d78700) | `33` |
| Model; effort (its own segment) | `35` | same |
| Profile, icon and name | `36` | same |
| Mode `local`, `passthrough` | `2` | same |
| Mode `serve <host>` | `32` | same |
| ctx `used/` and the percent segment | none (terminal default) | same |
| ctx window number (`1m`) | `2` | same |
| Bar filled, fraction < 60 % | `32` | same |
| Bar filled, 60 % ≤ fraction < 85 % | `33` | same |
| Bar filled, fraction ≥ 85 % | `31` | same |
| Bar empty cells | `2` | same |
| Threshold `⇣N` | `2` | same |
| Tokens | `2` | same |
| Spend | `32` | same |
| `≈` of notional spend | `2` | same |
| Cache, share ≥ 50 % | `2` | same |
| Cache, share < 50 % | `31` | same |
| Trimmed | `2` | same |
| Run time | `2` | same |
| `ws building` | `33` | same |
| `ws draining` | `31` | same |
| `ws stopping` | `1;31` | same |
| `ws down` | `2` | same |
| `stale` | `2` | same |
| `offline` | `31` | same |
| `suspended` | `33` | same |
| `ended` | `31` | same |

Worktree color (operator, OP13): 172 (#d78700). The author's earlier 136 is withdrawn.

With `NO_COLOR` set and non-empty, the HUD prints no escape byte at all and omits the stripe and the space after it (AU8, step 8).

### 6.5 Icons

| Use | Nerd set | Code point | Plain set | Code point |
|---|---|---|---|---|
| Stripe | `▌` | U+258C | `▌` | U+258C |
| Logo | `𝘇𝘆𝗴𝗼` | U+1D607 U+1D606 U+1D5F4 U+1D5FC | `zygo` | ASCII |
| Reflection (line 2) | `zʎƃo` | U+007A U+028E U+0183 U+006F | four spaces | — |
| Mail | `✉` | U+2709 | word `mail` | — |
| Branch | `` (Powerline branch) | U+E0A0 | none | — |
| GitHub issue | `` (nf-oct-mark_github) | U+F408 | none (`#123` is the marker) | — |
| Work graph | `◆` | U+25C6 | `♦` | U+2666 |
| Bead | `` (nf-oct-issue_opened) | U+F41B | `○` | U+25CB |
| Worktree | `󰙅` (nf-md-file_tree) | U+F0645 | `⌂` | U+2302 |
| Ahead / behind; tokens in / out | `↑` `↓` | U+2191, U+2193 | `↑` `↓` | U+2191, U+2193 |
| Model | `` (nf-oct-cpu) | U+F4BC | none | — |
| Profile | `󰘦` (the approved mockup's glyph) | U+F0626 | `≡` | U+2261 |
| Bar filled / empty | `▰` `▱` | U+25B0, U+25B1 | `■` `□` | U+25A0, U+25A1 |
| Threshold | `⇣` | U+21E3 | `▼` | U+25BC |
| Notional | `≈` | U+2248 | `≈` | U+2248 |
| Cache | `󰆼` (nf-md-database) | U+F01BC | word `cache` | — |
| Trimmed | `✂` | U+2702 | word `trim` | — |
| Run time | `󰅐` (nf-md-clock_outline) | U+F0150 | word `run` | — |
| Truncation | `…` | U+2026 | `…` | U+2026 |

Rule for the plain set (author): each plain glyph is in WGL4, the character set of the Windows console fonts (Consolas, Lucida Console) and of common Linux console fonts. Each segment has one text form in each set (SL§6.1 rule 5).

### 6.6 Formats and limits

- Token counts and trimmed tokens use `short` (`zygo_hooks::statusline::short`): `999`, `412k`, `1m`, `1.2m`, `1b`, `1.2b`. Below 1,000 the number as is; below 1,000,000 whole thousands with `k` (floor); below 1,000,000,000 millions with `m`; from 1,000,000,000 billions with `b`. An exact multiple of the unit has no decimal (`1m`, `12b`); else one decimal of tenths, floor (1,250,000 → `1.2m`, 999,999,999 → `999.9m`, 1,250,000,000 → `1.2b`). Every `u64` has a form, `u64::MAX` too.
- Trimmed tokens = `ceil(trimmed_bytes ÷ BYTES_PER_TOKEN)`, with `BYTES_PER_TOKEN = 4`, one constant in `zygo-core` (`zygo_core::tokens`) that both estimates in `run` (`forward.rs`) also use (OP1). 92,160 bytes → 23,040 → `23k`.
- Spend: round to whole cents first (half up), then choose the form from the rounded value: 0 cents with spend > 0 → `<$0.01`; below $100.00 → two decimals (`$3.41`); $100.00 and above → whole dollars, half up (`$123`). Example: $99.996 → $100.00 → `$100`. Suffix `+` or the form `$?` per AU15. Notional: prefix `≈`.
- Percent (the `percent` segment, cache): `round(x × 100)` then `%`, as `pct` (`statusline.rs:156-158`).
- Maximum widths (AU19), in cells: work item 32, worktree name 24, model 24, profile 16, effort 8, serve host 32, live branch 32, member name 32 (`MEMBER_CELLS`).
- The unread mail count shows as `99+` above 99.
- Run time uses the form of session run time design T§2.3 (`47m`, `5h12m`, `2d04h`). It has no maximum width and no truncation.

### 6.7 Width

A hook cannot see the terminal width. The HUD first finds the terminal width T:

1. Unix: the size of the controlling terminal, `TIOCGWINSZ` on `/dev/tty` (no write; skipped when `/dev/tty` cannot be opened or the call fails). Inside tmux this is the pane's size, so tmux needs no step of its own. Under Claude Code 2.1.330 this source does not answer (PH4);
2. `COLUMNS` from the environment. Claude Code 2.1.330 sets it to the terminal width for the status line command (PH4);
3. else no source answers.

A value outside 20 to 1000 from any source is skipped. Each source is a premise (PH4).

Claude Code draws the status line 2 cells from the left edge of the terminal and cuts it with `…` 2 cells before the right edge (PH4, P-HUD-1 2026-11-22). The HUD fits each line to the width W of that status area: W = T − 4 when a source answers (the indent 2 and the right gap 2 are named constants in the code); W = 120 when no source answers (120 is an assumed status-area width, so nothing is subtracted). The session log names the source and T, not W (P-HUD-1).

Width counting uses Unicode East Asian width (the `unicode-width` crate). The logo counts 4 cells (PH9). Each Nerd private-use glyph counts as 2 cells, which is safe for both "Mono" and proportional Nerd Font variants. Escape bytes count 0.

When line 1 is wider than W, the HUD removes whole segments, first to last in the drop order of the layout (SL§6.3), until the line fits. The default drop order (`LINE_1_DROPS`, SL§6.1):

- update → trimmed → cache → run time → tokens → threshold `⇣` → spend → profile → model → bar cells (the numbers stay) → `stale` → worktree → ctx numbers → work item.

The optional segments have their ranks in `LINE_1_DROPS` (SL§6.1). Line 2 has its own fixed drop order and width steps (SL§6.8). When line 1 drops a segment, line 2 does not change: the logo and the reflection keep their column.

The stripe, the logo and its reflection, the workspace phase, the member name, the unread mail count and `offline`/`suspended`/`ended` are never removed: they are not segments, or they are pinned segments (SL§6.1). A line that still does not fit is printed as it is; Claude Code then cuts or wraps it (premise PH3).

### 6.8 When data is missing

One outcome per condition. The conditions are independent; each row changes only the segments it names.

| Condition | Outcome |
|---|---|
| No `ZYGO_SESSION_DIR` | The hook prints nothing (as today, `statusline.rs:30`). |
| Status fetch fails or passes the deadline; cached status data 90 s old or less | Proxy-derived segments (AU20) from the cache, normal colors. |
| Status fetch fails or passes the deadline; cached status data older than 90 s | Proxy-derived segments from the cache in SGR `2`, and `stale`. |
| Status fetch fails; no cached status data; the error is a transport error, a timeout or another HTTP error | No proxy-derived segment; `offline`. |
| Status reply `401` `zygo_session_unknown` or `zygo_token_invalid` (`errors.rs:22-27`) | `outcome = ended`: no proxy-derived segment (the cached data is ignored); `ended` (SGR `31`); `retry_at` = now + 300 s (AU20). |
| Status fetch fails with `zygo_session_suspended` (`crates/zygo-proxy/src/errors.rs:28-30`) | Proxy-derived segments from cached status data when it exists (dim when older than 90 s); the marker is `suspended` (SGR `33`), never `offline` or `stale`. |
| Status data has no `model`, and no passthrough stdin `model.id` replaces it | No model segment (AU10). |
| Passthrough, and the stdin `model.id` in the proxy's terms differs from the status `model` (AU10) | The model segment shows the served form of the stdin id (the catalog row `id`, else the id without `[1m]`), cut to 128 bytes. ctx is `<used>/<window of the catalog row whose id is the full served form, before the cut>`, or `<used>/-` with no such row. The bar and the percent use that window. No numeric `⇣<n>`; `⇣off` as AU28. This holds until the status reply names the new model. |
| Passthrough switch, and the catalog load is not in by the deadline (AU10) | The status data shows unchanged (the served model); the next run loads again. The load starts after the status fetch, so when the fetch runs until the deadline the load gets no time, and the switch shows on the next run (known limit). |
| Passthrough switch, and the user config does not load (AU10) | The built-in catalog gives the row and the window. |
| Status data has no `context_window` (the model is not in the catalog, or its row has no window) | `ctx <used>/-`, no bar, no percent, no numeric `⇣<n>`; `⇣off` still shows when `compact = off` (AU28). |
| Status data has no `used_context` | `ctx -/<window>`, no bar, no percent. |
| Status data lacks a new field (old server) | The segment that needs that field is dropped (all new fields are `Option`, H§7.2). |
| Git missing, not a repository, or git timeout | No ahead/behind, no worktree, no live branch. |
| Usage store missing or busy, or `view.json` unreadable | No trimmed segment (`statusline.rs:160-164` gives `None`). |
| Member, and `workspace.json` cannot be read (bad id, missing, not a regular file, above 64 KiB, does not parse, `version` not 1) | No run time segment. |
| Member, `workspace.json` read, and its `members` is neither an object nor null (or absent), or `members.<pane>` does not decode as a member record (session run time design T§2.2) | The workspace phase shows as AU25 says; no run time segment. |
| Not a member, and `view.session` is not a ULID | No run time segment. |
| `view.json` unreadable, or it has no workspace member, or the member has no name, or the name does not match the M§6 grammar | No member name segment. |
| `view.json` unreadable, or it has no workspace member, or the ws id (WS AU84) or the pane key is not valid, or `mail/<pane key>/new/` or an entry in it cannot be read, or the deadline passes during the read | No unread mail segment. |
| `ZYGO_WORK` empty or unset and no status `work` and no live branch | No work item segment. |
| A new launch (also a workspace resume, which is a new zygo session, WS§8.2) | Tokens, spend, cache and trimmed start at 0 for this launch; the HUD shows this launch only. Until the first main-loop request, `used_context` is unknown: `ctx -/<window>` (AU7). |

## 7. Data sources

```
   Claude Code ──stdin JSON (≤64 KiB, fresh)──┐
                                              │
   environment: ZYGO_SESSION_DIR, ZYGO_WORK,  │
   ZYGO_URL, NO_COLOR, ZYGO_NERD_FONT, TERM,  │
   COLORTERM, WT_SESSION, COLUMNS ────────────┤
   /dev/tty (TIOCGWINSZ) ─────────────────────┤
                                              ▼
   session dir: view.json, overrides.json ─▶ zygo hook statusline ──▶ stdout: 1 or 2 rows
   (fresh)                                    │  ▲
                                              │  │ statusline.json (status + git, 30 s)
            ┌─────────────────────────────────┼──┴──────────────────┐
            ▼ worker 1 (≤ fetch cap)          ▼ worker 2 (≤ 400 ms)  ▼ fresh read (phase 2)
   GET /v1/zygo/sessions/{id}/status    1 git rev-parse        paths.workspaces_dir()/<id>/
   (local proxy or team server)         2 git rev-list --count        workspace.json `phase`
                                        (in the stdin cwd;            (WS§7.1, WS§7.2)
                                         GIT_NO_LAZY_FETCH=1)
   worker 3 (≤ deadline, 1 s cap): usage.db read-only, one indexed SUM of trimmed bytes for SessionView.session (no cache)
   lease: statusline.lock (create_new); cache: statusline.json (one file)
```

### 7.1 Stdin

Claude Code sends a JSON object to the status line command. The top-level keys seen on 2.1.328 are `context_window`, `cost`, `cwd`, `effort`, `exceeds_200k_tokens`, `fast_mode`, `model`, `output_style`, `session_id`, `thinking`, `transcript_path`, `version`, `workspace` (`fixtures/claude-code/q7/q7-claude.json:191-204`). No fixture holds a full payload, so the nested shapes are a premise (PH5).

The HUD reads only:

| Key | Use |
|---|---|
| `cwd` (string), else `workspace.current_dir` (string) | The git worker's directory. Else the hook's own cwd. |
| `effort` (string, or an object with a string level; PH5) | The optional segment `effort` (SL§6.1). |
| `model.id` (string; the nested shape is a premise, PH5) | In passthrough only: when its served form (the catalog row `id` when a row matches, else the requested name without `[1m]`, cut to 128 bytes) differs from the status `model`, the model segment shows that served form, with the window of the catalog row whose `id` is the full resolved name (the row `id`, else the name without `[1m]`), before the 128-byte cut (AU10). |

The HUD never reads `cost` (OP5). It shows the served form of the stdin `model` only in passthrough, where the stdin id is the real model id: the catalog row `id` when a row matches, else the requested name, cut to 128 bytes; outside passthrough the stdin `model` is a role name (AU10). It never uses the stdin `context_window` as the model window: the window after a passthrough switch comes from the catalog (AU10). It never uses Claude Code's context numbers for `used`: the §10.2.2 rewrite raises the usage that Claude Code sees, so its numbers are wrong after a trigger.

Today the dispatcher reads stdin with no bound (`crates/zygo/src/cmd/hook.rs:47-49`), and `HookInput::parse` fails on input that is not a JSON object (`crates/zygo-core/src/hook.rs:21-28`), so bad stdin gives no line at all. AU24 changes this for the status line only: its table entry stops the shared read (`reads_stdin: false`, as `token` at `hook.rs:15`), and the hook keeps at most 64 KiB itself, on a worker under the deadline, and discards the rest (AU24).

### 7.2 Proxy status reply

`GET /v1/zygo/sessions/{id}/status` (`crates/zygo-proxy/src/routes.rs:231-235`) returns `SessionStatus` (struct `SessionStatus` in `crates/zygo-proxy/src/client.rs`). The struct has no `deny_unknown_fields`, so new fields are compatible in both directions. Every new field is an `Option` with `#[serde(default)]`, so a reply from an old server parses and each missing field is `None` (acceptance 17).

| Field | Type | New | Meaning |
|---|---|---|---|
| `session`, `profile`, `work`, `used_context`, `compact`, `cache_read_share`, `expires_at`, `usage_note` | — | no | As today. |
| `effective_window` | `Option<u64>` | changed | §10.2.1 `effective` for `model` (AU29). |
| `model` | `Option<String>` | yes | Catalog id of the model of the last main-loop 2xx Messages request with a prompt above 0, stored with the row values of AU29 when the request's usage row is written (`Pending::drop`), under the same condition as `used_context`, also when the stream ends before `message_delta`. Before the first one, the main role's model from the session's config snapshot; in passthrough, absent from the reply until a request is served (AU29). In passthrough the proxy resolves the requested name without `[1m]` to the `id` of the first catalog row with a provider on the client's dialect whose `upstream_model` is that name, else to the name itself (`PassthroughStage::on_request`, `crates/zygo-proxy/src/passthrough.rs`). When the resolved name equals the requested name (an unmatched name, or a matched row whose `id` is the name, as every built-in row is), `passthrough_names` (`crates/zygo-proxy/src/forward.rs`) replaces it with the output of the secret pass (`requested_name`): with `redaction.secrets` on, `body.model` as the pipeline left it; with it off, `row_name`, the pass on the name alone, which gives none on a block match, a panic or another error of the pass. A matched row whose `id` differs from the name keeps that `id`, which the secret pass does not touch. The stored name has `[1m]` removed and is cut to at most 128 bytes on a character boundary; an empty stored name leaves `model` absent. With `redaction.secrets` on, a block (`zygo_redaction_block`) or a pass that cannot finish (`zygo_redaction_unavailable`: a panic or the deadline of the pass) refuses the request before it is served, for every name, so `model` keeps the model of the last served request. The reply is not changed by the HUD. In passthrough the hook resolves the stdin model in the same terms, but without the secret pass, and, when its served form (the catalog row `id`, else the id without `[1m]`, cut to 128 bytes) differs from `model`, shows that form in its place. So the hook and the reply differ only in AU10's secret-pass cases (1) and (2): in case (1), a request that the pass refuses, the hook shows the served form of the name as a switch that was not served; in case (2), a name that the pass changes or empties while its resolved name equals the requested name, the hook shows the raw name as a switch (known limit, AU10). In case (3), a matched row whose `id` differs from the name, both have the row `id`, and nothing shows raw. |
| `context_window` | `Option<u64>` | yes | `facts.context_window` of `model`'s catalog row, taken from the serving config when the request is served and stored (AU29); before the first main-loop request, from the main role's row in the session's config snapshot. After a passthrough switch the hook takes in its place `facts.context_window` of the catalog row whose `id` is the full resolved name of the stdin model (the row `id`, else the id without `[1m]`), before the 128-byte cut, as the proxy takes the windows (`Catalog::get` in `crates/zygo-proxy/src/forward.rs`) (AU10). |
| `threshold` | `Option<u64>` | yes | Present only when a numeric override or the row's `soft_context_window` exists; value = that number, clamped by the safety window (`min`), for `model` (`soft_threshold`, `crates/zygo-proxy/src/window.rs`, made public), from the row values stored at request time from the serving config (AU29; before the first main-loop request, the main role's row in the session's config snapshot). Absent with a safety window alone, with no soft window and no override, and with the override `off` (AU28). |
| `tokens_in` | `Option<u64>` | yes | AU16. |
| `tokens_out` | `Option<u64>` | yes | AU16. |
| `spend_usd` | `Option<f64>` | yes | Session spend (H§7.3). From a local proxy: catalog prices (notional prices in passthrough), 0.0 with no request. From a team server: built-in list prices (AU14). Absent from an old server (AU15). |
| `spend_notional` | `Option<bool>` | yes | `true` for a passthrough session and for every team session. |
| `requests_total` | `Option<u64>` | yes | Requests whose usage has at least one token (AU15). |
| `requests_priced` | `Option<u64>` | yes | Of those, the requests that were priced (AU15: route price or notional price locally; built-in catalog price on a team server). |
| `passthrough` | `Option<bool>` | yes | `SessionState.passthrough` (`session.rs`). |
| `team_session` | `Option<bool>` | yes | `SessionState.team_label.is_some()` (`session.rs`); the label itself is not sent (AU13). |
| `requests_in_flight`, `last_request_end` | — | yes, by WS AU91 | Planned by the workspaces design (WS AU91, approved by WS OP13). The HUD does not use them; WS X1 adds them after the HUD's fields (H§17 note 1). |

### 7.3 Spend

Today the proxy already reads output tokens (`crates/zygo-proxy/src/tee.rs:25-30`) and computes a cost per request for the usage row (`Pending::drop` in `forward.rs`). The session sum keeps only input, cache read and cache write (`PromptUsage` and `SessionState::add_usage` in `session.rs`). The changes:

1. **Price function** (AU5) in `zygo-config`: `Prices::cost(&usage) -> Option<f64>`. `prompt = input + cache_read + cache_write` (§10.2.1). When the table has `long_context` and `prompt > long_context.above`, all rates come from `long_context`; else the base rates. Cache writes follow AU33. Result = Σ tokens × rate ÷ 10⁶; a non-finite result is `None` (AU32).
2. **Catalog tier.** `Prices` (`crates/zygo-config/src/schema.rs:216-223`) gains `long_context: Option<LongContextPrices>` with `above` (tokens) and the four rates. The Haiku row's comment (`catalog.toml:111`, "prices are for prompts up to 100,000 tokens; above that: 0.50 / 2.50 / 0.05 / 1.00") becomes data: `long_context = { above = 100000, input = 0.50, output = 2.50, cache_read = 0.05, cache_write = 1.00 }`. The builder checks the provider's page and records `source` and `verified_on` (§19a). Each Anthropic row also gets `cache_write_5m` (AU33).
3. **Row and session.** `Pending::drop` (`forward.rs`) calls `Prices::cost` once. It writes the row's `estimated_usd` as today (now with the tier rule) and adds to the session: tokens in, tokens out, spend, `requests_total`, `requests_priced`.
4. **Passthrough.** The passthrough stage clears the price (`crates/zygo-proxy/src/passthrough.rs:226`), so the row cost is 0 (§14 keeps this). The stage finds the catalog match by the rule of `passthrough.rs:181-184` and `:200-206`: the first catalog model, in config order, with a provider on the credential type's dialect (`t.dialect`) whose `upstream_model` is the requested name without `[1m]` (a disabled provider counts). It keeps the price of the first provider of that row on `t.dialect` that has a price as `notional_prices`. The session spend uses it; the row does not. No match, or no priced provider: the request is not priced.
5. **Team session.** The team server computes the row's `estimated_usd` with its configured prices, as today, and keeps it in its own database. For the session spend it calls `Prices::cost` a second time with the price table from the built-in catalog of its binary (`zygo_config` built-in data; the first provider of the served model's row that has a price; the served model's catalog id, so the per-request tier test is exact). Its status reply carries that sum with `spend_notional = true` (AU14). No configured price leaves the server.

### 7.4 Usage store

The trimmed count is the sum of `stored_bytes − view_bytes` over the session's `trims` rows (today inside `summary`, `crates/zygo-usage/src/query.rs:179-183`, whose `?1 IS NULL OR session = ?1` form may not use the index), written by the trim hook (`crates/zygo-hooks/src/trim.rs:118-129`). A new `Store::bytes_trimmed(session)` runs `SELECT COALESCE(SUM(MAX(stored_bytes - view_bytes, 0)), 0) FROM trims WHERE session = ?1`, which uses the `trims_session` index (`crates/zygo-usage/src/schema.rs:63`), with the store opened read-only. Today the session id comes from the status reply (`statusline.rs:60-63`), so the count needs a working proxy. The HUD takes the id from `SessionView.session` (`crates/zygo-core/src/session_view.rs:8`) and runs the query on worker 3, apart from the status fetch, bounded by the same deadline and by a 1 s cap; a query that does not finish gives no trimmed segment. `stale` never dims it. The HUD converts the count to tokens (OP1).

### 7.5 Git

The worker uses the pinned git runner of `zygo-work`: `git_run` (`crates/zygo-work/src/repo.rs:99-110`, on `run_bounded_err`, `:52-94`, which kills the child at the deadline) sets `-c core.fsmonitor=false`, `GIT_OPTIONAL_LOCKS=0` and `GIT_TERMINAL_PROMPT=0`; `git_command` (`crates/zygo-config/src/repo_file.rs:79-91`) removes the repository-selecting `GIT_*` and every `GIT_CONFIG*` variable and sets `LC_ALL=C`. `git_run` and `find_checkout` (`repo.rs:119`) are both `pub(crate)`, so `zygo-work` gains one new public function for the HUD, built on `git_run`, that keeps stdout as bytes and adds `GIT_NO_LAZY_FETCH=1`. The HUD adds no fsmonitor override of its own: `rev-parse` and `rev-list` do not run the fsmonitor hook (evidence below), and `git_run` already passes `core.fsmonitor=false`. `zygo-hooks` already depends on `zygo-work`.

1. `git rev-parse --path-format=absolute --show-toplevel --git-dir --git-common-dir --symbolic-full-name HEAD` (150 ms). Linked worktree ⇔ canonical git dir ≠ canonical common dir. This is the same answer as `Checkout.top != Checkout.main_root` (`repo.rs:128-133`) without the `worktree list` call: the main worktree's git dir is the common dir; a linked worktree's git dir is `<common>/worktrees/<id>`; in a bare repository every worktree is linked by both rules. The output is parsed as bytes and must have exactly four lines; a path that holds a newline gives more, and then the worktree and branch are dropped. Name = the final component of `--show-toplevel`, decoded lossily (invalid UTF-8 → U+FFFD), then escaped (H-C6). The fourth line gives the live branch (AU11): `refs/heads/<name>` on a branch, also when a tag has the same name (`--abbrev-ref` would print `heads/<name>` then); the branch is `<name>`. `HEAD` means detached; any other line gives no branch. A non-zero exit gives no git result (an unborn HEAD exits 128). Exception: when the hook's parent ignores SIGCHLD, the kernel reaps git and the exit status is lost, so output that passes the checks counts; an unborn HEAD then shows the worktree with no branch.
2. `git rev-list --left-right --count HEAD...@{upstream} --` (the rest of the 400 ms): `<ahead>\t<behind>`. The `--` ends the revisions, so a file in the cwd named like the range cannot make the argument ambiguous. No upstream, or any error → no ahead/behind marks.

Neither command reads the index or the working tree, so no filter, attribute, submodule or index hook applies. Neither has a fixed output size beyond a few lines; the reader keeps at most 4 KiB.

Evidence (author, git 2.55.0, 2026-11-21, scratch directory `.../scratchpad/op14`): a clone with `core.fsmonitor` set to a script that writes a marker, `core.hooksPath` holding `post-index-change`, `reference-transaction` and `post-checkout` scripts that write markers, and `filter.m.clean` (writes a marker) named in `.gitattributes` for a stat-dirty file. Calls 1 and 2 (and `rev-parse --abbrev-ref --symbolic-full-name @{upstream}`), with `GIT_NO_LAZY_FETCH=1` and `GIT_OPTIONAL_LOCKS=0`, printed `main`, `origin/main`, `0 0` and created no marker. In the partial clone of `.../scratchpad/g2` (`remote.origin.uploadpack` set to a marker script), `GIT_NO_LAZY_FETCH=1` stopped a lazy fetch that otherwise ran the script. (These were the calls before the HUD-2 review: call 1 with `--abbrev-ref HEAD`, call 2 without `--`.)

Evidence for the current calls (HUD-2, git 2.55.0, 2026-11-21): in a plain clone with an upstream, call 1 (`--symbolic-full-name HEAD`) printed the three paths and `refs/heads/main`, and call 2 (with `--`) printed `0	0`. Both exited 0. The no-marker check above was not run again for these calls: the HUD-2 session's worktree guard refuses every git call that configures a program (`-c core.fsmonitor=…`, repository config writes). That check stays open for the current calls until H§14 #25 (HUD-9) or the operator runs it.

Budgets: 400 ms and not 200 ms (author): process start of git on Windows is slow, and the budget runs in parallel with the status fetch, so it adds nothing to the 3 s bound.

### 7.6 Workspace phase (phase 2)

The workspaces build records membership in the session view: `SessionView.workspace: Option<ViewWorkspace>` with `member: Member { ws_id, pane }` (WS AU58; WS node C1). The HUD reads `view.workspace.member.ws_id` from `view.json`, checks it (WS AU84), then reads `paths.workspaces_dir()/<ws_id>/workspace.json` (WS§7.1, WS§7.2; `workspaces_dir` is a `Paths` method, WS C1) without a lock, as the workspace hooks do (WS§9.2; the file is replaced by rename, W-C4). It deserializes `version` and `phase` with its own small serde struct (unknown fields ignored), so `zygo-hooks` gains no dependency on `zygo-workspace`. A missing marker, a bad id, a missing file, a parse error, a `version` other than 1, or a phase outside `building`, `draining`, `stopping`, `down` hides the segment (AU25). For the run time (session run time design T§2.2), the reader also takes, for the member's pane key, `first_started_at`, `zygo_session` and `pending.{zygo_session, started_at}` with its own small serde struct (unknown fields ignored), from the same read. Still no dependency on `zygo-workspace` from the status line module. This part ships with or after the workspaces build (H§17).

### 7.7 Cache and refresh

Claude Code runs the command on its own events and every 30 s (`refreshInterval: 30`, `crates/zygo-launch/src/claude_code.rs:268`).

- **One cache file.** `statusline.json` changes from `{at, line}` (`statusline.rs:20-24`) to `{v: 2, at, outcome, retry_at, latency_ms, status: {at, …}, git: {at, cwd, …}}`. A file without `v: 2` counts as no cache. `outcome` is `ok`, `offline`, `suspended` or `ended` (AU20); `retry_at` is the earliest next status fetch (now + 30 s after `offline` or `suspended`, now + 300 s after `ended`); `latency_ms` is the last successful status fetch time.
- **Numbers only (H-C4).** `status` holds only what segments render: model display name, profile, used, printed window, bar denominator, `⇣` value or `off`, tokens in and out, spend form inputs (value, notional flag, total and priced counts), cache share, mode flags. `git` holds branch, ahead, behind, linked flag, worktree name, and `common_dir`, the canonical common git folder (status line design SL§6.6, P5-6: the plan root; optional, the cache version stays 2).
- **Lease.** A run that finds a part due creates `statusline.lock` with `OpenOptions::create_new`, holding `{tried_at, retry_after}` (`retry_after` = 5 s, longer than the 3 s run). If the file exists, the run does not fetch; it renders from the cache. A lock older than its `retry_after` is left by a dead run: it is removed and taken again. The holder fetches the due parts, writes the whole cache file atomically (a unique temp file, then rename, as `statusline.rs:112-119`), removes `statusline-*.tmp` and `statusline.json.*.tmp` files older than 60 s, and removes the lock.
- **Due.** The status part is due when `now - status.at ≥ 30 s` (or it is missing or in the future) and `now ≥ retry_at`. The git part is due when `now - git.at ≥ 30 s`, or its `cwd` differs from the stdin cwd. A failed or timed-out git try (or a git worker panic) writes the git part with `at = now`, its `cwd` and no data, so it is not due again for 30 s and renders no git segment.
- **cwd change (M3).** Git data whose `cwd` differs from the stdin cwd is never rendered. A cwd change ignores the lease for git: when another run holds the lock, this run runs the git worker anyway, renders its result, and does not write the cache.
- **Fetch cap.** With a status part 90 s old or less, the status fetch waits `clamp(1.5 × latency_ms, 1 s, deadline)`; with none or an older one, it gets the full deadline. The 90 s `stale` rule uses `status.at`.
- The hook prints, then exits. A result that is not in by the print is lost; the next run fetches again when the part is due. There is no write after the print and no early stdout close.
- **Worker panics (C6).** The status line hook installs a silent process-wide panic hook at its start (`guarded` restores the previous hook after its call, `crates/zygo-core/src/hook.rs:77-80`, which is too late for a worker still running), and each worker body runs in `catch_unwind`. A worker panic counts as a failed try of its part and writes at most one stderr line, `zygo hook: statusline <part> failed`.
- The trimmed count is read on every call (AU4), never cached.
- `update.json` (segment 16, K§6.5.5) is read on every call when the view has a `zygo_version`, on a worker that stops at the work end or after the trimmed-count cap, whichever comes first; it is never cached.
- The plan (status line design SL§6.6) is read on every call from the `common_dir` of the git part of this render, on a worker, by the plan budget (200 ms) or the work end, whichever comes first. It starts no git process, and it is never cached. A git part with no `common_dir` gives no plan until it is due again.
- Rendering runs on every call from the cached data plus the fresh inputs (stdin, view, overrides, environment, phase), and, for a passthrough switch only, the config read (the catalog of AU10).

## 8. Status line settings

The style is removed (SL§6.2). The settings are the keys of SL§6.5: `line1`, `drop`, `icons`, `line2` and `colors`.

| Layer | Where | Notes |
|---|---|---|
| Default | the defaults of SL§6.1 to SL§6.5 | |
| User config | `[statusline]` with the keys of SL§6.5 | User config only. The repository file may not set it (§6.1 layer 4 ignores the table with one stderr line). The team config does not carry it. A profile cannot set it (SL-D9). An old `style` key loads with any string value and has no effect; `zygo config check` gives the warning `statusline.style`: `not used; the status line has two lines (remove the key)` (SL§6.2). |
| Launch | The launcher writes the valid keys that user config sets into `view.json` as the object `statusline` (SL§6.5). The object holds `line1`, `drop`, `icons`, `line2` and `colors`. A key with a bad value is not written (a `colors` slot alone: `zygo: [statusline] colors.<slot> ignored: <reason>`), and the launcher prints `zygo: [statusline] <key> ignored: <reason>` (SL-D6). It writes no `statusline_style`; a reader ignores an old one. | The hook loads no config (`statusline.rs:26`). |
| Session | `overrides.json` field `statusline`, an object with the same keys (SL§6.5). The verb `zygo statusline` writes it: each form sets one key, and `reset` removes it. The hook reads each of the keys `line1`, `drop`, `icons`, `line2` and `colors` from it, then from `view.json`, then the default; `colors` is read slot by slot (SL§6.4). A string, or a key or a slot with a bad value, is ignored alone (SL§6.2, SL-D6 rule 4). | Read on every hook call, as other hook-side settings (§17.1 last bullet). |

The verb:

- `zygo statusline [--save]` and `/zygo:statusline [--save]`, with the forms of SL§6.5. Scope: session, `--save` (`Scope::SessionSave`, as `results` at `crates/zygo-core/src/verbs.rs:24`). Summary: `Status line settings`.
- Replies follow the §17.1 N49 note and SL§6.5.
- With no argument, the verb prints the settings and their source, and exits 0, in any session (OpenCode included) and outside one. `zygo help` shows `statusline [line1|drop|icons|line2|color …] — Status line settings (now: default)`, or `changed (<source>)` after a change (SL§6.2).
- The old style words exit 2 with `zygo statusline: the compact and verbose styles are removed; type zygo statusline for the settings` (SL§6.2), `--save` forms included. Any other form that SL§6.5 does not give exits 2 with the usage line of SL§6.5.
- In an OpenCode session the verb works the same as in a Claude Code session **(operator, 2026-11-21)**: a session form stores the setting in `overrides.json` and gives the same reply, `--save` also writes the key to `[statusline]` in user config, and the form with no argument prints the settings and their source. The verb does not read `ZYGO_AGENT` (`crates/zygo/src/cmd/statusline.rs:5`). No zygo surface shows the HUD in an OpenCode session (H§3); a saved setting applies to a later launch.
- The verb writes `overrides.json` only through the shared session writer `set_session` (`crates/zygo/src/cmd/verbs.rs:171`, which loads, applies a `Setting` and saves at `:198-200`), with a new `Setting::Statusline`. So the workspaces mirror of WS AU105 (each code path that changes `overrides.json` also writes the member record) covers it with no extra code.
- `VERB_SPECS` (`crates/zygo-core/src/verbs.rs:20-32`) and `VERBS` (`crates/zygo/src/cmd/verbs.rs:35-49`) gain one entry each. The embedded plugin writes `commands/statusline.md` from `VERB_SPECS` with no extra code (`crates/zygo-plugins/src/embedded.rs:26-33`). The slash path is the shared one (`crates/zygo/src/cmd/mod.rs:358-371`).
- A workspace member keeps the session settings across `down` and `up`, because `member.overrides` saves `overrides.json` (WS§7.2).

## 9. Base-spec changes

| Base section | Change |
|---|---|
| §17, `zygo hook statusline` paragraph | Replace the line format with "The status line is the HUD of `docs/specs/2026-11-21-statusline-hud-design.md`." Keep the N38 note (P-N28-1). The `trimmed` bytes text and the `◇` format end. |
| §17, command table | Add `zygo statusline [compact\|verbose] [--save]` → H§8. |
| §17.1, verb table | Add `statusline [compact\|verbose]` · "Status line style" · session, `--save`. |
| §10.2.4, last bullet | "The status line shows `compact 600k` / `compact off`" becomes "The status line shows the soft or override threshold as `⇣600k`, and `⇣off` for an override of `off`; a safety-only window shows no `⇣` (H§6.1 AU28)." |
| §10.2.2, N15 note, last sentence | `effective_window` is computed for the model of the last main-loop request, else the main role's model (AU29). |
| §7.2 session API, status | The reply gains `model`, `context_window`, `threshold`, `tokens_in`, `tokens_out`, `spend_usd`, `spend_notional`, `requests_total`, `requests_priced`, `passthrough`, `team_session` (H§7.2), first (HUD-5, HUD-6); WS X1 adds the two WS AU91 fields later. A team server sends `spend_usd` at built-in list prices with `spend_notional = true` (AU14). The §7.2 rule "prices … never leave the server" does not change: no configured price leaves the server. |
| §6.3 catalog | `price_usd_per_mtok` may hold `long_context = { above, input, output, cache_read, cache_write }` (H§7.3). |
| §6.3 catalog, cache writes | `price_usd_per_mtok` may hold `cache_write_5m` (AU33). |
| §14 `requests.estimated_usd` | List price × tokens with the long-context tier when the row has one; still 0 for passthrough. |
| §6.1 / config | New table `[statusline]` with `style`; user config only. |
| §10.7, `zygo status` | Trimmed text in tokens, and a `spend:` line (AU26). |
| §14 usage recording | The tee also reads `cache_creation.ephemeral_5m_input_tokens` and `ephemeral_1h_input_tokens` for the cost (AU33); the row keeps one cache-write total. |
| §17, `zygo doctor` | Prints one icon test line (AU2). |
| §20 | Add the checks of H§14. |
| `docs/live-checks.md:77` (W-SHELL part 2) | "shows `zygo ◇`" becomes "shows the stripe, the logo (`𝘇𝘆𝗴𝗼` or `zygo`) and `ctx`". |

## 10. Alternatives rejected

- **Token estimate by word count.** It needs the text or a word count per trim. The usage store has bytes only (`trims`: `stored_bytes`, `view_bytes`, §14), and a new column breaks the "no schema change" non-goal. Bytes ÷ 4 is already the proxy's estimate.
- **Claude Code's stdin `cost`.** Claude Code prices each request as the Anthropic model it thinks it uses. zygo routes roles to other providers, and outside passthrough, in a zygo session, Claude Code's model name is a role name (AU10). The number is wrong (OP5).
- **Claude Code's stdin context numbers for `used`.** The §10.2.2 rewrite raises the usage that Claude Code reads, so Claude Code's own context number jumps to the full window after a trigger.
- **Spend from the local usage store in the hook.** In serve mode the request rows reach the local store only at session end (§14); in passthrough the rows hold 0. The proxy has the correct sums live.
- **Serve mode: the server sends the session spend at the team's configured prices.** Still rejected: a user can divide it by the tokens and get the team's blended price, against §7.2. AU14 sends a spend at the public built-in list prices instead, which reveals nothing that the binary does not already hold.
- **Serve mode: per-model token sums priced on the client** (an earlier draft). It needed a second price path, a bucket protocol for the long-context tier, and version skew between client and server catalogs; AU14 gives the same `≈` value with one price function.
- **Serve mode: no spend at all.** The user then sees no cost in the mode that a team uses most.
- **A format string.** SL§3, SL§8. The rejection of user-customizable segments (OP4) is replaced by SL-D1: line 1 has a layout config (SL§6.3 to SL§6.5).
- **starship or another external prompt tool.** It adds a runtime dependency (against C1, one binary), cannot read the proxy session, and its git module scans the tree with no zygo bound.
- **The git dirty count `●N`** (dropped by OP14). `git status` runs programs that the repository configures. Three critic passes found three vectors (clean, smudge and process filters from several attributes sources; the fsmonitor hook; lazy fetch through `remote.<n>.uploadpack` in a partial clone), each closed only by a git-version-dependent workaround. For a segment that the default HUD does not show, the cost exceeds the value.
- **Plain text only.** It does not meet OP6. The plain set stays as the fallback.
- **Powerline arrow separators with background colors.** They need a patched font even in the plain set, and background colors fail on one of light or dark themes.
- **Caching the rendered line (today).** Stdin values change between calls (model, effort, cwd), and the settings can change mid-session, so the cache must hold data.
- **The team token label as the serve-mode label.** The host of `ZYGO_URL` tells the user the same thing and adds no new value to the status reply.
- **The status reply carries the role-to-model map, or the model of a role, and the hook maps the stdin role (CC-21 option a).** Every reply would grow a field, and a team server would send its role table. The gain is only the lag between `/model` and the next served request outside passthrough. AU10 records the lag instead (author's call, CC-21).
- **The hook reads the effective roles itself (CC-21 option b).** `view.json` holds the role names without their models (`LegendEntry`), and the user config is not the session's view (profile model overrides, a team server's roles), so the hook would show a wrong model.

## 11. Files expected to change

| File | Change |
|---|---|
| `crates/zygo-hooks/src/statusline.rs` | Rewrite: data cache v2, bounded stdin, workers, render for two styles × two icon sets × color modes, width fit. The builder may split it into a `statusline/` module. |
| `crates/zygo/src/cmd/hook.rs` | Table entry `statusline` → `reads_stdin: false` (`:16`). |
| `crates/zygo-core/src/lib.rs` (or a new `tokens.rs`) | `BYTES_PER_TOKEN = 4`. |
| `crates/zygo-core/src/overrides.rs` | Field `statusline: Option<String>` (`:10-20`). |
| `crates/zygo-core/src/session_view.rs` | Field `statusline_style` with a serde default. |
| `crates/zygo-core/src/verbs.rs` | `VerbSpec` for `statusline`. |
| `crates/zygo/src/cmd/verbs.rs` | `VERBS` entry; `Setting::Statusline`. |
| `crates/zygo/src/cmd/statusline.rs` (new) | The verb. |
| `crates/zygo/src/cmd/mod.rs` | CLI subcommand `statusline`. |
| `crates/zygo/src/cmd/status.rs` | Trimmed in tokens (`:65-66`, tests `:117`, `:147`). |
| `crates/zygo/src/cmd/usage.rs` | Add `tokens trimmed (estimate)` (`:102`). |
| `crates/zygo/src/cmd/doctor.rs` | Icon test line. |
| `crates/zygo-proxy/src/session.rs` | `Live` sums: output, spend (built-in list prices on a team server), `requests_total`, `requests_priced`; stored last main-loop model, agent window, effective window and threshold (AU29); `status()` new fields. |
| `crates/zygo-proxy/src/window.rs` | `soft_threshold` public, for the status `threshold` (`:76-83`). |
| `crates/zygo-proxy/src/client.rs` | `SessionStatus` new fields with `#[serde(default)]`. |
| `crates/zygo-proxy/src/forward.rs` | `Pending::drop` uses the price function and feeds the session sums; `notional_prices`; `:350` and `:446` use `BYTES_PER_TOKEN`. |
| `crates/zygo-proxy/src/window.rs` (call site `:133`) and `forward.rs` | Pass the request's agent window to the main-loop store (AU29). |
| `crates/zygo-proxy/src/tee.rs` | Read `cache_creation.ephemeral_5m_input_tokens` and `ephemeral_1h_input_tokens` when present (AU33). |
| `crates/zygo-proxy/src/passthrough.rs` | Keep the matched row's price as `notional_prices` (`:226`). |
| `crates/zygo-proxy/src/routes.rs` | Status reply new fields. |
| `crates/zygo-config/src/schema.rs` | `Prices.long_context`, `Prices::cost`, `cache_write_5m`; `StatuslineConfig`; `Config.statusline`. |
| `crates/zygo-config/data/catalog.toml` | Haiku `long_context` data (`:110-115`); `cache_write_5m` on each Anthropic row: fable 10.0, opus 5.0, sonnet 2.5, haiku 0.125 (`long_context` 0.625) (1.25 × input, AU33). The price tables have no `source` field of their own; the row's `facts.source` and `verified_on` (`catalog.toml:13-14`) cover the row, so the builder checks the price page and updates `verified_on` (§19a). |
| `crates/zygo-config` `config check` | Validate `style`, prices and `long_context` (AU32). The repository-file filter needs no change: it keeps only `KEPT` tables and reports the rest (`crates/zygo-config/src/repo_file.rs:219-229`); a test covers `[statusline]`. |
| `crates/zygo-usage/src/query.rs` | `Store::bytes_trimmed(session)` (H§7.4). |
| `crates/zygo-launch/src/launcher.rs` | Write `statusline_style` into the view. |
| `crates/zygo-work/src/repo.rs` | Public bounded function for the HUD's two git calls. |
| `crates/zygo-plugins/embedded/skills/zygo-cli/SKILL.md` | Mention `zygo statusline`. |
| `Cargo.toml` (workspace), `crates/zygo-hooks/Cargo.toml` | `unicode-width`. |
| `docs/live-checks.md` | W-SHELL part 2 text; new check P-HUD-1. |
| `docs/specs/2026-11-18-zygo-design.md` | Dated notes per H§9. |
| `crates/zygo-hooks/tests/` | Golden files and tests of H§14. |

## 12. Premises to verify

Each premise is checked on the pinned Claude Code version before the work that depends on it. A failed premise applies its fallback and gets a dated note here.

| Id | Premise | Evidence so far | Fallback |
|---|---|---|---|
| PH1 | Claude Code renders SGR colors (16-color and `38;5;n`) in the status line. | The stripe ships (§17 2026-11-20 note). No capture with escapes: `p-n28-1-pane.txt` is a plain `capture-pane`. *(Note 2026-11-22, LIV-1, P-HUD-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux. capture-pane -e on tmux 3.7c: stripe fg 1,3,6, logo bold fg 15, worktree name fg 172 as 38;5;n. `docs/live-checks.md` row P-HUD-1/PH1.)* *(Note 2026-11-22, PRB-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. capture-pane -e on tmux 3.7c of the H§6.3 verbose printf bytes: stripe fg 1,3,6, logo bold fg 15, worktree name fg 172 as 38;5;n. Claude Code rewrites `\e[1;97m` as `\e[1m\e[97m` and puts `\e[38;5;246m` after each reset, so HUD text with no colour of its own shows in grey 246: `fixtures/claude-code/hud/prb-1-verbose.txt` lines 1 and 2. `docs/live-checks.md` row PRB-1/PH1.)* | No 256-color: AU23 always picks the 16-color fallback. No color at all: the HUD prints no escapes and no stripe, as with `NO_COLOR` (no new variable, OP4). |
| PH2 | Claude Code shows a two-row status line output as two rows. | None. *(Note 2026-11-22, LIV-1, P-HUD-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux. verbose shows two rows: the logo row, then the reflection row, on tmux 3.7c at 200 columns. `docs/live-checks.md` row P-HUD-1/PH2.)* *(Note 2026-11-22, PRB-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. the two rows of the H§6.3 verbose printf show as two rows on tmux 3.7c at 200 columns. `docs/live-checks.md` row PRB-1/PH2.)* | Verbose joins its rows into one row (stripe once, three spaces between the parts). |
| PH3 | How Claude Code shows a row wider than its area: cut, or wrapped. | None. *(Note 2026-11-22, LIV-1, P-HUD-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux. cut: at 70 columns the row is whole, 65 of 65 cells shown; at 19 columns, with the width source default 120, a row of 87 cells is cut. `docs/live-checks.md` row P-HUD-1/PH3.)* *(Note 2026-11-22, PRB-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. cut: a row of 302 cells in a 200-column pane shows 196 cells, ruler 193, ends in …: true; the next line does not go on with the row. `docs/live-checks.md` row PRB-1/PH3.)* | Cut: no change. Wrapped: lower the default W to 100. |
| PH4 | The width sources reach the hook: (a) `/dev/tty` opens and `TIOCGWINSZ` gives the terminal (or tmux pane) width, so the hook has a controlling terminal; (b) `COLUMNS` is exported. Also: Claude Code's status area is the full terminal width. | None. `COLUMNS` is a shell variable that shells often do not export. *(Note 2026-11-22, LIV-1, P-HUD-1: failed on Claude Code 2.1.330, tmux 3.7c, Linux. a: width source in tmux at 200 columns: COLUMNS 200; on a pseudo-terminal of 100 columns: COLUMNS 100; b: COLUMNS in the hook: tmux 200, pseudo-terminal 100; c: status area = pane width - 4 at 19 columns, indent 2, right gap 2; row at 70 columns: whole. `docs/live-checks.md` row P-HUD-1/PH4. FIX-5 builds the fallback: H§6.7 fits each row to T − 4.)* *(Note 2026-11-22, PRB-1: failed on Claude Code 2.1.330, tmux 3.7c, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. a: /dev/tty in the command: tmux 200 columns: ENXIO, pseudo-terminal 100 columns: ENXIO; b: COLUMNS: tmux 200, pseudo-terminal 100; c: status area = pane width - 4 at 200 columns, indent 2, right gap 2. The fallback of this row, each row fitted to T − 4 in H§6.7, is built by FIX-5, which is done; PRB-1 names no new node. `docs/live-checks.md` row PRB-1/PH4.)* | A source that fails is skipped; with none, W = 120, which is acceptable (the full compact row of the OP13 data is about 100 cells). If the status area is narrower than the terminal, subtract the difference found by P-HUD-1. |
| PH5 | Shape of stdin `effort` (string, or an object with a string level). | Top-level keys only (`q7-claude.json:191-204`). *(Note 2026-11-22, LIV-1, P-HUD-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux. stdin effort is {"level":"medium"}, an object; stdin keys: session_id transcript_path cwd scratchpad_dir prompt_id effort session_name model workspace version output_style cost context_window exceeds_200k_tokens prompt_cache fast_mode thinking rate_limits. `docs/live-checks.md` row P-HUD-1/PH5.)* *(Note 2026-11-22, PRB-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. stdin effort is of type object, {"level":"medium"}, in every logged run of the tmux and pseudo-terminal sessions; stdin keys of the first run: session_id transcript_path cwd scratchpad_dir effort model workspace version output_style cost context_window exceeds_200k_tokens fast_mode thinking. `docs/live-checks.md` row PRB-1/PH5.)* | Another shape drops the effort part of the model segment. |
| PH6 | Claude Code counts a Nerd private-use glyph as one cell when it lays out the status line. | None. *(Note 2026-11-22, PRB-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. Claude Code counts U+F0645 at cell width 1: the row with 10 glyphs shows 10 fewer ruler cells than the ASCII row, 193 against 183. `docs/live-checks.md` row PRB-1/PH6.)* | No change: H§6.7 already counts 2 cells, so a row is never wider than computed. |
| PH7 | `✂` U+2702 shows in text presentation (1 cell), not as an emoji. | None. *(Note 2026-11-22, PRB-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. cell widths only: Claude Code counts U+2702 at cell width 1: the row with 10 glyphs shows 10 fewer ruler cells than the ASCII row, 193 against 183; tmux 3.7c cell width 1; U+FE0F after it in the compact row: false; text or emoji presentation in a terminal font: not checked. Only cell widths were measured; the text or emoji presentation in a terminal font is not checked. `docs/live-checks.md` row PRB-1/PH7.)* | The Nerd set uses U+F0190 (nf-md-content_cut). |
| PH8 | On Windows, `WT_SESSION` reaches the status line command through Git Bash. | Git Bash runs it (`docs/live-checks.md`, Results row W-SHELL). *(Note 2026-11-22, LIV-2 plan: not run: no Windows machine available to the executor. Fallback applied by default: on Windows the plain set unless `ZYGO_NERD_FONT=1`; AU2 changed, LIV-2 builds it.)* | Windows uses the plain set unless `ZYGO_NERD_FONT=1`. |
| PH9 | Claude Code and the common terminals measure each Mathematical Sans-Serif Bold letter (U+1D5F4-U+1D607, outside the BMP) as one cell, and the user's font or its fallback has the glyphs. Some terminals measure these letters wrongly or show boxes. | None. *(Note 2026-11-22, LIV-1, P-HUD-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux. logo and reflection start at column 6 of the pane on tmux 3.7c; the glyphs of the font are not checked. `docs/live-checks.md` row P-HUD-1/PH9.)* *(Note 2026-11-22, PRB-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. cell widths only: Claude Code counts each logo letter at cell width 1: the row with 20 letters shows 20 fewer ruler cells than the ASCII row, 193 against 173; tmux 3.7c cell width 1; logo and reflection start at column 6 and 6; glyph shapes in a terminal font: not checked. Only cell widths and columns were measured; the glyph shapes of a terminal font are not checked. `docs/live-checks.md` row PRB-1/PH9.)* | The logo becomes plain `zygo` in SGR `1;97` in every icon set (AU8); the reflection stays. |
| PH10 | Windows Terminal, VS Code and other modern Windows terminals set `TERM_PROGRAM` (or `WT_SESSION`), and the value reaches the hook through Git Bash. | None. *(Note 2026-11-22, LIV-2 plan: not run: no Windows machine available to the executor. Fallback applied by default, the same rule as PH8: on Windows every terminal gets the plain set unless `ZYGO_NERD_FONT=1`.)* | Windows uses the plain set unless `ZYGO_NERD_FONT=1`, whatever `WT_SESSION` and `TERM_PROGRAM` hold (AU2). |
| PH11 | Claude Code tolerates a status line command that exits before it reads all of stdin (no error, no lost line). | None. Real payloads are a few KiB, so the detached discard normally reaches end of file first. *(Note 2026-11-22, PRB-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. a command that closes stdin unread and exits at once: each of 3 or more early runs that ended 2.5 s before the last capture showed its line, no run was lost to a stdout error or a missing end, no error text, and the status line went on after the phase; EPIPE likely not exercised: each logged stdin payload is smaller than a 64 KiB pipe buffer, so Claude Code's write likely ended before the command closed stdin. The early command closes fd 0 before it does anything else, but the largest stdin payload logged in this run was 1181 bytes, so Claude Code's write most likely ended in the pipe buffer first; the EPIPE path of Claude Code was likely not exercised. `docs/live-checks.md` row PRB-1/PH11.)* | The hook waits for the discard thread until end of file or the deadline before it exits. |
| PH12 | Observation only: how Claude Code treats a status run that is still going when the next refresh starts, and whether it kills slow runs. | None. *(Note 2026-11-22, LIV-1, P-HUD-1: verified on Claude Code 2.1.330, tmux 3.7c, Linux. observation, refreshInterval 2 s: the first slow run lived 2.16 s of its 3 s bound; the next run started 2.23 s after its start: Claude Code ends the run early; 22 runs in 45 s. `docs/live-checks.md` row P-HUD-1/PH12.)* *(Note 2026-11-22, PRB-1: observed on Claude Code 2.1.330, tmux 3.7c, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. refreshInterval 2 s, a command that sleeps 5 s: Claude Code ends a running command when the next refresh comes; signals seen: TERM; concurrent commands at most: 1; slow line shown: false. `docs/live-checks.md` row PRB-1/PH12.)* | The design does not depend on it: the hook prints within its deadline and exits (AU4); the lease stops runs from piling up fetches. P-HUD-1 records the behavior. |
| PH13 | OpenCode 1.18.16 has no command status line that zygo could set. | The A-9.1 to A-9.5 grades in `docs/conformance/opencode.toml` meet A-9 through the CLI. *(Note 2026-11-22, PRB-1: verified on OpenCode 1.19.6, Linux, with the probe status line command of `scripts/premises/live-hud-probe.sh`, not the zygo HUD. OpenCode 1.19.6: --help and debug --help exit 0 and name no status line; debug config --pure with each of 3 top-level keys drops it: statusLine dropped, statusline dropped, status_line dropped; control: username kept, zygoProbeUnknownKey dropped; nested keys not tested. Method: `opencode --help` and `opencode debug --help`, each with its exit status and output size checked, and `opencode debug config --pure` with `OPENCODE_CONFIG_CONTENT` holding one top-level key at a time, in 3 spellings, `statusLine`, `statusline` and `status_line`, each set to a command object, under a temporary HOME. Nested keys were not tested, for example `tui.statusLine`, `tui.statusline` and `experimental.statusLine`. `docs/live-checks.md` row PRB-1/PH13.)* | If one exists, a later design adds it; v1 keeps `zygo status`. |

**Probe first (author).** Before the build, a probe node installs a temporary `statusLine` command that prints the bytes of the two OP13 `printf` commands and logs its stdin and environment. It checks PH1 (colors), PH2 (two rows), PH4 (`/dev/tty`, `COLUMNS`, status area width), PH5 (`effort` shape), PH9 (logo width), PH11 (early stdin close) and PH12 (overlapping runs) on the pinned Claude Code version, and records each result as a dated note here. A fallback node is planned only for a premise that fails. The full live check P-HUD-1 runs at the end, on the built HUD.

Live check **P-HUD-1** (new, `docs/live-checks.md`): run `zygo claude` in tmux with each style; `capture-pane -e -p` shows the SGR codes (PH1) and two rows for verbose (PH2); a 70-column pane shows the cut or wrap (PH3); the hook logs which width source answered (`/dev/tty`, `COLUMNS`) inside and outside tmux, and the status area width (PH4); with a test seam that makes the status fetch take 5 s and `refreshInterval` 2, the log records whether Claude Code cancels, kills or waits for a run (PH12); the reflection on row 2 starts at the same column as the logo on row 1 (PH9); the hook writes its stdin and environment to a test file under the `test-hooks` feature (PH4, PH5); no recorded upstream request holds HUD text (C7, as P-N28-1).

*(Note 2026-11-22, LIV-1: P-HUD-1 ran with `scripts/premises/live-hud.sh` on Claude Code 2.1.330, tmux 3.7c, Linux. Parts PH1 to PH5, PH9 and PH12 ran through `zygo claude --passthrough` on the stored login. The C7 part ran on the mock upstream, as P-N28-1, because a passthrough request cannot be recorded: verified. HUD shown, verbose with --compact 777k; the logo, the reflection, 777k and 777000 are in none of 2 recorded requests, and 2 hold the tracer prompt; mock upstream. In a 70-column pane the HUD fits its row to the pane by H§6.7 step 1, so no row is wider than the pane there; the script also makes the pane 19 columns wide, below the 20-column limit of H§6.7, so the hook uses another width source and prints a row that is wider than the area, for PH3 and for the status area width of PH4. The "outside tmux" part of PH4 ran on a pseudo-terminal of 100 columns. PH9 compares columns in the tmux grid; the glyphs of a font are not checked. Rows: `docs/live-checks.md` P-HUD-1/PH1 to P-HUD-1/C7.)*

*(Note 2026-11-22, PRB-1: the probe of "Probe first" ran after the build, with `scripts/premises/live-hud-probe.sh` on Claude Code 2.1.330, tmux 3.7c, Linux, and OpenCode 1.19.6. It ran Claude Code directly with a `--settings` file that holds only the probe `statusLine` command at refreshInterval 2, with no prompt, in tmux at 200 columns and on a pseudo-terminal of 100 columns; the command printed the two OP13 `printf` outputs, then ruler rows that measure Claude Code's cell count of U+F0645, U+2702 and the logo letters, then an early exit and a slow run. Beside the ids of this paragraph it also checked PH3, PH6, PH7 and PH13, as the PRB-1 contract asks. PH7 and PH9 compare cell widths in Claude Code's cut and in tmux only; glyph shapes and the presentation of a terminal font are not checked. Round 2 of PRB-1, after a diff review, put each verdict gate under an offline test and ran the probe once more; the words did not change. Results: a dated PRB-1 note in each row; `docs/live-checks.md` rows PRB-1/PH1 to PRB-1/PH13.)*

## 13. Left to the builder

- Module layout of the hook; names of private types.
- How `zygo-work` exposes the git calls (one function or two).
- The exact text of the doctor icon line, and error texts beyond those quoted.
- The fixture values of the golden tests.
- The `long_context` source URL and `verified_on` date for the Haiku row.

## 14. Acceptance

Each item is a test or a command whose output decides it. "Fixture inputs" = one fixed status reply, stdin JSON, git result, trimmed count and environment, kept in the test directory.

**Rendering**

1. Golden tests: line 1, Nerd and plain × color and `NO_COLOR` = 4 golden files (`compact-*.ansi`); each render of the fixture inputs with no config equals its file byte for byte (SL§13 item 1). The verbose style is removed (SL§6.2), and its golden files with it.
2. With color: line 1 starts with the bytes `\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m `, and line 2, when it has content, starts with the same bytes. Then line 1 holds `\x1b[1;97m𝘇𝘆𝗴𝗼\x1b[0m`, and line 2 holds `\x1b[2;37mzʎƃo\x1b[0m`; logo and reflection start at the same column. Plain set: `\x1b[1;97mzygo\x1b[0m` on line 1 and four spaces on line 2. With `NO_COLOR=1`: no line holds `\x1b` or `▌`. With no line 2 content, the output has no `\n` (SL§13 item 4).
3. The fixture data of the OP13 mockups (work `branch:main`, linked worktree `hud-work`, ahead 1, `claude-opus-4.7` (a test catalog row), effort `high`, profile `fast`, local, used 196,000 of 1,000,000, tokens 1,200,000 in and 48,000 out, $3.41, cache 0.92, 92,160 trimmed bytes) renders to the same screen as the `printf` command of H§6.3: the two outputs are parsed by a small VT parser in the test into a grid of (cell, character, style) where style = (intensity, foreground), and the grids are equal (S1, author: the comparison keeps the operator's visual intent of OP13 and lets the emitter change escapes that draw the same screen; listed for operator check; the emitter still uses H§6.4). The comparison drops the final `\n` of the `printf` (H§6.4 step 7: no newline after the last line).
4. Emission examples 1 and 3 of H§6.4 are golden tests: the threshold case and the stale case render to the same grid as their `printf` output (as item 3). A unit test of the emitter covers each transition kind of H§6.4 step 6 (no change; add a part; reset then set) and gap absorption on both sides.
5. Work item markers: `branch:main` → branch icon + `main`, SGR `1;34`, no `branch:` text; `github:o/n#123` → `#123`; `github:a#b#7` → `#7`; `github:o/n` → `github:o/n`; `work-graph:hud/N3` → `◆ hud/N3` (plain `♦`); `beads:zy-a1b2` → `zy-a1b2` with its icon; `x:y` → `x:y`; `nocolon` → `nocolon`. `ZYGO_WORK=""` with no status `work` and git head `feat` → `<U+E0A0> feat` with SGR `34` (plain set: `feat`); `ZYGO_WORK=""`, no status `work`, no git → no work segment. `ZYGO_WORK=branch:main` with git head `feat` → `feat` (live branch); with git head `(detached)` or no git result → `main`. After `zygo work ENG-9` in the session, the HUD still shows the launch-time item.
6. Worktree: cwd in the main worktree → no worktree segment; cwd in a linked worktree at `<tmp>/a/b/feat-hud` → `feat-hud` and no `/` in the segment; a bare repository with two worktrees → each shows its own name; a worktree directory named `x\x1b[31my` → printed as `x\u{1b}[31my`; a 40-character name → 23 characters and `…`. Color `38;5;172` with `COLORTERM=truecolor`, `33` with `TERM=xterm` and no `COLORTERM`.
7. Git marks (the optional segment `git`, in a layout that holds it after the worktree): ahead 1 → `↑1` in SGR `36`; ahead 0 and behind 2 → `↓2`; no upstream → no marks; the default layout shows no git marks; no `●` appears in any output (OP14).

**ctx and threshold**

8. Model window 1,000,000, used 196,000: no `threshold` → `ctx 196k/1m`, no `⇣`; `threshold` 600,000 → `⇣600k`; override `off` → `⇣off`; `threshold` 1,000,000 (not below the window) → no `⇣`. Safety only: model window 200,000, agent window 1,000,000, no soft window, no override (so `effective_window` 180,000 and `threshold` None), used 90,000 → no `⇣`, bar fraction 0.5. Model window unknown → `ctx 196k/-` and no bar, no percent, no `⇣`. `used_context` unknown → `ctx -/1m` and no bar. Window known → the line never holds `/-`. Soft 190,000 with safety 180,000 (model window 200,000) → `threshold` 180,000 → `⇣180k`. Window unknown with `compact = off` → `ctx 196k/- ⇣off`; window unknown with `threshold` 600,000 → no `⇣`. `[1m]`: role `design` on a 200k Claude model called as `design[1m]` (or with an `anthropic-beta` token `context-1m-…`), soft window none, used 150,000 → after that main-loop request the status has `context_window` 200,000 and `effective_window` 180,000 (the safety window for agent window 1,000,000), not none; the bar fraction is 150/180. AU29: after a main-loop request served by another role's model (window 400,000), the status `model` and `context_window` are that model's. Passthrough before the first request → no `model` in the reply. S3: after `zygo compact 150k` with no new request, the next status has `threshold` 150,000 (computed in `status()` from the stored model and agent window). A non-streamed main-loop request stores model and agent window like a streamed one; an OpenCode request on `/anthropic/v1/messages` stores its model with `agent_window(row)`; a request on another route leaves the stored values unchanged.
9. Bar: fractions 0.59, 0.60, 0.84, 0.85 → SGR `32`, `33`, `33`, `31`. 20 % → 1 of 5 cells, and the `percent` segment shows `20%`; used 1 token → 1 cell; used > threshold → all cells. With a threshold of 600k and used 300k, the fraction is 0.5 (AU17). Bar fill matches OP13: 20 % → `▰▱▱▱▱`.

**Spend and tokens**

10. Spend format: 3.414 → `$3.41`; 99.994 → `$99.99`; 99.996 → `$100`; 0.004 → `<$0.01`; 0.005 → `$0.01`; 0 with `requests_total` 1 and `requests_priced` 1 → `$0.00`.
11. `Prices::cost`: Haiku, prompt 100,000 tokens → base rates; prompt 100,001 → all four rates from `long_context`; known values in, known USD out (to 1e-9).
12. AU32: `config check` rejects `input = -1`, `output = nan`, `cache_read = inf` and `above = 0`; a cost that overflows to infinity counts as not priced; spend 123456.0 → `>$99999`. AU33: a usage with 1,000 5-minute and 1,000 1-hour cache-write tokens on a table with `cache_write_5m` prices them at the two rates; without the split all 2,000 use `cache_write`.
13. Local mode, two routed requests on two priced providers: status `spend_usd` = the sum of the two rows' `estimated_usd`; `requests_total = 2`, `requests_priced = 2`; `tokens_in` = Σ(input + cache read + cache write); `tokens_out` = Σ output. HUD `$X.XX` in SGR `32`.
14. Passthrough: rows have `estimated_usd = 0`; status `spend_notional = true` and `spend_usd` = the notional cost; HUD `≈$1.84` with `≈` in SGR `2`. With `spend_notional = true`: one unpriced request of two → `≈$1.84+`; spend 0.004 → `≈<$0.01`; no priced request → `≈$?`. With `spend_notional` absent → no `≈` (`$1.84`).
15. Team session (test server whose configured prices differ from the built-in catalog): status `team_session = true`, `spend_notional = true`, and `spend_usd` = Σ `Prices::cost` with the built-in prices (a request with a prompt above `long_context.above` priced at long rates); no field holds a configured price or cost; the server's row `estimated_usd` uses its configured prices. The HUD shows `≈$X` with `≈` in SGR `2`. A served model missing from the built-in catalog makes `requests_priced < requests_total` → `≈$X+`. The same session through a loopback tunnel (`ZYGO_URL=https://127.0.0.1:…`) shows mode `serve 127.0.0.1`. A local proxy reply has `team_session = false`.
16. Local mode, a provider with no price: `requests_total = 2`, `requests_priced = 1` → `$X.XX+`; `requests_total = 1`, `requests_priced = 0` → `$?`; `requests_total = 0` → `$0.00`. A request with zero tokens (a refusal) counts in neither.
17. An old status reply with none of the new fields parses (every new field `None`); the HUD has no model, mode, tokens, spend or `⇣` segment (`spend_usd`, `passthrough` and `team_session` are absent), keeps ctx as `ctx <used>/-`, and logs no error.

**Trimmed**

18. 92,160 trimmed bytes → Nerd `✂ 23k`, plain `trim 23k`. `zygo status` prints `trimmed 23k tok`. `zygo usage` prints `bytes trimmed: 92160` and `tokens trimmed (estimate): 23040`. `zygo status` in a session prints `spend: $3.41`. A trimmed row inserted between two calls 1 s apart shows at the second call (no trimmed cache). `Store::bytes_trimmed` gives the same value as `summary` for the session; `EXPLAIN QUERY PLAN` names `trims_session`.
19. `rg 'div_ceil\(4\)' crates/zygo-proxy/src` finds nothing; `forward.rs` uses `BYTES_PER_TOKEN`.

**Width**

20. Fixture `width-all`: one status fixture with status data 100 s old (so `stale` shows), a `threshold` of 600k below a 1m window, a linked worktree, and every droppable segment present (work item, worktree, model, profile, ctx with bar, `⇣`, tokens, spend, cache, trimmed); its full line 1 is 115 cells. The fit width W is `COLUMNS` − 4 (H§6.7). `COLUMNS=200` → all segments; `COLUMNS=119` → all segments; `COLUMNS=118` → no trimmed; then each smaller `COLUMNS` removes segments in the H§6.7 order, one test step per segment (the row before a step is whole at `COLUMNS` = its cells + 4 and loses the segment at one less); `COLUMNS=20` → exactly `▌▌▌ 𝘇𝘆𝗴𝗼 <branch icon> main` (stripe, logo, work item; 16 cells). With phase `draining` added, the phase stays at every `COLUMNS`. The stripe and the logo are present at every `COLUMNS`. Width sources: with a test seam for each, `/dev/tty` 90 wins over `COLUMNS` 110; without `/dev/tty`, `COLUMNS`; none → 120; any source giving 5 or 5000 is skipped; `COLUMNS=abc` → skipped. Fit width: `/dev/tty` 90 → 86; `COLUMNS` 110 → 106; `COLUMNS` 20 → 16; no source → 120.
21. Line 1 and line 2 fit separately with their own drop orders (H§6.7, SL§6.8); the reflection keeps its column at every `COLUMNS`.

**Input, deadline, failure**

22. Stdin cases: empty; `[]`; `"x"`; invalid JSON; 10 MiB of JSON; a 1 MiB string in `model.id`; `effort` holding `\x1b]0;x\x07` and U+202E; a valid object followed by 10 MiB of garbage; a writer that sends half an object and then stalls. Each run prints a HUD, parses at most 64 KiB, finishes within 3 s, and prints every stdin string it uses escaped; the stalled writer is parsed (as empty) at 200 ms. Outside passthrough the stdin `model.id` never appears in the output (AU10). In passthrough (`statusline_model_switch`, at the parsed-input plus render seam, no clock): with the status `model` `claude-t-big` (window 1m, `⇣600k`) and the stdin `model.id` `claude-t-small` (catalog window 200k), the model segment is `t-small`, ctx is `<used>/200k`, the percent is against 200k, and no numeric `⇣` shows. The same id, also with `[1m]`, or no stdin `model.id` leaves the status data unchanged. An id with no catalog row shows with `ctx <used>/-`. `⇣off` stays. The upstream name of an alias row that the status already names (served `t-alias`, stdin `claude-t-alias-up`) is no switch and keeps `⇣`, with exactly one catalog load (a counting loader); a switch to it from `claude-t-big` shows `t-alias` with window 400k. An id longer than 128 bytes always loads the catalog once; with no row and a cut that matches the served name, the status data is unchanged. Two ids longer than 128 bytes with the same first 128 bytes, served as the row with the first id and as the alias row `t-long-two` (300k), switch to `t-long-two` with window 300k; when both are row ids, the status data is unchanged (known limit). `claude-`, `claude-[1m]`, and a catalog load not in by the deadline leave the status data unchanged. The window comes from the row whose `id` is the served name (`window_comes_from_the_id_row_when_its_upstream_name_differs`: row `claude-x` with another upstream name on the client's dialect, window 400k; `window_comes_from_the_id_row_when_it_is_on_another_dialect_only`: row `claude-y` on another dialect only, window 300k). `crossover_catalog_is_a_known_limit` pins the fast path: rows `claude-a` (upstream `claude-a-up`, 1m) and `claude-b` (upstream `claude-a`, 200k), served `claude-a` and stdin `claude-a` leave the status data unchanged with no catalog load. `switch_to_an_id_with_control_and_bidi_characters_renders_none_of_them_raw`: a switch to the stdin `model.id` `claude-\x1b]0;pwn\x07\u{202e}evil` renders a line with no raw ESC, BEL or U+202E (H-C6). `base_of_exactly_the_cut_length_with_1m_takes_the_fast_path`: a base of exactly 128 bytes plus `[1m]`, equal to the status `model`, takes the fast path with no catalog load (the length check is on the name without `[1m]`).
23. Deadline: with the `test-hooks` seam blocking the proxy fetch (`statusline.rs:65-76`) and a second seam blocking the git worker, the hook ends within 3 s; the git seam past 400 ms gives no git segments while the proxy segments show.
24. Backoff and lease: a status endpoint that accepts and never answers; five calls 1 s apart with no cache: only the first waits (to the deadline); it writes `outcome = offline` and `retry_at`; the next four make no request and print at once. With a status part 60 s old and `latency_ms` 200, a fetch waits at most 1 s; with `latency_ms` 2,000, at most 3 s (clamped to the deadline); with a part 100 s old, the full deadline. Two runs started together with an expired cache make one status request between them (the second finds `statusline.lock`). A `statusline.lock` 10 s old is removed and taken. After the print the process exits at once. A leftover `statusline.json.123.tmp` 2 minutes old is gone after the next write. A forced panic in the git worker: the HUD prints without git segments, stderr has one line `zygo hook: statusline git failed`, exit 0.
25. Git safety: a repository with `core.fsmonitor`, `core.hooksPath` (`post-index-change`, `reference-transaction`, `post-checkout`), `filter.m.clean` named in `.gitattributes`, `.git/info/attributes` and a global `core.attributesFile`, all writing marker files, every file stat-dirty, and a partial clone whose `remote.origin.uploadpack` writes a marker: after a render no marker exists, and the worktree, branch and ahead/behind show. A fake `git rev-list` that sleeps 1 s → worktree and branch still show (from call 1); the next call within 30 s does not run git (the git part is not due). A cwd change while another run holds the lock: the HUD shows the new cwd's branch, never the old one; the cache keeps the old git part. A git worker that panics → no git segments, one stderr line.
26. Git output: a worktree directory whose name holds invalid UTF-8 → U+FFFD in the name; a directory name that holds a newline → no worktree segment; a renamed file counts once.
27. Cache: two calls 10 s apart with different stdin `effort` → one fetch, two different outputs. A call 31 s later → a second fetch. An old `{at, line}` cache file → a fetch.
28. Proxy unreachable, no cache → work item, worktree, git, trimmed (from `SessionView.session`) and `offline` in SGR `31`; no mode segment. Cached status data 100 s old and the fetch failing → model, ctx, tokens, spend and cache in SGR `2` and `stale`, while work item, worktree, git marks and trimmed keep their colors. Suspended serve session → `suspended`. Status reply `401 zygo_session_unknown` (or `zygo_token_invalid`) with a cache present → the cache has `outcome = ended`; that call and five more calls within 5 minutes each print the local segments and `ended` in SGR `31`, and no model, mode, ctx, tokens, spend or cache segment; none of the five makes a request.
29. Mode: `passthrough = true` → `passthrough`; `team_session = true` → `serve <host of ZYGO_URL>` (also for a loopback host); both `false` → `local`; either field absent → no mode segment.
30. C6: a forced panic in render → empty stdout, exit 0, one stderr line.

**Icons and settings**

31. `ZYGO_NERD_FONT=0` → plain set. `ZYGO_NERD_FONT=1` with `TERM=linux` → Nerd set; Windows build with no `WT_SESSION` and `ZYGO_NERD_FONT=1` → Nerd set. Unset: `TERM=linux` → plain; `TERM=dumb` → plain; Windows build with no `WT_SESSION` and no `TERM_PROGRAM` → plain; Windows build with `WT_SESSION` or `TERM_PROGRAM` set → plain (PH8, PH10 fallback). `ZYGO_NERD_FONT=yes` → automatic rules. `NO_COLOR=1` alone → Nerd icons, no escapes.
32. `zygo doctor` prints one line that holds the Nerd glyphs of H§6.5 and names the active set.
33. `zygo statusline` with no argument → the settings and their source, exit 0, in a session and outside one. The old style words and their `--save` forms → exit 2 with the line of SL§6.2 (SL§13 item 5); any other form that SL§6.5 does not give → exit 2 with the usage line of SL§6.5. `zygo help` lists `statusline [line1|drop|icons|line2|color …] — Status line settings (now: default)`. The embedded plugin has `commands/statusline.md`. An `overrides.json` with `"statusline":"wide"` and a second override → the default HUD, and the second override is in effect; the same for the copy in a member record (SL§13 item 6). With `ZYGO_AGENT=opencode` in a session, the verb gives the same replies and exit codes as in a Claude Code session.
34. A `.zygo.toml` with `[statusline]` → ignored with one stderr line by the existing filter (`repo_file.rs:219-229`); the session renders the default.
35. User config `style = "wide"` (any string) → the config loads; `zygo config check` gives the warning `statusline.style`: `not used; the status line has two lines (remove the key)` and exits 0; the launcher prints nothing for it and writes no `statusline_style` into `view.json`; the HUD is the default (SL§13 item 5).

**Workspace (phase 2, with the workspaces build)**

36. A member session whose `workspace.json` has `phase = "draining"` → `ws draining` right after the logo (`▌▌▌ <logo> ws draining <branch icon> main`) in SGR `31`, at every `COLUMNS`. `phase = "up"` → no phase segment. A non-member session, a missing file or bad JSON → no phase segment and no error. The file is read from `paths.workspaces_dir()`; a marker `ws_id` of `../x` or `ABC` → no phase segment and no file read outside that directory; `version = 2` → no phase segment. `phase = "up"` or `"other"` → no phase segment; `"building"`, `"stopping"`, `"down"` → shown in SGR `33`, `1;31`, `2`.

**Live**

37. P-HUD-1 passes on the pinned Claude Code version, or its fallbacks are applied and noted.
38. W-SHELL part 2 (Windows) passes with the new text. Not run by the executor (2026-11-22: no Windows machine available to it): `docs/live-checks.md:77` gets the new text, part 1 keeps its 2026-11-20 pass (the shell that runs `statusLine` did not change), and the W-SHELL row records part 2 as "not run: no Windows machine"; the stop report and the PR say so. W-SHELL has no fallback cell: a later Windows run that fails part 2 re-opens HUD-8 (rows, logo) or HUD-9 (hook entry) as a new node.

## 15. Brief corrections

Places where the repository contradicts the brief:

1. **Output tokens and per-request cost exist today.** The tee reads `output` (`tee.rs:25-30`); `Pending::drop` writes it and computes `estimated_usd` per request (`Pending::drop` in `forward.rs`). Only the session sum lacks output and cost (`PromptUsage`, `SessionState::add_usage` in `session.rs`).
2. **Serve mode cannot send spend as briefed.** The brief's AU5 says the team server computes it the same way. Prices never leave the server (§7.2, §14 N16 note, `routes.rs:160-162`, `:187`). Resolved by AU14 (lead decision): the team server prices with the public built-in list prices and marks the value notional.
3. **No price tier exists in the schema.** The >100k text is a comment on the Haiku row (`catalog.toml:111`, threshold 100,000), and `Prices` has four flat fields (`schema.rs:216-223`). H§7.3 adds `long_context`.
4. **Passthrough rows cost 0 by design** (`passthrough.rs:184`, `:226`; §14). Notional spend needs the matched row's price kept apart from the row.
5. **Stdin `model` is a role name** outside passthrough in a zygo session (`crates/zygo-launch/src/client/claude_code/mod.rs:189`, `:598`), so a model segment from stdin would show `lead`. There, AU10 takes the model from the proxy. In passthrough the launch sets no model (`:183`, `:579`), so the stdin id is the real model, and AU10 shows its served form (the catalog row `id` when a row matches, else the requested name, cut to 128 bytes) when it differs from the status model.
6. **Only two bytes ÷ 4 sites.** Two lines in `run` (`forward.rs`: the local `count_tokens` estimate and `let estimate`) divide; `string_bytes` is the helper.
7. **Bad stdin already breaks the line.** `run` ignores its input (`statusline.rs:29`), but the dispatcher reads stdin with no bound (`hook.rs:49`) and `HookInput::parse` fails on a non-object (`crates/zygo-core/src/hook.rs:21-28`), so the line is empty.
8. **The cache holds the rendered line** (`statusline.rs:20-24`, `:86-119`). Fresh stdin per call needs a data cache (AU4).
9. **Mode is verbose only**, so it cannot be in the compact drop order of the brief's AU3. H§6.7 puts it first in verbose row 1.
10. **The live fixture has no ANSI.** `p-n28-1-pane.txt:17` is a plain capture and older than the stripe; color and two-row output are unverified (PH1, PH2).
11. **`find_checkout` is `pub(crate)`** (`repo.rs:119`). The HUD needs a public function in `zygo-work`.
12. **`effective_window` is also `None` when the model has no `context_window`** (`effective_for` in `window.rs`), not only with no soft window, an override or a safety window.
13. **The first compact mockup's bar** (2 of 5 cells at 20 %) matched no rounding rule; the OP13 mockups (1 of 5, 2 of 8) match AU18.
14. **`NO_COLOR` is about color only.** The brief's AU2 made it select plain icons; AU2 here does not.
15. **W-SHELL expects `zygo ◇`** (`docs/live-checks.md:77`); the new rows have no `◇`, so the check text changes.
16. **`zygo usage` already shows an estimated cost** (`usage.rs:101`). It gains the tier rule through the shared price function.
17. **Stdin key evidence.** The key list is at `q7-claude.json:191-204`, as the brief says; it lists top-level keys only.
18. **Citation style.** The workspaces design calls its own sections `W§n`; this document writes `WS§n` as the brief asks.
19. **The status call refreshes the session's idle time** (`routes.rs:233`, `accept`). The HUD keeps this behavior; it is not new.

## 16. Not resolved

Nothing. The former S4 (dirty count) is decided by OP14. The former Q1 (serve-mode spend) is resolved by AU14; the operator checks that author's call.


## 17. Plan notes

Author's calls for the planner. WS node ids and HUD node ids refer to `docs/work/phase2/graph.md`.

1. **Branch and order.** The HUD and the workspaces build are one work graph on `feat/workspaces` (`docs/work/phase2/graph.md`), and the HUD nodes come first. The one HUD change to `SessionStatus` is made by HUD-5 and HUD-6 on today's code: HUD-5 adds `#[derive(Default)]` and ends each test literal it breaks in `..Default::default()`; WS X1 then adds its two fields (`requests_in_flight`, `last_request_end`) after the HUD's, changing only `status()` in `session.rs`. HUD-7 adds `statusline_style` with `impl Default` for `SessionView` and ends each view literal in `..Default::default()`; WS C1 then adds only its `workspace` field. The HUD writes its own dated §7.2 note in the base spec (DOC-1); WS D1 writes the W§15 rows after it.
2. **Operator checks.** Plan as written. AU14 (team-server spend at built-in list prices) and S1 (grid comparison in acceptance 3 and 4) are listed for the operator to check at approval. Team-server spend is its own node.
3. **Late nodes.** Two nodes come last: the workspace phase segment (H§7.6; depends on WS C1 and WS W2) and the `zygo up` check of the auto-update design (`docs/specs/2026-11-21-auto-update-design.md`; depends on WS W7). The phase segment reads `view.workspace.member.ws_id` and parses only `version` and `phase` (AU25).
4. **Probe node first** (H§12): it checks PH1, PH2, PH4, PH5, PH9, PH11 and PH12 before the build; P-HUD-1 runs at the end; fallback nodes only for a premise that fails.
5. **AU29 tests.** The agent window is computed at request time and kept in `Pending` (AU29). Checked: the existing assertions in `client_compact_and_status` (`crates/zygo-proxy/tests/session_api.rs`; no request; main role), `status_used_and_effective` (`crates/zygo-proxy/tests/window.rs`; main-loop requests served by the main role's model, no `[1m]`) and `slash_off_disables_and_on_clears` (`crates/zygo/tests/compact_cmd.rs`; no request) keep their expected values, because before the first main-loop request, and when the main role's model serves with no `[1m]`, AU29 gives today's numbers. Those tests gain assertions for `model` and `context_window`; new tests cover `[1m]`, another role's model, a non-streamed request, and an OpenCode request (acceptance 8).
6. **Config node.** One small config-schema node adds `[statusline]` (this design) and `[update]` (auto-update design) together: user config only; both tables are dropped from the team layer, as WS W5 does for `[workspace]`; the repository-file filter already drops them (`crates/zygo-config/src/repo_file.rs:219-229`, `KEPT`). Shared files that the plan must order: `crates/zygo/src/cmd/mod.rs` (CLI subcommands of this design, the auto-update design and the workspaces graph) and base spec §17 (command table and status line paragraph).

## Change log

| Date | Section | Decided by | Reason |
|---|---|---|---|
| 2026-11-21 | H§17 intro and note 1, H§7.2 (row `requests_in_flight`) | author's call (lead decision: one merged graph, HUD first) | The HUD and workspaces graphs are merged with the HUD nodes first, so the HUD makes its `SessionStatus` and `SessionView` changes before WS X1 and C1. |
| 2026-11-21 | H§9 (row §7.2 session API, status) | author's call | The merged graph lands the HUD fields first and WS X1 adds its two fields later, so the row no longer says "in the same change". |
| 2026-11-21 | H§7.5 (calls 1 and 2), AU11 (detached-head note) | author's call (HUD-2 review) | rev-list gets "--" (a file named like the range made it ambiguous); branch read with --symbolic-full-name (a tag named like the branch made --abbrev-ref print heads/<name>). |
| 2026-11-21 | AU11 (no-branch cases), H§7.5 (call 1 SIGCHLD exception; evidence for the current calls) | author's call (HUD-2 review, round 3) | AU11 lists every no-branch case of call 1 (detached, refs/remotes/…, refs/tags/…, empty, any line outside refs/heads/), each with the launch-time-id fallback; with SIGCHLD ignored the exit status is lost, so an unborn HEAD shows the worktree with no branch (kept, not told apart from detached). |
| 2026-11-21 | H§7.2 model row | author's call (HUD-5 review) | matches AU29: stored under the used_context condition |
| 2026-11-21 | AU29, H§7.2 rows context_window and threshold | author's call (HUD-5 review) | status() uses the row values stored at request time from the serving config, so a serve-mode reload does not change them; before the first main-loop request, also after a reload, the main role's row from the session snapshot |
| 2026-11-21 | H§7.2 model row | author's call (HUD-5 review) | the stored model name is at most 128 bytes, cut on a character boundary, so a passthrough client cannot put a long string into every status reply; an empty name stores no model |
| 2026-11-21 | H§1, H§5, AU13, AU20, AU28, H§6.6, H§7.2, H§7.3, H§15 items 1, 6, 12, H§17 note 5 | author's call (HUD-5 review, round 2) | line citations of `session.rs`, `forward.rs`, `window.rs`, `client.rs` and the AU29 test files that HUD-5 moved now name the function, type or test |
| 2026-11-22 | H§12 (rows PH1, PH2, PH3, PH4, PH5, PH9, PH12; note below the P-HUD-1 paragraph) | LIV-1 (live check) | P-HUD-1 ran on Claude Code 2.1.330, tmux 3.7c, Linux; each result is a dated note. |
| 2026-11-22 | H§6.7, H§12 row PH4 (note), H§14 #20 | H§12 PH4 fallback (FIX-5); author's call for: the source order is kept, no source keeps W = 120, the log keeps T | P-HUD-1 on Claude Code 2.1.330: /dev/tty does not answer the hook, COLUMNS is the terminal width, and the status area starts 2 cells in and ends 2 cells before the right edge; the HUD fits its rows to T − 4. |
| 2026-11-22 | AU2, H§12 rows PH8 and PH10 (notes), H§14 #31, #38 | author's call, PH8/PH10/W-SHELL: no Windows machine available to the executor; fallback applied by default | PH8 and PH10 are not run; their fallback applies: on Windows the plain icon set unless `ZYGO_NERD_FONT=1` (node LIV-2 builds it). W-SHELL part 2 is not run; part 1 keeps its 2026-11-20 pass; reported as "not run: no Windows machine". |
| 2026-11-22 | H§12 (rows PH1, PH2, PH3, PH4, PH5, PH6, PH7, PH9, PH11, PH12, PH13; note below the LIV-1 note) | PRB-1 (live probe) | The probe ran on Claude Code 2.1.330, tmux 3.7c, and OpenCode 1.19.6; each result is a dated note. |
| 2026-11-22 | H§12 (PRB-1 notes of rows PH1, PH2, PH3, PH4, PH5, PH6, PH7, PH9, PH11, PH12, PH13; the PRB-1 paragraph) | PRB-1 round 2 (diff review) | The notes hold no bracket; they come from the round 2 run; PH1 records the SGR rewrite, PH4 names FIX-5, PH11 the EPIPE reach, PH13 its method. |
| 2026-11-22 | H-C4, AU30, H§12 row PH8 | LIV-2 (citation fix) | The citations of `docs/live-checks.md` named lines 93 and 104, which moved when rows were added; they now name the Results rows P-N28-1 and W-SHELL. |
| 2026-11-22 | H§12 row PH10 (fallback cell); H§12 LIV-1 notes of rows PH1, PH2, PH3, PH4, PH5, PH9 and the LIV-1 note below the P-HUD-1 paragraph | LIV-2 round 2 (diff review) | The PH10 fallback cell states the rule that LIV-2 built: on Windows the plain set unless `ZYGO_NERD_FONT=1`. The LIV-1 notes hold no parenthesis inside the note body; the words keep their meaning. |
| 2026-11-22 | H§3 (OpenCode bullet), H§8, H§14 #33 | operator, 2026-11-21 ("same as Claude Code"); built by HUD-11 | The `statusline` verb works the same in an OpenCode session as in a Claude Code session and does not read `ZYGO_AGENT`; the text that the session form exits 2 there is replaced. zygo still sets no OpenCode status surface. |
| 2026-11-22 | H§6.6 (token counts and trimmed tokens) | operator | HUD numbers roll over to b after 999m |
| 2026-11-25 | AU9, AU20, H§6.2, H§6.4 (example note, color table), H§6.5, H§6.6, H§6.7, H§6.8, H§7.6 | operator-approved session run time design T§3.1 (2026-11-24); built by RT-3 | The run time segment: its row, groups, color, glyph, form, place in the width order, missing-data rows and the one `workspace.json` read. |
| 2026-11-25 | H§6.8 | author's call | The run time rows named only a `workspace.json` that cannot be read; a readable file whose `members` is not an object or whose pane record does not decode also gives no run time, and the phase still shows (`phase.rs` `member_read`). |
| 2026-11-25 | AU4 (the mail directory read fresh), AU9 (member name and mail groups; text unchanged), AU20 (both segments are local), AU25 (segment order and the verbose gap), H§6.2 (rows 2a and 2b; the note below the table), H§6.4 (rows Member name and Unread mail), H§6.5 (row Mail), H§6.6 (member name width; `99+`), H§6.7 (the never-removed sentence), H§6.8 (member name and unread mail rows) | author's call (ML-15 review F4; FX-10); review fixes (FX-10 round 2) | M§9a adds the member name and unread mail segments and `✉` U+2709. RT-3 (`fab29ce1`) already wrote their AU9 groups, which match `COMPACT` and `ROW_1` in `crates/zygo-hooks/src/statusline/render.rs`; the two H§6.2 rows, their H§6.4 colors (`BOLD` and `fg(33)` in `render.rs`), the H§6.5 Mail row (after Reflection, the glyph table order of FX-11) and the H§6.7 sentence (the `Hud::seg` never-removed arms) complete the amendment. |
| 2026-11-25 | H§3 (OpenCode bullet), H§12 row PH13 | author's call (CF-4 review round 2, pointer correction) | CF-4 generates `docs/conformance.md`, so a line number in it is not stable; the A-9 citations name the A-9.1 to A-9.5 grades and the A-9 cell in `docs/conformance/opencode.toml`. |
| 2026-11-29 | AU10, H§6.2 row 6, H§6.8, H§7.1, H§7.2 rows `model` and `context_window`, H§10, H§14 #22, H§15 item 5 | operator order (CC-21); author's call for non-passthrough (option c) | The HUD lagged /model by up to 60 s. In passthrough it now shows the stdin model and its catalog window at the next run. Outside passthrough the stdin model is a role name and the hook has no role map, so the served model stays (known lag). |
| 2026-11-29 | AU10, H§6.8, H§14 #22 | author's call (CC-21 review round 1) | The proxy reports an alias row by its `id` and cuts the name to 128 bytes, so the stdin model is compared in those terms; the catalog load is bounded by the deadline and falls back to the built-in catalog; the passthrough proxy is the launcher's, so the load uses the launch context; a config edit in the session is a known limit. |
| 2026-11-29 | AU10, H§7.2 | author's call (CC-21 review round 2) | The repository layer cannot set the catalog, so the hook loads with no repository and runs no git; the alias steady state costs one config read per run, stated; the secret pass needs the session's compiled patterns and act-lite values, which the hook cannot build, so a name that a pattern changes or blocks shows raw (known limit); AU10 and H§7.2 now say the same. |
| 2026-11-29 | AU10, H§6.2 row 6, H§6.8, H§7.2 rows `model` and `context_window` | author's call (CC-21 re-plan after review round 3) | After a switch the window comes from the row whose `id` is the served name, the proxy's own rule; the fast path is kept, and a crossover catalog or an `x` / `claude-x` collision is a known limit until the next fetch; the rows say the served form, cut to 128 bytes; the secret-pass limit is git and secrets, not a profile. |
| 2026-11-29 | AU10, H§6.8, H§14 #22 | author's call (CC-21b review round 1) | A stdin name longer than 128 bytes always reads the catalog, and two long row ids with the same cut are a known limit; the window comes from the row whose `id` is the full resolved name, before the cut; a status fetch that runs until the deadline leaves the catalog load no time, so the switch shows on the next run (known limit); H§14 #22 lists the id-row window tests and the crossover pin. |
| 2026-11-29 | AU10, H§7.1, H§7.2, H§15 item 5 | author's call (CC-21b review round 2) | A blocked name: with `redaction.secrets` on the request is refused and the status keeps the old model, with it off the status has no `model`; H§7.1 and H§15 item 5 say the served form, cut to 128 bytes; the cost is one config load (user file read, merge with the built-in layer, pattern compile); after a switch the model segment takes the stale dimming of the status part. |
| 2026-11-29 | AU10, H§7.1, H§7.2, H§7.7 | author's call (CC-21 re-plan 2) | AU10 gives the secret-pass cases as the code does them: a matched row whose `id` differs from the name stores the row `id`, so a change, or a block with `redaction.secrets` off, shows no switch; AU10 records the premise that the stdin `model.id` equals the main-loop `body.model`, and its effect if not; H§7.1 and H§7.2 `context_window` take the window of the row whose `id` is the full resolved name, before the cut; H§7.7 lists the config read among the render inputs, for a passthrough switch only. |
| 2026-11-29 | AU4, AU10, H§7.2 row `model`, H§14 #22 | author's call (CC-21c review round 1) | H§7.2 `model` gives the three secret-pass cases of AU10: the pass's output is stored when the resolved name is the requested name (an unmatched name or a row whose `id` is the name), a row whose `id` differs keeps it, and nothing shows raw then; `zygo_redaction_unavailable` refuses as a block does, and with `redaction.secrets` off `row_name` gives none on a panic; AU10 states that after any switch every run loads the config until a status fetch names the new model; AU4 lists the config read as a fresh input for a passthrough switch only; H§14 #22 names the two CC-21c tests (commit `9a803da9`). |
| 2026-12-01 | AU9 (compact and verbose row 1 groups), AU20 (local segment list), H§6.2 (row 16 and the note below the table), H§6.7 (compact and row 1 lists), H§7.7 (the `update.json` read) | K§6.5.5 (author; lead ruling M17), built by UP-3 | HUD segment 16 for a zygo update. |
| 2026-12-02 | Citation rule, H§1 (last paragraph), H-G5, H§3 (first non-goal; the OpenCode non-goal), H§5 (rows Line 1/line 2, Stripe, Logo, Effective window), OP4, OP7, OP10 to OP13, AU1, AU2, AU3, AU6, AU7, AU8, AU9, AU13, AU17, AU18, AU21, AU25, H§6.2 (table and the note below it), H§6.3, H§6.4 (intro, steps 2, 7 and 8, the run time note, the table), H§6.5 (row Reflection, the plain-set rule), H§6.6 (Percent), H§6.7, H§7.1 (row `effort`), H§8, H§10 (format string, git dirty count, cached line), H§14 (items 1, 2, 3, 7, 9, 18, 20, 21, 22, 33 to 36) | status line design SL§12 (P5-2), built by SL-2 | The status line has two lines and no style: line 1 is the compact row, line 2 is the plan report. Each segment has one text form; `git`, `effort`, `mode` and `percent` are optional segments; the groups and the drop order are the defaults of a layout; colors are slot defaults. |
| 2026-12-02 | AU1, H§8 rows Launch and Session | status line design SL§6.5, SL-D6 (P5-2), built by SL-3 | The key `line2` is built: the launcher writes it into the `statusline` object of `view.json` and prints one line for a bad value; the hook reads it from `overrides.json`, then `view.json`, then the default; a string, or a key with a bad value, is ignored alone. |
| 2026-12-02 | AU1, AU3, AU9, H§8 row Launch | status line design SL§6.3, SL-D6 (P5-3), built by SL-5 | The keys `line1` and `drop` are built: the user sets the layout and the drop order of line 1; the launcher writes them into the `statusline` object of `view.json`. |
| 2026-12-02 | AU1, AU2, H§6.4 (SGR codes), H§8 row Launch | status line design SL§6.4, SL-D7, SL-D8 (P5-4), built by SL-6 | The keys `icons` and `colors` are built: `icons` selects the icon set after `ZYGO_NERD_FONT` (also for the `zygo doctor` icon line); `colors` sets the color of each slot, slot by slot; the launcher writes them into the `statusline` object of `view.json`. |
| 2026-12-02 | H§7.7 (the git part, the plan read) | status line design SL§6.6, SL§12 (P5-6), built by SL-10 | The git part of the cache gets `common_dir` (optional; the cache version stays 2). The hook reads the plan on every call from the `common_dir` of the git part of its render, on a worker by the plan budget or the work end; it starts no git process and does not cache the plan. |
| 2026-12-02 | AU1, H§8 (row Session; the verb, bullets 3 and 4), H§14 (item 33) | status line design SL§6.5, SL-D6 (P5-5), built by SL-7 | The verb `zygo statusline` has the forms of SL§6.5 and writes the `statusline` object of `overrides.json` (and, with `--save`, user config). The no-argument form prints each setting with its source; `zygo help` shows `default` or `changed (<source>)`. The old style words keep the line of SL§6.2; any other form gives the usage line. |
| 2026-12-02 | AU3, H§6.7 (the note on line 2) | status line design SL§6.8 (P5-8), built by SL-14 | Line 2 shows the plan and the plan report, and it is fitted to the width by the steps of SL§6.8. |
| 2026-12-02 | H§3 (the OpenCode non-goal, a note) | status line design SL§6.9 (P5-9), built by SL-18; written by FM-32 (phase 5 D90 R8, D96) | The OpenCode A-9 cell is partial after SL-18: OpenCode meets A-9.8 and A-9.9 through `zygo status` and does not meet A-9.10. |
