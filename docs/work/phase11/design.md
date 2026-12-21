# Phase 11 design: backlog remediation, release v0.9.1

## 1. Intent

Phase 11 fixes the defects and gaps of `docs/backlog.md` that the operator chose on 2026-12-08. It also fixes one new defect (§3.1) and delivers act-lite through its own marketplace (§4). The batch ships as release v0.9.1.

Sources of scope, all 2026-12-08:

- The proposal of 10 tasks, 33 🥟, then the operator's additions: "drops approved. add AP-1. add mail plugin correctness. add marketplacing. add this bug: plugins missing: zygo plugins sync. we should not be pinning so hard that a background update breaks running instances."
- The scope of 13 tasks, 54 🥟: "yes".
- The release: "and we will release this batch as v0.9.1".

A source line is cited by its backlog tag (for example `[plugin-host:25]`), or by the line's first words when it has no tag. The line text is in `docs/backlog.md`.

## 2. Non-goals

- The lines that stay in `docs/backlog.md` for a later program. They include the flaky and slow tests, the OpenCode preflight edit rules `[phase5:59]` `[phase5:60]`, plugin performance (PH-10, PH-12, PH-13, PH-14, PH-15) and the decisions with no code yet (the status-line program pick, HB-8, HB-13).
- The 73 dropped lines. Each has its own row in `decisions.md`, and this program removed them from the global backlog `docs/backlog.md`.

## 3. Tasks

Each task lists the outcome and its source lines. Each node contract cites its task section.

### 3.1 Running sessions keep their own plugin set (new defect)

**Defect.** A plugin sync drops the old store entry of each plugin it restages (`crates/zygo-plugins/src/sync.rs:768`, `:775-786`). It swaps in the new folder (`sync.rs:793`) and removes the old one (`:805`, `store::finish`). A running session checks its pinned version and digest against the store manifest at each plugin open (`crates/zygo-plugin-host/src/session.rs:417-424`). The status line opens the plugin session at each render. The check then fails, the default-set plugin is off, and the status line shows `plugins missing: zygo plugins sync` (`crates/zygo-hooks/src/statusline/plugins.rs:232-247`).

**Outcome.**

- At launch, the session takes its own copy of each plugin of its set: a hard link, else a plain copy.
- The session's plugin open reads and checks that copy.
- A later sync or update changes only new launches.
- A running session keeps its launch set until it ends; a new set applies at the next launch (PH§3, `docs/specs/2026-12-03-plugin-host-design.md:49`). `zygo plugins sync` does not move a running session today (`crates/zygo/src/cmd/plugins.rs:86-97`), and this program adds no hot reload.
- Also `[plugin-host:142]`: the check reads a manifest that a writer of the store cannot change under the session.

### 3.2 Plugin trust and pins

Sources: `[plugin-host:29]` (team pre-approval; follow PH§6.11 and D10: no third-party digest is pre-approved), review 2026-12-07 `embedded.rs:12` `is_reserved`, MK-3 `migrate` user `act101` entry over the team entry, review 2026-12-07 `migrate.rs:151-156` the 0.6.6 `disable` rewrite, review 2026-12-07 `builtin.rs:169` `pinned_digest`, `[plugin-host:124]`, `[plugin-host:64]`, review 2026-12-07 `publish-marketplace.sh:57` host key.

### 3.3 Plugin host hardening

Sources: `[plugin-host:25]`, `[plugin-host:141]`, `[plugin-host:52]`, `[plugin-host:46]`, `[plugin-host:135]`, `[plugin-host:137]`, `[plugin-host:153]`.

### 3.4 Usage store robustness

Sources: `[phase5:155]`, `[phase5:156]`, `[plugin-host:13]`, `[plugin-host:14]`, `[plugin-host:47]`, `[plugin-host:16]`, review fix 2026-12-07 `module_metrics.rs` `metric_rows`, review fix 2026-12-07 `query.rs` `tool_call_stats_in`.

### 3.5 Proxy route choice

Sources: `[phase6:71]` (`launch_mode::decide` ignores `require_zdr`), `[phase6:26]` (`kind::usable` ignores `require_zdr`), `[phase6:29]` (the AP-7 error code).

### 3.6 OpenCode 2.4.3 flag handling

Sources: `[phase5:77]`, `[phase5:131]`, `[phase5:132]`, `[phase5:213]`, `[phase5:80]`, `[phase5:96]`, `[phase5:97]`, `[phase6:22]`, and the records `[phase5:212]`, `[phase5:72]`, `[phase5:16]`, `[phase5:83]`. The live results of 2026-12-08 in those lines are the evidence; each node records them as fixtures.

### 3.7 Claude Code login mode (AP-1)

Sources: `[phase6:5]` (`/model` writes into the user's `~/.claude/settings.json`), `[phase6:10]` (the PA5 run leaves transcript folders and trusted project entries), `[phase6:7]` (record the `behavesAs` live result as a premise).

### 3.8 Background-command process groups (D70)

Sources: `[plugin-host:163]`, `[plugin-host:164]`, `[plugin-host:165]`, `[plugin-host:166]`.

### 3.9 Mail and workspace plugin correctness

Sources: `[plugin-host:89]`, `[plugin-host:91]`, `[plugin-host:92]`, `[plugin-host:99]`, `[plugin-host:100]`, `[plugin-host:101]`, `[plugin-host:143]`, `[phase5:21]`.

### 3.10 Marketplacing

See §4.

### 3.11 Misleading doctor and launch messages

Sources: `[phase5:178]`, `[phase5:179]`, `[phase5:143]`, `[phase5:142]`, `[phase5:84]`, `[phase5:58]`, `[phase5:110]`, MK-3 `plugins.rs:334` doctor panic, MK-3 `select.rs` "output style … not applied".

### 3.12 CI gaps

Sources: `[phase5:207]` (a build without `test-hooks`, target checks for Windows and macOS), `[phase5:192]` (the `scope.py` entry for `crates`).

### 3.13 Spec text gaps

Sources: `[phase5:31]`, `[phase5:81]`, `[phase5:82]`, `[phase5:86]`, `[phase5:93]`, `[phase5:103]`, `[phase5:111]`, `[phase5:112]`, `[phase5:124]`, `[phase5:146]`, `[phase5:154]`, `[phase5:168]`, `[phase5:182]`, `[phase5:201]`, `[phase5:210]`, `[phase5:41b]`, `[phase6:36]`, `[phase6:74]`, `[plugin-host:61]`, `[plugin-host:75]`, `[plugin-host:130]`, `[plugin-host:131]`, `[plugin-host:134]`, `[plugin-host:149]`, `[plugin-host:159]`, `[quota-hud:7]`, and the spec rows that §4 changes. Where the spec and the code conflict, the spec records the code as built.

### 3.14 Release v0.9.1

- The workspace version is 0.9.1.
- The program removes from `docs/backlog.md` each line that a node closed and each dropped line.

## 4. Marketplacing

Source: the backlog line "Marketplacing" (operator, 2026-12-08). Nodes: MP-1 to MP-5. `PS§n` is `docs/specs/2026-12-01-plugin-sources-design.md`. `MK§n` is `docs/specs/2026-12-07-zygo-marketplace-design.md`. D16 is the row of `docs/work/phase7/decisions.md`.

### 4.1 Outcome

- The zygo marketplace lists act-lite as an external entry. The entry names the folder `plugin` of the repository `act101-ai/act-lite`. This is the folder that the marketplace of act-lite (`act-lite-marketplace`, source `./plugin`) delivers.
- The zygo repository holds no copy of act-lite.
- A new act-lite version reaches a user with no zygo pull request and no zygo release (§4.5).
- The plugin id stays `zygo:act-lite`. It stays on by default. No user gets a question.

### 4.2 Facts (read 2026-12-08)

- `act101-ai/act-lite` is public. Its default branch is `main`. `main` and the tag `v1.3.11` are the same commit (`eb35b801`).
- Its `.claude-plugin/marketplace.json` has the name `act-lite-marketplace` and one entry: `act-lite`, version 1.3.11, source `./plugin`.
- `plugin/` holds `.claude-plugin/plugin.json`, `.mcp.json`, `bin/` and `skills/`. These are the parts that the vendored copy holds.
- zygo accepts an external plugin only at the root of its repository: `check_external` checks the cache root (`crates/zygo-plugins/src/check.rs:309-313`), and `check_marketplace` refuses each object source other than `github` (`check.rs:431-443`).
- An external pin moves only by `zygo marketplace update` (PS§6.2; `sync_external`, `crates/zygo-plugins/src/sync.rs:847-856`).
- An entry `version` stops each other upstream version: the sync compares it with `plugin.json` (`sync.rs:898-902`).
- A source approval is for the default style plugin only, and only a person at a terminal writes it (`source_approvable`, `crates/zygo-plugins/src/snapshot.rs:101-107`).
- The release pin must hold a digest for each `default_on` plugin but `zygo` (`crates/zygo-config/src/pin_parse.rs:104-108`). The pin tool fails for a plugin that is not in the tree (`found`, `crates/zygo-plugins/src/builtin.rs:162-164`).
- The zygo installers run the installer of act-lite from its `main` branch today (`scripts/install.sh:70`).
- Claude Code 2.1.340 names the source form `git-subdir` in its program text.

### 4.3 The source form

zygo accepts one more object form of PS§6.1, the Claude Code form `git-subdir`:

```json
{
  "name": "act-lite",
  "source": { "source": "git-subdir", "url": "https://github.com/act101-ai/act-lite.git", "path": "plugin" },
  "description": "<the description of the plugin.json of act-lite>"
}
```

- **`url`** names a GitHub repository: `https://github.com/<owner>/<repo>`, with or without `.git`, or `<owner>/<repo>`. The owner and the repository pass the rule of `clone_url`. Each other value is refused.
- **`path`** is a relative path with `/` between its segments. It has 255 characters at most. Each segment is a name that the path rules of §15.6 accept. A segment `.`, `..` or `.git`, an empty segment, a `\` and a control character are refused.
- **`ref` and `sha`** are optional, with the rules of the `github` form.
- **A refused field** gives the line `plugin <m>:<p>: skipped, source is not a valid git-subdir source (<field>)`. It stops only its plugin.
- **The entry rules** of an external plugin apply (PS§6.1): the name, one entry, the description rule, the `plugin.json` name.
- **No `version`** on an external entry that has no `sha`. Such an entry follows its source, and a `version` would stop each newer version. This closes the backlog line "MK-1 (2026-12-07)": the entry `structured-dialog` keeps no `version`, and that is correct.
- **The description** of an external entry is the text of the upstream `plugin.json` at the time of the edit. No check compares it later, because the release reads no repository outside zygo's own (MK-G3). MP-5 sets the two texts.
- The entries `act-lite` and `structured-dialog` have no `ref` and no `sha`: each follows the default branch of its repository. This is what a Claude Code user of `act-lite-marketplace` gets.
- zygo does not read the `marketplace.json` of the source repository (PS§6.3 item 4 stays). The path `plugin` is written in the zygo marketplace. If act-lite moves its folder, one zygo pull request changes the entry.

### 4.4 Fetch, check and store

The steps of PS§6.3 apply, with these changes for a subfolder plugin:

- **The source cache** is `<marketplaces_dir>/<marketplace>.src/<plugin>/`, as for each external plugin.
- **The fetch takes file content for `path` only.** The clone takes no file content (`--filter=blob:none`), and the checkout is limited to `path`. Reason: the act-lite repository holds its program source (4.9 MB today), and the first fetch must end inside the 5 s bound of PS§6.3 item 3. zygo needs git 2.30, which has both options.
- **The check** reads the folder `path` as one plugin, with each rule of §15.6 and PS§6.4. No segment of `path` is a symbolic link, on disk or in the git index. A `path` that is not in the commit is the failure `check failed`.
- **The store** entry is `<store>/<marketplace>/<plugin>/<version>/`, as today. `Origin` gets the optional field `path`. An older zygo reads the manifest (PS-C5).
- **A changed `path`** is a moved source, as a changed `repo` is: `zygo marketplace update` shows it, and the sync stores the plugin again.
- **Each line that names an external source** names its path also: `zygo plugins list`, `zygo plugin check`, `zygo marketplace add` and `zygo marketplace update`.

### 4.5 When the pin moves

PS§6.2 says: the external pin moves only by `zygo marketplace update`. One rule is added:

- **A record is good only for the marketplace commit at which it was made.** When the marketplace pin moved, the sync resolves each external plugin of that marketplace again.

Result for act-lite:

| Event | The act-lite commit of the user |
|---|---|
| A new install | The head of `main` at the first sync. |
| `zygo marketplace update` | The head of `main` at that time. No zygo release is necessary. |
| A zygo upgrade | The head of `main` at the first sync after the upgrade. The upgrade moves the marketplace pin. |
| Each other launch | No change. No git call for act-lite (PS§6.3 item 1). |

- A user marketplace moves its pin only by `zygo marketplace update`, which resolves its external plugins already. Thus the new rule changes only the built-in marketplace and a team marketplace whose ref the team changes.
- A launch with a current store makes no network call. This property stays.

### 4.6 The trust rule

An external plugin is delivered only when its digest is approved (PS§6.4). The digest of act-lite changes at each act-lite release, and the release pin of zygo cannot hold it. Thus one rule is added: **the built-in source approval**.

- The binary holds one constant: the plugin `zygo:act-lite`, the repository `act101-ai/act-lite` and the path `plugin`.
- The gate approves a store entry at each digest when each of these is true:
  1. the plugin is `zygo:act-lite`, and the marketplace `zygo` is the built-in marketplace: the test that gives the pin pre-approvals today (`crates/zygo-plugins/src/select.rs:172-173`). Node TR-1 makes the source of that entry fixed for the team layer also;
  2. the store entry has an `origin` whose `repo` and `path` equal the constant.
- No config layer, no team config and no row of `approvals.toml` can give this approval to another plugin or to another source.
- It gives delivery only. It gives no first-party rights: first-party identity stays the pinned digest (`is_first_party`, `crates/zygo-plugin-host/src/first_party.rs:87`).
- `zygo plugins list` shows `code: approved (source)`. `zygo doctor` prints the source line of PS§6.11. `zygo plugins approve zygo:act-lite` prints `code already approved`. `zygo marketplace update` shows the change and asks nothing.
- The source approval of `structured-dialog` does not change: a person gives it one time.
- The release pin holds no block for act-lite. The pin check accepts that for an external default plugin.

Reasons:

- act-lite and zygo have the same owner. The installers run act-lite's installer from `main` with no review today.
- The session of each existing user has act-lite with no question today. A question would remove navigation from each launch that cannot ask: a workspace pane, print mode, a launch inside a session (PS§6.11).

Cost: the branch `main` of `act101-ai/act-lite` becomes a root of trust for each zygo user. The review of an act-lite change in a zygo pull request goes away. §4.10 has the operator actions that limit this.

### 4.7 The effect on existing users

- **No config change.** The id, the `enable` and `disable` lists, the profiles and the act101 rule of MK§6.6 do not change. No rewrite runs.
- **The first launch after the upgrade** syncs the new marketplace commit. The entry is external now, so the sync fetches act-lite and stores it in place of the vendored copy. The version folder can be the same (`1.3.11`) with other bytes: the external copy holds the upstream files as they are.
- **A running session** keeps its own copy of its plugin set (§3.1, node ST-1). The new store copy changes only new launches.
- **No question and no approval row.** The built-in source approval applies.
- **An older zygo** on the same machine keeps its own marketplace pin, whose tree holds the vendored copy. A downgrade syncs that copy again.
- **The language list** `fixtures/act-lite/languages.json` stays compiled in, at the act-lite version of its record. It no longer follows the delivered plugin. The lines of `zygo doctor` and of the launch log that compare the installed program with the list stay.

### 4.8 The release flow

- **An act-lite release** is a push to `main` of `act101-ai/act-lite` and its tag. Nothing happens in the zygo repository. §4.5 says when a user gets it.
- **A zygo release** does not change in its jobs (MK§6.4). The tree has no folder `plugins/act-lite/`. The manifest lists `act-lite` and `structured-dialog` from the head file. The pin file holds no act-lite block. The release reads only zygo-owned repositories (MK-G3 stays true).

### 4.9 Failures

| Case | Behaviour |
|---|---|
| The store is current (each launch but the first after a pin move) | No git call for act-lite. An act-lite repository that cannot be read has no effect. |
| The pin moved; the marketplace is read; act-lite cannot be read or passes its 5 s bound | One failure `zygo:act-lite: <reason>`. The launch prints `plugins: partial` and continues. The other plugins are delivered. |
| The same, and the store holds an earlier external copy | That copy is delivered (PS§6.3 item 6). The next launch tries again, inside the same bound. |
| The same, and the store holds only the vendored copy of an older zygo | That copy has no pre-approval in the new binary. It gets the approval lines of today (PS§6.11). The next launch that reads act-lite replaces it. |
| The same, and the store holds no copy (a new install) | No act-lite in the session. `zygo plugins list` shows `zygo:act-lite (not synced)`. The next launch tries again. |
| The head of `main` fails the plugin check (a file above 1 MiB, a link, a name or version fault) | The failure `check failed: …`. An earlier copy stays. A new install has no act-lite until act-lite corrects `main`. |
| No network at all | As today: `plugins: offline`, and the store is not changed (MK§6.8). |

### 4.10 Operator actions outside the repository

1. Add a branch ruleset for `main` of `act101-ai/act-lite`: block force pushes and deletion.
2. Add to the CI of act-lite one step that runs `zygo plugin check plugin`, so that a `main` that zygo refuses is found there.
3. Keep the act-lite rule of today: `main` holds a `plugin.json` version only when that release exists. The launcher `bin/act-lite-mcp` downloads the release of that version.

### 4.11 What is removed

- `marketplace/plugins/act-lite/` and `marketplace/act-lite.pin`.
- `scripts/vendor-act-lite.sh` and its test cases.
- The fixture writer `write_fixture` (`crates/zygo-plugins/src/builtin.rs`), its helpers, its tests, and the command `fixture` of the example `pin_digests`.
- The test that compares the vendored tag with `fixtures/act-lite/languages.json`, and the same check of `scripts/test-build-marketplace.sh`.
- The act-lite block of the release pin.

### 4.12 Alternatives rejected

- **A `github` entry that zygo resolves through the `marketplace.json` of act-lite.** zygo would read a second marketplace file, which is new hostile input. Claude Code cannot read such an entry of the zygo marketplace.
- **A second built-in marketplace, `act-lite-marketplace`.** The id becomes `act-lite-marketplace:act-lite`: a second id move, a second pin and a second sync (MK§7).
- **Follow the highest tag of act-lite.** It is a new resolve rule that Claude Code does not have. `main` and the newest tag are the same commit today.
- **A refresh at a launch, one time each day.** A launch with a current store makes no network call today, and code would move with no act of the user. It needs a setting at each config layer. It can be added later with no change to this design.
- **A question to a person, as for `structured-dialog`.** Each launch that cannot ask loses navigation until a person approves at a terminal.
- **The act-lite digest in the release pin.** The release must then read act-lite (against MK-G3), and the next act-lite release is not approved.
- **A table of the digests of the old vendored copies.** It keeps the old copy approved in one failure case of §4.9, which the next launch repairs. It is one more constant to keep.

### 4.13 Spec rows that change (node SP-1)

Plugin sources design:

- PS§5: the terms "External source" and "Source URL" (the `git-subdir` form, the path); new terms "Subfolder plugin" and "Built-in source approval".
- PS§6.1: a new table row for `git-subdir`; the row "another `source` value" loses `git-subdir`; the bullet "Only `github` is accepted".
- PS§6.2: item 2 (the record is good for its marketplace commit) and the bullet "The pin moves only by `zygo marketplace update`".
- PS§6.3: items 2 (the fetch), 4 (the folder `path` is checked) and 5 (`origin.path`).
- PS§6.4: the first paragraph and consequence 2 (a second exception: the built-in source approval).
- PS§6.8: the rows `plugins list`, `marketplace add`, `marketplace update` and `plugin check` (the path).
- PS§6.9: a new row for the built-in source approval (owner: one constant of `zygo-plugins`).
- PS§6.10: "Hostile input" item 1 (`url`, `path`).
- PS§6.11: the gate rule (a third way), and the sentence "a pre-approval of the binary [is] never [a] source approval".
- PS§8: the row "Each Claude Code source form" gets a dated note.
- PS§12: the row of §15.1 "Layout", sentence 2. PS§13: item 1. The change log.

Marketplace design:

- MK§4: the non-goals "A new source form" and "A change to the trust rules" get a dated note.
- MK§5: "Marketplace source". MK§6.1: "Layout" and "Manifest".
- MK§6.2: the whole section (the row that replaces D16).
- MK§6.3: bullet 1 and step 2. MK§6.5: the pin check (no act-lite block). MK§6.9: the row `marketplace/`.
- MK§6.10: "A changed plugin at the pinned commit" (true for a plugin of the tree only).
- MK§7: the row "act-lite as an external source in the manifest". MK§12: the risks of §4.6 and §4.9. The change table.

Base spec `docs/specs/2026-11-18-zygo-design.md`: §15.1 "Layout" (the source forms) and the note of 2026-12-07 at §15.1 that names the act-lite copy.

## Changes

- D102 (replaces D94): §4.10 items 1 and 2 are lead work, node AL-1, not operator actions. Item 1 was already in place on 2026-12-08 (ruleset `default` of `act101-ai/act-lite`). The text of §4.10 stays.

- D105: node SL-1 (2 🥟) fixes the plan root of a git worktree for the status line and `zygo plan`; RL-1 depends on it. Phase 11 is 83 🥟.

- *(Amended 2026-12-21, portable agent capabilities D12, D40)* Historical statements in §4.2/§4.5/§4.8 that an external pin moves only by `zygo marketplace update` or a marketplace commit change apply to non-semver / unpinned-branch entries and explicit `sha` constraints. External entries with a semantic-version minimum `ref` and no `sha` resolve to the highest compatible version within the same major (including major zero) independently of marketplace commit changes, and an automatic marketplace update cannot raise an external plugin's allowed major. Marketplace packages may be published independently under immutable tags (`marketplace-v*` via `scripts/publish-marketplace.sh --marketplace-only`) without colliding with binary `v*` release tags. Under D40, compiled-in digests (`marketplace_pin::builtin()` and `LEGACY`) remain required for privileged first-party WASM host rights (`SESSION_FILES`, `WORK_UNITS`, `IDLE`, `hook_owner`).
