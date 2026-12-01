# Fragment PS — external plugin sources and plugin output styles (roadmap row P5-45)

Authority: `docs/specs/2026-12-01-plugin-sources-design.md` (`PS§n`, proposed 2026-12-01). Code references are at commit `a07a8439`. No row of this fragment is done on `main`: `git log` has no commit for an external source or for `output-styles/`, and the code refuses both (`crates/zygo-plugins/src/check.rs:192-193`, `:327-336`).

## Rows

| ID | Node | Depends | State | Capability | Refs |
|---|---|---|---|---|---|
| PS-1 | External plugin sources: the GitHub object form and each refused form with its line, the recorded pin, the source cache, the check of the tree, approval of each file; `zygo marketplace add` and `update`; base-spec §15.1, §15.3, §15.7, §15.8, A20, item 39a | — | TODO | judgment | P5-45 |
| PS-2 | The `output-styles/` part: store copy, the `output-style` code item, the style list, the Claude Code snapshot with no forced style, the fields `styles:` and `source:` of `zygo plugins list`; base-spec §15.1, §15.3, §15.7 | PS-1, ?P5-44 | TODO | implementation | P5-45 |
| PS-3 | Output style selection: `[plugins] output_style` and the profile key, the style name of PS-D10 (short and long form) in one file, premise PP1, `outputStyle` of the session, the not-applied lines for both clients, `zygo doctor`, `zygo config check`, criterion A-11.3; base-spec §11.1, §15.2, §15.3, item 40b; `docs/install.md` | PS-2 | TODO | implementation | P5-45 |

## Cross-prefix needs

None. No PS node consumes a name of another prefix. The edge `?P5-44` of PS-2 is a file order only: NP-1 and NP-2 change `list` in `select.rs`, `deliver_from` in `snapshot.rs` and the two delivery functions of `adapter.rs`, and PS-2 and PS-3 change the same functions.

## Shared files

Changed by two or more PS nodes (the chain PS-1 → PS-2 → PS-3 gives each pair a path):

- `crates/zygo-plugins/src/check.rs` (PS-1: the source forms, `external-file`; PS-2: `PARTS`, `output-style`)
- `crates/zygo-plugins/tests/check.rs`, `crates/zygo-plugins/tests/sync_external.rs` (PS-1, PS-2)
- `crates/zygo-plugins/src/style.rs`, `crates/zygo-plugins/src/snapshot.rs`, `crates/zygo-plugins/src/select.rs` (PS-2: the styles and the list fields; PS-3: the choice, the client value, the configured value)
- `crates/zygo-plugins/tests/style.rs`, `crates/zygo-plugins/tests/snapshot.rs`, `crates/zygo-launch/tests/output_style.rs`, `crates/zygo-launch/tests/claude_code.rs` (PS-2, PS-3)
- `docs/specs/2026-11-18-zygo-design.md` (each node, its own rows of PS§12)

Files that a node of another prefix also names (found in `docs/work/phase5/nodes/` on 2026-12-01). The integrator must give each pair a dependency path:

- `crates/zygo-plugins/src/select.rs` (NP-1, NP-2), `crates/zygo-plugins/src/snapshot.rs` (NP-2), `crates/zygo/src/cmd/plugins.rs` (NP-2), `crates/zygo-launch/src/adapter.rs` (NP-1, NP-2), `docs/install.md` (NP-2)
- `crates/zygo-plugins/tests/snapshot.rs` (NP-2, LQ-2, SL-2, SL-7, SL-13, FM-11)
- `crates/zygo-launch/tests/claude_code.rs` (HC-1, HC-2, HC-8, FM-14); `crates/zygo-launch/src/client/claude_code/mod.rs` (HC-8, SL-12, FM-9)
- `crates/zygo-config/src/schema.rs` (WS-4, UP-7, SL-2, SL-3, SL-5, SL-6, FM-18); `crates/zygo-config/src/check.rs` (WS-4, UP-7, SL-2, SL-3, SL-5, SL-6, FM-16); `crates/zygo-config/src/profile.rs` (HC-6, FM-2); `crates/zygo-config/tests/profile.rs` (FM-2); `crates/zygo-config/tests/config_layers.rs` (WS-4, SL-2, SL-3, SL-5, SL-6, SL-7, FM-1, FM-16)
- `crates/zygo/src/cmd/doctor.rs` (UP-4, UP-8, SL-6, SL-8, OC-9, FM-3, FM-15); `crates/zygo/tests/usage_doctor.rs` (HC-13, SL-8, OC-9, FM-15, FM-16)
- `docs/premises.md`, `scripts/check-premises.sh` (WS-3, EN-2, OC-9, OC-10, OC-11, UP-5, UP-6, SL-4, SL-15)
- `docs/conformance/capabilities.toml`, `claude-code.toml`, `opencode.toml`, `docs/conformance.md`, `docs/conformance.json` (UP-4, UP-8, SL-2, SL-12, OC-9, OC-10, FM-3, FM-7)
- `docs/specs/2026-11-18-zygo-design.md` (most prefixes; PS changes §11.1, §15.1, §15.2, §15.3, §15.7, §15.8, A20 and acceptance items 38, 39a, 40b; NP changes §15.2, §15.3, §15.4 and §15.9)

Files of the brief that PS does not change: `crates/zygo-launch/src/launcher.rs` (the configured value is in `Selection`, which the launcher makes already) and `crates/zygo-launch/src/client/opencode/mod.rs` (the OpenCode line comes from `converted_delivery` in `adapter.rs`). No PS node has a file in common with the OpenCode adapter rows.

## Review focus

- **A refused form stops only its plugin**, and the line names the plugin and the reason; a plugin that is not selected gives no line (PS§6.1; items 1 and 11). PS-1.
- **The pin never moves at a sync or a launch.** After a new commit in the source repository, a second sync makes no git call for the source (PS§6.2; item 4). PS-1.
- **`sha` wins over the record and over `ref`**, and a `sha` that the repository does not have stores nothing (item 3). PS-1.
- **An external plugin with no code item of §15.7 still needs approval**, for the Claude Code snapshot and for the OpenCode delivery (PS§6.4; item 6). PS-1.
- **Hostile tree**: a symbolic link in the git index only, a file over 1 MiB, parts over 4 MiB, a `plugin.json` path that goes out, a name that is not the entry name, the name `zygo` (PS§6.3 item 4; item 7). The relative plugins of the same marketplace must still sync. PS-1.
- **A `marketplace.json` in the source repository is not read** (PS§6.3 item 4). PS-1.
- **A failed first fetch and a failed later fetch differ**: `partial` and `(not synced)` for the first, no line and the store copy for the second (item 8). PS-1.
- **The manifest stays readable for an older zygo**: `origin` is optional and left out when there is none (PS-C5). PS-1.
- **`zygo marketplace update` with no new marketplace tag** still resolves the external pins, and an entry with `sha` is left (item 5). PS-1.
- **Each form of the forced style**: the values `yes`, `True`, `"true"`; the keys `force_for_plugin`, `forceForPlugin` and a quoted key; a style file in a subfolder (PS§5; item 14). One missed form lets a plugin select itself. PS-2.
- **A plugin with the `plugin.json` key `outputStyles` has no styles** (PS§6.5; item 15). PS-2.
- **The digest of each existing fixture plugin does not change** (PS§6.4): `sh scripts/pin-builtin-marketplace.sh --check` passes with no edit of `crates/zygo-plugins/data/act101-approved.toml`. PS-2.
- **No `outputStyle` key with no config key**, so the user's own Claude Code setting applies (PS§6.6; item 17). PS-3.
- **The user's `--settings` value wins** over the zygo value (item 19). PS-3.
- **Each not-applied case prints one line and writes no key** (items 18 and 20); each printed name goes through `esc`. PS-3.
- **The style name is in one file** (`crates/zygo-config/src/style_name.rs`): no other source file builds or parses the form of PS-D10. PS-3.
- **The short form needs exactly one style**: one style gives the key; two styles give the line that lists them; no style gives its line; the long form works for one style and for more (PS-D10; items 25, 26, 27). PS-3.
- **`"none"` is valid only in a profile**, and a profile that sets only `output_style` is valid (item 16). PS-3.

## Global constraints

- Each git call for a plugin source goes through the hardened builder; no hook, filter or submodule of a fetched repository runs (PS-C1).
- A launch never prompts and stays inside the sync bounds; with no network it delivers what the store has (PS-C2, PS-C3).
- Nothing is written to `~/.claude` or to the user's OpenCode config (PS-C4).
- The store manifest keeps version 1; a new field is optional (PS-C5).
- No CI test uses the network; a test puts a local git repository in the place of GitHub. The one network test has `#[ignore]` (PS-C6; item 24).
- The texts of the lines in PS§6.1, PS§6.6, PS§6.7 and PS§6.8 are fixed by the spec; a node does not change a word.
- The two forms of the style name are written in PS-D10 (decided 2026-12-01). A node that needs them reads PS-D10; only `style_name.rs` parses a style name and makes the client value.
- Each changed base-spec text gets the mark of PS§12.
- All items of PS§13: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures.

## Coverage

| Spec part | Node |
|---|---|
| PS§1 intent; PS-G1, PS-G4 | PS-1 |
| PS-G2 | PS-2 |
| PS-G3 | PS-3 |
| PS§3 non-goals (nothing to build; each one is kept by the node of its part) | PS-1 (source forms, built-in `default_on`), PS-2 (`outputStyles`), PS-3 (no verb, no repository key, OpenCode) |
| PS-C1, PS-C2, PS-C3, PS-C5, PS-C6 | PS-1 |
| PS-C4 | PS-2, PS-3 |
| PS§5 terms: relative source, external source, external plugin, external pin, source cache | PS-1 |
| PS§5 terms: style file, style, forced style | PS-2 |
| PS§5 term: style name; PS-D10 | PS-3 |
| PS§6.1 the source forms | PS-1 |
| PS§6.2 the external pin | PS-1 |
| PS§6.3 fetch, check and store | PS-1 |
| PS§6.4 trust: `external-file` | PS-1 |
| PS§6.4 trust: `output-style` | PS-2 |
| PS§6.5 the `output-styles/` part and its delivery | PS-2 |
| PS§6.6 the selection | PS-3 |
| PS§6.7 OpenCode | PS-3 (the line, the criterion); PS-2 (no style file in the session) |
| PS§6.8 `zygo plugins sync`, `enable`, `approve`, `zygo marketplace add`, `update`, the `external` and `skipped` lines of `zygo plugin check` | PS-1 |
| PS§6.8 `zygo plugins list` fields `styles:` and `source:`; the `output-style` items of `zygo plugin check` | PS-2 |
| PS§6.8 `zygo plugins list` mark ` (selected)` and the not-applied line; `zygo doctor`; `zygo config check` | PS-3 |
| PS§6.9 owners of state | PS-1 (rows 1 to 4), PS-3 (rows 5 to 7) |
| PS§6.10 flows and hostile input | PS-1 (inputs 1 to 4, 7), PS-2 (input 5), PS-3 (inputs 6, 7) |
| PS-D1, PS-D3, PS-D4, PS-D5, PS-D6, PS-D8, PS-D12 | PS-1 |
| PS-D2, PS-D7 | PS-2 |
| PS-D9 | PS-2 (a forced style is not delivered), PS-3 (the keys, the default, `outputStyle`) |
| PS-D10, PS-D11 | PS-3 |
| PS-D13 | PS-2 (no `outputStyles` key), PS-3 (no repository key, no verb) |
| PS§8 alternatives (nothing to build) | PS-1 (items 1 to 5, 7), PS-2 (items 6, 8), PS-3 (items 9 to 12) |
| PS§10 left to the builder | PS-1 (items 1, 2), PS-2 (item 4), PS-3 (items 3, 5) |
| Premise PP1 | PS-3 |
| Premise PP2 | PS-3 |
| PS§12: §15.1 "Layout" sentence 2, §15.1 "Pin", §15.3 first bullet, note N30 "skipped-source", §15.7 `:809` (external plugin) and `:810`, §15.8 `add` and `update`, A20, item 38 (external plugin), new item 39a | PS-1 |
| PS§12: §15.1 "Layout" sentence 3, §15.3 "Claude Code", §15.3 `zygo plugins list` row format, §15.7 `:809` (`output-styles/`), item 38 (`output-styles/`) | PS-2 |
| PS§12: §15.2 new bullet, §15.3 "OpenCode", the `zygo doctor` sentence, note N30 "not-applied output style", §11.1 shape, new item 40b, criterion A-11.3 with `docs/conformance.md` and `docs/conformance.json`, `docs/install.md` | PS-3 |
| PS§13 items 1, 3 to 11 | PS-1 |
| PS§13 item 2 | PS-1 (the store, the record, the source cache), PS-2 (the `source:` field of `zygo plugins list`) |
| PS§13 items 12 to 15, 24 | PS-2 |
| PS§13 items 16 to 23, 25 to 27 | PS-3 |
| Note to PS-D10 (the name of the marketplace file; the literal of `scripts/premises/live-doctor.sh`) | PS-3 |
| PS§13 "all items" (format, workspace tests, forbidden content) | PS-1, PS-2, PS-3 |
| PS§14 risks | PS-1 (risks 2 to 5), PS-2 (risk 6), PS-3 (risks 1, 7); risk 8 is for the integrator |

## Author's calls

- Three nodes. A reviewer can reject the trust rules of an external source (PS-1) and approve the style part (PS-2), or approve both and reject the selection (PS-3).
- The order PS-1 → PS-2 → PS-3 comes from the shared files and from item 24, which needs both the external sync and the style part.
- No OpenCode node. OpenCode gets no style; the one line and the criterion are in PS-3.
- The ` · source: ` field of `zygo plugins list` is in PS-2, not PS-1, so that PS-1 does not change `select.rs` and needs no order against P5-44.
- The configured value is a field of `Selection`, not of the plugin request or of the launch context, so that `launcher.rs` and each test literal of the plugin request do not change.
- The OpenCode line comes from `converted_delivery` in `adapter.rs`, not from the OpenCode adapter, so that no PS node needs an order against the OpenCode 2 rows.
- The style name has its own file in `zygo-config` (`style_name.rs`), because `zygo config check` cannot use `zygo-plugins`, and one file holds the two forms of PS-D10.
- The new launch tests go to a new target `crates/zygo-launch/tests/output_style.rs`, not to `opencode.rs`, which the OpenCode 2 rows write again.
- The premise ids are `PP1` and `PP2`; `PS1` is in use in `docs/premises.md`.
- PP1 is measured in PS-3, not in a node of its own: only the selection depends on it.
- Capability: PS-1 is `judgment` (a second origin, the trust rule, the sync path of each launch). PS-2 and PS-3 are `implementation`.
- The test name filters (`external_`, `style_`, `no_style_file_`, `style_name_`, `choose_`, `output_style_`) are names for the new tests; the spec does not fix test names.

## Not done / doubts

- **The naming point is closed** (lead, 2026-12-01): PS-D10 has the short form and the long form. `zygo config check` cannot refuse a short form for a plugin with two styles, because it does not read the store; the launch, `zygo doctor` and `zygo plugins list` give the line.
- **The live records of check N35-D** (`fixtures/claude-code/live/doctor-*.txt`, `installed_plugins.json`, `docs/live-checks.md:670`) keep the old marketplace name until a person runs `scripts/premises/live-doctor.sh` again. It was not checked if `scripts/check-premises.sh` compares these records with the script text.
- **PP1 is not measured by a run.** The program text of the installed Claude Code 2.1.333 gives the name form `<plugin name>:<frontmatter name or file name>` for a plugin style. No run shows that a `--plugin-dir` plugin gives its styles to the session or that `outputStyle` of a `--settings` file selects one, and nothing was read for 2.1.332.
- **PP2 comes from the keys that zygo writes**, not from the OpenCode config schema.
- **The layer rule of `[plugins] output_style` in team config was not traced in the code.** The spec says that the key follows the rule of each `[plugins]` key (§6.1). PS-3 must confirm in `crates/zygo-config/src/layers.rs` that a team layer can set it, and that a repository file cannot.
- **How `zygo marketplace update` asks for approvals** (`crates/zygo/src/cmd/marketplace.rs`) was read only at its report types, not line by line. PS-1 adds the external changes to the same `Change` list.
- **`scripts/check-premises.sh` has a fixed id list for each spec** (`:15-23`). How a new spec and its ids are added was not read in full; PS-3 names the file.
- **A full clone of a source repository** has only the 5 s bound as a size limit (PS§14). A shallow clone was not designed.
- **The wide test for a forced style can refuse a style that is not forced** (a frontmatter line that holds the text in a value). The result is safe: the file is not delivered, and `zygo plugins list` says so.
- **Base-spec line numbers** in PS§12 are those of commit `a07a8439`. They move when another row changes §15 first.
- **The other fragments were read only as file lists.** No HC, SL, FM, UP, OC, WS, LQ or EN contract was checked for a conflict in the same lines.
- The spec has the status "proposed"; the operator approved the row, not this text.

## Roadmap text

Applied to `docs/roadmap/phase-5.md` on 2026-12-01 by the planner, on the lead's instruction.

**The row**, directly after row P5-44:

```
| P5-45 | Plugin sources and output styles **(operator, 2026-12-01)**: zygo syncs a plugin whose marketplace source is another repository, and zygo delivers the `output-styles/` folder of a plugin, so that each agent that zygo starts can use the operator's `structured-dialog` output style with no install in the agent's own Claude Code config. The design is the author's (PS§6): the one accepted external form is the GitHub repository object, and each other form is skipped with one line; zygo records the commit at the first sync, and only `zygo marketplace update` moves it; each file of an external plugin and each output style file needs `zygo plugins approve`; the key `[plugins] output_style` (also in a profile) selects one style for a Claude Code session, and with no key zygo selects none; a plugin never selects a style; OpenCode gets no style and one launch line. The style name in the config is `<marketplace>:<plugin>` for a plugin with one style (`output_style = "act101:structured-dialog"`) and `<marketplace>:<plugin>:<style>` for more (PS-D10) | P5-44 (the same files; no feature dependency) | `docs/specs/2026-12-01-plugin-sources-design.md` (`PS§n`) |
```

**The status sentence**, at the end of the `**Status:**` paragraph:

```
The plugin sources row (P5-45, added 2026-12-01) has its spec (`docs/specs/2026-12-01-plugin-sources-design.md`, proposed 2026-12-01).
```

**"Plan of work" item 10**: the list "with P5-42 and P5-43, P5-44" becomes "with P5-42, P5-43, P5-44 and P5-45".
