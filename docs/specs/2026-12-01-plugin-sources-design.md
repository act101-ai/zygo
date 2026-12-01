# zygo: external plugin sources and plugin output styles — design

**Status:** proposed 2026-12-01; approved by the operator 2026-12-01 (pull request #336)
**Date:** 2026-12-01
**Release:** roadmap row P5-45 (`docs/roadmap/phase-5.md`), release 0.5.1. The row goes to the rendezvous branch `phase-5` (roadmap, "Plan of work" item 4).
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`; §8.5, §11.1, §15.1 to §15.9, A18, A20, acceptance items 38 to 40). `PS§n` is a section of this document. Decisions are `PS-Dn`. Premises are `PPn` (the id `PS1` is in use in `docs/premises.md`).
**Related:** `docs/specs/2026-12-01-navigation-plugin-choice-design.md` (P5-44) changes the same files `crates/zygo-plugins/src/select.rs` and `snapshot.rs`. `docs/specs/2026-11-30-opencode-2-design.md` (P5-33 to P5-38) writes the OpenCode delivery again; this document needs nothing from it (PS§6.7).

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are `file:line` at commit `a07a8439` (branch `docs/phase-5-work-graph`, 2026-12-01).

---

## 1. Intent

The operator's plugin `structured-dialog` is in the built-in marketplace `act101`. zygo cannot deliver it, for two reasons:

| Fact | Evidence |
|---|---|
| The marketplace entry has an object source: `"source": { "source": "github", "repo": "act101-ai/structured-dialog" }`. It has no `ref`, no `sha` and no `version`. | `.claude-plugin/marketplace.json` of `act101-ai/act101` at the tags `v2.9.7` and `v2.9.2` (the tag that zygo pins now, `crates/zygo-config/data/marketplace.toml:5`), read 2026-12-01 |
| zygo reads only a source that is a string with `./` at its start. Each other source is put in the `skipped` list, and a sync prints `plugin act101:structured-dialog: skipped, source is not a relative path`. | `crates/zygo-plugins/src/check.rs:327-336`, `crates/zygo-plugins/src/sync.rs:628-632`; §15.1 (`:766`); A20 (`:979`) |
| The plugin holds `.claude-plugin/plugin.json` and `output-styles/structured-dialog.md`, and files that zygo does not copy (`README.md`, `LICENSE`, `.github/`). Its default branch is `main`; its tags are `v0.1.0` and `v0.1.1`. | the tree of `act101-ai/structured-dialog` at `v0.1.1` (commit `f3d0c0b8`), read 2026-12-01 |
| The plugin layout of zygo has no `output-styles/` folder, so zygo copies no such file to the store. | `PARTS`, `crates/zygo-plugins/src/check.rs:192-193` |

The operator's decision **(operator, 2026-12-01)**: zygo syncs a plugin whose marketplace source is another repository, and zygo delivers the `output-styles/` folder of a plugin. The purpose: each agent that zygo starts can use the operator's output style, with no install in the Claude Code config of each agent.

The operator's second decision **(operator, 2026-12-01)**: "structured-dialog is critical to all of this." zygo delivers the output style structured-dialog and selects it by default in a Claude Code session. A profile can still set `output_style = "none"`. The plugin still needs one approval before its first delivery. PS§6.6 holds the rule; PS-D9, PS-D14, PS-D15 and PS-D16 hold the decisions.

## 2. Goals

- **PS-G1** `zygo plugins enable act101:structured-dialog` fetches the plugin from its own repository, shows its content, and asks for approval.
- **PS-G2** A Claude Code session that zygo starts has the output style files of each delivered plugin.
- **PS-G3** One key in the zygo config selects one style for each Claude Code session that zygo starts, or selects no style. With no key, zygo selects the style of the default style plugin `act101:structured-dialog`, when that plugin is delivered.
- **PS-G4** Content from a second origin never reaches an agent before a person approved that content.

## 3. Non-goals

- Source forms other than a GitHub repository object (PS§6.1).
- A `sha` or a `ref` that zygo adds to a marketplace file. The author of the marketplace writes the entry.
- The `plugin.json` key `outputStyles` (style files at other paths). A plugin with that key has no styles for zygo (PS§6.5).
- An output style for OpenCode (PS§6.7).
- A style that a plugin selects by itself (PS§6.5, `force-for-plugin`).
- A verb that sets the style key. The user edits the config file.
- The style key in a repository file (`.zygo.toml`, `.zygo/profiles/`).
- An external plugin in the key `default_on` of the built-in marketplace data, and a general rule for such a plugin. `default_on` of `crates/zygo-config/data/marketplace.toml:7` stays `["act-lite"]`, and the pin script and its two writers do not change: they accept relative sources only (`crates/zygo-plugins/src/builtin.rs:124-127`). The one external plugin that is on by default is a constant of the selection (PS§6.6, PS-D14).
- A pre-approval of the default style plugin, and an approval that zygo or an installer gives for the user (PS§6.6).
- A second default style, or a default style for a plugin of another marketplace.
- A change of a plugin name or of a namespace that Claude Code shows (PS-D10).

## 4. Constraints

- **PS-C1** Each git call for a plugin source goes through the hardened builder of the marketplace sync (`git_command`, `crates/zygo-plugins/src/sync.rs:38-82`): no hook, no filter, no submodule, no prompt, the protocols `file`, `https` and `ssh` only.
- **PS-C2** A launch never prompts and never waits longer than the sync bounds (§15.3: 20 s in total).
- **PS-C3** A launch with no network delivers what the store has.
- **PS-C4** Nothing is written to `~/.claude` or to the user's OpenCode config (§15.3).
- **PS-C5** The store manifest keeps version 1. A new field is optional, so an older zygo reads the file.
- **PS-C6** No CI test uses the network. A test puts a local git repository in the place of GitHub.

## 5. Terms

- **Relative source**: a marketplace entry `source` that is a string with `./` at its start.
- **External source**: a marketplace entry `source` that is an object of an accepted form (PS§6.1).
- **External plugin**: a plugin with an external source.
- **External pin**: the commit of the source repository that zygo recorded for an external plugin.
- **Source cache**: the clone of a source repository, `~/.cache/zygo/marketplaces/<marketplace>.src/<plugin>/`.
- **Style file**: a file with the suffix `.md` under `output-styles/` of a plugin, at any depth. Claude Code reads that folder with its subfolders (the program text of Claude Code 2.1.333, read 2026-12-01).
- **Style**: the name of a style file: the frontmatter value `name`, when it is one line that is not empty; else the file name with no folder and no `.md`.
- **Style name**: how the zygo config and each zygo line write one style of one plugin: a short form or a long form (PS-D10).
- **Default style plugin**: the plugin `act101:structured-dialog`. It is on by default, and its one style is the style of a session whose config has no style key (PS§6.6).
- **Style request**: what the config asks for one launch: no style (`"none"`), the default (no key in any layer), or one style name (an explicit key).
- **Forced style**: a style file whose frontmatter block has a line that holds the text `forceforplugin` and whose value is not `false`. zygo tests each line in lower case, with each `-`, `_`, quote and blank removed. Reason for the wide test: Claude Code reads the frontmatter with a YAML reader and makes the key names uniform, so zygo must not miss a form of the key that Claude Code accepts.

## 6. Decided approach

### 6.1 The source forms **(operator: a source in another repository; author: the forms)**

`check_marketplace` (`crates/zygo-plugins/src/check.rs:303-374`) reads the `source` of each entry:

| `source` of the entry | Result | Line for a selected plugin (sync and launch) |
|---|---|---|
| A string with `./` at its start | relative source, as today | none |
| A string that goes out of the marketplace | violation `path-outside`, as today | as today |
| An object with `"source": "github"`, a `repo` of the form `<owner>/<repo>`, and optional `ref` and `sha` | **external source** | none |
| An object with `"source": "github"` and a bad field: `repo` is absent or does not pass the rule of `github:<owner>/<repo>` (`clone_url`, `sync.rs:135-152`); `ref` is not a string, is empty, has `-` at its start, has a control character, or `git check-ref-format` refuses `refs/tags/<ref>`; `sha` is not 40 characters of `0-9a-f` | refused | `plugin <m>:<p>: skipped, source is not a valid GitHub source (<field>)` |
| An object with another `source` value (`url`, `git-subdir`, `npm`, `archive`, `command`, a value that zygo does not know), or with no `source` string | refused | `plugin <m>:<p>: skipped, source type <type> is not supported` (`<type>` through `esc`, 32 characters at most; `none` when there is no string) |
| Each other value (a string with no `./`, a number, a list) | refused | `plugin <m>:<p>: skipped, source is not a relative path` (the line of today) |

- The entry rules of today apply to an external plugin also: the entry name is a valid name, it is the `plugin.json` name, it occurs one time, the description rule, and an entry `version` equals the `plugin.json` version (`check.rs:346-371`). The name and version checks run after the fetch, because they need `plugin.json`.
- Only `github` is accepted **(author)**. Reason: it is the one form that the request needs, and each further form is new input from a marketplace author that zygo must check (a URL with user data, a path in a repository, a package program).
- A refused form stops only its plugin. The other plugins of the marketplace sync as today.

### 6.2 The external pin **(author)**

The commit that zygo takes for an external plugin, in this order:

1. The entry has `sha`: that commit. When the source repository does not have it after one fetch of that id, the plugin fails with `pinned commit not found`.
2. The store entry of the plugin has a record (PS§6.3) whose `repo`, `ref` and `sha` equal those of the entry: the recorded commit. zygo does not resolve again.
3. The entry has `ref`: the commit of the tag `refs/tags/<ref>`; when there is no such tag, the head of the branch `<ref>`. When there is none: the plugin fails with `ref is not a tag or a branch`.
4. Else: the head of the default branch of the source repository. When the repository has none: `no default branch`.

- zygo records the commit when it stores the plugin. The record is the pin: a later sync and each launch use it (item 2). This is the rule of the marketplace pin (§15.1 "Pin"): a commit, not a name, decides the content.
- A branch name is accepted here, and §15.1 refuses it for a marketplace. Reason: the marketplace author writes the entry in the Claude Code form, where `ref` is a branch or a tag and its default is the default branch. The recorded commit gives the same result each time on one machine. A marketplace author who wants the same commit on each machine writes `sha`.
- **The pin moves only by `zygo marketplace update`** (PS§6.8). A sync and a launch never move it. A record is dropped when the plugin leaves the store (it is not selected at a full sync); a later `zygo plugins enable` resolves again, and the approval of PS§6.4 applies to the result.

### 6.3 Fetch, check and store **(author)**

The steps are in `sync_marketplace` (`crates/zygo-plugins/src/sync.rs:474-739`), after the check of the marketplace tree (`:616`), for each selected external plugin, under the marketplace lock that the function holds. No new lock.

1. **No git call when the store is current.** When the store entry of the plugin is intact and its record equals the pin of PS§6.2, the entry stays and no git call is made for the source. The skip of an unchanged marketplace (`sync.rs:574-586`) stays as it is; it is correct, because the marketplace commit and thus the entry are the same.
2. **The source cache.** `<marketplaces_dir>/<marketplace>.src/<plugin>/`. A marketplace name has no `.` (`valid_name`, `check.rs:377-383`), so the folder `<marketplace>.src` is not a marketplace cache and not a leftover of one (`remove_old_caches`, `sync.rs:402-412`). zygo makes and uses it as it does the marketplace cache: a clone with `--no-checkout --no-local` from `https://github.com/<owner>/<repo>.git`, a cache that is not a real folder with a real `.git` for that URL is removed and cloned again (`ensure_cache`, `sync.rs:776-809`), then a detached checkout of the pin and `git clean -ffdxq`.
3. **The bound.** Each external source has its own bound of `SyncOpts.per_marketplace` (5 s), inside the total of 20 s. Reason: with one bound for a marketplace and its sources, the first clone of a source would fail each time the marketplace fetch is slow.
4. **The check.** The root of the source cache is checked as one plugin, with the rules of §15.6 as they are: names, versions, no file larger than 1 MiB, 4 MiB at most for the copied parts, no symbolic link (on disk or in the git index), each path inside the plugin, no path that Windows cannot use. A `.claude-plugin/marketplace.json` in the source repository is not read. A plugin with the name `zygo` is refused as today.
5. **The store.** A plugin that passes is staged and swapped in as a relative plugin is (`store::stage`, `swap_in`), at `<store>/<marketplace>/<plugin>/<version>/`. Only the parts of the §15.1 layout are copied. `StoredEntry` (`crates/zygo-plugins/src/store.rs:52-61`) gets the optional field `origin`: `repo`, `ref`, `sha` (as the entry gave them) and `commit` (the pin). `commit` of the entry stays the marketplace commit.
6. **A failure** (a fetch that fails or passes its bound, a pin that is not found, a check violation, a stage error) is one entry in the failures of the sync, `(<m>:<p>, <reason>)`, with the reason texts of today (`git timed out`, `git failed: <first stderr line>`, `check failed: <rule> <path> (<detail>)`). The marketplace is then `partial`: the launch prints `plugins: partial`, and `zygo plugins sync` prints the reason. An earlier store copy of the plugin stays and is delivered. With no earlier copy, `zygo plugins list` shows `<m>:<p> (not synced)`.
7. **A marketplace that leaves the config.** The full sync that removes its cache (`prune_unconfigured`, `sync.rs:359-398`) removes `<marketplace>.src` also.

### 6.4 Trust **(author)**

A20 gave the reason for relative sources only: "Every plugin is then covered by the marketplace's pin." An external plugin is content of a second origin, and no pin in a config file or in the zygo binary covers it. Two rules replace that cover:

- **Each copied file of an external plugin is a code item.** A copied file that is not a code item by §15.7 becomes an item of the kind `external-file` (its path and its bytes). Thus an external plugin always has a code digest, and the digest covers each byte that zygo delivers. An external plugin is delivered only when its digest is approved (§15.7). This is true also for an external plugin that holds only skills.
- **Each file under `output-styles/` is a code item**, of the kind `output-style` (its path and its bytes), in each plugin, also one with a relative source. Reason: a selected style is in the system prompt of each request of the main conversation. A skill is read when the model decides to use it; a style is not a decision of the model. The approval shows that a style came or changed. The cost is one `zygo plugins approve` for each new digest.

Consequences:

- `zygo plugins enable <m>:<p>` fetches the plugin, shows each item and asks, as it does for a plugin with code (`crates/zygo/src/cmd/plugins.rs:79-100`). The lines are `code external-file <path>: <n> bytes` and `code output-style <path>: <n> bytes` (`render`, `check.rs:139-153`).
- A moved pin with other bytes gives a new digest. The plugin is not delivered until a person approves it; the launch prints `plugin <m>:<p>: code needs approval; run zygo plugins approve <m>:<p>` (`crates/zygo-plugins/src/snapshot.rs:116-119`).
- Team approvals (team config) apply as today. A team admin gets the digest from the line `approved <m>:<p> <digest>` of `zygo plugins approve`. `zygo plugin check <dir>` on a source repository gives the digest of a relative plugin, which has no `external-file` item.
- No digest of an existing plugin changes: no plugin of the pinned `act101` marketplace has an `output-styles/` folder (`fixtures/act101-marketplace/tree/`; the trees of `plugin/` and `plugin-act-lite/` at `v2.9.7`).

### 6.5 The `output-styles/` part and its delivery **(operator: the folder is delivered; author: the rest)**

- `output-styles` joins the parts of the §15.1 layout (`PARTS`, `check.rs:192-193`). Each file under it is copied to the store, counts for the limits of §15.6 and is a code item (PS§6.4).
- **Claude Code.** The snapshot writes each manifest file (`write_plugin`, `snapshot.rs:280-296`), so a style file is at `$ZYGO_SESSION_DIR/plugins/<plugin>/output-styles/<file>.md`. Claude Code reads the folder `plugins` through `--plugin-dir` (`crates/zygo-launch/src/client/claude_code/mod.rs:672-676`) and loads the styles of each plugin in it (premise PP1).
- **A forced style is not written to the session.** Claude Code applies a style with `force-for-plugin: true` when its plugin is enabled, and this overrides the `outputStyle` setting (Claude Code documentation, "Output styles", frontmatter reference, read 2026-12-01). The failure that this rule prevents: a plugin, or an update of one, replaces the style of each agent and overrides the key of PS§6.6. The file stays in the store and in the digest. `zygo plugins list` shows the style as `(forced, not delivered)`. zygo prints no launch line for it, except when an explicit request names it (PS§6.6).
- **`plugin.json` with the key `outputStyles`.** Claude Code then reads the named paths and not `output-styles/`. zygo does not copy those paths (they are not in the layout). Such a plugin has no styles for zygo: `styles: -`, and a selection of one gives the "no such style" line.
- The style list of a plugin is: each style file that is not forced, by its style (PS§5). When two files give one style, the first by path keeps it.

### 6.6 The selection **(operator: the default style; lead and author: the rest, PS§7)**

A plugin never selects a style. The config does, and with no key zygo selects the style of the default style plugin:

```toml
[plugins]
output_style = "<style name>"        # PS-D10; or "none": no style. No key in any layer: the default style

[profile.review]
output_style = "<style name>"        # or "none": this profile selects no style
```

- The value of the profile in use wins over `[plugins] output_style`. This is true for each pair of values: a profile with a style name wins over `"none"` at `[plugins]`, and a profile with `"none"` wins over a style name at `[plugins]`.
- `"none"` is valid at the two keys **(lead, 2026-12-01)**. It selects no style, and it turns the default off: in a profile, for the sessions of that profile; at `[plugins]`, for each session whose profile has no key.
- `[plugins] output_style` follows the layer rule of each `[plugins]` key (§6.1). It is not a key of a repository file.
- A profile that sets only `output_style` is a valid profile (the "sets no part" rule, `crates/zygo-config/src/profile.rs:79-87`, counts it).

**The style request.** `selection` (`crates/zygo-plugins/src/select.rs:108-141`) reads the config and the profile, and gives one of three requests:

| The profile in use | `[plugins] output_style` (the merged value of all layers) | Request |
|---|---|---|
| has a style name | any | **explicit**: that style name |
| has `"none"` | any | **off** |
| has no key, or there is no profile | a style name | **explicit**: that style name |
| has no key, or there is no profile | `"none"` | **off** |
| has no key, or there is no profile | no key in any layer | **default** |

**The default style plugin (operator, 2026-12-01: the default; author: the mechanism, PS-D14).**

- **On by default.** One constant in `select.rs` holds the plugin id `act101:structured-dialog` as a pair (marketplace `act101`, plugin `structured-dialog`). `selection` adds that id to `Selection.default_on` when the config has the marketplace `act101` from the built-in layer. This is the test that gives the built-in pre-approvals today (`select.rs:122-124`); a marketplace with the name `act101` that a team entry or a test puts in another layer gets no default plugin. Nothing more is necessary, because each reader of today takes the id from `default_on`:
  - it is selected unless the user disables it (`select.rs:128`) or the profile map says `false` (`:129-139`);
  - each full sync syncs it, also the sync of a launch (`engine`, `crates/zygo-plugins/src/sync.rs:313`; `crates/zygo-launch/src/launcher.rs:678`);
  - `zygo plugins list` shows `default` in its row, and `disabled` after `zygo plugins disable` (`status`, `select.rs:77-91`); with no store copy the row is `act101:structured-dialog (not synced)` (`:326-328`);
  - `zygo doctor` gives its plugin lines (`crates/zygo/src/cmd/doctor.rs:423-437`).
- **The built-in data does not change.** `default_on` of `crates/zygo-config/data/marketplace.toml:7` stays `["act-lite"]`. Reason: the pin script reads that list (`scripts/pin-builtin-marketplace.sh:68`) and gives each name to the approval writer (`:94`, `:112`) and to the fixture writer (`:110`). The fixture writer stops for a name with no relative source (`crates/zygo-plugins/src/builtin.rs:124-127`). The approval writer stops for a name that the check does not list as a plugin (`builtin.rs:73-74`), and for each name with a digest it writes a pre-approval into the binary (`:91-94`), which is against the approval rule below.
- **One approval, by a person (operator; lead, 2026-12-01).** The plugin is an external plugin, so it always has a code digest (PS§6.4). It has no pre-approval: `crates/zygo-plugins/data/act101-approved.toml` holds only what the pin script wrote. zygo never approves for the user; the launch, the sync and the installers write no approval. Before the approval the plugin is in the store and not in the session, the session has no `outputStyle`, and the launch prints the line of today: `plugin act101:structured-dialog: code needs approval; run zygo plugins approve act101:structured-dialog` (`crates/zygo-plugins/src/snapshot.rs:116-119`). No new line kind.
- **The default request** selects the style of the default style plugin by the rule of the short form of PS-D10: the plugin is in the snapshot (marketplace `act101`, name `structured-dialog`) and has exactly one style, which is not a forced style. Then `outputStyle` gets the client value of PS-D10. The default request applies to the plugin with that id in the snapshot, from each layer and from each source; only "on by default" needs the built-in layer.
- **The default path prints no line about the style (lead, 2026-12-01).** In each other case of the default request (the plugin is not in the snapshot, or it has no style, more than one style or a forced style), zygo writes no `outputStyle` and prints no `output style` line. The plugin lines of today say what is wrong with the plugin: the `code needs approval` line, `plugins: offline`, `plugins: partial`, a `skipped` line of PS§6.1. `zygo doctor` gives the reason (PS§6.8). A failure on the default path never stops a launch.
- **Off.** `zygo plugins disable act101:structured-dialog` puts the id into `[plugins] disable` (`set_enabled`, `select.rs:153-180`). The plugin is then not selected, not synced and not delivered, the default request selects nothing, and no line is printed for the plugin or for the style. `"none"` at a key turns off only the selection: the plugin stays selected, its files are delivered after approval, and before approval its `code needs approval` line is printed at each launch. A user who wants no line approves the plugin or disables it.
- **An explicit request for another style wins**, as each explicit request does: the default is only the request of a config with no key.
- **`zygo serve` does not change.** The server does not sync and does not read `Selection`; its known plugin set comes from the config text only (`known_plugins`, `crates/zygo-proxy/src/team.rs:110-116`), and it holds each id that `[plugins] enable`, `[plugins] disable` or a profile map names. A team config that disables the default style plugin, or a team profile that sets it to `false`, is thus valid with no change of the server.
- **The installers do not change** (`scripts/install.sh:144-161`, `scripts/install.ps1`). They name the navigation plugins only, and they do not enable, approve or name the default style plugin. Reason: `zygo plugins enable <id> --yes` in a script is an approval that no person gave.

**At a Claude Code launch**, the plugin delivery decides (`snapshot_delivery`, `crates/zygo-launch/src/adapter.rs:145-152`), directly after it made the snapshot. The selection of the launch holds the style request, and the plugin request holds the selection (`adapter.rs:125-132`). The launcher does not change. The delivery puts the client value into the snapshot value and its line into the delivery lines, which the launcher prints with the other plugin lines (`launcher.rs:688-690`). The adapter writes the key from the snapshot value (`build`, `claude_code/mod.rs:645-676`). The cases:

| Case | `outputStyle` in the session settings | Launch line (stderr) |
|---|---|---|
| The request is off (`"none"`) | not written | none |
| The default request, and the default style plugin is in the snapshot with exactly one style, which is not forced | the client value of PS-D10 | none |
| The default request, each other case (the plugin is disabled, not synced, not approved, or its store copy changed; it has no style, more than one style, or a forced style) | not written | none about the style; the plugin lines of today |
| **The rows below are for an explicit request only.** | | |
| The value does not have the form of PS-D10 | not written | `output style: not applied, <key path> is not a style name` |
| The plugin of the style name is not in the snapshot (not selected, not synced, not approved, store copy changed) | not written | `output style <style name>: not applied, plugin <m>:<p> is not delivered` |
| A short form, and the plugin is in the snapshot with no style | not written | `output style <style name>: not applied, plugin <m>:<p> has no output style` |
| A short form, and the plugin is in the snapshot with more than one style | not written | `output style <style name>: not applied, plugin <m>:<p> has <n> styles (<style>, <style>); write <m>:<p>:<style>` (the styles in path order) |
| A long form, and the plugin is in the snapshot and has no such style | not written | `output style <style name>: not applied, plugin <m>:<p> has no such style` |
| The style is a forced style | not written | `output style <style name>: not applied, the style sets force-for-plugin` |
| The style is delivered (a short form for a plugin with one style, or a long form) | the client value of PS-D10 | none |

- zygo writes the key in its settings file (`settings`, `claude_code/mod.rs:572-609`), which Claude Code gets by `--settings`. That scope is above the user and project settings files (base spec `:386`: "`--settings` is the highest non-managed scope"), so the zygo key wins over an `outputStyle` of `~/.claude/settings.json`.
- An `outputStyle` in a `--settings` value that the user gives on the command line wins over the zygo key. This is the merge rule of today for each ordinary key (`merge_settings`, `claude_code/mod.rs:350-352`).
- When zygo writes no `outputStyle` (the request is off, or the default request finds no style), the user's own Claude Code setting applies as today. A user can thus set `"none"` and select a delivered style in Claude Code itself. When the default request finds its style, the zygo key wins over the user's Claude Code setting, as an explicit request does.
- The selection applies in each mode in which the snapshot is delivered, passthrough included (`crates/zygo-launch/src/launcher.rs:684-690` has no mode test).
- Each printed name goes through `esc`.
- Claude Code applies a style to the main conversation and not to a subagent with its own system prompt (Claude Code documentation, "How output styles work"). zygo adds nothing for subagents.

### 6.7 OpenCode **(author)**

OpenCode has no output style (premise PP2). The OpenCode delivery reads only `skills/`, `agents/`, `commands/`, `bin/`, `scripts/`, `.mcp.json`, `opencode/plugin.js` and `plugin.json` (`read_plugin`, `crates/zygo-launch/src/client/opencode/mod.rs:276-287`), so it writes no style file, and this does not change.

- When the request is explicit (a key with a value other than `"none"`), an OpenCode launch prints one line: `output style <style name>: not applied, OpenCode has no output styles`. A value with a bad form gives the line of PS§6.6.
- When the request is the default or off, an OpenCode launch prints no line about the style **(lead, 2026-12-01)**. The default style plugin is selected for an OpenCode session as each default plugin is, so its plugin lines of today apply (the `code needs approval` line before the approval); after the approval the OpenCode delivery reads its `plugin.json` and no style file (the list above), so the session gets no style from it.
- The line comes from the delivery of the converted plugin form (`converted_delivery`, `crates/zygo-launch/src/adapter.rs:155-164`), which reads the style request of the selection. The OpenCode adapter (`crates/zygo-launch/src/client/opencode/mod.rs`) does not change, so this row and the OpenCode 2 rows change no common source file of the OpenCode adapter.
- The conformance registry gets the criterion A-11.3 (PS§12): `met` for Claude Code, `not met` for OpenCode with this reason, as §15.3 requires for a part that OpenCode cannot read.
- Reason for "not delivered": a style as a part of the OpenCode system prompt is another feature. It has no `keep-coding-instructions` rule and no main-conversation rule, and it would be built on a plugin that P5-35 writes again. This row needs nothing from the OpenCode 2 track, and that track needs nothing from this row.

### 6.8 The commands **(author)**

| Command | What it shows or refuses |
|---|---|
| `zygo plugins list` | The row gets the field `styles:` after `skills:`: the styles of the store entry, `-` for none; a forced style has ` (forced, not delivered)`; the style that the style request selects (with the profile that `list` got; an explicit request by a long form, or by a short form when the plugin has one style; the default request for the default style plugin when it has exactly one style, which is not forced) has ` (selected)`. The mark shows the request, not the delivery: the field `code:` of the row shows whether the plugin needs approval. An external plugin gets, at the end of its row, ` · source: github:<owner>/<repo>@<first 7 characters of the pin>`. After the rows, the line of PS§6.6 that a Claude Code launch would print, when there is one, with two spaces before it, as the delivery details have; the default request gives no such line. The default style plugin has the status `default` in its row, or `disabled`, and with no store copy its row is `act101:structured-dialog (not synced)` (PS§6.6). |
| `zygo plugins sync` | The lines of PS§6.1 for each selected plugin with a refused source, and each failure of PS§6.3 with its reason. |
| `zygo plugins enable`, `approve` | No change in form. An external plugin is fetched by the sync of one plugin, then shown and asked (PS§6.4). |
| `zygo marketplace add` | An external plugin is listed as `plugin <m>:<p>: source github:<owner>/<repo>; enable it with zygo plugins enable <m>:<p>`, and a refused form with its line of PS§6.1. `add` does not fetch a source repository. `--enable all` does not enable an external plugin, and `--enable <p>` for one is refused: `<m>: plugin <p> has an external source; add the marketplace, then run zygo plugins enable <m>:<p>`. Reason: `add` shows the code of what it enables before it writes the config, and it does not have the tree of a source. |
| `zygo marketplace update [<name>]` | For each target marketplace, also when its own pin does not move, and for each selected external plugin without `sha`: it resolves the pin again by PS§6.2 items 3 and 4. A commit other than the record is a change: `update` shows the version change and the code block, as it does for a moved marketplace (`Change`, `crates/zygo-plugins/src/marketplace.rs:243-251`, `:376-393`), the sync that follows stores the plugin at the new commit, and the approval of §15.7 is asked. An external source that cannot be read is a failure line; its pin stays. `--accept` has no effect on an external source. |
| `zygo plugin check <dir>` | For a marketplace folder: `external <name>: github:<owner>/<repo>` for each external source, with ` ref <ref>` and ` sha <sha>` when the entry has them, and `skipped <name>: <reason of PS§6.1>` for each refused one. It does not fetch. Style files give `output-style` items. |
| `zygo doctor` | For the key `[plugins] output_style` and for each profile key, when the value is not `"none"`, one line: `output style <style name>: ok`, or `output style <style name>: <reason>`, with the reasons of PS§6.6 (also the two reasons of a short form) and, where the store shows more, `plugin <m>:<p> is not selected`, `plugin <m>:<p> is not in the store; run zygo plugins sync` or `plugin <m>:<p> needs approval; run zygo plugins approve <m>:<p>`. A key with `"none"` gives no line. **The default (author):** when `[plugins] output_style` has no value in any layer and the default style plugin is selected (the selection with no profile, `crates/zygo/src/cmd/doctor.rs:423`), one line with the same reasons: `output style act101:structured-dialog (default): ok`, or `output style act101:structured-dialog (default): <reason>`. When the plugin is not selected (the user disabled it), there is no such line. `zygo doctor` is thus the one place that says why the default style is not in effect. The plugin lines of today apply to an external plugin as they are, also `also installed in Claude Code as <key>; it would load twice` (`crates/zygo/src/cmd/doctor.rs:436-437`). |
| `zygo config check` | `"none"` is valid at `plugins.output_style` and at `profile.<name>.output_style`, with no error and no warning. An error for each other value that does not have the form of PS-D10, at the path `plugins.output_style` or `profile.<name>.output_style`: `must be a style name: <marketplace>:<plugin> or <marketplace>:<plugin>:<style>`. A warning at the same path when the marketplace of the style name is not a configured marketplace: `unknown marketplace`. `config check` does not read the store, so it accepts a short form for each plugin; the launch, `zygo doctor` and `zygo plugins list` give the line when the plugin does not have exactly one style. |

### 6.9 Owners of state

| State | Owner | Readers |
|---|---|---|
| The source form of an entry | the marketplace file, at the marketplace pin | the check, the sync, `marketplace add`, `plugin check` |
| The external pin (`origin.commit`) | the store manifest, written by the sync under the store lock | the sync, `marketplace update`, `plugins list`, `doctor` |
| The source cache | the sync, under the marketplace lock | the sync, `marketplace update` |
| The approval of a digest | `approvals.toml`, team config, as today | the delivery |
| The selected style (an explicit request, or off) | the user config, the team config and the profile | `selection` (for the plugin delivery and for `plugins list`), `doctor`, `config check` |
| The default style plugin (its id; that it is on by default; that it is the default request) | one constant in `crates/zygo-plugins/src/select.rs` | `selection`, and through it the sync, the delivery, `plugins list` and `doctor`; the choice of a launch |
| The client value of a session | the snapshot value, set by the plugin delivery | the Claude Code adapter |
| `outputStyle` of a session | the session settings file, written by the Claude Code adapter | Claude Code |

### 6.10 Flows and hostile input

- **Normal path, the default style.** The user has no style key. The launch runs its full sync as each launch does (`sync_all_in`, `crates/zygo-launch/src/launcher.rs:678`). The sync set holds the default style plugin, because it is in `default_on` (PS§6.6). The sync reads the entry, clones the source into the source cache, takes the head of the default branch, checks the tree, and stores `plugin.json` and the style file with the record. The delivery finds a digest with no approval: the session gets no file of the plugin and no `outputStyle`, and the launch prints `plugin act101:structured-dialog: code needs approval; run zygo plugins approve act101:structured-dialog`. The user runs that command in a shell; it shows two code items and asks (`approval`, `crates/zygo/src/cmd/plugins.rs:146-162`). The next launch writes the style file into the session and the `outputStyle` key into the settings file, and prints no line. `zygo plugins enable act101:structured-dialog` gives the same result in one step (sync of one plugin, then the question), also before the first launch.
- **The first launch on a machine where no sync ran.** This is the path of a default plugin of the built-in marketplace today: the launch sync clones the marketplace and stores each selected plugin; `act101:act-lite` is pre-approved and is delivered. The default style plugin follows the same path, with its own 5 s bound (PS§6.3 item 3), and stops at the approval, as the normal path says. `zygo plugins approve act101:structured-dialog` before a sync stored the plugin gives the error of today: `act101:structured-dialog is not in the store; run zygo plugins sync` (`plugins.rs:154-156`).
- **The first launch with no network.** The marketplace fetch fails, so no source is fetched: the launch prints `plugins: offline` (`crates/zygo-plugins/src/sync.rs:344-345`), delivers nothing, selects no style and continues. When the marketplace is read and only the source repository cannot be read (no route to it, or the repository is gone): one failure for `act101:structured-dialog`, the launch prints `plugins: partial` (`sync.rs:346-347`), each other plugin is delivered, no style is selected, and the launch continues. `zygo plugins sync` prints the reason, `zygo plugins list` shows `act101:structured-dialog (not synced)`, and each later launch tries the fetch again (PS§14). No `output style` line is printed in the two cases.
- **The marketplace at the pin has no entry `structured-dialog`** (a user moved the built-in `ref` to an older tag): the sync finds no plugin with that name and reports no failure (`sync.rs:628-637` reads only the names that the check found). No line, no style; `zygo plugins list` shows `(not synced)`. The skip of an unchanged marketplace (`sync.rs:574-586`) needs each selected plugin in the store, so it does not apply here, and each full sync checks the marketplace tree again. This is the result of today for each selected plugin that its marketplace does not have.
- **An update from an older zygo.** The first launch after the update is the normal path above: the plugin is fetched and the `code needs approval` line is printed at each launch, until the user approves the plugin or disables it.
- **The default turned off.** `"none"` at a key: no `outputStyle`; the plugin stays selected. `zygo plugins disable act101:structured-dialog`: the next full sync drops the store copy and its record (PS§6.2), and no line is printed. A later `zygo plugins enable act101:structured-dialog` resolves the pin again and asks again when the digest is not approved.
- **Normal path, an explicit request.** `zygo plugins enable <m>:<p>` for a plugin with a style, the approval, then the key of PS§6.6 with its style name. The next launch writes the style file into the session and the `outputStyle` key into the settings file.
- **A failure partway.** A clone that passes its bound is killed with its process group (`run_bounded`, `sync.rs:92-132`), and the next sync removes a cache that git cannot use. A check violation stores nothing. A failed swap or manifest write is rolled back as today. An approval that the user refuses leaves the plugin in the store and not delivered.
- **Two actors.** Two sync runs: the marketplace lock holds both the marketplace cache and its source caches. A sync and a launch: the store lock, as today.
- **Each other entry.** A launch sync, `plugins sync`, `plugins enable` and the sync at the end of `marketplace add` and `marketplace update` all go through `sync_marketplace`. `marketplace update` reads a source repository in a probe clone of its own, as it does for a marketplace (`Probe`, `marketplace.rs:71-125`).
- **Hostile input.** (1) The entry: `repo` passes the rule of `clone_url` and becomes a part of a fixed `https://github.com/` URL, given to git after `--`; `ref` and `sha` pass the rules of PS§6.1 and are given to git after `--end-of-options` or as a hex object id (`checkout_detached`, `sync.rs:267`). (2) The plugin name: a valid name, so `<marketplace>.src/<plugin>` is inside the cache folder. (3) The tree: the §15.6 rules, read with no link followed (`open_nofollow`, `store.rs:109-129`); repository hooks, filters, submodules and config do not run (PS-C1). (4) A large repository: the bound of 5 s stops the clone, and only the layout parts are copied, within the §15.6 limits. (5) A style file: it is text for the model, never run by zygo; it reaches a session only after approval; its frontmatter is read by the line reader of the check (`frontmatter`, `check.rs:408-444`), with no YAML program. (6) The config value: checked by the form of PS-D10; it goes into JSON as one string. (7) Each printed value from a marketplace file, a tree or the config goes through `esc`.

## 7. Decisions

| Id | Decision | By |
|---|---|---|
| PS-D1 | zygo syncs a plugin whose marketplace source is another repository | operator, 2026-12-01 |
| PS-D2 | zygo delivers the `output-styles/` folder of a plugin | operator, 2026-12-01 |
| PS-D3 | The one accepted external form is the `github` object (`repo`, optional `ref`, optional `sha`); each other form is refused with a line that names the plugin and the reason | author |
| PS-D4 | The pin is `sha`, else the recorded commit, else the tag or branch `ref`, else the head of the default branch; zygo records it in the store manifest; only `zygo marketplace update` moves it | author |
| PS-D5 | The source cache is `<marketplaces_dir>/<marketplace>.src/<plugin>/`, under the marketplace lock; each source has its own 5 s bound inside the 20 s total | author |
| PS-D6 | Each copied file of an external plugin is a code item, so an external plugin always needs approval | author |
| PS-D7 | Each file under `output-styles/` is a code item in each plugin | author |
| PS-D8 | The §15.6 limits and rules apply to an external tree with no change; a failure stops only that plugin and keeps an earlier store copy | author |
| PS-D9 | **The default style.** With no style key in any layer, a Claude Code session gets the output style of the plugin `act101:structured-dialog`, which is on by default. A profile can set `output_style = "none"`. The plugin needs one approval before its first delivery. The other parts: a config key selects a style (`[plugins] output_style`, `[profile.<name>] output_style`); zygo writes `outputStyle` into the session settings; a forced style is not delivered. | operator, 2026-12-01 (the default, `"none"` in a profile, the one approval; before this decision the author's default was no style); author (the other parts) |
| PS-D10 | **The style name.** In the zygo config and in each zygo line, a style name has one of two forms. The short form is the plugin id of §15.2, `<marketplace>:<plugin>`, for example `act101:structured-dialog`; it names the one style of a plugin that has exactly one style (a forced style counts). The long form is `<marketplace>:<plugin>:<style>` (the plugin id, one `:`, then the style of PS§5, 1 to 64 bytes with no control character); it is necessary for a plugin with more than one style, and it is accepted for a plugin with one style. A short form for a plugin with no style or with more than one style is refused with one line that lists the styles (PS§6.6). zygo prints a style name as the config wrote it. The client value that zygo writes as `outputStyle` is Claude Code's own name, `<plugin name>:<style>` (PP1). | author (lead), 2026-12-01; the operator gave the choice to the author |
| PS-D11 | OpenCode gets no style; a launch with an explicit request prints one line, and the default request prints none (PS-D15) | author |
| PS-D12 | `zygo marketplace add` lists an external plugin and does not enable it; `zygo plugins enable` does | author |
| PS-D13 | No `outputStyles` manifest key, no style key in a repository file, no verb for the key | author |
| PS-D14 | **How the plugin is on by default.** One constant in `crates/zygo-plugins/src/select.rs` holds the id `act101:structured-dialog`; `selection` adds it to `Selection.default_on` when the marketplace `act101` is of the built-in layer, and the same constant is the default style request. The built-in marketplace data, the pin script and its writers do not change; no general rule for an external plugin in the built-in `default_on` (PS§6.6). Reason: one special case in one place; each reader of `default_on` then works with no change, and the pin script would stop for an external name and would write a pre-approval for it. | author |
| PS-D15 | **The limits of the default.** (a) The approval does not change: no pre-approval, zygo never approves for the user, and before the approval the launch prints the `code needs approval` line of today and selects no style. (b) `"none"` is valid at `[plugins] output_style` also, and `zygo plugins disable act101:structured-dialog` turns the default off with no line. (c) An explicit key that names another style wins. (d) A failure on the default path never stops a launch; the default path prints no `output style` line, only the plugin lines of today. (e) OpenCode: an explicit key gives its one line; the default gives no line about the style. (f) The first launch on a machine follows the path of a default plugin of the built-in marketplace (PS§6.10). | lead, 2026-12-01 |
| PS-D16 | **What the commands show for the default.** `zygo doctor` prints one line for the default request, with the mark ` (default)` and the reasons of an explicit key, and no line when the plugin is disabled; `zygo plugins list` marks the default style with ` (selected)` and shows the plugin status `default`; the installers do not name, enable or approve the plugin (PS§6.6, PS§6.8). | author |

The marketplace file of `act101-ai/act101` keeps the name `act101-marketplace`; zygo's ids use zygo's own marketplace name `act101` (`crates/zygo-config/data/marketplace.toml:3`). A rename was made and rolled back on 2026-12-01 (operator).

## 8. Alternatives considered and rejected

- **Each Claude Code source form** (`url`, `git-subdir`, `npm`, `archive`, `command`). Each one is a new fetch path with its own hostile input (a URL with user data, a sparse path, a package program, an archive reader, a command that runs). The request needs one form.
- **The pin in the user config** (a key for each external plugin). The store record and the approval of the digest give the same protection with no new key. A marketplace author who wants one commit for all machines has `sha`.
- **A new resolve at each sync or launch.** The content of an agent's session would change with no act of a person, and each launch would need the network.
- **A branch `ref` refused**, as §15.1 does for a marketplace. An entry that is valid for Claude Code would not sync, and the operator's own entry has no `ref` at all.
- **The highest semver tag when the entry has no `ref`.** Claude Code takes the default branch for the same entry; two clients would get two versions of one plugin.
- **An output style delivered with no approval**, as a skill is. The safer rule wins: a selected style is in each request, and for an external plugin no pin covers its bytes.
- **Approval only for an external plugin that has a code item of §15.7.** An external plugin with only skills would then reach each member of a team from a branch head that no person saw (A20's reason).
- **A forced style delivered and shown at approval.** The style would override the config key, and `zygo doctor` and `zygo plugins list` would name a style that is not in effect.
- **The style body as `--append-system-prompt`.** It changes what a style is (no `keep-coding-instructions` rule, no style name in Claude Code), and zygo removes that flag from the user's saved arguments (`crates/zygo-core/src/client/claude_code.rs:116`).
- **The style file written to `~/.claude/output-styles/` or to `.claude/output-styles/` of the checkout.** PS-C4, and a repository must not get files from a launch.
- **A style for OpenCode as a system prompt part.** See PS§6.7.
- **A plugin selects its style when it is enabled.** A plugin update would then change the prompt of each agent. zygo selects one fixed style by default (PS-D9, the operator's decision), and each other style needs a key that the user writes one time.
- **`structured-dialog` in `default_on` of the built-in marketplace data.** The pin script gives each name of that list to its two writers: the fixture writer stops for an external source, and the approval writer would compile a pre-approval into the binary (PS§6.6). The script, the two writers and each test that reads the list of the built-in data (for example `crates/zygo-config/tests/builtin.rs:240`) would change for one plugin.
- **A general rule "an external plugin can be in the built-in `default_on`".** The product has three special plugins (the two navigation plugins and this one). One constant is smaller than a rule with its own pin, fixture and approval data.
- **The default as a value of the built-in config layer** (`[plugins] output_style` in the built-in data). The key would then have a value in each config, and the launch, `zygo doctor` and the OpenCode delivery would each need a test of the layer to keep the default path without a style line.
- **A pre-approved default style plugin**, or an approval by the installer. The plugin has no pin that the zygo release covers (its entry has no `sha`), so the release cannot know the bytes that a machine gets. The operator kept the one approval.
- **A style line on the default path** (for example `output style act101:structured-dialog: not applied, ...` before the approval). The `code needs approval` line already names the plugin and the command; a second line at each launch says the same thing.

## 9. Files to create or change

| File | Part | Why |
|---|---|---|
| `crates/zygo-plugins/src/check.rs` | PS§6.1, PS§6.4, PS§6.5 | the source forms; `CheckReport.external` and the reasons of `skipped`; the kinds `external-file` and `output-style`; `output-styles` in `PARTS` |
| `crates/zygo-plugins/src/sync.rs` | PS§6.2, PS§6.3 | the pin, the source cache, the fetch, the check of the root, the failures, the prune |
| `crates/zygo-plugins/src/store.rs` | PS§6.3 | `StoredEntry.origin` |
| `crates/zygo-plugins/src/marketplace.rs`, `crates/zygo/src/cmd/marketplace.rs` | PS§6.8 | `add` lists and does not enable; `update` resolves again |
| `crates/zygo-plugins/src/style.rs` (new), `crates/zygo-plugins/src/lib.rs` | PS§5, PS§6.5, PS§6.6 | the styles of a store entry; the choice of a launch |
| `crates/zygo-plugins/src/snapshot.rs` | PS§6.5, PS§6.6 | a forced style is not written; the styles of each snapshot plugin; the client value of the session |
| `crates/zygo-plugins/src/select.rs` | PS§6.6, PS§6.8 | the constant of the default style plugin and its place in `default_on`; the style request in `Selection`; the fields `styles:` and `source:` of `list`, the ` (selected)` mark and the selection line |
| `crates/zygo-config/src/style_name.rs` (new), `crates/zygo-config/src/lib.rs` | PS-D10 | the style name: its parse, its text and its client value. This file is the one place in the code for PS-D10; `zygo-config` holds it because `config check` cannot use `zygo-plugins` |
| `crates/zygo-config/src/schema.rs`, `profile.rs`, `check.rs` | PS§6.6, PS§6.8 | the two keys, the profile part rule, the form check |
| `crates/zygo-launch/src/adapter.rs` | PS§6.6, PS§6.7 | the choice in `snapshot_delivery`; the one line of `converted_delivery`, for an explicit request only |
| `crates/zygo-plugins/tests/builtin.rs`, `crates/zygo/tests/slash_parity.rs` | PS§6.6 | the cases of a built-in `act101` marketplace: the default style plugin in `default_on`, its status and its `(not synced)` row. `slash_parity.rs:288-289` expects the one row `act101:act-lite (not synced)` from the real built-in config; it gets the second row `act101:structured-dialog (not synced)`. Each test that gives a marketplace `act101` to the built-in layer (in `crates/zygo-plugins/tests/builtin.rs`, `sync.rs`, `marketplace.rs`, `snapshot.rs`) now has one more selected plugin: an expected selection, an expected `plugins list` output and a test of the skip of an unchanged marketplace can change (PS§6.10) |
| `crates/zygo-config/data/marketplace.toml`, `scripts/pin-builtin-marketplace.sh`, `crates/zygo-plugins/src/builtin.rs`, `crates/zygo-plugins/data/act101-approved.toml`, `fixtures/act101-marketplace/`, `scripts/install.sh`, `scripts/install.ps1` | PS§6.6 | **no change** (PS-D14, PS-D16) |
| `crates/zygo-launch/src/client/claude_code/mod.rs` | PS§6.6 | `outputStyle` in the settings file |
| `crates/zygo/src/cmd/doctor.rs` | PS§6.8 | the style lines |
| `crates/zygo-plugins/tests/sync_external.rs` (new), `tests/style.rs` (new), `tests/check.rs`, `tests/sync.rs`, `tests/snapshot.rs`, `tests/marketplace.rs`, `tests/common/mod.rs`; `crates/zygo-launch/tests/output_style.rs` (new), `claude_code.rs`; `crates/zygo-config/tests/profile.rs`, `config_layers.rs`; `crates/zygo/src/cmd/plugins.rs` (its tests); `crates/zygo/tests/usage_doctor.rs` | PS§13 | new tests; each expected `plugins list` row gets `styles:`; each struct literal with a new field |
| `scripts/premises/run-PP1.sh` (new), `fixtures/claude-code/pp1/` (new), `scripts/check-premises.sh`, `docs/premises.md`, `docs/live-checks.md` | PS§11 | the measurement and the record of PP1; the row of `docs/live-checks.md` only when PP1 was not run |
| `docs/conformance/capabilities.toml`, `claude-code.toml`, `opencode.toml`, `docs/conformance.md`, `docs/conformance.json` | PS§12 | criterion A-11.3 |
| `docs/specs/2026-11-18-zygo-design.md`, `docs/install.md` | PS§12 | the base-spec changes; how to enable an external plugin and select a style |

## 10. Left to the builder

- The private helpers of the sync for an external source, and how `zygo marketplace update` gives the new commit to the sync that follows it (for example a field of `SyncOpts`).
- The test seam for GitHub: a git program of the test or a global git config of the test (`SyncOpts.git_program`, `SyncOpts.git_config_global`, `sync.rs:181-185`) that maps `https://github.com/<owner>/<repo>.git` to a local repository.
- The names of the private functions in `style.rs` and `style_name.rs`, and the names of the new fields of `Selection` and of the snapshot value, of the type of the style request and of the constant of the default style plugin. The constant is a plugin id (two names), not a style name text, so no file other than `style_name.rs` parses or builds the form of PS-D10.
- The list of tests whose expected text changes because the `plugins list` row has one more field or a struct has one more field.
- The exact arguments of `run-PP1.sh`, which follows `scripts/premises/run-P2.sh` (the mock upstream, a temporary `HOME`, one request in print mode).

## 11. Premises

| Id | Premise | Confirmed by | Each outcome and its action |
|---|---|---|---|
| PP1 | Claude Code at the pinned minimum (2.1.332) loads each style file of each plugin in a folder that `--plugin-dir` names, under the client value of PS-D10; a `--settings` file with `outputStyle` = that value applies the style to the main conversation: the style body is in the system prompt of the request. | **Confirmed in part, not measured by a run.** The program text of the installed Claude Code 2.1.333 (read 2026-12-01) makes the name of a plugin style from the plugin name, one `:`, and the frontmatter `name` or the file name with no `.md`; it reads a style file of 1 MiB at most; it has the field `force-for-plugin` for plugin styles only. The documentation (read 2026-12-01) says that a plugin can have `output-styles/` and that `outputStyle` is a settings key. `claude --help` of 2.1.333 says that `--plugin-dir` with a folder of plugins loads each child. Not in a record: that a plugin from `--plugin-dir` gives its styles to the session, that `outputStyle` of a `--settings` file selects one, and the same facts for 2.1.332. The selection part of the row measures first, with `scripts/premises/run-PP1.sh` on the mock upstream, and records the result in `docs/premises.md`. | **Holds:** PS§6.6 as written. **The style loads under another name** (for example with no plugin part): the client value of PS-D10 becomes the measured form, in the one function that makes it; the row adds a dated note to PS-D10. **The style applies only from a later Claude Code version:** zygo writes `outputStyle` only when the detected version is that version or later; an older version gets, for an explicit request, the line `output style <style name>: not applied, Claude Code <version> does not load it`. **The style does not load from `--plugin-dir`, or `outputStyle` of `--settings` has no effect:** zygo writes no `outputStyle`; each Claude Code launch with an explicit request prints that same line; criterion A-11.3 is `not met` for Claude Code with this reason; the files are still delivered, and the rest of the row does not change. In these two outcomes, in each launch where an explicit request gets that line, the default request writes no `outputStyle` and prints no line (PS§6.6), and `zygo doctor` gives the reason `Claude Code <version> does not load it` in its line for the default. **The executor cannot run Claude Code on the mock upstream:** PS§6.6 as written; the script stays in the repository; `docs/premises.md` gets no row PP1, and the id `PP1` is not added to the id list of `scripts/check-premises.sh`; the Results table of `docs/live-checks.md` gets one row `PP1` with `not run: <reason>` and the default applied (the rule of the work graph for a premise that was not run, decision D11 of `docs/work/phase5/decisions.md`). |
| PP2 | OpenCode (1.18.16, and 2.4.3 of the OpenCode 2 track) has no output style: no config key and no file kind that sets the response style of a session. | The OpenCode config keys that zygo writes and reads (`crates/zygo-launch/src/client/opencode/mod.rs:188-212`; the native keys of V§6.2.1) hold no such key. Not measured against the OpenCode schema. | **Holds:** PS§6.7 as written. **OpenCode has such a feature:** this row does not change; the reason text of criterion A-11.3 for OpenCode names the feature, and a later row decides. **The executor cannot read the schema:** PS§6.7 as written. |

## 12. Base-spec changes

All in `docs/specs/2026-11-18-zygo-design.md`. Each changed text gets the mark *(changed 2026-12-01, plugin sources design)*.

| Place | New text |
|---|---|
| §15.1 "Layout" (`:766`), sentence 2 | "A plugin `source` is a relative path inside the marketplace (`./…`), or a GitHub repository object (`{ "source": "github", "repo": "<owner>/<repo>" }`, with an optional `ref` and an optional `sha`); a plugin with such an object is an external plugin (plugin sources design PS§6.1). Each other source form (a git URL, a subdirectory of a repository, a package, an archive, a command) is skipped with one line that names the plugin and the reason **(author)**." |
| §15.1 "Layout" (`:766`), sentence 3 | "Per plugin: `.claude-plugin/plugin.json`, `skills/<skill>/SKILL.md`, and optionally `agents/`, `commands/`, `hooks/hooks.json`, `.mcp.json`, `.lsp.json`, `scripts/`, `bin/`, `output-styles/`, `opencode/plugin.js`." |
| §15.1 "Pin" (`:768`) | Add: "An external plugin has a pin of its own: the `sha` of its entry, else the commit that zygo recorded in the store when it first stored the plugin (the tag or branch `ref` of the entry, else the head of the default branch). Only `zygo marketplace update` moves a recorded pin (PS§6.2)." |
| §15.2 (`:772-774`) | Add a bullet: "`[plugins] output_style` and `[profile.<name>] output_style` select one output style of one delivered plugin for a Claude Code session; the profile value wins, and `"none"` at one of the two keys selects no style. With no key in any layer, zygo selects the style of the plugin `act101:structured-dialog`, when that plugin is delivered (operator, 2026-12-01). No other plugin gets a style without a key, and a plugin never selects a style (PS§6.6)." |
| §15.2 (`:773`), the order | After "built-in `default_on` (§15.9)": " and the default style plugin `act101:structured-dialog` (PS§6.6)". |
| §15.7 "Pre-approved" (`:812`) | Add: "An external plugin of the built-in marketplace is not pre-approved; `act101:structured-dialog` needs one approval by the user (PS§6.6)." |
| §15.9 (`:826`) | Add a bullet after the `act101:act-lite` bullet: "*(2026-12-01, plugin sources design)* `act101:structured-dialog` is on by default also: it holds the output style that a Claude Code session gets when the config has no style key. It is an external plugin; the list `default_on` of the built-in data does not name it, and zygo adds it in the selection. It is delivered after one `zygo plugins approve act101:structured-dialog`. A user may disable it (PS§6.6)." |
| A8 (`:972`) | After "built-in marketplace plugins come approved by the release": " (not an external plugin of that marketplace: PS§6.6)". |
| §15.3 first bullet (`:778`) | After "into `~/.cache/zygo/marketplaces/<name>/`": ", fetch each selected external plugin at its pin into `~/.cache/zygo/marketplaces/<name>.src/<plugin>/` (5 s for each one, inside the total)". |
| §15.3 "Claude Code" (`:782`) | "Claude Code loads the plugin's skills (namespaced `<plugin>:<skill>`), agents, commands, hooks, MCP servers and output styles itself. An output style file that sets `force-for-plugin` is not written to the session (PS§6.5)." |
| §15.3 "OpenCode" (`:783`) | Add: "OpenCode has no output style: no file of `output-styles/` is delivered, and a launch whose config names a style prints one line (PS§6.7)." |
| §15.3 `zygo plugins list` (`:785`) | "`<marketplace>:<name> <version> (required \| default \| optional \| disabled) skills: a, b · styles: s, t · mcp: <servers> · code: approved \| needs approval \| none · missing: <commands>`, and for an external plugin ` · source: github:<owner>/<repo>@<commit>` at the end." And add to the `zygo doctor` sentence: "and the state of the selected output style". |
| §15.3 note N30 (`:787`) | "skipped-source" becomes "skipped-source (each form of PS§6.1), not-applied output style (PS§6.6, PS§6.7)". |
| §15.7 "Code" (`:809`) | Add to the list: "each file under `output-styles/`, and each copied file of an external plugin". |
| §15.7 (`:810`) | "A plugin without code is delivered when selected." gets: "An external plugin always has code (PS§6.4)." |
| §15.8 `add` (`:816`) | Add: "An external plugin is listed with its source and is not enabled by `--enable`; `zygo plugins enable` fetches it." |
| §15.8 `update` (`:818`) | Add: "For each selected external plugin without `sha`, it resolves the pin again, also when the marketplace does not move, and shows the change." |
| §11.1 shape (`:555-565`) | Add one line to the example profile: the key `output_style`, with the example value of PS-D10 as its value, and the comment `# plugin sources design PS§6.6; "none" = no style; no key = the default style`. The row copies the value from PS-D10 when it writes the line. |
| A20 (`:979`) | "*(A1; changed 2026-12-01, plugin sources design)* A plugin source is a relative path inside the marketplace or a GitHub repository object. \| A relative plugin is covered by the marketplace's pin. An external plugin is covered by its recorded commit and by an approval of each of its files (PS§6.4)." |
| Acceptance item 38 (`:1113`) | In the list of code kinds, after "frontmatter `hooks`": ", a file under `output-styles/`, a file of an external plugin". |
| Acceptance, new item 39a | "*(2026-12-01, plugin sources design)* Sync of a fixture marketplace whose entry has a GitHub repository object, with a local repository in the place of GitHub, stores the plugin at the head of its default branch and records that commit; a later sync after a new commit keeps the stored commit; `zygo marketplace update` moves it; the plugin is not delivered before `zygo plugins approve`. An entry with another object form prints its `skipped` line." |
| Acceptance, new item 40b | "*(2026-12-01, plugin sources design)* The Claude Code snapshot holds `output-styles/<file>.md` of a delivered plugin. With `[plugins] output_style` set to a style of that plugin, the session settings hold `outputStyle`; with `"none"` they hold none; an OpenCode launch with the key prints its one line. With no style key and a built-in marketplace that has the external plugin `structured-dialog`: before `zygo plugins approve act101:structured-dialog` the launch prints the `code needs approval` line of that plugin and the session settings hold no `outputStyle`; after it they hold the `outputStyle` of its style and the launch prints no line about the style; an OpenCode launch with no style key prints no line about the style." |

Other documents:

| Place | Change |
|---|---|
| `docs/conformance/capabilities.toml`, capability A-11 | New criterion `A-11.3`: "The output style that the zygo config selects, or with no key the default style, applies to the main conversation (plugin sources design PS§6.6)." Claude Code: `met`, with the tests of PS§13 items 17, 28 and 14 and `premise:docs/premises.md#PP1`. OpenCode: `not met`, reason "OpenCode has no output style; a style that the config names gives one launch line (plugin sources design PS§6.7)". `docs/conformance.md` and `docs/conformance.json` are written again. |
| `docs/install.md` | A short part "Output style": the style structured-dialog is the default of a Claude Code session; the first launch fetches the plugin and prints the `code needs approval` line; `zygo plugins approve act101:structured-dialog` (run one time, in a shell) starts the delivery; `output_style = "none"` at `[plugins]` or in a profile selects no style; `zygo plugins disable act101:structured-dialog` removes the plugin and its line; the key of PS§6.6 for another style; `zygo doctor` gives the state. The installers do not approve the plugin. |

## 13. Acceptance

Each item is a test or a command. All items: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures. "A source repository" in a test is a local git repository in the place of GitHub (PS-C6).

**External sources.**

1. `zygo plugin check` on a marketplace fixture prints, for each row of the table in PS§6.1, the result of that row: `external <name>: github:<owner>/<repo>` for the object with `repo` only, with `ref`, with `sha` and with both; the `not a valid GitHub source (<field>)` reason for `repo` = `a`, `a/b/c`, `-a/b`, for a `ref` with `-` at its start and with a control character, and for a `sha` of 39 characters and one with a capital letter; the `source type <type> is not supported` reason for `url`, `git-subdir`, `npm`, `archive`, `command`, an unknown type and an object with no `source`; the `not a relative path` reason for the string `plugin` and for a number.
2. A sync with one selected external plugin: the store has `<marketplace>/<plugin>/<version>/` with the layout parts only (a `README.md`, a `LICENSE` and a `.github/` folder of the source repository are absent); the manifest entry has `origin` with the `repo` and the commit of the head of the default branch; the source cache is `<marketplaces_dir>/<marketplace>.src/<plugin>/`; `zygo plugins list` ends that row with ` · source: github:<owner>/<repo>@<7 characters>`.
3. The pin forms: an entry with `sha` gives that commit when the branch head is newer; a `ref` that is a tag gives the tag's commit; a `ref` that is a branch gives the head of that branch; a `sha` that the repository does not have gives the failure `pinned commit not found` and stores nothing; a `ref` that is no tag and no branch gives `ref is not a tag or a branch`.
4. The pin stays: after a new commit in the source repository, a second full sync keeps the stored commit and the stored bytes, and a git program that records its calls shows no call with the source URL.
5. `zygo marketplace update <name>` with no new marketplace tag and a new commit in the source repository: the report has one change for the plugin (old and new version, the code block); after it the store entry has the new commit and a new digest, and the plugin is not delivered until `zygo plugins approve`. With no new commit: the marketplace is `current` and nothing changes. An entry with `sha` is not resolved again.
6. Trust: an external plugin that holds only one skill has a digest and the item `code external-file skills/<skill>/SKILL.md`; `zygo plugins list` shows `code: needs approval`; the Claude Code snapshot and the OpenCode delivery do not hold it, and the launch prints the `code needs approval` line; after `zygo plugins approve` both hold it. The same tree as a relative source has `code: none` and is delivered with no approval.
7. A hostile tree in the source repository, each in its own case: a symbolic link, a file of more than 1 MiB, copied parts of more than 4 MiB, a `plugin.json` `skills` path that goes out of the plugin, a `plugin.json` name that is not the entry name, an entry `version` that is not the `plugin.json` version, the plugin name `zygo`. In each case: a failure with the rule, nothing in the store for that plugin, the relative plugins of the marketplace are synced, and the report has `plugins: partial`.
8. A failed fetch: with a source that cannot be read at the first sync, the failure names the plugin, the report has `plugins: partial`, `zygo plugins list` shows `(not synced)`, and a launch continues. With a source that cannot be read after a good sync: no line, and the stored plugin is delivered. With a git program that sleeps longer than the bound in the clone of the source: `git timed out` for the plugin, and the next sync with a normal git program stores it.
9. An external plugin that is not selected gets no git call. After its marketplace leaves the config, a full sync removes `<marketplace>.src`.
10. `zygo marketplace add` on the fixture prints the `source github:<owner>/<repo>; enable it with` line; `--enable all` leaves the external plugin out of `[plugins] enable`; `--enable <plugin>` for it fails with the line of PS§6.8 and writes nothing.
11. A selected plugin with a refused source gives its line of PS§6.1 from `zygo plugins sync` and at a launch; the same plugin, not selected, gives no line.

**The `output-styles/` part.**

12. `zygo plugin check` on a plugin with `output-styles/a.md` lists `code output-style output-styles/a.md` and a digest that changes when one byte of the file changes. A relative plugin that holds only that file is not delivered before approval.
13. A sync copies each file under `output-styles/` to the store, and the 1 MiB and 4 MiB limits count them.
14. The Claude Code snapshot of an approved plugin holds `plugins/<plugin>/output-styles/a.md` with the stored bytes. A style file with `force-for-plugin: true` is not in the session, and the other files of the plugin are; the same for the values `yes`, `True` and a quoted `"true"`, for the key forms `force_for_plugin`, `forceForPlugin` and a quoted key, and for a style file in a subfolder of `output-styles/`. A file with `force-for-plugin: false` is in the session. An OpenCode launch writes no file of `output-styles/` in the session folder.
15. `zygo plugins list` shows `styles: a, b` for two style files, `styles: -` for a plugin with none, the frontmatter `name` in place of the file name when the file has one, ` (forced, not delivered)` for a forced style, and `styles: -` for a plugin whose `plugin.json` has the key `outputStyles`.

**The selection.**

16. `zygo config check`: a value of the short form and a value of the long form of PS-D10 at `plugins.output_style` and at `profile.<name>.output_style`, and `"none"` at each of the two paths: `config ok`. An empty value, a value with a control character, and a value that the one parse function of PS-D10 refuses for each of its rules: the error of PS§6.8 at the path. A marketplace that is not configured: the warning. A profile that sets only `output_style` passes the profile validation.
17. A Claude Code launch with `[plugins] output_style` set to a style of a delivered plugin: the session settings file holds `outputStyle` with the client value of PS-D10, and no `output style` line is printed. With a profile key: the profile value is written. With `"none"` in the profile: the settings file has no `outputStyle`. With no key at all and no default style plugin in the snapshot: the settings file has no `outputStyle`, and no `output style` line is printed.
18. Each row of the table in PS§6.6 that writes no key: the plugin is not selected; it needs approval; it has no such style; the style is forced; the value has a bad form. Each gives its line one time and no `outputStyle`.
19. A launch with the key and with `--settings '{"outputStyle": "x"}'` from the user: the settings file holds `x`.
20. An OpenCode launch with the key prints the line of PS§6.7, and the inline config holds no part of the style file. With `"none"`: no line. With no key: item 32.
21. `zygo doctor` prints `output style <style name>: ok` for a delivered style, and one line with the reason for: a plugin that is not selected, not in the store, not approved; a style that the plugin does not have; a forced style. `zygo plugins list` marks the selected style with ` (selected)` and prints the not-applied line of the same cases.
22. `scripts/premises/run-PP1.sh` exists, and `sh scripts/check-premises.sh` passes: with the row PP1 and its result in `docs/premises.md`, or, when PP1 was not run, with no row PP1 there and one row `PP1` (`not run: <reason>`) in the Results table of `docs/live-checks.md` (PS§11).
23. `cargo test -p zygo-core --test conformance` passes with the criterion A-11.3 and its two grades, and `docs/conformance.md` and `docs/conformance.json` equal the written output.
24. A test with `#[ignore]` (it uses the network) syncs the built-in marketplace with `act101:structured-dialog` selected and finds `output-styles/structured-dialog.md` in the store and `origin.repo` = `act101-ai/structured-dialog`.
25. A short form for a delivered plugin with exactly one style (`<marketplace>:<plugin>`): the session settings file holds `outputStyle` = `<plugin name>:<style>`, no line is printed, `zygo doctor` prints `output style <marketplace>:<plugin>: ok`, and `zygo plugins list` marks that style with ` (selected)`.
26. A short form for a delivered plugin with two styles `a` and `b`: no `outputStyle`, and the launch, `zygo doctor` and `zygo plugins list` give `output style <m>:<p>: not applied, plugin <m>:<p> has 2 styles (a, b); write <m>:<p>:<style>`. A short form for a delivered plugin with no style: the `has no output style` line.
27. A long form (`<marketplace>:<plugin>:<style>`): for a plugin with two styles it writes `outputStyle` = `<plugin name>:<style>` for the named style; for a plugin with one style it gives the same result as the short form; with a style that the plugin does not have it gives the `has no such style` line.

**The default style** (PS§6.6). In these items "the default fixture" is: a config whose built-in layer has the marketplace `act101` with a local source (the test gives its own built-in table, as `load_pinned` does, `crates/zygo-plugins/tests/builtin.rs:875-883`), a marketplace file with the entry `structured-dialog` that has a GitHub object source, a source repository with `plugin.json` and one style file, and no style key in any layer.

28. **The default selects the style.** With the default fixture, after a full sync and `zygo plugins approve act101:structured-dialog`: a Claude Code launch writes the style file into the session and `outputStyle` with the client value of PS-D10 into the session settings, and it prints no `output style` line and no `code needs approval` line. `zygo plugins list` shows the row with `(default)`, `styles: <style> (selected)` and `code: approved`. `zygo doctor` prints `output style act101:structured-dialog (default): ok`.
29. **Not approved.** With the default fixture and no approval: the full sync stores the plugin; the launch writes no folder of the plugin into the session and no `outputStyle`, prints `plugin act101:structured-dialog: code needs approval; run zygo plugins approve act101:structured-dialog` one time, and prints no `output style` line. The sync and the launch do not write the approvals file, and the pre-approvals of the selection hold no row for `structured-dialog`. `zygo plugins list` shows `(default)` and `code: needs approval`. `zygo doctor` prints `output style act101:structured-dialog (default): plugin act101:structured-dialog needs approval; run zygo plugins approve act101:structured-dialog`.
30. **`"none"`.** With the default fixture, the approval, and `[plugins] output_style = "none"`: the session holds the style file and no `outputStyle`; no line; `zygo doctor` prints no `output style` line. A profile with a style name of a second delivered plugin wins over that `"none"` (its `outputStyle` is written); a profile with `"none"` wins over a style name at `[plugins]`.
31. **The plugin is disabled.** With the default fixture and `zygo plugins disable act101:structured-dialog`: a full sync with a git program that records its calls makes no call with the source URL; the launch writes no folder of the plugin and no `outputStyle`, and no launch line holds `structured-dialog`; `zygo plugins list` shows no row with `(default)` for the plugin; `zygo doctor` prints no `output style` line.
32. **OpenCode.** With the default fixture, an OpenCode launch prints no line that starts with `output style`, before and after the approval, and the inline config holds no part of the style file.
33. **A failure on the default path.** Each case in the default fixture gives a launch that continues, no `outputStyle` and no `output style` line: the source repository cannot be read at the first sync (the launch prints `plugins: partial`, and `zygo plugins list` shows `act101:structured-dialog (not synced)`); the marketplace file has no entry `structured-dialog` (no line and no failure); the approved plugin has two style files; its one style file is a forced style. In the last two cases `zygo doctor` prints the line for the default with the reason of PS§6.6 (`has 2 styles (a, b); write act101:structured-dialog:<style>`, `the style sets force-for-plugin`).
34. **An explicit key wins.** With the default fixture, the approval, and `[plugins] output_style` set to a style of a second delivered plugin: `outputStyle` is the client value of that style.
35. **The mechanism.** A marketplace `act101` in the user layer and not in the built-in layer: `Selection.default_on` does not hold `act101:structured-dialog`. `default_on` of the built-in data is `["act-lite"]`, `crates/zygo-plugins/data/act101-approved.toml` has no change, and `sh scripts/pin-builtin-marketplace.sh --check` passes. With the real built-in config and an empty store, `zygo plugins list` prints the two rows `act101:act-lite (not synced)` and `act101:structured-dialog (not synced)`.

## 14. Risks

- **PP1 is not measured.** The delivery of the files and the trust rules do not depend on it. The selection does: each outcome has its action (PS§11), and the worst one is a launch line and no style.
- **A source that cannot be read costs time at each launch.** A selected external plugin with no store copy makes each launch try the clone again, up to 5 s. `zygo plugins sync` prints the reason; the user disables the plugin or corrects the network. With the default style plugin this risk is that of each user, not only of a user who enabled an external plugin: a machine that reads the marketplace and cannot read `github.com/act101-ai/structured-dialog` prints `plugins: partial` and can lose up to 5 s at each launch, until `zygo plugins disable act101:structured-dialog`.
- **A full clone of a large source repository.** zygo clones a source as it clones a marketplace, with the whole history. The bound stops a clone that is too slow, and such a plugin never syncs. A shallow clone is not in this design; the marketplace cache has the same limit today.
- **Two machines can hold two commits of one external plugin**, when the entry has no `sha` and the machines synced at different times. Each machine approved the bytes that it has. A team approval names one digest; a machine with another commit prints the `code needs approval` line and delivers nothing.
- **More approvals.** Each external plugin and each plugin with a style needs one `zygo plugins approve` for each new digest, also when it holds only text.
- **The `plugins list` row gets a field.** A script that reads the row by position changes. The field order of the fields of today does not change.
- **The same plugin in the user's own Claude Code config.** The operator has `structured-dialog@act101-marketplace` installed there; a zygo session would then load the plugin two times. `zygo doctor` reports this today, and this design does not change it. Because the plugin is now on by default, each user with that install gets the `it would load twice` line from `zygo doctor`, with no act of their own.
- **Shared files with P5-44.** `select.rs`, `snapshot.rs` and the base spec change in both rows; the work graph puts the rows in an order.
- **A line at each launch until the user acts.** After the first sync, each launch of each client prints the `code needs approval` line of the default style plugin, until the user approves or disables the plugin. This is the cost of "one approval, and zygo never approves for the user" (PS-D15). `"none"` does not stop the line.
- **The default follows the default branch of the source repository.** The entry of `structured-dialog` has no `ref` and no `sha` (PS§1), so each machine records the head of `main` at its first sync, and `zygo marketplace update` moves it. A new commit there gives a new digest and one new approval. A team that wants one commit on each machine gives the entry a `sha` in the marketplace file.
- **A later version of the plugin with two styles, or with a forced style, ends the default with no launch line.** `zygo doctor` gives the reason (PS§6.8). An explicit key with the long form selects one style.

## Change log

- 2026-12-01: first text.
- 2026-12-01: PS-D10 decided (lead; the operator gave the choice to the author): the short form `<marketplace>:<plugin>` for a plugin with one style, the long form for more; the two short-form lines in PS§6.6; acceptance items 25 to 27; the note on the name of the marketplace file, with each use of the old name in the repository.
- 2026-12-01 (operator): the rename of the marketplace file of `act101-ai/act101` to `act101` is rolled back. The note to PS-D10 on that rename is removed, and its place holds one line; the row `scripts/premises/live-doctor.sh` of PS§9 is removed; PS-D10 does not change.
- 2026-12-01 (operator): "structured-dialog is critical to all of this." The output style structured-dialog is the default of a Claude Code session: PS-D9 is now the operator's decision for the default (it said "the default is no style", an author's call). The plugin `act101:structured-dialog` is on by default by one constant of the selection (PS-D14, author); the built-in data and the pin script do not change, and the non-goal on `default_on` says this. The lead's calls are PS-D15: the approval does not change, `"none"` is valid at `[plugins] output_style` also, `zygo plugins disable` turns the default off, a failure on the default path never stops a launch, the default path and OpenCode print no style line. PS-D16 (author): the `zygo doctor` line for the default, the `plugins list` mark, no change of the installers. Changed: PS§1, PS-G3, PS§3, PS§5, PS§6.6 (the style request, the default style plugin, the cases), PS§6.7, PS§6.8 (`plugins list`, `doctor`, `config check`), PS§6.9, PS§6.10 (the flows of the default, the first launch, no network), PS§7, PS§8, PS§9, PS§10, PS§11 (PP1 for the default request), PS§12 (§15.2, §15.7, §15.9, A8, §11.1, item 40b, criterion A-11.3, `docs/install.md`), PS§13 (items 16, 17, 20; new items 28 to 35), PS§14.
- 2026-12-01: PS§11 row PP1 and acceptance item 22 follow the rule of the work graph for a premise that was not run (decision D11 of `docs/work/phase5/decisions.md`): no row in `docs/premises.md`, and one row in the Results table of `docs/live-checks.md`. The text said that the row of `docs/premises.md` says `not measured`.
