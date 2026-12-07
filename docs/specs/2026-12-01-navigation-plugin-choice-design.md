# zygo: navigation plugin choice — design

**Status:** proposed 2026-12-01; approved by the operator 2026-12-01 (pull request #336)
**Date:** 2026-12-01
**Release:** roadmap row P5-44 (`docs/roadmap/phase-5.md`), in release 0.5.1. The row goes to the rendezvous branch `phase-5` (roadmap, "Plan of work" item 4).
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`; §8.6 item 7, §10.5, §11.1, §13.4, §15.2, §15.3, §15.4, §15.7, §15.9, O11, O12, acceptance items 19 and 40a). `NP§n` is a section of this document. Decisions are `NP-Dn`.
**Source:** the operator's statement of 2026-12-01 (NP§1).

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are `file:line` at commit `a07a8439` (branch `docs/phase-5-work-graph`, 2026-12-01).

---

## 1. Intent

The operator's statement **(operator, 2026-12-01)**: "zygo always chooses act101 if available, installs act-lite if not. we should never have both in the same env. i should be able to choose one or the other in a profile."

The behavior that the operator then approved **(operator, 2026-12-01)**: zygo enforces "never both" at launch. When both `act101:act101` and `act101:act-lite` are selected for a session, zygo delivers `act101:act101` only and prints one line that names the plugin it left out. A profile that selects only act-lite still gets act-lite.

What exists today:

- **Both can be delivered.** Selection is set arithmetic with no rule between the two plugins (`crates/zygo-plugins/src/select.rs:108-143`). Delivery takes each selected plugin that passes its checks (`crates/zygo-plugins/src/snapshot.rs:93-124`). The test `enabling_act101_needs_its_own_approval` expects both plugin folders after the approval (`crates/zygo-plugins/tests/builtin.rs:966-970`), as acceptance item 40a says (`docs/specs/2026-11-18-zygo-design.md:1118`).
- **Only the installers choose one.** They enable one plugin and disable the other in the user config (§15.3 note, `docs/specs/2026-11-18-zygo-design.md:780`; `scripts/install.sh:153-160`). A later `zygo plugins enable`, or a profile entry, gives both again.
- **Navigation is lost with act101.** "Navigation present" is true only for `act101:act-lite` (`crates/zygo-launch/src/adapter.rs:150`, `:157-162`). A navigation call is counted only from a server whose name ends with `act-lite` (`crates/zygo-work/src/hooks.rs:367-369`). The sentence names act-lite (`crates/zygo-hooks/src/session_text.rs:10`). Thus a session with act101 selected and act-lite disabled, which is the installers' result when `act` is found, has no navigation sentence and no navigation guard (`crates/zygo-work/src/guards.rs:100`), although act101 serves the same four tools.

## 2. Goals

- **NP-G1** A session never gets both `act101:act101` and `act101:act-lite`.
- **NP-G2** When both are selected and act101 is available, the session gets act101, and one launch line names act-lite as left out.
- **NP-G3** A profile chooses one or the other with the plugin map that exists.
- **NP-G4** The navigation sentence and the navigation guard work with the plugin that was delivered, act101 included.

## 3. Non-goals

- A new config key. The plugin map of a profile and `[plugins] enable` / `disable` are sufficient.
- The zygo binary installs a program. It still installs none (§15.3). The installers install act-lite when neither program is found; that rule does not change.
- The launch selects a plugin that the user or the profile did not select. When only act101 is selected and it cannot be delivered, act-lite is not added.
- A change to the selection order of §15.2. The choice is made at delivery, after selection.
- A language list for act101. The navigation guard keeps the list that is compiled for the pinned act-lite (NP§6.3).
- A change to `zygo doctor` (NP-D6).
- A rule for other pairs of plugins.

## 4. Constraints

- **NP-C1** The two clients deliver plugins in two forms: the session snapshot (Claude Code) and the converted store plugins (OpenCode) (`crates/zygo-launch/src/adapter.rs:62-66`). The rule must give the same plugin set in both.
- **NP-C2** A launch line is not a `plugins: partial` condition. A text in `details` gives `plugins: partial` (`crates/zygo-plugins/src/snapshot.rs:386-388`); the line of this design must not.
- **NP-C3** A `view.json` of an older zygo has no new field and must load (`crates/zygo-core/src/session_view.rs:21-59` gives each later field a default).
- **NP-C4** No CI test needs the program `act` or the program `act-lite`. The tests use stub programs, as `crates/zygo-launch/tests/plugin_delivery_store.rs:101-103` does.

## 5. Terms

- **Navigation plugins**: `act101:act101` and `act101:act-lite`, in this order of preference. They are matched by the marketplace name `act101` and the plugin name, as today (`crates/zygo-launch/src/adapter.rs:150`).
- **Candidate**: a navigation plugin that passes each delivery check of today: it is selected, it is in the store from the configured source, its store copy is intact, its name is free, and its code is approved (§15.7) (`crates/zygo-plugins/src/snapshot.rs:99-119`).
- **Available**: a candidate of which one MCP server or more stays in after the command check of §15.3 (`filter_mcp`, `crates/zygo-plugins/src/snapshot.rs:240-259`).
- **Choice line**: the line of NP§6.2.
- **Navigation plugin of a session**: the term of NP§6.3.

## 6. Decided approach

### 6.1 The choice at delivery

**Decision (operator, 2026-12-01).** A session never gets both navigation plugins. When both are selected, act101 is delivered and act-lite is left out. The meaning of "available" and the cases below are the author's **(author)**.

The rule applies only when both navigation plugins are candidates:

- act101 is available: act-lite is left out.
- act101 is not available (no command of its MCP servers is found): act101 is left out and act-lite is delivered. The operator's words "chooses act101 if available" give this case.

In each other case there is one candidate or none, and delivery is as today.

| Case | Delivered | Lines |
|---|---|---|
| Both selected, both approved, `act` found | `act101:act101` only | choice line A |
| Both selected, both approved, `act` found, `act-lite` not found | `act101:act101` only | choice line A; no missing-command line for act-lite |
| Both selected, both approved, `act` not found | `act101:act-lite` only | choice line B; no missing-command line for act101 |
| Both selected, both approved, neither command found | `act101:act-lite` only, with no MCP server | choice line B, and the §15.3 missing-command line of act-lite |
| Both selected, act101 code not approved | `act101:act-lite` only | the approval line of today for act101 (`snapshot.rs:117`); no choice line |
| Both selected, act101 not in the store, or its store copy not intact | `act101:act-lite` only | as today; no choice line |
| Both selected, act-lite is not a candidate | `act101:act101`, when it is a candidate | as today; no choice line |
| Only act101 selected | `act101:act101`, when it is a candidate; with `act` not found it keeps its skills and loses its MCP server, as today | as today |
| Only act-lite selected | `act101:act-lite`, as today | as today |
| None selected | none | none |

The details **(author)**:

- **Where.** The rule is in `deliver_from` (`crates/zygo-plugins/src/snapshot.rs:93`), after its loop. The snapshot (`snapshot_in`, `:331`), the OpenCode delivery (`delivered_in`, `:128`) and `zygo plugins list` (`crates/zygo-plugins/src/select.rs:330`) all read its result, so the three give one plugin set (NP-C1).
- **The command check.** `deliver_from` gets the launch `PATH`. `snapshot_in` and `list` hold it already (`snapshot.rs:305`, `select.rs:273`). `delivered_in` gets a parameter for it; its callers hold a `PATH` (`crates/zygo-launch/src/adapter.rs:156` has `req.search`; `crates/zygo/src/cmd/plugins.rs:73` reads the environment as `:62` does). The check reads `.mcp.json` from the store through `read_verified` and `filter_mcp`, as `list` does (`select.rs:294-303`). A `.mcp.json` that cannot be read or has no server gives "not available".
- **A required plugin.** The rule applies also when a team config marks a navigation plugin `required` (§15.2). The operator's rule has no exception, and the choice line names the plugin.
- **A later failure.** When the plugin that the rule kept fails at the session write (`snapshot.rs:350-360`), the session has no navigation plugin and the launch prints `plugins: partial`, as today for each plugin. The other plugin is not put back.

### 6.2 The choice line

**Decision (operator, 2026-12-01).** The launch prints one line that names the plugin that was left out. The texts and the places are the author's **(author)**.

| Id | When | Line |
|---|---|---|
| A | act-lite is left out | `plugin act101:act-lite: left out; act101:act101 is the navigation plugin` |
| B | act101 is left out | `plugin act101:act101: left out, <command> not found; act101:act-lite is the navigation plugin` |

- The form is that of the launch plugin lines of today: `plugin <marketplace>:<plugin>: <text>` (`snapshot.rs:117`, `:370-371`).
- `<command>` is the command of the first MCP server of act101 whose command is not found (`act` for the pinned plugin). It goes through `zygo_core::esc`, as in the missing-command line (`snapshot.rs:370`).
- *(Note 2026-12-01, lead, D33 of the phase 5 work program, node NP-2: when act101 is a candidate but its `.mcp.json` cannot be read or has no server, there is no `<command>`. act101 is left out (NP§6.1) and the line is B′: `plugin act101:act101: left out, no MCP server; act101:act-lite is the navigation plugin`.)*
- **At launch.** The line is in `Delivered.lines`, after the approval lines. It is not in `details` (NP-C2). Claude Code prints the lines of the snapshot (`snapshot.rs:346`; `crates/zygo-launch/src/launcher.rs:688-690`). OpenCode prints the lines of the delivered value (`crates/zygo-launch/src/client/opencode/mod.rs:304`). Each launch prints the line once.
- **`zygo plugins list`.** `Delivered` gets a field that holds the choice line, or nothing. `list` prints it after the rows, indented by two spaces, before the delivery details (`select.rs:330`). The row of the left-out plugin does not change. `list` reads no profile (`crates/zygo/src/cmd/plugins.rs:62`), so it shows the choice for the user config only, as it does for each plugin today.
- **`zygo doctor`.** No change. `doctor` reports the store and the commands of each selected plugin and makes no delivery decision; it has no approval state (`crates/zygo/src/cmd/doctor.rs:423-439`). `zygo plugins list` is the command that shows delivery.

### 6.3 Navigation with the delivered plugin **(author)**

Today navigation is lost with act101 (NP§1). The smallest correct rule:

- **Navigation plugin of a session**: the first navigation plugin, in the order of NP§5, that is delivered with one MCP server or more in. After NP§6.1 a session has one navigation plugin at most.
- **Navigation present**: the session has a navigation plugin. For `act101:act-lite` this is the definition of today (§10.5).
- **The record.** `PluginDelivery` gets `navigation_plugin: Option<&'static str>` (the plugin name, `act101` or `act-lite`); `navigation` stays and is true when the new field holds a name (`crates/zygo-launch/src/adapter.rs:136-141`). `SessionView` gets `navigation_plugin: Option<String>` with a serde default (`crates/zygo-core/src/session_view.rs:23`). A view with `navigation` true and no name reads as `act-lite` (NP-C3).
- **The sentence** (§8.6 item 7): `Use <name>'s skeleton, symbols or repo_outline before reading a whole source file.`, with `<name>` the plugin name. For act-lite the text is the text of today (`crates/zygo-hooks/src/session_text.rs:10`).
- **A navigation call**: a call to `skeleton`, `symbols`, `symbols_batch` or `repo_outline` of an MCP server whose name ends with `act-lite` or with `act101` (`crates/zygo-work/src/hooks.rs:286`, `:367-369`). The path keys do not change (`hooks.rs:287`): act101 uses `file`, `files` and `path` (premise NP-P1).
- **The guard** (§13.4) runs when navigation is present, as today (`crates/zygo-work/src/guards.rs:100`). Its text does not change; it names no plugin.
- **Source file.** The guard keeps the language list that is compiled for the pinned act-lite (`crates/zygo-work/src/guards.rs:410-414`), also with act101. act101 reads more languages; a file outside the list gets no guard, as today.
- **The version check of act-lite** (`crates/zygo-launch/src/launcher.rs:692-700`) runs only when the navigation plugin is act-lite.
- **The shared names.** The two plugin ids are one public constant, `zygo_plugins::select::NAV_PLUGINS: [(&str, &str); 2]`, in the order of NP§5. The delivery rule and the adapter read it.

### 6.4 A profile chooses **(operator: the need; author: the form)**

A profile chooses with its `plugins` map (§11.1; `crates/zygo-config/src/profile.rs:22`). `true` adds a plugin to the selection and `false` removes it (`crates/zygo-plugins/src/select.rs:129-140`). A profile that must give act-lite on a machine where act101 is enabled names both:

```toml
[profile.lite]
plugins = { "act101:act-lite" = true, "act101:act101" = false }
```

A profile that must give act101 names `"act101:act101" = true`; the entry for act-lite is not necessary, because act101 is preferred. A profile that sets only `"act101:act-lite" = true`, on a machine where act101 is enabled and available, gets act101 and choice line A: the selection then holds both. The line tells the user why.

### 6.5 The installers **(author)**

No change. The installers enable one plugin and disable the other (`docs/specs/2026-11-18-zygo-design.md:780`), which agrees with the rule: the selection that they write holds one navigation plugin. The zygo binary installs no program.

### 6.6 Flows and hostile input

- **Normal path.** The installers found `act`: only act101 is selected; it is delivered; navigation is present with the name `act101`.
- **Both selected.** The user ran `zygo plugins enable act101:act-lite` later: each launch delivers act101 and prints choice line A; `zygo plugins list` shows the line.
- **A failure partway.** `act` is removed from `PATH`: the next launch delivers act-lite and prints choice line B. The approval of act101 changes (its code changed at a marketplace update): act101 is no candidate; act-lite is delivered, and the approval line says what to run.
- **Two actors.** Two launches read the store under the shared store lock, as today; the rule reads no other state.
- **Each other entry.** A workspace member launch and a resume use the same launcher path. Passthrough and `zygo serve` do not change plugin delivery.
- **Hostile input.** (1) The command name in choice line B comes from the `.mcp.json` of a marketplace; it goes through `esc`. (2) A marketplace of another source with the name `act101` is matched as today; its plugins pass the approval of §15.7 before the rule sees them. (3) An MCP server of another plugin whose name ends with `act101` counts as a navigation server; the same holds today for `act-lite`, and the only effect is a guard that is satisfied.

## 7. Decisions

| Id | Decision | By |
|---|---|---|
| NP-D1 | A session never gets both navigation plugins; zygo chooses act101 when it is available | operator, 2026-12-01 |
| NP-D2 | Both selected: act101 only, and one launch line names the left-out plugin; only act-lite selected: act-lite | operator, 2026-12-01 |
| NP-D3 | A profile chooses with the plugin map that exists; no new key | operator (the need), author (the form) |
| NP-D4 | "Available" is: a candidate (selected, in the store, intact, approved) with one MCP server or more whose command is found | author |
| NP-D5 | act101 selected and not available: act-lite is delivered when it is selected; with a missing command, act101 is left out fully and choice line B is printed | author |
| NP-D6 | The choice line is a launch line, not a `partial` detail; `zygo plugins list` prints it; `zygo doctor` does not change | author |
| NP-D7 | The rule is in `deliver_from`, for both client forms and for `list` | author |
| NP-D8 | Navigation present, the sentence and the navigation call follow the delivered navigation plugin; the sentence names it | author |
| NP-D9 | The guard keeps the compiled act-lite language list with act101; the act-lite version check runs only for act-lite | author |
| NP-D10 | The rule applies to a `required` navigation plugin too | author |
| NP-D11 | The installers and the "installs no program" rule do not change; the launch adds no plugin to the selection | author |

## 8. Alternatives considered and rejected

- **"Available" is "selected" only.** With act101 selected and not approved, or with `act` not on `PATH`, the session then has no navigation tools although act-lite is selected and works. The operator's words "if available" exclude it.
- **The rule in the selection (§15.2).** The selection has no store, no approval state and no `PATH` (`select.rs:108`), so it cannot know "available". `zygo plugins list` and the profile validation read the selection and would show a plugin as not selected that the user selected.
- **The rule in each adapter.** The Claude Code snapshot is written before the adapter sees it (`adapter.rs:146`); two adapters would hold the rule twice (NP-C1).
- **A config key `navigation.plugin = "act101" | "act-lite"`.** The plugin map gives the same choice (NP§6.4); a key would be a second owner of one fact.
- **A profile entry `true` for one navigation plugin removes the other.** The profile map would then mean two things, and §15.2 would get a special case. Two entries give the result with no new rule, and choice line A tells the user.
- **Refuse the launch when both are selected.** The operator approved "deliver act101 only and print one line".
- **The launch disables act-lite in the user config.** A launch does not write the user config; a profile that selects act-lite would be changed by a launch with another profile.
- **A sentence with no plugin name.** It changes the text of each act-lite session and removes the hint that tells the model which tools are meant.
- **Navigation with act101 as a non-goal.** The rule of NP§6.1 makes act101 the plugin of each session where both are selected; without NP§6.3 that session loses the sentence and the guard that it has today through act-lite.
- **A `zygo doctor` line for the choice.** `doctor` would need the approval state and the delivery rule; `zygo plugins list` shows the same fact (NP-D6).

## 9. Files to create or change

| File | Part | Why |
|---|---|---|
| `crates/zygo-plugins/src/select.rs` | NP§6.3, NP§6.2 | `NAV_PLUGINS`; `list` prints the choice line |
| `crates/zygo-plugins/src/snapshot.rs` | NP§6.1, NP§6.2 | the rule in `deliver_from`; the `PATH` parameter of `deliver_from` and `delivered_in`; the field of `Delivered` |
| `crates/zygo-launch/src/adapter.rs` | NP§6.3, NP§6.1 | the navigation plugin of the two delivery forms; `PluginDelivery.navigation_plugin`; the `PATH` argument of `delivered_in` |
| `crates/zygo-launch/src/launcher.rs` | NP§6.3 | the view field; the act-lite version check only for act-lite |
| `crates/zygo-core/src/session_view.rs` | NP§6.3 | `navigation_plugin` |
| `crates/zygo-hooks/src/session_text.rs` | NP§6.3 | the sentence with the plugin name |
| `crates/zygo-work/src/hooks.rs` | NP§6.3 | the navigation call of an `act101` server |
| `crates/zygo/src/cmd/plugins.rs` | NP§6.1 | the `PATH` argument of `delivered_in` |
| `crates/zygo-plugins/tests/builtin.rs` | NP§6.1 | `enabling_act101_needs_its_own_approval` (`:954-971`): after the approval the session holds one plugin folder and the choice line; new cases |
| `crates/zygo-plugins/tests/snapshot.rs`, `crates/zygo-launch/tests/plugin_delivery.rs` | NP§6.1 | the callers of `delivered_in` (`snapshot.rs:259`, `:408`, `:446`, `:451`, `:621`; `plugin_delivery.rs:103`); new cases for `list` |
| `crates/zygo-launch/tests/plugin_delivery_store.rs`, `crates/zygo-launch/tests/launch_plugin_lines.rs` | NP§6.3, NP§6.1 | an `act101` plugin and a stub `act` in the store fixture; the `PluginDelivery` literal (`launch_plugin_lines.rs:58`) |
| `crates/zygo-work/tests/nav_client.rs`, `crates/zygo-work/tests/guards.rs`, `crates/zygo-hooks/tests/session_text.rs`, `crates/zygo-core/tests/core_basics.rs` | NP§6.3 | the tool names of act101; the guard with an act101 view; the sentence; the view field and its default |
| `docs/specs/2026-11-18-zygo-design.md` | NP§12 | the base-spec changes |
| `docs/install.md`, `README.md` | NP§12 | the rule in the user text |

## 10. Left to the builder

- The name of the field of `Delivered` that holds the choice line, and the private helper that makes the rule.
- If the OpenCode form of "one MCP server or more in" keeps the test of today, "no command is missing" (`adapter.rs:160-161`), or reads the kept servers. The two give the same result for both pinned plugins, which have one server each.
- The stub programs and the store fixture of the tests (an `act101` plugin with code, an approval, a program `act`).
- The list of tests whose expected value changes because a `delivered_in` call gets one more argument.

## 11. Premises

| Id | Premise | Confirmed by | If it does not hold |
|---|---|---|---|
| NP-P1 | The MCP server of `act101:act101` has the name `act101` and the command `act`. It serves `skeleton` and `symbols` (path key `file`), `symbols_batch` (`files`) and `repo_outline` (`path`). The Claude Code tool names are `mcp__plugin_act101_act101__<tool>`. | Observed 2026-12-01 in a Claude Code session that zygo started with `act101:act101` delivered (act 2.9.7, marketplace tag v2.9.2): the `.mcp.json` of the delivered plugin, and the tool definitions of the four tools. It is not a repository fixture: `scripts/check-premises.sh` has a fixed id list (`:15`) and CI has no `act` program (NP-C4). | The row measures again when `act` is on the `PATH` of its executor (`act mcp serve`, `tools/list`). When a name or a key differs, the row uses the measured name for the act101 server and adds a dated note to this row. When the four tools do not exist, navigation is not present with act101 (the definition of NP§6.3 then holds for act-lite only), the row adds a dated note, and NP§6.1 does not change. When the executor has no `act`, the names of this row apply. |

## 12. Base-spec changes

All in `docs/specs/2026-11-18-zygo-design.md`. Each changed text gets the mark *(changed 2026-12-01, navigation plugin choice design)*.

| Place | Change |
|---|---|
| §8.6 item 7 (`:410`) | The navigation sentence becomes: "Use `<name>`'s skeleton, symbols or repo_outline before reading a whole source file.", where `<name>` is the navigation plugin of the session (`act-lite` or `act101`, §10.5). |
| §10.5 first paragraph (`:522`) | Add: "When `act101:act101` is selected and available, it gives code navigation in place of act-lite; a session never gets both (navigation plugin choice design NP§6.1)." |
| §10.5 "Navigation present" (`:526`) | New text: "**Navigation present** for a session: the session has a navigation plugin. The navigation plugin is `act101:act101` when it is delivered with an MCP server; else `act101:act-lite` when it is selected (§15.2) and its MCP command is found on `PATH` at launch (§15.3). Only then does the session text carry the navigation sentence (§8.6) and the navigation guard (§13.4) run." |
| §10.5 "Source file" (`:527`) | Add: "The list of the pinned act-lite applies also when the navigation plugin is act101. The version check of act-lite runs only when the navigation plugin is act-lite." |
| §10.5 "navigation call" (`:528`) | "the act-lite MCP server's" becomes "the MCP server of the navigation plugin (a server whose name ends with `act-lite` or `act101`)". |
| §15.2 (`:774`) | Add a bullet: "Of the two navigation plugins `act101:act101` and `act101:act-lite`, a session gets one at most. When both are selected and can be delivered, `act101:act101` is delivered if one of its MCP commands is found; else `act101:act-lite` is delivered. The launch prints one line that names the plugin that was left out (NP§6.1, NP§6.2)." |
| §15.3 "Missing commands" (`:780`) | Add after the first sentence: "A navigation plugin that the choice of §15.2 left out gets no missing-command line." The note on the installers does not change. |
| §15.4 (`:791`) | "Navigation is switched by selecting or deselecting `act101:act-lite`" becomes "Navigation is switched by selecting or deselecting the navigation plugins `act101:act-lite` and `act101:act101`". |
| §15.9 (`:826-827`) | Add a bullet: "When both are selected, a session gets `act101:act101` only, when it is available (§15.2)." |
| O11 (`:943`) | Add: "When both are selected, a session gets one of them: `act101` when it is available (operator, 2026-12-01)." |
| O12 (`:944`) | "come from act-lite" becomes "come from act-lite, or from act101 when it is the navigation plugin". |
| Acceptance, new item 19a | "With only `act101:act101` selected and approved and a stub `act` on `PATH`, the session text has the navigation sentence with the name `act101`, and the navigation guard at `enforce` denies a `Read` of a 500-line Rust file with no earlier `skeleton` call of the act101 server; after such a call it permits the `Read`." |
| Acceptance item 40a (`:1118`) | New text: "40a. *(A1; changed 2026-12-01, navigation plugin choice design)* With no user config, a Claude Code launch delivers `act101:act-lite` (skills and MCP server) and not `act101:act101`. After `zygo plugins enable act101:act101` and approval, with `act` on `PATH`, the launch delivers `act101:act101` only and prints `plugin act101:act-lite: left out; act101:act101 is the navigation plugin`. With `act` absent from `PATH`, the launch delivers `act101:act-lite` only and prints `plugin act101:act101: left out, act not found; act101:act-lite is the navigation plugin`. A profile with `"act101:act-lite" = true` and `"act101:act101" = false` gets `act101:act-lite` only and no such line. An OpenCode launch delivers the same plugin and prints the same line." |

Other documents:

| Place | Change |
|---|---|
| `docs/install.md` "Code navigation" (`:45`) | Add after "To change it later, run those commands yourself.": "A session never gets both plugins. When both are enabled, zygo delivers `act101:act101` if `act` is found and prints one line that names the plugin it left out. A profile chooses one with its `plugins` map, for example `plugins = { "act101:act-lite" = true, "act101:act101" = false }`." |
| `README.md` (`:3`, `:62`, `:95`) | "the act-lite plugin" gets "or the act101 plugin, when you enable it and `act` is installed"; one sentence that a session gets one of the two. |

Acceptance item 19 (`:1074`) and item 38a (`:1114`) stay true and do not change.

## 13. Acceptance

Each item is a test. All items: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures. No test starts the real `act` or `act-lite` (NP-C4).

**Navigation with the delivered plugin (NP§6.3).**

1. A `PostToolUse` of `mcp__plugin_act101_act101__skeleton` with `{"file": "src/lib.rs"}` on Claude Code, and of `act101-act101_symbols_batch` with `{"files": [...]}` on OpenCode, each writes a `navigated` line. `mcp__plugin_act101_other__skeleton` writes none. Each case of today in `navigation_reads_the_client_tool_names` keeps its result.
2. `mechanics` of a view with `navigation` true and `navigation_plugin` `act101` holds `Use act101's skeleton, symbols or repo_outline before reading a whole source file.`; with `act-lite`, and with no name, it holds the sentence of today; with `navigation` false it holds neither.
3. A `view.json` with no `navigation_plugin` field loads; a view with the field saves and loads to an equal value.
4. A store with only `act101:act101` selected and approved and a stub `act` on the launch `PATH`: the delivery of each client has `navigation` true and `navigation_plugin` `act101`. With `act` absent: `navigation` false and no name.
5. The store of today with `act101:act-lite` and a stub `act-lite`: `navigation` true and `navigation_plugin` `act-lite`; the four tests of today in `plugin_delivery_store.rs:178-216` pass with no change of their expected values.
6. With a view whose navigation plugin is `act101`, the guard at `enforce` denies a `Read` with no `limit` of a 500-line Rust file; after the `skeleton` call of item 1 on that file it permits the `Read` (base-spec item 19a).

**The choice (NP§6.1, NP§6.2, NP§6.4).**

7. Both selected, both approved, stub `act` and stub `act-lite` on `PATH`: the Claude Code snapshot holds the folder of act101 and no folder of act-lite; the lines are exactly choice line A; no `plugins: partial`. The OpenCode delivered value holds `act101:act101` and not `act101:act-lite`, and its `lines` hold choice line A once.
8. As item 7 with no `act-lite` on `PATH`: the same result, and no line `plugin act101:act-lite: act-lite not found`.
9. Both selected, both approved, no `act` on `PATH`, stub `act-lite`: act-lite only; the lines are exactly choice line B with `act`; no line `plugin act101:act101: act not found`; the navigation plugin is `act-lite`.
10. As item 9 with neither program: act-lite only, with no MCP server; the lines are the missing-command line of act-lite and choice line B; navigation is not present.
11. Both selected, act101 not approved: act-lite only; the one line is the approval line of act101; no choice line. After the approval, with `act` on `PATH`: item 7 (the changed test `enabling_act101_needs_its_own_approval`).
12. Only act101 selected, approved, no `act`: act101 is delivered with its skills and no MCP server, with the missing-command line of today; act-lite is not delivered. Only act-lite selected: the result of today, no choice line.
13. A profile with `"act101:act-lite" = true` and `"act101:act101" = false` over a user config that enables act101: act-lite only, no choice line. A profile with only `"act101:act-lite" = true` over the same config, with `act` on `PATH`: act101 only and choice line A.
14. A command name with a control character in the `.mcp.json` of act101 is escaped in choice line B.
15. `zygo plugins list` with both enabled and approved and `act` on `PATH` prints choice line A once, indented by two spaces, after the rows; with only one enabled it prints no such line.
16. A team config that marks `act101:act-lite` `required`, with act101 enabled, approved and available: act101 only and choice line A.

**Documents.**

17. `docs/specs/2026-11-18-zygo-design.md`, `docs/install.md` and `README.md` hold the changes of NP§12; `sh scripts/check-premises.sh` and `cargo test -p zygo-core --test conformance` pass.

## 14. Risks

- **A user who relies on both plugins loses act-lite in the session.** This is the operator's rule. The choice line names the cause at each launch, and `zygo plugins list` shows it.
- **The guard list is that of act-lite.** With act101, a file in a language that act-lite does not know gets no guard. If act101 cannot read a language of the list, the guard at `enforce` asks for a call that fails; a `Read` with `limit` still passes, and the default level is `monitor` (`crates/zygo-config/src/schema.rs:547`).
- **Premise NP-P1 has no fixture.** A later act101 that renames a tool or a path key gives a session with the sentence and a guard that no call satisfies. `zygo marketplace update` moves the pin; the re-pin step must check the four names.
- **The `PATH` of the choice and the `PATH` of the OpenCode build can differ.** The choice reads the launch `PATH` (`adapter.rs:156-161` does the same for navigation today); the OpenCode adapter reads `PATH` of the child environment for the server commands (`crates/zygo-launch/src/client/opencode/mod.rs:309`). When they differ, the session can get act101 with no MCP server and a missing-command line. The same difference exists today for act-lite.
- **A test of today changes.** `enabling_act101_needs_its_own_approval` expects both folders; the change is the direct effect of item 40a, and the per-node test-edit check must see it as an approved change.
- **`zygo doctor` still reports each selected plugin.** With both selected and no `act-lite` program, `doctor` prints a missing-command line for a plugin that the launch leaves out. The line is true and names the program.

## Change log

- 2026-12-01: first text.
- 2026-12-07 (D15, D18, D19 of `docs/work/phase7/decisions.md`, MK§6.6): NP§5, NP§6.1 and NP§6.5 change. The navigation plugins are `zygo:act-lite` and `act101`; `act101` is a user marketplace plugin or a client-own plugin, not a built-in one. When it is installed, `zygo:act-lite` is left out with one launch line. The installers enable no act101 plugin and write no plugin setting.
