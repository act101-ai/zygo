# zygo: status line, two lines — design

**Status:** proposed 2026-11-30; corrected the same day after the one audit (change log)
**Date:** 2026-11-30
**Release:** roadmap rows P5-1 to P5-9 (`docs/roadmap/phase-5.md`); the rows P5-31 and P5-32 keep their spec (K§6.5) and get only their registry entry here
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`, constraints `Cn`), `docs/specs/2026-11-21-statusline-hud-design.md` (`H§n`, `H-Cn`, `H OPn`, `H AUn`, premises `PHn`), `docs/specs/2026-11-22-workspace-mail-design.md` (`M§n`), `docs/specs/2026-11-24-session-runtime-design.md` (`T§n`), `docs/specs/2026-11-25-client-model-design.md` (`K§n`), `docs/specs/2026-11-30-host-contract-design.md` (`HC§n`, `HC-Dn`), `docs/specs/2026-11-30-opencode-2-design.md` (`V§n`), `docs/specs/2026-11-30-auto-enlistment-design.md` (`E§n`). `SL§n` is a section of this document. `SL-Dn` are its decisions and `PSn` its premises.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are `file:line` at commit `8d2fd44c` (`main`, 2026-11-30). The work graph script is `fixtures/act101-marketplace/tree/plugin-act-lite/skills/work-graph/scripts/work_graph.py`, cited as `WG`.

This is the third of the four Phase 5 specs (roadmap, "Plan of work", item 1). It does not plan work nodes.

---

## 1. Intent

The status line (the HUD) is fixed today: "The HUD is fixed. No segment config." (H OP4). It has two styles, compact and verbose (H OP7). The operator replaced the two decisions on 2026-11-25 **(operator)**:

- The HUD has two lines with fixed roles. Line 1 is the "IT report": today's compact row, on top. Line 2 is the "project manager report".
- The compact/verbose style is removed.
- The user can change line 1. The logo is excluded.
- An agent that runs a plan reports to line 2: done/total rows and a brief status sentence that the agent writes. Improvements on that base are the author's.

Today no code reads a work graph for its progress, no place stores a sentence from the agent, and each segment is a variant of a private `enum Seg` with its place and its drop rank in constants (`crates/zygo-hooks/src/statusline/render.rs:442-505`).

## 2. Goals

- **SL-G1.** With no config, line 1 is today's compact row, byte for byte. The four compact golden files do not change.
- **SL-G2.** Each segment is one registry entry. A feature module gives its segments through the host contract (HC§6.2).
- **SL-G3.** The user sets, for line 1: the segments, their order, their groups and the width-drop order; and for both lines: the icon set and the colors.
- **SL-G4.** Line 2 shows the progress of the active plan, which zygo reads from the work graph with no agent action, and one sentence that the agent reports.
- **SL-G5.** A session with no plan and no report has a one-line HUD.
- **SL-G6.** A client with no status surface gets the same facts from `zygo status`.

## 3. Non-goals

- **The logo and the stripe.** They stay fixed and first **(operator: the logo)**. No config moves, hides or colors them.
- **A layout config for line 2.** Its order is fixed. The user sets its colors and can turn the line off.
- **A format string, a named preset, a custom glyph for a segment, a maximum width in config.** See SL§8.
- **A status surface for OpenCode.** zygo sets none (H§3 holds). OpenCode gets `zygo status` and `zygo plan`.
- **A network call.** Line 2 shows no pull request count (§3: nothing phones home).
- **A stored report outside the session.** A member does not see the sentence of another member.
- **The file-overlap rule of the schedule** (`WG:550-566`). Line 2 shows ready ids, not the schedule.
- **A change to the usage store.** "The HUD adds no column" (H§3) holds.

## 4. Constraints

- **SL-C1.** H-C1 to H-C6 hold on both lines: the 3 s deadline of the whole hook run (H-C2), C6 (H-C3), escaping (H-C6), and no window number in what the agent can read (H-C4, C7).
- **SL-C2.** A segment's render code is a pure function of data that the hook collected. It reads no file, starts no process and uses no network (HC§6.5).
- **SL-C3.** The usage store holds no free text (§14 "Never"). The workspace state holds no content (W-C7). The report is in neither.
- **SL-C4.** The hook loads no config (H§8).
- **SL-C5.** HC-C1: a row that changes a file of the no-change set names the file. This document names them in SL§9.

## 5. Terms

- **Line 1, line 2:** the two output rows of `zygo hook statusline`.
- **Head:** the stripe and the logo (line 1), or the stripe and the logo reflection (line 2).
- **Segment id:** the registry name of a segment, for example `model`.
- **Pinned:** never removed for width.
- **Color slot:** one name that selects one color of one segment, for example `bar.low`.
- **Plan:** one work graph, `docs/work/<program>/graph.md`.
- **Derived part / reported part:** what zygo reads from the graph / what the agent wrote with `plan_status`.

## 6. Decided approach

```
 config.toml [statusline] ──launch──▶ view.json "statusline"  ─┐
 zygo statusline … ──────────────────▶ overrides.json           ├─▶ zygo hook statusline
 plan_status tool / zygo plan report ▶ plan-status.json         │      collect (bounded) ─▶ render (pure)
 docs/work/<program>/graph.md, history.md ─────────────────────┘      line 1 [\n line 2]
```

### 6.1 Segment registry (P5-1)

**Declaration.** The declaration type of the kind "HUD segment" (HC§6.2 rule 1) is:

```rust
pub struct SegDecl { pub name: &'static str, pub gate: Gate, pub line: Line, pub pinned: bool, pub slots: &'static [Slot], pub capability: &'static str }
                                    // capability: feature modules design FM§6.14 (FM-31, changed 2026-12-02)
pub enum Line { One, Two }
pub struct Slot { pub name: &'static str, pub default: &'static str }   // default: a color value of SL§6.4
```

`ModuleSpec.segments` holds `SegDecl` values. The behavior table is `pub const SEGMENTS: &[SegRow]` in `crates/zygo-hooks/src/statusline/`, where a `SegRow` gives the declared name and the render function. A test calls `table_faults` (HC§6.7). The gate of a `SegDecl` is the gate of its module with no added `Need`. `zygo hook statusline` applies no segment gate **(SL-D2)**: the hook loads no config (SL-C4), and a segment shows when its data is present, as today. This is an exception to the `active` rule of HC§6.3 for the kind "HUD segment" (SL§12). The other readers of the declarations (the doctor preview, `zygo statusline`) list each declared segment.

**Order lists (the form that HC§6.4 leaves to this document).** In `zygo_core::module::order`:

- `LINE_1: &[&[&str]]`: the default layout of line 1, as groups.
- `LINE_1_DROPS: &[&str]`: the default drop order of line 1.
- `LINE_2: &[&[&str]]` and `LINE_2_DROPS: &[&str]`: the fixed layout and drop order of line 2.

A test fails unless: each name in the four lists is a declared segment of that line; no name is two times in one list; each declared segment that is not pinned is one time in the drop list of its line; no pinned segment is in a drop list. This test takes the place of the general test of HC§6.4 for this kind, because `LINE_1` does not hold the optional segments (SL§12).

**The entries.** The text, glyphs and maximum width of each segment are those of H§6.2 in the compact form. "Opt" means: declared, and not in the default layout.

| Id | H§6.2 | Module | Default group | Drop rank | Pinned | Slots and defaults |
|---|---|---|---|---|---|---|
| `phase` (the tmux state, HUD OP15 (4)) | 2 | `statusline` | 1 | | yes | `phase.building` `yellow`, `phase.draining` `red`, `phase.stopping` `bold red`, `phase.down` `dim` |
| `name` | 2a | `mail` | 1 | | yes | `name` `bold` |
| `mail` | 2b | `mail` | 1 | | yes | `mail` `yellow` |
| `work` | 3 | `statusline` | 1 | 18 | no | `work` `bold blue`; `work.branch` `blue` (a live branch when the session has no work item, `render.rs:605`) |
| `worktree` | 4 | `statusline` | 1 | 16 | no | `worktree` `172/yellow` |
| `model` | 6 | `statusline` | 2 | 13 | no | `model` `magenta` |
| `profile` | 7 | `statusline` | 2 | 12 | no | `profile` `cyan` |
| `ctx` | 9 | `statusline` | 3 | 17 | no | `ctx` `default`, `ctx.window` `dim` |
| `bar` | 9 | `statusline` | 3 | 14 | no | `bar.low` `green`, `bar.mid` `yellow`, `bar.high` `red` |
| `threshold` | 10 | `statusline` | 3 | 10 | no | `threshold` `dim` |
| `tokens` | 11 | `statusline` | 4 | 6 | no | `tokens` `dim` |
| `spend` | 12 | `statusline` | 5 | 11 | no | `spend` `green`, `spend.notional` `dim` |
| `quota` | 12a | `statusline` | 5 | 11, after `spend` | no | `quota.low` `green`, `quota.mid` `yellow`, `quota.high` `red` |
| `quota.reset` | 12a | `statusline` | 5 | 1, before `update` | no | `quota.reset` `dim` |
| `cache` | 13 | `statusline` | 6 | 4 | no | `cache` `dim`, `cache.low` `red` |
| `trimmed` | 14 | `results` | 7 | 3 | no | `trimmed` `dim` |
| `runtime` | 14a | `statusline` | 8 | 5 | no | `runtime` `dim` |
| `stale` | 15 | `statusline` | 9 | 15 | no | `stale` `dim` |
| `marker` | 15 | `statusline` | 9 | | yes | `marker.offline` `red`, `marker.suspended` `yellow`, `marker.ended` `red` |
| `update` | 16 | `statusline` | 10 | 1 | no | `update` `yellow` |
| `git` | 5 | `statusline` | opt | 8 | no | `git` `cyan` |
| `effort` | 6 | `statusline` | opt | 7 | no | `effort` `magenta` |
| `mode` | 8 | `statusline` | opt | 2 | no | `mode` `dim`, `mode.serve` `green` |
| `percent` | 9 | `statusline` | opt | 9 | no | `percent` `default` |

*Change 2026-12-06 (quota HUD design Q§5.1, Q§5.2; node QH-8).* The two rows `quota` and `quota.reset` are new. Both are in the group of `spend`. `quota.reset` has drop rank 1, before `update` (QH-3 set it in `LINE_1_DROPS`); `quota` goes right after `spend`. The ranks of the other rows are relative and do not change. The rules of this section do not change. The rules of the gauge are in the quota HUD design (`docs/specs/2026-12-03-quota-hud-design.md`).

Rules of the table:

1. **`stale` and `marker`.** Today one `Seg::Marker` holds four texts, and only `stale` is removable (`render.rs:774-778`). The registry has two entries: `stale` (the text `stale`) and `marker` (`offline`, `suspended`, `ended`). At most one of the two has content at one time, so the default bytes do not change.
2. **`update`.** P5-31 builds segment 16 (K§6.5.5). Its registry entry is this row: last group, first removed. It has the compact text of K§6.5.5.
3. **`effort`.** From P5-2, its text is the effort level (for example `high`), maximum 8 cells. It is not joined to `model`; the ` · ` mark of the verbose style goes with the style.
4. **`mode`, `git`, `percent`.** Their text is that of H§6.2 segments 8, 5 and 9 (the percent of the context use).
5. **Text forms.** From P5-2, each segment has one text form, the compact one: 5 bar cells, `↑1.2m ↓48k`, the cache icon, `✂ 23k` (`render.rs:725-789`).
6. **Coupled segments.** When `ctx` is removed for width, `bar` and `percent` go with it. `name` is hidden while `worktree` shows the same name. Both rules are today's (`render.rs:776`, `:788-790`) and they belong to the segments, not to the layout.
7. **The head** is not a segment. It is not in the registry and not in a layout (SL§3). The roadmap row P5-1 names "segments 0 to 15"; segments 0 and 1 are the head, and they get no entry, because an entry would have no field that a reader uses.
8. **Stale data.** When its data is stale, a proxy-derived segment has the style `2` alone, in place of the color of its slot (H AU20; `proxy()`, `render.rs:564-570`). `example-3-stale.ansi` holds this.

**Notice `plugins missing` *(changed 2026-12-05, plugin host D68)*.** When a `default_on` plugin of the session's set is missing or failed to load, line 1 ends with the core notice `plugins missing: zygo plugins sync`, in yellow (`33`). It is not a registry entry and not in a layout or the drop order: the core renders it with no plugin (`render::PLUGINS_MISSING`), as one group after every other group, and the fit of line 1 never removes it. It is a local segment: stale data does not dim it, and an ended session does not drop it. Its data: the launcher writes the `default_on` plugins of the selection that it did not load (no store copy, or a zygo part refused or not compiled; a plugin that waits for approval or has no zygo part is not named) to `plugins_missing` of `view.json`; the hook also sets it when a plugin of the default set (`DEFAULT_SET`) does not load at its open of the session's set. With nothing missing the bytes of line 1 do not change.

*(changed 2026-12-02, FM-D1, built by FM-23: the line 1 segments that are not of `results` or `mail` are of the module `statusline`, which cannot be turned off; `crates/zygo-core/src/module/statusline.rs`.)*

**P5-1 changes no output.** `enum Seg`, `COMPACT` and `COMPACT_DROPS` are removed; the registry and the order lists take their place. Until P5-2, the verbose style stays: its two rows and their drop orders (`ROW_1`, `ROW_2`, `ROW_1_DROPS`, `ROW_2_DROPS`) stay as private constants of `render.rs` that name segment ids, and the verbose text forms and the ` · effort` part of the model stay. All eight golden files hold after P5-1.

### 6.2 Two lines (P5-2)

**Output.** The hook prints line 1. When line 2 has content, it prints `\n` and line 2. There is no final newline. When line 2 has no content, or `line2 = false` (SL§6.5), the output is line 1 only.

**Only during an execute run** *(operator, 2026-12-03)*. The hook prints line 2 only when the session directory holds a readable run record (`execute-run.json`, lead quick-edit design L§6.12). With no record, or a record that cannot be read, the output is line 1 only. The `line2` setting has no effect then. During a run, the rules above apply. The preview of `zygo doctor` and `zygo statusline` (SL§6.5) always shows line 2 as a sample.

**Line 1** is the layout of SL§6.3. Gaps are today's compact gaps and are fixed: one space after the logo when the first group of the layout shows, two when a later group is first; two between groups; one inside a group (`row`, `render.rs:818-834`).

**Line 2 head (SL-D3).** The stripe, one space, the logo reflection `zʎƃo` in `2;37`; with the plain icon set, four spaces in place of the reflection; with `NO_COLOR`, no stripe (H OP10, H OP11, H AU8 as they were for verbose row 2). One space follows, then the content of SL§6.8. The space after the head of line 2 is always one.

**The style is removed.** P5-2 removes each of these:

| Place | Today | After P5-2 |
|---|---|---|
| `[statusline] style` (`crates/zygo-config/src/schema.rs:651-666`) | `compact` or `verbose` | The field becomes optional. A set key loads with any string value and has no effect. `zygo config check` gives the warning `statusline.style`: `not used; the status line has two lines (remove the key)`. The launcher prints nothing for it. |
| `view.json` `statusline_style` (`crates/zygo-core/src/session_view.rs:33-36`) | written at launch | Not written. A reader ignores it. |
| `overrides.json` `statusline` (`crates/zygo-core/src/overrides.rs:8-24`) | a style string (`Option<String>`, `:23`) | An object (SL§6.5). The field takes each JSON value: a string, or an object key with a bad value, is ignored alone, and the other overrides of the file stay in effect (today one field of a wrong type makes the whole file the default, `:38`). The same holds for the copy in a member record. |
| `zygo statusline compact` and `verbose` | switch the style | Exit 2 with `zygo statusline: the compact and verbose styles are removed; type zygo statusline for the settings`. |
| `zygo help` style line (`crates/zygo/src/cmd/help.rs:54-56`) | the style | `statusline default` or `statusline changed`, with the source. |
| Verbose render code (`ROW_1`, `ROW_2`, their drop constants, the verbose text forms), the four `verbose-*.ansi` golden files, the verbose tests | exist | Removed. Rules 3 and 5 of SL§6.1 start. |

P5-2 gives line 2 as a slot with no content. P5-8 fills it.

### 6.3 Line 1 layout (P5-3)

**Config form (SL-D4).** Two keys of `[statusline]`:

```toml
[statusline]
line1 = [["phase", "name", "mail", "work", "worktree"], ["model", "profile"], ["ctx", "bar", "threshold"],
         ["tokens"], ["spend"], ["cache"], ["trimmed"], ["runtime"], ["stale", "marker"], ["update"]]
drop  = ["update", "trimmed", "cache", "runtime", "tokens", "threshold", "spend", "profile", "model", "bar",
         "stale", "worktree", "ctx", "work"]
```

The values above are the defaults (`LINE_1`, and `LINE_1_DROPS` without the segments that the layout does not hold).

- `line1` is a list of groups; a group is a list of segment ids of line 1. A segment that is not in the list does not show. Each segment can be left out **(SL-D5)**: the pinned flag is about width only.
- `drop` is the order in which segments are removed when the line is too wide: the first id goes first. A segment of the layout that is not in `drop` is not removed. The algorithm is today's (`fit`, `render.rs:838-848`): whole segments only; a line that is too wide after all drops is printed as it is.
- When `drop` is not set, the drop order is `LINE_1_DROPS` without the ids that the layout does not hold. Thus a user who sets only `line1` gets a correct order.

*Change 2026-12-06 (Q§5.2; node QH-8).* The default `line1` holds `["spend", "quota", "quota.reset"]` in the spend group (`spend` and `quota` never both show), and the default `drop` starts with `"quota.reset", "update"` and holds `"quota"` right after `"spend"`. The rules of this section do not change. A user whose `line1` is set and does not hold `quota` does not see the gauge. Rules: quota HUD design (`docs/specs/2026-12-03-quota-hud-design.md`).

**Valid values.** `line1`: at least one group; no empty group; each id is a declared segment of line 1; no id two times. `drop`: each id is a declared segment of line 1 that is not pinned; no id two times. An id of `drop` that the layout does not hold is permitted and has no effect.

**A bad value (SL-D6).** Five places check, and the hook writes nothing to stderr for a bad value:

1. `zygo config check` gives an error for each fault, with the path (`statusline.line1[2][0]`) and the reason (`unknown segment "modle"`).
2. The launcher checks each key when it writes the view. It does not write a key with a fault, and prints one line on stderr: `zygo: [statusline] <key> ignored: <reason>`. The launch continues.
3. The verb refuses a bad value before it writes (SL§6.5).
4. The hook checks each key of each layer with the same rules, because a file can come from an older zygo or from an edit by hand. It ignores a key that is not valid and uses the next layer.
5. `zygo serve` runs `config check` on its own user config (`checked`, `crates/zygo-proxy/src/serve.rs`), and each error stops it, as for every other `config check` error: a bad `[statusline] line2` stops the start, and a reload with one keeps the running config and reports `reload failed`. The server has no launcher and no view, so it leaves no key out (D63 w).

### 6.4 Icon set and colors (P5-4)

**Icon set (SL-D7).** `[statusline] icons = "auto" | "nerd" | "plain"`, default `auto`. Order: `ZYGO_NERD_FONT=1` or `0` first (the environment is a fact of one terminal); then the key when it is `nerd` or `plain`; then the rule of H AU2. The two glyph sets do not change. *(changed 2026-12-02, HUD OP15, merged by SL-19: both sets get the tmux icon and the ctx icon; the plain set has `↺`, `✂`, `✉`, `◷` in place of the words `cache`, `trim`, `mail`, `run`, and line 2 has `▶`, `✖`, `▷` in both sets.)*

**Colors (SL-D8).** `[statusline.colors]` is a table from a color slot to a color value. It covers both lines.

```toml
[statusline.colors]
model = "bright-magenta"
"bar.low" = "cyan"
worktree = "208/yellow"
```

A color value is one or two words in this order: an optional `bold` or `dim`; then an optional color. A color is `default`, or one of `black red green yellow blue magenta cyan white`, or one of these with the prefix `bright-`, or a 256-color index `0` to `255`, which can have `/<name>` for the 16-color case. Examples: `dim`, `bold blue`, `172/yellow`, `bold 39`.

- zygo builds the SGR codes: `30`-`37`, `90`-`97`, `38;5;<n>`, `1`, `2`. A user value is never printed as it is, so no escape sequence comes from config (H-C6).
- In 16-color mode (H AU23) an index prints its `/<name>` color, or the default foreground when it has none. In `NO_COLOR` mode no color prints.
- The slots and their defaults are in the tables of SL§6.1 and SL§6.8. A slot that is not in the table keeps its default.
- Fixed and not in a slot: the stripe, the logo, the reflection, the bar levels (60 % and 85 %), the cache level (50 %), and the dim color of empty bar cells.
- *Change 2026-12-06 (Q§5.4; node QH-8):* the quota bar levels (more than 40 % left, 15 % to 40 %, less than 15 %) and the fixed quota styles are fixed and not in a slot. The three quota slots `quota.low`, `quota.mid` and `quota.high` and the slot `quota.reset` set the colors. Rules: the quota HUD design (`docs/specs/2026-12-03-quota-hud-design.md`).
- Fault: a slot name that does not exist, or a value that is not of the grammar. The four checks of SL-D6 apply, slot by slot.

### 6.5 Layers, verb and preview (P5-5)

**Layers (SL-D9).** `[statusline]` stays a table of user config only (§6.1; `USER_ONLY`, `crates/zygo-config/src/layers.rs:69`; the repository filter, `crates/zygo-config/src/repo_file.rs:48`). A profile cannot set it. The session can set it (layer 7). The keys are `line1`, `drop`, `icons`, `line2` (a boolean, default `true`) and `colors`.

**From config to the hook.** The launcher writes into `view.json` the object `statusline` with only the keys that user config sets and that are valid. It writes no derived value. The hook reads, for each key (and for `colors`, for each slot): `overrides.json`, then `view.json`, then the default. When no layer gives `drop`, the hook derives it (SL§6.3) from the `line1` that the layers give. Thus a session layout that adds `git` gets `git` in its drop order.

**Session form.** `overrides.json` `statusline` is an object with the same five keys, each optional. The one writer is `set_session` with `Setting::Statusline` (`crates/zygo/src/cmd/verbs.rs:278-334`), so the member mirror covers it.

**The verb.** `VERB_SPECS` entry `statusline`, arguments `[line1|drop|icons|line2|color …]`, scope session and `--save`, as today (`crates/zygo-core/src/verbs.rs:33`). The slash form and the shell form do the same (§17.1).

| Form | Effect |
|---|---|
| `zygo statusline` | Prints the settings: one line each for `line1` (groups divided by a space, ids by a comma), `drop`, `icons`, `line2`, each with its source (`session`, `launch`, `default`; outside a session `user config`, `default`); one line `colors:` with each changed slot as `slot=value`, or `default`; one line `not shown:` with the declared line 1 ids that the layout does not hold. Exit 0. |
| `zygo statusline line1 <group>…` | Each argument is one group: ids divided by a comma. Example: `zygo statusline line1 work,worktree model ctx,bar marker`. |
| `zygo statusline drop <id>…` | The drop order. |
| `zygo statusline icons auto\|nerd\|plain` | The icon set. |
| `zygo statusline line2 on\|off` | Line 2. |
| `zygo statusline color <slot> <value>` | One color. The value is the rest of the arguments. |
| `… reset` in place of the value, for each of the five forms (`line1 reset`, `color <slot> reset`) | Removes the session value. With `--save`, removes the key from user config. The word is `reset`, because `default` is a color. |

Replies follow today's forms (`verbs.rs:288`, `:328-333`): `statusline line1 set for this session`, with `; saved to user config` after `--save`; `statusline line1 saved to user config` outside a session with `--save`; and outside a session without `--save`, exit 2 with today's line. A bad value: exit 2 with `zygo statusline: <reason>`, and nothing is written. Any other form: exit 2 with `zygo statusline: usage: statusline [line1 <group>…|drop <id>…|icons auto|nerd|plain|line2 on|off|color <slot> <value>]`. In the no-argument form the source `launch` means the view and `session` means `overrides.json`.

**Preview in `zygo doctor`.** After the icon line (`crates/zygo/src/cmd/doctor.rs:268`) doctor prints two lines, `preview: <line 1>` and `preview: <line 2>`: what the render gives for fixed sample data (compiled in: each segment of the layout and of line 2 has content) with the settings in effect. In a session the settings are those of the hook (`overrides.json`, then `view.json`); outside a session they are user config. The width and the icon set are those of doctor's own terminal by the rules of the hook. The color mode is that of the hook when doctor's output is a terminal, and "off" when it is not; so the doctor test that permits no escape character holds (`crates/zygo/tests/usage_doctor.rs:1016-1031`), and that test gets the prefix `preview: `. Outside a session, a fault in user config shows as one line `statusline: <key> ignored: <reason>` before the preview.

### 6.6 Plan reader (P5-6)

`zygo-work` gets one function that reads a plan. The hook calls it in `collect`; `zygo status` and `zygo plan` call it too.

**Which plan (SL-D10).** The first rule that gives a program whose graph can be read:

1. the `program` of the stored report (SL§6.7), when it has one;
2. the program of the work item, when the environment value `ZYGO_WORK` is `work-graph:<program>/<node>` (the hook does not use the work item of the proxy status for this);
3. the one program that has a graph with an open row, when exactly one exists. An open row is a row of `graph.md` with the state `TODO`, `PLANNED`, `IN-PROGRESS` or `BLOCKED(…)`;
4. none: no derived part.

**Where (one root for both readers).** The plan roots are the top folder of the worktree that holds the cwd (`Checkout.top`; for the hook `HudGit.top`, kept in the git part next to `common_dir`), then the main worktree of the repository (`co.main_root`, `crates/zygo-work/src/sources.rs:79`) when that is another folder. The rules of SL-D10 run on each root in turn, with the one budget below; the first root that gives a plan or an ambiguous scan wins (`zygo_work::plan::select_in`). A program can live on a worktree branch only, so the worktree is read first; a worktree with no graph of its own falls back to the main worktree, so the work item of line 1 and the counts of line 2 still come from the same file for a member of a workspace. A repository with no main worktree (bare) gives no root, as before. A cached git part of an older zygo has no top folder and reads the main root only.

- The verbs (`zygo status`, `zygo plan`) take `main_root` from `zygo_work::repo::Checkout` of their working directory, with the git budget that `current::resolve` has today.
- The hook starts no git process for the plan. The git part of its cache (`GitPart`, `crates/zygo-hooks/src/statusline/data.rs:203-218`) gets one field, `common_dir`, from `HudGit.common_dir` (`crates/zygo-work/src/repo.rs:509-519`); the hook takes the root as the parent of `common_dir` when the final name of `common_dir` is `.git`. For a repository that is not bare this is `main_root`. With no git part, or another name, there is no derived part.

The graph of a program is `<root>/docs/work/<program>/graph.md`. For rule 3 the reader takes the folders of `<root>/docs/work/` in name order, at most 64, and skips a folder whose name is not a program name (SL§6.7).

**Bounds.** Each file is opened as `Overrides::load` opens its file: a regular file only, with no follow of a symbolic link and no wait (`crates/zygo-core/src/overrides.rs:27-30`). At most 1 MiB is read from each file; a larger file is a malformed graph. The whole plan read of one hook run has a budget of 200 ms; at its end the plan has no derived part for that run. The files are read new on each call.

**What is read.** `graph.md` and, when it exists, `history.md` beside it. The reader follows `WG`:

- the marker `<!-- work-graph -->` is required (as `sources.rs:85`);
- the node rows of each file as `WG:193-229` reads them (the tables under `## Nodes`), with the cell rule of `WG:113-145` and the header of `WG:39-44`;
- the id by `ID_RE` (`WG:34`), the state by `STATE_RE` (`WG:36`), the dependencies by `WG:226`.

The `**Run:**` line is not read.

**What is derived.**

| Value | Rule |
|---|---|
| total | the rows of both files whose state is not `DROPPED(…)` |
| done | the rows of both files with the state `DONE` |
| running | the ids of the `graph.md` rows with `IN-PROGRESS`, in table order |
| blocked | the ids of the `graph.md` rows with `BLOCKED(…)`, in table order |
| ready | the ids of the `graph.md` rows with `TODO` or `PLANNED` whose dependencies are all `DONE` in the two files, in table order (`WG:542-547`) |

The roadmap rows name "stuck ids" (P5-6) and "operator-wait ids" (P5-8). Line 2 shows the `BLOCKED(…)` rows only **(SL-D14)**: a row that depends on a blocked row is not ready and so is not in "next", and the graph format has no state for a wait on the operator; the sentence says it.

**A malformed graph shows nothing (C6).** No marker, no node row, a row that does not have six cells, an id or a state that does not match, an id two times across the two files, or a file above the size limit: the plan has no derived part. The reader does not do the other checks of `WG:422-511`. A dependency that names no row is "not done".

The `work-graph` work-item source (`sources.rs:75-188`) does not change its results. If it uses the new parser is the builder's choice.

### 6.7 Plan report (P5-7)

**The tool (SL-D11).** One new MCP tool, `plan_status`, a contribution of the module `plan` (FM-D2; gate `needs: [SessionDir]`, `also: ["work_units"]`: it is listed when the session has a directory and `work_units` is on, as it was in `work_units`, `crates/zygo-core/src/module/plan.rs:8`). *(changed 2026-12-02, FM-D2, built by FM-26; before: a contribution of the module `work_units`.)* Its place in `tools/list` is directly after `work_verdict`. When P5-10 is done first, it is born as a module contribution; else it is built as the tools are today and P5-12 migrates it (roadmap, "Plan of work", item 6).

| Input | Rule |
|---|---|
| `text` (required) | After trim: 1 to 200 bytes, one line. A control character is refused. |
| `program` (optional) | A program name: 1 to 48 of `[A-Za-z0-9._-]`, and the first is not `.`; or the path form `docs/<dir>/<program>` of the run record, with an optional `/graph.md`. It is the program of the plan (rule 1 of SL-D10). *(changed 2026-12-09, operator, backlog status-line program pick: the path form.)* |
| `round` (optional) | A whole number 1 to 99: the gate round that is in work. |

Description (the words can change in review; the content cannot): `Lead only. When you run a work graph, report one short sentence for the user's status line after each change of state: what is in work and what you wait for. zygo reads the row counts from the graph itself.`

Replies: `noted` on success. A refusal is a tool error with `plan_status: <reason>`.

**Lead only.** An MCP call has no caller identity (`crates/zygo-mcp/src/tool.rs:49-53`). On Claude Code the launch adds a `PreToolUse` matcher for `mcp__zygo__plan_status` that runs `zygo hook work --event status`, as `work_verdict` has (`crates/zygo-launch/src/client/claude_code/mod.rs:525-526`); the hook refuses a call whose payload has an `agent_id` key, with `plan_status is for the lead; put your status in your report`. On OpenCode the V2 plugin (P5-35) makes the same refusal in `execute.before` for a child session (the session kind of V§6.4, rules K1 to K3); this part is in P5-9. The shell form below has no such check; this is accepted.

**The verb (SL-D12).** A new verb `plan`, scope session (`zygo work status` would collide with `zygo work <id>`, §17):

| Form | Effect |
|---|---|
| `zygo plan` | Prints the plan lines of SL§6.9. With no plan and no report: `plan: none`. |
| `zygo plan report <text> [--program <p>] [--round <n>]` | The same write as the tool, with the same rules and replies. |
| `zygo plan clear` | Removes the stored report. Reply `plan report cleared`. |

The slash form `/zygo:plan` does the same; `slash_parity.rs` gets rows for the three forms.

**Modules.** The tool, the verb `plan` and the segments of line 2 are of the module `plan`, which cannot be turned off; the tool has `also: ["work_units"]`: with `work_units` off, the tool is not listed, and the verb and line 2 work. *(changed 2026-12-02, FM-D2, built by FM-26.)*

**Storage (SL-D13).** The file `plan-status.json` in the session directory, written with `write_atomic` (`crates/zygo-core/src/session_dir.rs:155`): `{"v": 1, "at": <unix seconds>, "text": "…", "program": "…", "round": <n>}`, with the optional fields absent when not given. A new report replaces the file. The file ends with the session directory. It is not the usage store and not the workspace state, so SL-C3 holds with no amendment.

**Secret pass.** Before the write, the text goes through the secret pass of §16.1 (`zygo_redact::secret::redact`, `crates/zygo-redact/src/secret.rs:74`) with the patterns of the session and, when the session has a repository, the act-lite store of that repository (`zygo_redact::secret_pass::check`, the store found through the process environment; the text goes in as a one-string array), when the secret redaction is on for the session. A finding refuses the report: `plan_status: the text holds a secret; not stored`. A pass that does not end inside its deadline, or that cannot run (for example the patterns do not load, or a store file exists and cannot be read), refuses it: `plan_status: the secret check did not run; not stored`. Nothing is written. A repository with no store file gives the patterns only. *(changed 2026-12-06, D2, built by HB-1.)* The program, when given, goes through the same pass after the text, as its own string; a finding in the program refuses with `plan_status: the program holds a secret; not stored`, and a pass that cannot run refuses with the line above. The order is text, program, round, then the text check and the program check; a later check is not called after a refusal. *(changed 2026-12-06, D3, built by HB-2.)*

**Read.** Each reader opens the file as SL§6.6 opens a graph (a regular file, no wait), new on each call, at most 4 KiB. The agent can write this file with its shell, so the reader applies the rules of the tool again to each field. A file that is not the object above, or a `text` that fails its rule, is "no report"; a `program` or a `round` that fails its rule is absent. On print, the text and the program are escaped and then cut (H-C6, H AU19).

**End of a report.** A report older than 4 hours is "no report" for each reader: it is not shown and rule 1 of SL-D10 does not use it. The file stays. The session directory is removed at the end of the session (`crates/zygo-launch/src/session_dir.rs:98-112`), so a later session starts with no report.

**Outside a session.** `zygo plan` and `zygo status` have no report; they show the derived part by rule 3 for the repository of the working directory. `zygo plan report` and `zygo plan clear`: exit 2 with `zygo plan: not in a zygo session`.

**Age.** `now − at`: `<1m`, then `<n>m` below 60 minutes, then `<n>h`. An `at` in the future prints `<1m`.

**The numbers win (SL-D14).** zygo does not read numbers from the sentence. The counts and the ids come only from the graph. The report gives the text, the program and the round. When no rule of SL-D10 gives a graph, line 2 shows the round and the sentence only.

### 6.8 Line 2 content and width (P5-8)

Line 2 has content when the plan has a derived part or a report is stored. The hook shows line 2 only during an execute run (SL§6.2, L§6.12) *(operator, 2026-12-03)*. The layout is fixed:

```
▌▌▌ zʎƃo ◆ phase5  ▰▱▱▱▱ 12/31  ▶ CX-3 CX-4  ✖ PR-2  r2  ▷ HC-1 HC-2 HC-5 +4  waiting on CI for CX-3 3m
```

| Id | Text, nerd / plain | Shows | Slots and defaults | Drop rank |
|---|---|---|---|---|
| `plan.program` | `◆ <program>` / `♦ <program>`, maximum 24 cells | the plan has a derived part | `plan.program` `bold blue` | pinned |
| `plan.bar` | 5 cells `▰▱` / `■□`; filled cells = floor(5 × done ÷ total) | total ≥ 1 | `plan.bar` `green` | 5 |
| `plan.count` | `<done>/<total>` | total ≥ 1 | `plan.count` `default` | pinned |
| `plan.running` | `▶ <ids>` in both sets *(HUD OP15, 2026-12-02)* | one or more | `plan.running` `cyan` | 3 |
| `plan.blocked` | `✖ <ids>` in both sets *(HUD OP15, 2026-12-02)* | one or more | `plan.blocked` `red` | 4 |
| `plan.round` | `r<n>` | the report has a round | `plan.round` `dim` | 2 |
| `plan.ready` | `▷ <ids>` in both sets *(HUD OP15, 2026-12-02)* | one or more | `plan.ready` `dim` | 1 |
| `plan.report` | the sentence | a report is stored | `plan.report` `default` | 6 |
| `plan.age` | the age | a report is stored | `plan.age` `dim`, `plan.age.old` `yellow` | with `plan.report` |

- **Groups.** `[plan.program] [plan.bar, plan.count] [plan.running] [plan.blocked] [plan.round] [plan.ready] [plan.report, plan.age]`. Two spaces between groups, one inside, one after the head.
- **Id lists.** The first three ids, divided by a space, then `+<n>` for the rest.
- **Old report.** The age uses `plan.age.old` when the report is older than 30 minutes.
- **Width.** The same width as line 1 (H§6.7). The steps:
  1. Build the line with each segment and the whole sentence. If it fits, print it.
  2. Else cut the sentence with `…` (H AU19) to the cells that are left for it, but not below 20 cells or its own length. If the line fits, print it.
  3. Else remove the segment of the next drop rank (1 to 5) and do step 2 again.
  4. After rank 5 is gone: cut the sentence to the cells that are left; with fewer than 8 cells for it, `plan.report` and `plan.age` go. Print the line as it is.

  With no report, only step 3 applies. `plan.program` and `plan.count` are never removed.
- All segments of line 2 are of the module `plan` (SL§6.7, FM-D2). *(changed 2026-12-02, FM-D2, built by FM-26.)* Line 2 is of the "local" kind (H AU20): no stale dim.

### 6.9 Per client (P5-9)

**Claude Code.** The HUD, through `statusLine` (`crates/zygo-launch/src/client/claude_code/mod.rs:581`). No wiring change: the refresh interval of 30 s holds, so line 2 is at most 30 s old.

**`zygo status` (each client; the surface of OpenCode).** After the lines of today (`crates/zygo/src/cmd/status.rs:44-100`) it prints, when the content exists:

```
plan: phase5 12/31; running CX-3 CX-4; blocked PR-2; next HC-1 HC-2 HC-5 +4; round 2
report: waiting on CI for CX-3 (3m)
```

A part with no content is left out of the `plan:` line; with a report and no graph the line is `plan: round 2`, or it is absent when the report has no round. `zygo plan` prints the same two lines. These lines hold no window number (H-C4).

**OpenCode.** The tool `plan_status` is listed (its name there is `zygo_plan_status`). The lead check is one more step of `execute.before` in the V2 plugin (SL§6.7; V§6.4.5). The verb `zygo statusline` works and stores its values, as today (H§8); they have no effect without a status surface.

**Conformance.** Capability A-9 (K§6.2.2) gets three criteria in `docs/conformance/capabilities.toml`:

| Id | Text | Claude Code | OpenCode |
|---|---|---|---|
| A-9.8 | The progress of the active plan (done and total rows, the running and the blocked rows) shows on the client's status surface, or in `zygo status` when the client has no surface. | met | met |
| A-9.9 | The status sentence that the lead reports, and its age, show on the client's status surface, or in `zygo status` when the client has no surface. | met | met |
| A-9.10 | The user's line 1 layout, icon set and colors apply to the client's status surface. | met | not-met: zygo writes no status surface for OpenCode |

### 6.10 Order of the rows

P5-1 waits for P5-31 (the `update` entry) and for P5-15 (the declaration and the order lists are in `zygo_core::module`); the roadmap row gets P5-15 in its `Depends`. Then P5-2; then P5-3 and P5-4; then P5-5. P5-6 and P5-7 wait for nothing of this document. P5-8 waits for P5-2, P5-6 and P5-7. P5-9 is last, and its OpenCode part waits for P5-35.

## 7. Decisions

| Id | Decision | Mark |
|---|---|---|
| SL-D1 | Two lines; line 1 is the compact row and is on top; line 2 is the plan report; the style is removed; the user can change line 1; the logo is fixed; a feature module can give a segment. | operator (2026-11-25, 2026-11-27) |
| SL-D2 | The registry: `SegDecl` in the module descriptors, the table `SEGMENTS`, four order lists; `stale` and `marker` are two entries; the head has no entry; the verbose-only segments `git`, `effort`, `mode`, `percent` are declared and not in the default layout; the hook applies no segment gate. | author |
| SL-D3 | Line 2 starts with the stripe and the logo reflection. | author |
| SL-D4 | The config form is a list of groups of segment ids, and one drop list that has a derived default. | author |
| SL-D5 | Each segment of line 1 can be left out or moved, the pinned ones too. Pinned means "not removed for width". | author |
| SL-D6 | A bad value: `config check` refuses; the launcher leaves the key out of the view and prints one line; the verb refuses; the hook checks each layer and is silent; `zygo serve` runs `config check` on its user config and stops (D63 w). | author |
| SL-D7 | `icons` key; `ZYGO_NERD_FONT` wins over it. No custom glyphs. *(Changed 2026-12-02 by HUD OP15, merged by SL-19: the glyph sets change as SL-D7's paragraph says.)* | author |
| SL-D8 | Colors by slot, with a value grammar of names and 256-color indexes. No SGR text from the user. | author |
| SL-D9 | User config and the session only. No team, repository or profile layer. | author |
| SL-D10 | The plan is: the reported program, else the work item's program, else the one open graph. The graph is read from the main worktree, as the `work-graph` source reads it. Each member resolves its own plan. | author |
| SL-D11 | The tool `plan_status`, lead only, in the module `work_units`; the verb and the segments of line 2 in `base`. *(Changed 2026-12-02 by FM-D2, built by FM-26: the tool, the verb and the line 2 segments are of the module `plan`; the tool has `also: ["work_units"]`; the behavior is the same.)* | author |
| SL-D12 | The verb `plan` (show, `report`, `clear`). | author |
| SL-D13 | The report is one file in the session directory, after the secret pass; a finding refuses it; a report ends after 4 hours. | author |
| SL-D14 | Counts and ids come from the graph only. Blocked rows show; rows that only depend on them, and a wait on the operator, do not. The gate round comes from the report. No pull request count. | author |
| SL-D15 | With no plan and no report, line 2 prints nothing. `line2 = false` turns it off. | author (the roadmap's recommendation) |
| SL-D16 | Line 2 has a fixed layout and its own drop order; the sentence takes the rest of the width. | author |

## 8. Alternatives considered and rejected

| Alternative | Reason |
|---|---|
| A format string for line 1 | It needs its own escape and width rules, and a group and a drop order cannot be read from it. |
| Named presets | A preset is a layout that the user cannot change; the list form covers it. |
| Raw SGR codes as color values | Text from config would go to the terminal as it is (H-C6). |
| A computed 16-color match for a 256-color index | The one index in use, 172, must give `33`; a computed match gives `31`. The `/<name>` form is exact. |
| The config key wins over `ZYGO_NERD_FONT` | The variable is set for one terminal; the key is for all. |
| A profile, the team config or the repository file sets the layout | The status line is the display of one user (§6.1, H§8). A layer more adds merge rules for lists with no known need. |
| The hook prints a stderr line for a bad value | The hook runs each 30 s; the launcher and `config check` tell the user one time. |
| Pinned segments cannot be left out | The user's own display; a rule more for no failure that zygo must prevent. |
| The reflection is removed | H OP10 and H OP11 are operator decisions for row 2; they hold. |
| The gate round from the usage store | A row of `work_units` is written at the fold (`crates/zygo-launch/src/session_dir.rs:76-95`), so a round in work has no row; no query gives the latest round. |
| A pull request count | It needs a network call from the hook, or a number that the agent types; the sentence can say it. |
| The report in the workspace state, so that members see the orchestrator's sentence | W-C7 would need an exception as M-C2; each member reads the same graph already (SL-D10). |
| The graph of the session's own checkout first | The `work-graph` source reads the main worktree; two roots would let line 1 and line 2 disagree. |
| A report with no end | After the delivery deletes `graph.md`, an old sentence would stay on line 2 until the session ends. |
| The report in the usage store | §14 "Never". |
| A redacted report (the marker in place of the secret) | A sentence with a marker is of no use on a status line; a refusal tells the agent to write it again. |
| `zygo work status` | It collides with `zygo work <id>` for an item named `status` (§17). |
| A cache for the plan read | The reads are bounded in size and in time (SL§6.6) and run each 30 s; a cache adds a second owner of the plan state. |
| The full check of `work_graph.py` in zygo | Contract files and overlap rules are the script's work; the reader needs rows and states only. |
| A layout config for line 2 | Not asked; the operator's customization is line 1. |

## 9. Files to create or change

| File | Why |
|---|---|
| `crates/zygo-core/src/module/` (from P5-15) | `SegDecl`, `Line`, `Slot`; the four order lists; the declarations |
| `crates/zygo-hooks/src/statusline/render.rs` | `SEGMENTS`; layout and drop from data; colors from slots; line 2; the verbose code goes |
| `crates/zygo-hooks/src/statusline/mod.rs`, `data.rs` | the settings read (overrides, view, default); the plan read and the report read in `collect` |
| `crates/zygo-hooks/src/statusline/` (new file) | the color value grammar and the layout check, used by the hook, the launcher, the verb and `config check` (the crate that holds it is the builder's choice; `zygo-core` if the others need it) |
| `crates/zygo-hooks/tests/statusline_render.rs`, `golden/` | the four `verbose-*.ansi` files go (P5-2); new golden files for line 2 and for a custom layout; the four `compact-*.ansi` files and the two `example-*.ansi` files do not change |
| `crates/zygo-hooks/src/statusline/data.rs` (`GitPart`) | the field `common_dir` (P5-6) |
| `crates/zygo-config/src/schema.rs`, `check.rs` | the keys of `[statusline]`; the checks; the `style` warning |
| `crates/zygo-core/src/session_view.rs`, `overrides.rs` | the `statusline` objects |
| `crates/zygo-launch/src/launcher.rs` | the checked values into the view (`:746`); the one stderr line |
| `crates/zygo-launch/src/client/claude_code/mod.rs` | the `plan_status` matcher |
| `crates/zygo/src/cmd/statusline.rs`, `verbs.rs`, `help.rs`, `doctor.rs`, `status.rs` | the verb forms; the help line; the preview; the plan lines |
| `crates/zygo/src/cmd/` (new file), `crates/zygo-core/src/verbs.rs` | the verb `plan` |
| `crates/zygo/tests/slash_parity.rs`, `statusline_cmd.rs` | the rows of `plan`; the new forms of `statusline` |
| `crates/zygo-work/src/` (new file), `hooks.rs` | the plan reader; the `status` event of the `work` hook |
| `crates/zygo-mcp/src/tools/work.rs`, `mod.rs` | the tool `plan_status`; the `tools_list` golden files of each client change by one tool |
| `crates/zygo-launch/src/client/opencode/` (the V2 plugin of P5-35) | the lead check for `plan_status` |
| `docs/conformance/capabilities.toml`, `claude-code.toml`, `opencode.toml`; `docs/conformance.md`, `.json` | A-9.8 to A-9.10 |
| The base specs | SL§12 |

No-change set (HC-C1). These files change, each by the row named. No other file of the set changes.

| Row | Files |
|---|---|
| P5-2 | the four `verbose-*.ansi` golden files (removed) and their cases in `crates/zygo-hooks/tests/statusline_render.rs`; `crates/zygo-config/tests/config_layers.rs` (the `StatuslineConfig` literal, `:1460`; the style error becomes a warning, `:1540-1544`); `crates/zygo/tests/slash_parity.rs:316-322`, `crates/zygo/tests/cli_surface.rs:159` and `crates/zygo-plugins/tests/snapshot.rs:38` (the style arguments of `statusline`); `crates/zygo/tests/golden/help/verb-help.txt` (the value line); the scanner exceptions for the word `compact` as a style (HC§6.11), which go with their four sites |
| P5-5 | the verb list and the command file of `statusline` (its argument text); `crates/zygo/tests/usage_doctor.rs` (the prefix `preview: `) |
| P5-7 | the `tools_list` golden files of each client; the generated hook wiring of Claude Code; the verb list, the command files and the help golden file (the verb `plan`) |
| P5-9 | `crates/zygo-launch/tests/fixtures/opencode/plugin-v2.golden` and `crates/zygo-launch/tests/opencode.rs` (the step of the V2 plugin) |

## 10. Left to the builder

- The row type of `SEGMENTS`, the data type that `collect` gives to the render, and the crate of the shared checks.
- The sample data of the doctor preview.
- The use of the new graph parser by the `work-graph` source.
- How the tool and the verb share the secret pass with mail (`crates/zygo-mail-sync/src/secret.rs:23`).
- The words of each reply that this document does not give in code font.
- The names and the number of the new golden files.

## 11. Premises

| Id | Premise | How it is checked | If true | If false |
|---|---|---|---|---|
| PS1 | Claude Code counts each of `▶`, `✖`, `▷` and `◆` as 1 cell and shows them (as PH6 for the glyphs of line 1). | P5-8, with the premise script of the HUD on the pinned Claude Code. | The glyphs of SL§6.8. | The nerd set uses the plain words (`run`, `blocked`, `next`) for the glyph that fails. *(2026-12-02, HUD OP15: the plain set has these glyphs too; SL-PS1 is verified, so the fallback words are not used.)* |
| PS2 | Claude Code shows the HUD correctly when the output changes between one row and two rows from one refresh to the next (PH2 covers two rows at each refresh only). | P5-2, by a live run with a test seam that gives line 2 content on each second refresh. | SL§6.2 as written. | From the first time line 2 has content until the session ends, the hook prints line 2 on each run; with no content it prints the head only. The flag is one field of `statusline.json`. |
| PS3 | The V2 plugin can refuse a tool call of a child session in `execute.before` (V§6.4 uses this for the lead rule). | P5-35 proves it for the lead edit rule. | The lead check of SL§6.7 on OpenCode. | `plan_status` has no lead check on OpenCode; the tool description stays; A-9.9 stays met. |

## 12. Base-spec changes

P5-2 makes these changes in the text of the base specs, unless a row is named.

| Base section | Change |
|---|---|
| H OP4, H§3 (first non-goal), H§10 (the rejected alternative "User-customizable segments") | Replaced by SL-D1: line 1 has a layout config (SL§6.3 to SL§6.5). The logo and the stripe stay fixed. |
| H OP7, H AU1, H§8 | The style is removed (SL§6.2). `[statusline]` has the keys of SL§6.5. |
| H OP10, H OP11, H AU8 | "Verbose row 2" becomes "line 2". |
| H AU2 | The `icons` key, after the variable (SL-D7). |
| H AU7, H AU13, H§6.2 | One text form for each segment; `mode`, `git`, `effort` and `percent` are optional segments; the segment 16 row is added (P5-1). |
| H AU9, H§6.7 | The groups and the drop order are the defaults of a layout (SL§6.1, SL§6.3); the verbose rows go; `update` is first in the drop order (P5-1). |
| H§6.4 | Colors are slot defaults (SL§6.4). |
| H§14 | Items that name a style or two rows follow SL§13. |
| §6.1 (the user-config-only rule), §17, §17.1 | `zygo statusline` has the forms of SL§6.5; the verb `plan` is added (P5-7). |
| §8.1 (A-9 row), K§6.2.2 | A-9.8 to A-9.10 (P5-9). |
| K§6.5.5 | The verbose text of the update notice goes. The notice for an ungraded client shows in `zygo status` and `zygo doctor` only. |
| M§9a | "Both are fixed segments" becomes: both are pinned segments of the default layout; the user can move or leave them out (SL-D5). |
| T§2.4 | The verbose place of the run time goes. |
| T§2.3 (the sentence on the place of the run time) | The run time is one segment of line 1 with its own group (T§2.4), not the last segment of its row. |
| T§5 (row Small terminal width) | The run time goes in the drop order of line 1 (SL§6.3), after `update`, trimmed and cache. There is no verbose place. |
| T§7 item 6 | The verbose example goes: the bytes are the compact and stale examples. |
| T§7 item 7 | The width test is for line 1; the verbose row 1 case goes. |
| HC§6.2 | `segments: &'static [Decl]` becomes `&'static [SegDecl]` (P5-1). |
| HC§6.3 | `zygo hook statusline` applies no segment gate (SL§6.1) (P5-1). |
| HC§6.4 (HUD segment row) | The form is the four order lists of SL§6.1, with the test of SL§6.1 in place of the general test (P5-1). |
| H§7.7 | The git part of the cache gets `common_dir` (P5-6). |
| §13.3 (the tool list) | `plan_status` is added (P5-7). |
| V§6.4.5, V§13 item 13 | `execute.before` gets one more step, the lead check for `plan_status`; "the four steps" becomes six (P5-9; V§6.4.5 had five steps when SL-17 added the lead check as step 4). |

## 13. Acceptance

Each item is a test, unless it names a live run.

P5-1:

1. After P5-1, each of the eight golden files of the two styles and the two `example-*.ansi` files holds, byte for byte. After P5-2, with no config, the four `compact-*.ansi` files and the two `example-*.ansi` files hold. These files do not change.
2. The `table_faults` test and the order-list test of SL§6.1 pass, and each fails when one name is removed from a list.
3. With `update.json` that names a newer version, `* update <new>` is the last segment of line 1, and it is the first one removed when the width goes down.

P5-2:

4. With no plan and no report the output has no `\n`.
5. `zygo statusline verbose`: exit 2 and the line of SL§6.2. A config with `style = "verbose"` loads; `zygo config check` gives the warning and exit 0; the HUD is the default.
6. An `overrides.json` with `"statusline": "verbose"` and a second override gives the default HUD, and the second override is in effect. The same with `"statusline": {"icons": 7, "line2": false}`: `icons` is ignored, `line2` and the second override are in effect. The same two cases for the copy in a member record.
7. PS2, by a live run, with its result in `docs/premises.md`.

P5-3:

8. A `line1` that moves `model` before `work`, leaves out `tokens` and adds `git`: the render has that order and those groups; `tokens` is absent; `↑N` shows.
9. With `line1` set and no `drop`: the drop order is `LINE_1_DROPS` without the absent ids. With `drop = ["model"]`: only `model` is removed, and a line that is still too wide is printed as it is.
10. A layout without `ctx` and with `bar` shows the bar. A layout with both removes `bar` when `ctx` is removed.
11. Each fault of SL§6.3 (unknown id, id two times, empty group, empty list, pinned id in `drop`): an error of `config check` with its path; the launcher line and no such key in the view; a refusal of the verb; and the hook, with the fault in the view or in `overrides.json`, uses the next layer.
11a. With `line1` in user config and no `drop`, a session `line1` that adds `git`: `git` is removed for width at its rank of `LINE_1_DROPS`.

P5-4:

12. `icons = "plain"` gives the plain set; with `ZYGO_NERD_FONT=1` the Nerd set; `icons = "auto"` follows H AU2.
13. Each example value of SL§6.4 gives its SGR codes in 256-color mode, in 16-color mode and with `NO_COLOR`. `worktree = "208"` prints the default foreground in 16-color mode.
14. A value with an escape character, a slot that does not exist and a value with three words: refused or ignored in the four places of SL-D6; the other slots keep their values.
15. A stale proxy-derived segment with a custom color has the style `2` alone.

P5-5:

16. Each form of the verb table, as a command and as a slash command, in a session, outside a session, with and without `--save`: the reply, the exit code and the file that changed. `reset` removes the value, and `color ctx default` sets the default foreground.
17. `[statusline]` in the team config and in `.zygo.toml` is ignored as today. A profile with a `statusline` table does not change the view.
18. The session value wins over the view for each key, and for one color slot while the other slots come from the view.
19. `zygo doctor` prints the two `preview: ` lines with a custom layout; with output that is not a terminal, and with `NO_COLOR`, they have no escape character. In a session after an edit of user config, the preview follows the view, as the HUD does.

P5-6:

20. A graph and a `history.md` fixture: total, done, running, blocked and ready equal the values that `work_graph.py status` and `ready` give for the same files (the fixture holds each state, a dependency on a history row, and a `|` in a code span).
21. Each malformed case of SL§6.6 gives no derived part and no stderr line.
22. Plan selection: each of the four rules of SL-D10; two open graphs and no work item give no plan; a reported program with no graph goes to rule 2; a session in a linked worktree reads the graph of the main worktree, the same file that gives its work item.
23. The plan read of the hook starts no process (the test counts them), and it works on a run that takes the git part from the cache.
23a. A FIFO and a symbolic link at `graph.md`, 65 program folders, a folder named `..x`, and a read that takes more than the budget: no derived part, line 1 is whole, and the hook ends inside its deadline.

P5-7:

24. `plan_status` with a valid text: `noted`; the file has the object of SL-D13. A second call replaces it.
25. Each refusal: empty text, 201 bytes, a newline, a `program` of `..` and one with `/`, `round` 0 and 100, a text with a secret of the built-in patterns, and a secret check that cannot run. No file is written or changed.
25a. A `plan-status.json` written by hand with a text of 300 bytes, and one with `"program": "../x"`: the first is no report; the second is a report with no program. A report of 4 hours and 1 minute is no report.
26. On Claude Code a call from a subagent is refused by the hook, and a call from the lead is not.
27. `tools/list` holds `plan_status` after `work_verdict` when `work_units` is on, and not when it is off.
28. `zygo plan`, `zygo plan report …` and `zygo plan clear`, as commands and as slash commands: the replies of SL§6.7, in a session and outside a session, and with `work_units` off.

P5-8:

29. A golden file for line 2 with each segment, in the four cases Nerd and plain, color and `NO_COLOR`.
30. Width: from wide to narrow, the sentence is cut to 20 cells first; then the segments go in the order `plan.ready`, `plan.round`, `plan.running`, `plan.blocked`, `plan.bar`; then the sentence is cut more and goes below 8 cells; `plan.program` and `plan.count` stay. A sentence of 10 cells is not cut while the other segments go. With no report, the same order.
31. A report with no graph: the round, the sentence and the age only. A graph with no report: no sentence and no age. 12 done of 31 gives one filled bar cell.
32. Ages (the test sets the clock of the reader): 20 s, 59 min and 3 h give `<1m`, `59m` and `3h`; above 30 minutes the age has the `plan.age.old` color.
33. A sentence with an escape character prints escaped. The window number is in no line 2 text.
34. `line2 = false` gives one line with a plan and a report present.
35. PS1, by the premise run.

P5-9:

36. `zygo status` and `zygo plan` print the two lines of SL§6.9 for the fixture of item 20 with a report, and neither line with no plan and no report.
37. On OpenCode: `zygo_plan_status` is in the tool list; a call from a child session is refused (PS3); `zygo status` in a second shell shows the report.
38. The conformance files hold A-9.8 to A-9.10 with the grades of SL§6.9, and the conformance test passes.

## 14. Risks

- **Line 2 is as fresh as the refresh.** A report shows at the next run of the hook, at most 30 s later.
- **The sentence is the agent's.** zygo cannot check that it is true. The counts beside it come from the graph.
- **A graph that the main worktree does not hold** (for example on the branch of a linked worktree only) is not read, by the plan reader and by the `work-graph` source alike. Line 2 then shows the report with no counts.
- **Many keys for one verb.** The session verb has five forms. The no-argument form prints each of them with its source.

## Change log

- 2026-11-30: first version (author).
- 2026-11-30: corrections after the one audit (author). The plan root is the main worktree for both readers, and the hook gets it from a new cache field; P5-1 changes no output and the verbose style goes in P5-2; bounds for each new file read; the hook applies no segment gate; the plan verb and line 2 are of `base`; a report ends after 4 hours; the view holds only the set keys; `reset` in place of `default` in the verb; the doctor preview form; the full lists of the no-change files and of the base-spec changes.
- 2026-12-01 (lead): the premises PS1, PS2 and PS3 of SL§11 have the ids `SL-PS1`, `SL-PS2` and `SL-PS3` in the node contracts, in `docs/premises.md`, in `docs/live-checks.md` and in the lines of the live scripts, because the id `PS1` is in use in `docs/premises.md` for a different premise.
- 2026-12-02 (SL-17, lead decision D77 o): the SL§12 row of V§6.4.5 and V§13 item 13 counts six steps: V§6.4.5 had five steps when SL-17 added the lead check of `plan_status` as step 4.
- 2026-12-02 (FM-32; feature modules design FM§12 row "SL§6.1, SL§6.7, SL§6.8, SL-D11", FM-D1, FM-D2; built by FM-23 and FM-26): the line 1 segments that are not of `results` or `mail` are of `statusline`; the tool `plan_status`, the verb `plan` and the line 2 segments are of `plan`, and the tool has `also: ["work_units"]`. The `SegDecl` block of SL§6.1 has `capability` (FM§6.14, FM-31).
- 2026-12-02 (SL-19, D100; HUD OP15, operator): PR #391 is merged. The segment `phase` shows the tmux icon, `ctx` the ctx icon; the plain set has symbols in place of label words, on line 1 and line 2 (SL-D7, SL§6.8, SL§11 PS1). The segment ids and slots do not change. `update <new>` (K§6.5.5) and `r<n>` keep their text: no glyph is approved for them (backlog).
- 2026-12-03 (operator): line 2 shows only during an execute run (SL§6.2, SL§6.8). The hook reads the run record of lead quick-edit design L§6.12. With no readable record, the HUD is line 1 only, whatever the `line2` setting. The preview keeps line 2 as a sample.
- 2026-12-05 (plugin host D68): line 1 ends with the core notice `plugins missing: zygo plugins sync` (yellow, local, never dropped) when a `default_on` plugin of the session's set is missing or failed to load (SL§6.1, notice `plugins missing`). The data is `plugins_missing` of `view.json`, written by the launcher, and a load failure of a default-set plugin in the hook.
- 2026-12-05 (operator): the zygo update segment starts with the marker `*`: `* update <new>` (K§6.5.5, SL§13 item 3). The marker is plain ASCII, the same in both icon sets.
- 2026-12-04 (operator, unit hud:line2-align): "the graph name in statusline line2 should align with the branch name in line1". When the fitted line 1 shows the branch name (the segment `work` with a `branch:` value, or no work value and a live branch), the first character of the `plan.program` name on line 2 is in the screen column of the first character of the branch name, in both icon sets and with and without color. The space between the head of line 2 and `◆`/`♦` changes: it grows, or in the plain set it can take the four spaces of the head. The column counts each Nerd private-use glyph as 1 cell, as Claude Code lays it out (H§12 PH6); the width fit of SL§6.8 still counts it as 2 (H§6.7). The width steps of SL§6.8 count the padding; when the last row of the steps does not fit W with the padding, line 2 is fitted again without it. With no branch on line 1 (another work source, `work` not in the layout, or `work` removed for width), line 2 does not change. Line 1 does not change. This entry replaces the sentence "The space after the head of line 2 is always one" of SL§6.2 for the case of a branch on line 1.
- 2026-12-07 (operator, unit hud:line2-program): line 2 stayed empty in a repository with two open programs, and a repository that keeps its graphs in `docs/sdlc/<program>/graph.md` never showed it. Six changes. (1) *The run's graph.* The run record of L§6.12 has a new field `graph` (a repo-relative path of a `graph.md`, or a bare program name). The hook `prompt` takes it from the first word after the skill name of a typed `/execute-work` or `/<plugin>:execute-work` prompt: a path of a `graph.md`, a folder, or a program name; a flag, a path with `..` or outside the cwd, or any other word gives no graph. A record with no `graph` still loads. (2) *Graph folders.* The picker reads a program from `docs/work/<program>/` first, then from `docs/<dir>/<program>/` for each other folder of `docs` in name order, when its `graph.md` holds the `<!-- work-graph -->` marker. The bound of SL§6.6 (64 folders) covers all the folders scanned together. The display name is the name of the folder. (3) *Program pick.* The key `program` has a layer at each place that can set the status line, lowest first: the built-in default (no pick), user config `[statusline] program`, the repository file `.zygo.toml` `[statusline] program` (the one key of `[statusline]` that the repository file may set), `[profile.<name>] program`, the loadout pane key `statusline_program`, the launch flag `--statusline-program <name>` (the pane value arrives as the flag), and the session verb `zygo statusline program <name>|reset`. The highest set layer wins. `--save` writes `[statusline] program` of user config, as the other forms do; `reset --save` removes it. One launcher function resolves user, repository, profile and flag and writes the result to the `statusline` object of `view.json`; the session value (`overrides.json`) is read over it by the hook, so it also holds after a resume. `zygo config check` refuses a name that is empty or holds `/` or `..` in each layer (user, repository file, profile, pane); at launch such a value is skipped for the next lower layer with one line. (4) *Order of SL-D10.* 1 the stored `plan_status` report, 2 the pick of the session or config, 3 the graph of the run record, 4 `ZYGO_WORK` in the form `work-graph:<program>/<node>`, 5 the one open program of the scan, 6 two or more open programs: the outcome `ambiguous(n)`, not `None`. A rule whose program gives no plan passes to the next. (5) *Warning.* During an execute run with the outcome `ambiguous(n)`, line 2 is `⚠ <n> open programs: close one or pick with zygo statusline program <name>`, in yellow, with `!` for `⚠` in the plain icon set. It follows the width fit of line 2: when the row does not fit W, the text after the colon goes (`⚠ <n> open programs`); a row that still does not fit is printed as it is. `line2 off` and no run give no line 2, as before. (6) *Report.* In a session, the line `line2: on (<source>)` of `zygo statusline` ends with the reason: ` · no run open`, or ` · run open · plan <program>`, ` · run open · <n> open programs` or ` · run open · no plan found`. Outside a session the output does not change. The verb `plan` and `zygo status` use the same picks. The session text of the lead has one more sentence: at the start of an execute run, call the MCP tool `plan_status` with the program.
- 2026-12-08 (D105, unit phase11:SL-1): the plan root of a linked git worktree is its own top folder first, then the main worktree (SL§6.6 "Where"). Before, a program whose graph exists only on the worktree's branch was never found.
- 2026-12-08 (phase 11, SP-1, `[phase5:93]`, `[phase5:103]`): SL§12 gets four rows for T§2.3, T§5 and T§7 items 6 and 7, which follow T§2.4. SL-D6 names five places: the server (`zygo serve`) stops on a bad `[statusline] line2` in its user config, as built (D63 w accepted it).
- 2026-12-09 (operator, backlog line "Status-line program pick", review of PR #408): a program name in two graph folders (`docs/work/foo` and `docs/sdlc/foo`) could be picked only in `docs/work`; the `docs/sdlc` one was reachable only through the run record. (1) *Path form.* A program pick (rule 2: each config layer, the pane key, the launch flag and the session verb `zygo statusline program`) and the `program` of the `plan_status` report (rule 1) take a bare program name or the path form of the run record: `docs/<dir>/<program>`, with an optional `/graph.md`, each part a program name (`zygo_work::plan::graph_text`). A bare name keeps its meaning: `docs/work` first, then each other `docs/<dir>` in name order. A path form reads only that folder (`run_plan`). (2) *Checks.* `zygo config check`, the launcher and the session verb accept exactly these two forms and refuse any other value (`..`, a root, another depth); the reason text names both forms. The plugin `zygo-work` applies the same rule to the report. (3) *Scan.* Rules 5 and 6 do not change: the same name in two folders is two programs, and the line 2 warning does not change. (4) *Display.* Line 2 shows the folder name, as before.
