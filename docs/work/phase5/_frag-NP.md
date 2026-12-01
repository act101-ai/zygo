# Fragment NP — navigation plugin choice (roadmap row P5-44)

Authority: `docs/specs/2026-12-01-navigation-plugin-choice-design.md` (`NP§n`). Code references are at commit `a07a8439`.

## Rows

| ID | Node | Depends | State | Capability | Refs |
|---|---|---|---|---|---|
| NP-1 | Navigation follows the delivered navigation plugin: `NAV_PLUGINS`, `navigation_plugin` in the delivery and in the view, the sentence with the plugin name, the navigation call of an `act101` server; base-spec §8.6, §10.5, §15.4, O12, item 19a | — | TODO | implementation | P5-44 |
| NP-2 | The choice at delivery in `deliver_from`: never both navigation plugins, choice lines A and B at launch and in `zygo plugins list`, the `PATH` parameter of `delivered_in`; base-spec §15.2, §15.3, §15.9, O11, item 40a; `docs/install.md`, `README.md` | NP-1 | TODO | judgment | P5-44 |

## Cross-prefix needs

None. No NP node consumes a name of another prefix.

## Shared files

Changed by both NP nodes (NP-2 depends on NP-1):

- `crates/zygo-plugins/src/select.rs` (NP-1: `NAV_PLUGINS`; NP-2: `list`)
- `crates/zygo-launch/src/adapter.rs` (NP-1: the navigation plugin; NP-2: the `PATH` argument of `delivered_in`)
- `crates/zygo-launch/tests/plugin_delivery_store.rs` (the store fixture gets an `act101` plugin in NP-1; NP-2 adds cases)
- `docs/specs/2026-11-18-zygo-design.md` (different rows of NP§12)

Files that a node of another prefix also names (found in `docs/work/phase5/nodes/` on 2026-12-01: OC-2, OC-3, OC-4, OC-5, OC-7, OC-8, OC-9, OC-10, HC-6, HC-13 name one or more of them):

- `crates/zygo-launch/src/adapter.rs`, `crates/zygo-launch/src/launcher.rs`
- `crates/zygo-core/src/session_view.rs`, `crates/zygo-hooks/src/session_text.rs`, `crates/zygo-work/src/hooks.rs`
- `crates/zygo-plugins/src/snapshot.rs`, `crates/zygo-plugins/src/select.rs`, `crates/zygo/src/cmd/plugins.rs`
- `crates/zygo-launch/tests/plugin_delivery.rs`, `crates/zygo-launch/tests/plugin_delivery_store.rs`
- `docs/specs/2026-11-18-zygo-design.md`, `docs/install.md`, `README.md`

The integrator must give each such pair a dependency path. The NP changes are small and local: one constant, one field in two structs, one sentence, one predicate, one rule after the loop of `deliver_from`, one parameter of `delivered_in`.

## Review focus

- **The choice is made only between two candidates.** act101 not approved, not in the store or not intact must give act-lite with no choice line (NP§6.1 table; NP§13 item 11). NP-2.
- **The left-out plugin gets no missing-command line**, and the kept plugin keeps its own (NP§13 items 8, 9, 10). NP-2.
- **The choice line is not a `partial` detail** (NP-C2; NP§13 item 7 asserts no `plugins: partial`). NP-2.
- **Both client forms give one plugin set** (NP-C1): the Claude Code snapshot folder and the OpenCode delivered value, and the line once for each launch (NP§13 item 7). NP-2.
- **The profile cases**: two entries give act-lite; one entry `true` for act-lite over an enabled act101 gives act101 and line A (NP§6.4; NP§13 item 13). NP-2.
- **A `required` navigation plugin can be left out** (NP-D10; NP§13 item 16). NP-2.
- **The command name in line B is escaped** (NP§6.6 hostile input 1; NP§13 item 14). NP-2.
- **A view of an older zygo**: `navigation` true and no `navigation_plugin` reads as act-lite and gives the sentence of today (NP-C3; NP§13 items 2 and 3). NP-1.
- **The act-lite results of today do not change**: each case of `navigation_reads_the_client_tool_names` and the four tests of `plugin_delivery_store.rs:178-216` (NP§13 items 1 and 5). NP-1.
- **A server of another plugin with a similar name**: `mcp__plugin_act101_other__skeleton` is no navigation call (NP§13 item 1). NP-1.
- **The act-lite version check does not run for act101** (NP§6.3; `crates/zygo-launch/src/launcher.rs:692-700`). NP-1.

## Global constraints

- No test starts the real `act` or `act-lite`; the tests use stub programs (NP-C4).
- No new config key; the launch adds no plugin to the selection; the binary installs no program (NP§3, NP-D11).
- The texts of choice lines A and B and of the sentence are fixed by NP§6.2 and NP§6.3; a node does not change a word.
- Each changed base-spec text gets the mark of NP§12.
- All items of NP§13: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures.

## Coverage

| Spec part | Node |
|---|---|
| NP§5 terms, `NAV_PLUGINS` | NP-1 |
| NP§6.1 the choice at delivery (each case of its table) | NP-2 |
| NP§6.2 the choice line (launch, `zygo plugins list`; `zygo doctor` no change) | NP-2 |
| NP§6.3 navigation with the delivered plugin | NP-1 |
| NP§6.4 a profile chooses | NP-2 |
| NP§6.5 the installers (no change; nothing to build) | NP-2 |
| NP§6.6 flows and hostile input | NP-2 (inputs 1 and 2), NP-1 (input 3) |
| NP-C1, NP-C2 | NP-2 |
| NP-C3 | NP-1 |
| NP-C4 | NP-1, NP-2 |
| Premise NP-P1 | NP-1 |
| NP§12: §8.6 item 7, §10.5 (four rows), §15.4, O12, new item 19a | NP-1 |
| NP§12: §15.2, §15.3, §15.9, O11, item 40a, `docs/install.md`, `README.md` | NP-2 |
| NP§13 items 1 to 6 | NP-1 |
| NP§13 items 7 to 16 | NP-2 |
| NP§13 item 17 | NP-1 and NP-2, each for its rows of NP§12 |

## Author's calls

- Two nodes, not one: navigation with act101 (NP-1) and the choice (NP-2) are in different crates and a reviewer can reject one and approve the other.
- NP-1 is first: with the choice and no NP-1, a session with both plugins selected loses the sentence and the guard that it has today through act-lite.
- `NAV_PLUGINS` is in `zygo-plugins` (`select.rs`), because `zygo-launch` depends on `zygo-plugins` already (`crates/zygo-launch/src/adapter.rs` calls `snapshot_in`).
- `PluginDelivery.navigation` and `SessionView.navigation` stay; `navigation_plugin` is added beside each. The many test literals that set `navigation` then do not change.
- The test filters `np_nav` and `np_choice` are names for the new tests; the spec does not fix test names.
- NP-2 has the capability `judgment`: `deliver_from` is the one delivery path of both clients. NP-1 is `implementation`.
- `README.md` and `docs/install.md` go to NP-2, because their new text is the "never both" rule.

## Not done / doubts

- Premise NP-P1 has no repository fixture. Its evidence is one session of 2026-12-01 (act 2.9.7). NP-1 measures again only when its executor has `act`.
- The names of `HC` nodes were read only as a file list; no HC or OC contract was checked for a conflict in the same lines. The integrator must order NP against them.
- The per-node test-edit check was not run against the planned change of `enabling_act101_needs_its_own_approval`; NP-2 has a premise line for each outcome.
- The spec has the status "proposed"; the operator has approved the behavior, not this text.
