# zygo: the zygo marketplace — design

**Status:** approved 2026-12-07; the gate rows are D15 to D22 of the ledger.
**Date:** 2026-12-07
**Ledger:** `docs/work/phase7/decisions.md` (rows `D<n>`)
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`; §15.1 to §15.9), `docs/specs/2026-12-01-plugin-sources-design.md` (`PS§n`), `docs/specs/2026-12-01-navigation-plugin-choice-design.md` (`NP§n`), `docs/specs/2026-12-03-plugin-host-design.md` (`PH§n`). `MK§n` is a section of this document; `MK-Pn` are its premises.
**Replaces:** PH-G7, PH§6.10 and the "Release coupling" risk of PH§13; D8 (the marketplace part), D23, D30, D39, D60 and D65 of `docs/work/plugin-host/decisions.md`.
**Source:** the operator's four rules of 2026-12-07 (MK§3).

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are `file:line` at commit `0390ae7d` (branch `phase-7`, 2026-12-07).

This document does not plan work nodes. MK§9 gives the slices that a planning step cuts into nodes.

---

## 1. Intent

zygo delivers its default plugins from a marketplace repository that the zygo project owns. A zygo release publishes that marketplace and pins it in one workflow run. No zygo release waits for a change, a merge or a tag in the act101 repository.

What exists today (the defect):

- **The built-in marketplace is the act101 repository.** `crates/zygo-config/data/marketplace.toml` names `act101`, source `github:act101-ai/act101`, ref `v2.9.13`. Its `default_on` list holds `act-lite` and the six `zygo-*` plugins.
- **The release writes to the act101 repository.** The `plugins` job of `.github/workflows/release.yml:29-98` opens a pull request there with the secret `ACT101_TOKEN`.
- **The pin follows by hand.** A person merges that pull request, tags act101, then runs `scripts/pin-builtin-marketplace.sh <tag>`. Only the next zygo release ships the pin (PH§6.10 steps 3 and 4).
- **The result.** A plugin fix of release N reaches users in release N+1, after an act101 release. Node HB-3 of the phase7 graph is blocked by this (D12).
- **The ids carry the name.** Each default plugin has the id `act101:<plugin>` in the user config, the approvals file, the plugin store and the tests.

## 2. Goals

- **MK-G1** The built-in marketplace is the repository `act101-ai/zygo-marketplace`, with the config name `zygo`.
- **MK-G2** One push of a zygo tag publishes the marketplace, tags it, pins it and builds the binaries.
- **MK-G3** A zygo release reads and writes only repositories that the zygo project owns.
- **MK-G4** An install that upgrades keeps each feature, approval and setting.
- **MK-G5** A user's own `[[marketplace]]` entry for `act101-ai/act101` works as each other user marketplace does.
- **MK-G6** A session with act101 installed does not get the act-lite plugin.

## 3. Constraints (operator, 2026-12-07)

- **MK-C1** Plugins ship through a marketplace. zygo never compiles a plugin into its binary.
- **MK-C2** zygo has its own marketplace repository, made as a product repository. It holds the first-party plugins of zygo.
- **MK-C3** Nothing from zygo goes into the repository `act101-ai/act101`. zygo never delivers act101.
- **MK-C4** At startup, if act101 is installed, zygo does not configure the act-lite plugin. This is the whole act101 rule.

Further constraints from the code:

- **MK-C5** No `.wasm` file is committed to the zygo repository (D29 of the plugin host ledger).
- **MK-C6** Premise PH4 (two machines build the same `.wasm` bytes) is open (`docs/premises.md:134`). No rule of this design needs it.
- **MK-C7** A config, an approvals file and a session of an older zygo must load.

## 4. Non-goals

- A change to the marketplace manifest format, the plugin package or the plugin check (§15.1, §15.6, PH§6.7).
- A change to the trust rules: version approval, source approval and team approvals stay (§15.7, PS§6.11). *(Amended 2026-12-08, phase 11 nodes MP-1 to MP-5, node SP-1; `docs/work/phase11/design.md` §4.6: the built-in source approval for `zygo:act-lite` is added, as a second exception to the approval of a digest; it gives delivery only.)*
- A change to the act101 repository. Its folders `plugin-zygo-*` and `plugin-act-lite` stay or go as its owner decides.
- A build of act-lite or of structured-dialog. Each keeps its own repository and releases.
- A new source form. The `github` object of PS§6.1 is sufficient. *(Amended 2026-12-08, phase 11 nodes MP-1 to MP-5, node SP-1; `docs/work/phase11/design.md` §4.3: the form `git-subdir` is added for act-lite, because act-lite is the folder `plugin` of its repository.)*
- An offline first launch with plugins. It runs the core only, as D8 says.

## 5. Terms

- **Marketplace repository**: `act101-ai/zygo-marketplace`.
- **Marketplace source**: the folder `marketplace/` of the zygo repository. It holds each file of the marketplace repository that is not built: `README.md`, `LICENSE` and `marketplace.head.json`. *(Amended 2026-12-08, phase 11 nodes MP-1 to MP-5, node SP-1; `docs/work/phase11/design.md` §4.11: it holds no copy of act-lite.)*
- **Marketplace tree**: the full content of one marketplace commit. `scripts/build-marketplace.sh` writes it to `target/marketplace/`.
- **Pin**: the tag, the commit and the code digests of one marketplace tree. One file holds it: the **pin file**.
- **Moved plugins**: the eight plugins whose id changes from `act101:<p>` to `zygo:<p>`: `act-lite`, `structured-dialog`, `zygo-compact`, `zygo-hud`, `zygo-shaping`, `zygo-mail`, `zygo-workspace`, `zygo-work`.
- **Legacy id**: an id `act101:<p>` of a moved plugin.
- **Client-own plugin**: a plugin that the client installed itself. Claude Code lists them in `plugins/installed_plugins.json` (`ClientSpec::installed_plugins`, `crates/zygo-core/src/client/claude_code.rs:72`).

## 6. Decided approach

### 6.1 The marketplace repository **(operator: its own product repository; author: the form, D15)**

- **Name.** `act101-ai/zygo-marketplace`, public, licence MIT.
- **Config name.** `zygo`. A plugin id is `zygo:<plugin>`, for example `zygo:zygo-hud`. The manifest key `name` is `zygo`, so `zygo marketplace add` and Claude Code give the same name.
- **One writer.** Only the zygo release writes to the repository. Each commit is the marketplace tree of one zygo release. No person edits it; a change is a change to the zygo repository.
- **Layout.**

  ```
  README.md                       what the repository is, the plugin table, how zygo uses it
  LICENSE
  .claude-plugin/marketplace.json
  plugins/zygo/                   the client commands and the skill zygo-cli (MK§6.7)
  plugins/zygo-compact/           .claude-plugin/plugin.json, zygo/plugin.toml, zygo/plugin.wasm
  plugins/zygo-hud/
  plugins/zygo-mail/
  plugins/zygo-shaping/
  plugins/zygo-work/
  plugins/zygo-workspace/
  ```

  *(Amended 2026-12-08, design.md §4.1, §4.11: the tree has no folder `plugins/act-lite/`. act-lite is an external entry of the manifest, MK§6.2.)*

- **Manifest.** The format that zygo reads today (§15.1; `fixtures/act101-marketplace/tree/.claude-plugin/marketplace.json`): the keys `$schema`, `name`, `description`, `owner` and `plugins`. Each entry has `name`, `source`, `description` and `version`. A built plugin has the source `./plugins/<name>`. `structured-dialog` keeps the external source `{"source": "github", "repo": "act101-ai/structured-dialog"}` that the act101 manifest has today. *(Amended 2026-12-08, phase 11 nodes MP-1 to MP-5, node SP-1; `docs/work/phase11/design.md` §4.3: `act-lite` is an external entry with the source `{"source": "git-subdir", "url": "https://github.com/act101-ai/act-lite.git", "path": "plugin"}`. The two external entries have no `version`, no `ref` and no `sha`: each follows the default branch of its repository, and the description is the text of the upstream `plugin.json` at the time of the edit.)*
- **Tags.** One tag for each zygo release, with the same name: zygo `v0.6.7` gives marketplace `v0.6.7`. A prerelease tag (`v1.0.0-rc.1`) gives the same prerelease tag. The code agrees with this choice: `zygo marketplace add` takes the highest semver tag (`crates/zygo-plugins/src/marketplace.rs:134`), and the rule of D67 compares semver refs.
- **A release with no plugin change** makes no new commit. Its tag names the commit of the earlier release.
- **No GitHub release objects.** A tag is the release of the marketplace. The plugin files are in the tree; a download asset adds nothing.

### 6.2 act-lite and structured-dialog **(author, D16)**

Finding: act-lite is not built by zygo. Its plugin source is the folder `plugin/` of the public repository `act101-ai/act-lite`. That repository is its own marketplace (`act-lite-marketplace`, source `./plugin`) with its own tags (`v1.3.5` on 2026-12-07). The act101 repository holds a copy, `plugin-act-lite`, at version 1.2.9; the zygo fixture comes from that copy.

Decision:

- zygo delivers act-lite by default, so the zygo marketplace lists it. *(Replaced 2026-12-08, phase 11 nodes MP-1 to MP-5, design.md §4.1 to §4.11; this row replaces D16.)* The entry is external, of the form `git-subdir`: the repository `act101-ai/act-lite`, the folder `plugin` (PS§6.1). The zygo repository keeps no copy of act-lite: `marketplace/plugins/act-lite/`, `marketplace/act-lite.pin`, `scripts/vendor-act-lite.sh`, the fixture writer `write_fixture` and its tests are gone.
- A new act-lite version reaches a user with no zygo pull request and no zygo release: a new install and `zygo marketplace update` take the head of the default branch of act-lite, and a zygo upgrade moves the marketplace pin, which resolves each external plugin again (PS§6.2 item 2). A launch with a current store makes no git call.
- The trust of act-lite is the built-in source approval (PS§6.11): the plugin `zygo:act-lite` from the folder `plugin` of `act101-ai/act-lite` is delivered at each digest with no question. The release pin holds no digest for it. It gives no first-party rights, which stay with the pinned digest.
- `fixtures/act-lite/languages.json` stays compiled in, at the act-lite version of its record. No test compares it with a vendored tag. The release reads no act-lite repository (MK-G3).
- `structured-dialog` stays an external plugin (PS§6.1) of the repository `act101-ai/structured-dialog`. Its id becomes `zygo:structured-dialog`. Its trust rule (the source approval of PS§6.11) does not change.

### 6.3 The marketplace source and the tree **(author)**

- `marketplace/` in the zygo repository holds `README.md`, `LICENSE` and `marketplace.head.json` (the manifest with no built entry; it lists the external entries `act-lite` and `structured-dialog`). *(Amended 2026-12-08, design.md §4.11.)*
- `sh scripts/build-marketplace.sh` writes the marketplace tree to `target/marketplace/`:
  1. It runs `scripts/build-plugins.sh` (the `.wasm` builds of today).
  2. It copies `marketplace/` and each folder of `target/plugins/` to `plugins/<name>/`. *(Amended 2026-12-08: no act-lite folder is copied; act-lite is an external entry of the head.)*
  3. It writes the files of the plugin `zygo` (MK§6.7).
  4. It writes `.claude-plugin/marketplace.json`: the head, then one entry for each plugin folder, in name order. The description and the version come from each `plugin.json`.
  5. It runs the marketplace check of `zygo plugin check` on the tree. A violation stops the script.
- The tests, the CI and the release use this one script. The Python text in `release.yml:61-86` that edits the act101 manifest goes away.

### 6.4 The release flow **(author, D17)**

The chicken-and-egg: the binary of release N must pin the marketplace tag N. Only release N can make that tag, and only after it built the `.wasm` files. The digests are not known before the build, because premise PH4 is open (MK-C6). Thus no committed file can hold the pin of its own release.

Resolution: the pin is a build input of the release, not a committed file. One workflow run makes the tag and then builds with it.

The jobs of `.github/workflows/release.yml` after the change, on a push of a tag `v*`:

| Order | Job | What it does |
|---|---|---|
| 1 | `ci` | As today. |
| 2 | `marketplace` | Builds the tree, publishes it, tags it, writes the pin file. Needs `ci`. |
| 3 | `build` | Builds the six binaries with the pin file. Needs `marketplace` with result `success`. |
| 4 | `publish` | Makes the zygo release. Adds the asset `marketplace-pin.toml`. Needs `build`. |

The `marketplace` job, step by step:

1. Check that the tag equals the workspace version (the check that `build` has today, `release.yml:151-158`).
2. `sh scripts/build-marketplace.sh`.
3. `sh scripts/publish-marketplace.sh <tag>`:
   - It clones the marketplace repository with the deploy key (MK§10).
   - **The tag exists.** Its commit message must hold the trailer `Zygo-Commit: <the zygo commit of this run>`. Then the script publishes nothing and uses the tag. With another trailer it fails: the version was cut from another commit.
   - **The tag does not exist.** The script replaces the content of the clone with `target/marketplace/`. When the tree changed, it makes one commit, `zygo <tag>`, with the trailer `Zygo-Commit`. It pushes `main` with no force, then it pushes the tag.
   - It clones the tag again from GitHub and computes the pin from that clone: the commit, and the code digest of each `default_on` plugin (`render_approved`, `builtin.rs:194`). It writes `marketplace-pin.toml`.
4. Upload `marketplace-pin.toml` as the artifact `marketplace-pin`.

The `build` job downloads the artifact and sets `ZYGO_MARKETPLACE_PIN=<file>` and `ZYGO_REQUIRE_PIN=1` for `cargo build`.

Rules:

- **A failed publish stops the release.** This reverses D39 and PH§13. Reason: zygo owns the repository now, and a binary with no plugin tag for its version has no default set.
- **A second run is safe.** The tag is made one time. A later run of the same zygo commit reads the tag and builds the same pin.
- **A version is cut one time.** When a zygo tag is deleted and pushed on another commit after its marketplace tag exists, the release fails with a clear line. The fix is the next version, or an administrator deletes the marketplace tag.
- **The job holds one secret**, the deploy key. It holds no write token of the zygo repository. `ACT101_TOKEN` is not read.
- **Nothing outside zygo-owned repositories is read.** The run reads `act101-ai/zygo` and `act101-ai/zygo-marketplace` only.

### 6.5 The pin in the binary **(author, D17)**

- `crates/zygo-config/data/marketplace.toml` becomes:

  ```toml
  [[marketplace]]
  name = "zygo"
  source = "github:act101-ai/zygo-marketplace"
  default_on = ["zygo", "act-lite", "zygo-compact", "zygo-hud", "zygo-shaping", "zygo-mail", "zygo-workspace", "zygo-work"]
  ```

  It holds no `ref` and no `commit`. No script writes this file.
- **The ref** is `v<workspace version>`. The built-in layer adds it at load from the crate version. The tag rule of MK§6.1 makes this correct for each build.
- **The commit and the digests** come from the pin file. A build script of `zygo-config` reads the file that `ZYGO_MARKETPLACE_PIN` names and compiles its content in. It refuses a file whose ref is not `v<workspace version>`, whose commit is not 40 hex characters, or that lacks the digest of a `default_on` plugin that has code. *(Amended 2026-12-08, phase 11 node MP-3, design.md §4.6: a `default_on` plugin that the marketplace lists with an external source, `act-lite` (`EXTERNAL`, `crates/zygo-config/src/pin_parse.rs`), needs no block: the pin file holds none, and the pin tool writes a pin for a tree that has no act-lite folder.)* With `ZYGO_REQUIRE_PIN=1` and no file, the build fails.
- **The pin file form** is the form of `crates/zygo-plugins/data/act101-approved.toml` today, with the marketplace `zygo`: `ref`, `commit`, then one `[[approval]]` block for each plugin.
- **The readers.** `zygo_plugins::builtin::approved` (`builtin.rs:126`) and `zygo_plugin_host::first_party` (`first_party.rs:32`) read the compiled-in pin. `first_party::MARKETPLACE` becomes `zygo`.
- **A build with no pin file** (a developer build, a build from source) has the ref and no commit and no digest. The first sync records the commit of the tag, as the sync does today for a ref with no commit (`crates/zygo-plugins/src/sync.rs:581`). Each default plugin with code then needs one approval. Reason: a build that the release did not make has no proof of the plugin bytes. A person who builds from a release tag can pass the asset `marketplace-pin.toml` and get the release pin.
  - *(Note 2026-12-27, operator rule: an intrinsic plugin of zygo never needs approval.)* The plugins in the tree of the built-in marketplace `zygo` (no `origin`) are delivered at each digest with no approval, also in a build with no pin file (PS§6.11). This replaces the approval in the bullet above for these plugins. It replaces also the same statement in the risk "A developer build asks for approvals". It gives no first-party rights, which stay with the pinned digest. A build with a pin delivers these plugins from the pinned commit only (D42).
- **Tests** do not use the pin. The default-set tests use the local test marketplace `zygo-default-set` as today (`first_party.rs:19`).
- Deleted: `crates/zygo-plugins/data/act101-approved.toml`, `fixtures/act101-marketplace/`, `scripts/pin-builtin-marketplace.sh` and the `.pin` records of D29.

### 6.6 The act101 startup rule **(operator: the rule, MK-C4; author: the meaning of "installed", D19)**

Current behaviour (NP§6.1, `choose_navigation`, `crates/zygo-plugins/src/snapshot.rs:233`):

- The rule compares two plugins of the built-in marketplace: `act101:act101` and `act101:act-lite` (`NAV_PLUGINS`, `crates/zygo-plugins/src/select.rs:25`).
- When both are selected and act101 is available, act-lite is left out, with one launch line.
- The installers select one of the two: with the program `act` found, they run `zygo plugins enable act101:act101 --yes` (`scripts/install.sh:153-160`).
- Thus zygo delivers the act101 plugin today. MK-C3 forbids this.

Behaviour after the change:

- **zygo delivers no act101 plugin of its own.** The built-in marketplace has none. The installers enable none.
- **"act101 is installed"** is true for one launch when one of these holds:
  1. A user marketplace delivers a plugin with the name `act101`, with one MCP server or more in. This is the candidate and command check of NP§5.
  2. The client holds a client-own plugin with the name `act101` (a key `act101@<marketplace>` of the installed-plugins file).
- **The rule.** When act101 is installed, `zygo:act-lite` is left out of the session. The launch prints one line:
  - Case 1: `plugin zygo:act-lite: left out; <id> is the navigation plugin` (choice line A of NP§6.2, with the id of the user's plugin).
  - Case 2: `plugin zygo:act-lite: left out; act101 is installed in <client>`.
- **In each other case** act-lite is delivered as each default plugin is. The choice line B of NP§6.2 stays for case 1: act101 is selected and its command is not found.
- **Navigation** (NP§6.3). The navigation plugin of the session is `act101` in both cases, else `act-lite`. The sentence, the guard and the navigation call test do not change: they match the MCP server name (`NAV_SERVERS`, `crates/zygo-work/src/hooks.rs:254`), and a client-own act101 has a server name that ends with `act101`.
- **The match is by plugin name**, not by the marketplace name `act101`. Reason: `zygo marketplace add github:act101-ai/act101` takes the manifest name, `act101-marketplace`. `NAV_PLUGINS` becomes the act-lite id `("zygo", "act-lite")` and the plugin name `act101`.
- **The program `act` alone does not count.** With `act` on `PATH` and no act101 plugin, the session has no act101 tool. To leave act-lite out then would remove navigation.
- **The installers.** With the program `act` found, they install no act-lite program and write no plugin setting. They print: `found act: zygo leaves act-lite out when the act101 plugin is installed`. With no `act`, they install the act-lite program as today. They run no `zygo plugins enable` or `disable`: act-lite is on by default.
- **OpenCode** has no installed-plugins file (`crates/zygo-core/src/client/opencode.rs:68`). Only case 1 applies.
- **`zygo doctor`** keeps its line for a plugin that is also client-own (`crates/zygo/src/cmd/doctor.rs:602`).

Consequence of MK-C3: a new install with `act` found gets act101 navigation only when the act101 plugin is installed by act101's own means, or the user adds its marketplace.

### 6.7 The client plugin `zygo` **(author, D20)**

Finding: the binary holds one plugin today. `crates/zygo-plugins/src/embedded.rs` compiles in the plugin `zygo`: the client commands made from `VERB_SPECS`, and the skill `zygo-cli`. The snapshot writes it into each session (`snapshot.rs:446`). It holds no code. MK-C1 does not allow it.

Decision:

- The plugin `zygo` becomes a plugin of the zygo marketplace, `zygo:zygo`, on by default. Its client names do not change (`/zygo:<verb>`, the skill `zygo:zygo-cli`).
- `scripts/build-marketplace.sh` writes its files with the generator of today (`embedded::files`), run as an example program of `zygo-plugins`. The files match the verb table of the same zygo commit.
- The name `zygo` stays reserved: a plugin `zygo` of each other marketplace is refused, as today (`sync.rs:674`).
- It has no code, so it has no digest and needs no approval.
- An offline first launch has no `/zygo:` commands. The line `plugins missing (offline): <names>` names the plugin (PH§6.9).

This slice is apart from the others (MK§9, MK-8). The operator can drop it by a row that states that MK-C1 does not cover a plugin with no code.

### 6.8 The upgrade path **(author, D18)**

An install of zygo 0.6.6 or older holds legacy ids in five places. The rule for each:

| Place | Rule |
|---|---|
| User config: `[plugins] enable`, `disable`, `output_style`; `[profile.<n>] plugins`, `output_style`; loadout panes | Rewritten one time (below). Read through the alias also. |
| Team config, repository `.zygo.toml`, launch flags, session overrides | Not written by zygo. Read through the alias. |
| `~/.local/share/zygo/approvals.toml` | For each row of a legacy id, one twin row with the marketplace `zygo` is added. The old row stays. |
| Plugin store `<data>/plugins/act101/`, marketplace cache | Not moved. The first sync fetches `zygo`; the full sync removes the folders of a marketplace that left the config, as today (`prune_unconfigured`, `sync.rs:359`). |
| Plugin data `<data>/plugin-data/<name>/`, usage store, session files | No change. Plugin data is by plugin name (D62). Old usage rows keep their text. |

- **The alias.** Each config reader that parses a plugin id or a style name reads a legacy id as `zygo:<p>`. The list of moved plugins is one constant. The alias has no end date; its cost is one table. `zygo config check` prints one warning for each legacy id, with the new id.
- **The alias takes the eight names** also when the user has a marketplace named `act101`. That marketplace keeps each other plugin, `act101:act101` first of all.
- **The one-time rewrite.** One function, `zygo_plugins::migrate`, runs before the config load of each zygo command that writes or launches. It holds the user config lock (`edit_user_config`). It changes each legacy id in the user config with `toml_edit`, so comments stay. It adds the twin approval rows. A run with nothing to change writes nothing. A failure prints one warning; the alias still gives the correct selection.
- **A source approval** of `act101:structured-dialog` gets its twin row with the same `source` URL. The default style has no new question.
- **The user's `act101` marketplace.** After the change, no built-in marketplace has the name `act101`. An entry `[[marketplace]] name = "act101"` of the user config is a user marketplace like each other.
  - An entry with `source` (the form that `zygo marketplace update act101` wrote, `marketplace.rs:647`) works with no change.
  - An entry with no `source` was a ref change of the old built-in entry. The rewrite adds `source = "github:act101-ai/act101"`.
  - **A selected `act101:act101` with no user entry** (the state that the installers made): the rewrite adds the entry `name = "act101"`, `source = "github:act101-ai/act101"`, with the last built-in pin, `ref = "v2.9.13"` and its commit. The user keeps the act101 plugin and its approval row. zygo adds no such entry on a new install (MK-C3): the rewrite keeps a choice that the user's config holds.
  - A user entry never gets the built-in pre-approvals: `select.rs:151` gives them to the built-in layer only.
- **The first launch after the upgrade** syncs the marketplace `zygo` inside the sync bound of today. With no network it runs the core only, with the line of PH§6.9. The next launch with a network delivers the set.
- **A downgrade** to an older zygo finds its old approval rows. Its config ids were rewritten; the user runs `zygo plugins enable` again for a non-default plugin. This is accepted.

### 6.9 Owners of state

| State | Owner |
|---|---|
| The marketplace repository, its commits and tags | the `marketplace` job of the zygo release |
| `marketplace/` (README, licence, manifest head) | pull requests of the zygo repository |
| The pin file | the `marketplace` job; an input of `build`; an asset of the release |
| The user config and the approvals file | zygo commands; the rewrite of MK§6.8 one time |

### 6.10 Flows and hostile input

- **Normal path.** A tag push; `marketplace` publishes and tags; `build` compiles the pin in; `publish` makes the release. A user updates; the first launch syncs `zygo` at the pinned commit; each default plugin matches its digest.
- **A failure partway.** `marketplace` pushed `main` and failed before the tag: the next run finds no tag, finds the tree unchanged, makes no commit and pushes the tag. `build` failed after the tag: the next run uses the tag.
- **Two actors.** Two release runs push the same tag: the second push is refused, and that run reads the tag of the first and checks its trailer.
- **A moved tag.** The binary holds the commit. A tag that moved gives the line of today, `tag <ref> moved` (`sync.rs:598`), and the pinned commit is used. The tag rule of MK§10 refuses the move at GitHub.
- **A changed plugin at the pinned commit** cannot occur for a plugin of the tree: the commit names the content. *(Amended 2026-12-08, design.md §4.5, §4.6: an external entry follows its source, so its bytes are those of the source at the fetch. A new install, `zygo marketplace update` and a zygo upgrade fetch the head of the default branch of act-lite; the built-in source approval covers each digest of `zygo:act-lite`.)*
- **A plugin named like a moved plugin in another marketplace** is not first-party: the identity is the marketplace `zygo` and the pinned digest (`first_party.rs:51`).

## 7. Alternatives rejected

- **Keep the pin as committed files, written after the release.** A person or a bot must open a pin change after each release. The committed pin is one release old. This is the manual step that the operator rejected.
- **Commit the digests before the tag, checked by CI.** The digests of the developer machine must equal those of the release runner. Premise PH4 is open, so a release could fail on a digest that no code change caused.
- **Publish on each merge to `main`.** Each plugin change then needs a second pull request for the pin. The tag would no longer name a zygo release.
- **act-lite as an external source in the manifest.** The plugin is in the folder `plugin/` of its repository. zygo accepted only a plugin at the repository root (PS§6.3 item 4) and no `git-subdir` form (PS§6.1). *(Reversed 2026-12-08, phase 11 design.md §4.3, §4.12: zygo accepts the form `git-subdir`, and act-lite is an external entry; the vendored copy is gone.)*
- **Read act-lite at release time.** The release would read a repository outside MK-G3, and a release could change act-lite with no review.
- **A second built-in marketplace for act-lite.** It adds a second pin and a second sync at each launch, for one plugin.
- **Keep the name `act101` for the new repository.** The ids would stay, but a user's own act101 marketplace would collide with the built-in name (MK-G5).
- **Move the store entries at the upgrade.** The delivery check compares the stored source with the configured source (`doctor.rs:590`), so a moved entry is not delivered. One sync is simpler and correct.
- **Rewrite only, with no alias.** Team config and repository files are not zygo's to write; their legacy ids would select nothing.
- **Count the program `act` as "installed".** A session with `act` and no act101 plugin would lose navigation.

## 8. Premises

| Id | Premise | Check | Outcome when false |
|---|---|---|---|
| MK-P1 | A deploy key with write access can push `main` and a new tag to the marketplace repository while the tag rule refuses a tag move. | The prerelease run of MK§10 item 6. | The rule gets the deploy key as a bypass actor for creation only, or the job uses a GitHub App token. |
| MK-P2 | Claude Code loads a client-own plugin in a session that zygo starts with its session plugin folder. | The line of `zygo doctor` (`doctor.rs:602`) says so; `scripts/premises/live-doctor.sh` is the live check. | Case 2 of MK§6.6 is removed; only case 1 stays. |
| MK-P3 | The manifest name `zygo` is accepted by Claude Code as a marketplace name. | `claude plugin marketplace add` on the tree of `target/marketplace/` (a local path). | The manifest name becomes `zygo-marketplace`; the zygo config name stays `zygo`. |

## 9. Changes by file, as vertical slices

Sizes are in 🥟 (`docs/sizing.md`). The total is 36 🥟.

**MK-1 The marketplace source and the tree script (5 🥟).**

- New: `marketplace/README.md`, `marketplace/LICENSE`, `marketplace/marketplace.head.json`, `marketplace/plugins/act-lite/`, `marketplace/act-lite.pin`.
- New: `scripts/build-marketplace.sh`, `scripts/vendor-act-lite.sh`, `scripts/test-build-marketplace.sh`.
- Change: `crates/zygo-plugins/examples/pin_digests.rs` (the command `fixture` serves the vendor script; `render` serves the pin file).
- Change: `scripts/ci/scope.py` and `scope_test.py` (`marketplace/` and the two scripts are inputs of the unit `zygo-plugins`; the row `fixtures/act101-marketplace` goes).
- Test: the tree passes the marketplace check; the manifest lists each plugin folder; the act-lite tag equals `fixtures/act-lite/languages.json`.

**MK-2 The built-in marketplace is `zygo`, pinned by a build input (8 🥟).**

- Change: `crates/zygo-config/data/marketplace.toml` (MK§6.5); new `crates/zygo-config/build.rs`; `crates/zygo-config/src/layers.rs` (the ref from the version; the pin; the D67 rule reads the new name with no code change).
- Change: `crates/zygo-plugins/src/builtin.rs` (`approved` reads the compiled-in pin; the pin text writer names `zygo`), `crates/zygo-plugin-host/src/first_party.rs` (`MARKETPLACE`, the pin source), `crates/zygo-plugins/src/select.rs` (`DEFAULT_STYLE_PLUGIN`, the comments), `crates/zygo-plugin-host/src/rights.rs:103` (the text `zygo:zygo-work only`).
- Delete: `crates/zygo-plugins/data/act101-approved.toml`, `fixtures/act101-marketplace/`, `scripts/pin-builtin-marketplace.sh`.
- Tests: `crates/zygo-plugins/tests/builtin.rs` is written again (the pin file parse and its refusals; no hardcoded tag). Each test that names `act101:<moved plugin>` or the fixture path takes the new id; the tests that read the act-lite fixture folder read `marketplace/plugins/act-lite/`. The files are those of the `act101` count in `crates/*/tests` (the largest: `zygo-plugins/tests/snapshot.rs`, `source_approval.rs`, `zygo-launch/tests/plugin_delivery_store.rs`, `zygo-config/tests/config_layers.rs`).
- Change: `scripts/accept/PS-3.sh`, `scripts/premises/run-PH1.sh`, `run-PH5.sh` (the names).
- Test: the precedence of the pin (a file, no file, `ZYGO_REQUIRE_PIN`); a user entry `zygo` cannot change the built-in source.

**MK-3 The alias and the one-time rewrite (5 🥟).**

- New: `crates/zygo-plugins/src/migrate.rs`; the constant of the moved plugins in `zygo-config` (the lowest crate that parses an id).
- Change: `crates/zygo-config/src/style_name.rs`, the id readers of `schema.rs` and `profile.rs`, `crates/zygo-config/src/check.rs` (the warning), `crates/zygo/src/main.rs` or the command entry (the call).
- Tests (MK§11).

**MK-4 The act101 startup rule (5 🥟).**

- Change: `crates/zygo-plugins/src/select.rs:25` (`NAV_PLUGINS`), `crates/zygo-plugins/src/snapshot.rs:233` (`choose_navigation`: the match by name, the client-own case, the lines), `crates/zygo-launch/src/adapter.rs:154` (the navigation plugin with a client-own act101), `crates/zygo-launch/src/launcher.rs:852`.
- Change: `scripts/install.sh`, `scripts/install.ps1`, `scripts/test-install.sh`, `scripts/test-install.ps1`, `scripts/accept/NP-1.sh`, `scripts/premises/live-doctor.sh`.
- Change: `docs/install.md` (the table of line 41), `README.md:91`, `README.md:124`.
- Tests: the table of MK§6.6, for the two clients; no test needs the program `act` (NP-C4).

**MK-5 The release flow (5 🥟).**

- New: `scripts/publish-marketplace.sh`, `scripts/test-publish-marketplace.sh` (a local bare repository in place of GitHub).
- Change: `.github/workflows/release.yml` (the job `plugins` becomes `marketplace`; `build` needs its success and takes the pin; `publish` counts 7 files and adds the asset).
- Change: `scripts/ci/workflow_test.py:475-561` (the job order, the one secret, no `ACT101_TOKEN`, the pin environment of `build`).
- Tests: the tag exists with the same trailer; with another trailer; no tag; an unchanged tree.

**MK-6 The first publish (1 🥟; waits on the operator).**

- The operator actions of MK§10. Then one prerelease tag proves MK-P1 on the real repository.

**MK-7 Specs and docs (2 🥟).**

- `docs/specs/2026-11-18-zygo-design.md`: dated notes at §15.1, §15.3, §15.5, §15.7 and §15.9 (the name, the pin, the client plugin).
- `docs/specs/2026-12-01-plugin-sources-design.md` (the default style plugin id) and `docs/specs/2026-12-01-navigation-plugin-choice-design.md` (NP§5, NP§6.1, NP§6.5): one change row each.
- `docs/specs/2026-12-03-plugin-host-design.md`: the change row of this commit.
- `CLAUDE.md` (the `fixtures/` line, the pin script), `docs/premises.md` (MK-P1 to MK-P3), `docs/live-checks.md`.
- `docs/work/phase7/graph.md`: HB-3 is dropped; the nodes of this design are added (D21).

**MK-8 The client plugin `zygo` leaves the binary (5 🥟; risk: the operator can drop it, D20).**

- Change: `crates/zygo-plugins/src/embedded.rs` (the generator stays; the snapshot no longer writes it), `snapshot.rs:162` and `:446`, `sync.rs:674` and `:840` (the name is free for the marketplace `zygo`), `crates/zygo-launch/src/client/opencode/mod.rs:418`.
- New: an example program that writes the files, called by `scripts/build-marketplace.sh`.
- Tests: `crates/zygo-plugins/tests/embedded_golden.rs`, `crates/zygo/tests/slash_parity.rs` read the tree of `target/marketplace/`.

Order: MK-1, then MK-2 and MK-5; MK-3, MK-4 and MK-8 after MK-2; MK-6 after MK-5; MK-7 last.

## 10. Operator actions outside the repository

1. Create the public repository `act101-ai/zygo-marketplace`, empty, default branch `main`. The first release run writes each file.
2. Make one SSH key pair. Add the public key to `act101-ai/zygo-marketplace` as a deploy key with write access, title `zygo-release`.
3. Add the private key to `act101-ai/zygo` as the Actions secret `ZYGO_MARKETPLACE_DEPLOY_KEY`.
4. Add a tag ruleset to `act101-ai/zygo-marketplace` for `v*`: restrict updates and deletions. Repository administrators are the bypass actors.
5. Add a branch ruleset for `main` there: block force pushes and deletion.
6. After MK-5 merges, push one prerelease tag of zygo (for example `v0.6.7-rc.1`). Read the result: the marketplace tag, the asset `marketplace-pin.toml`, the six binaries (MK-P1).
7. After the first release with this flow, delete the Actions secret `ACT101_TOKEN` of `act101-ai/zygo`, and revoke its token.
8. Optional: close the open pull requests `zygo-plugins-v*` of `act101-ai/act101`.

No action is necessary in the act101 repository.

## 11. Acceptance

The upgrade tests (MK-3), each from a fixture of a 0.6.6 install:

1. A user config with `enable = ["act101:zygo-loop"]` and `disable = ["act101:zygo-mail"]`: after one command, the file holds the `zygo:` ids, with its comments; the selection is the same set of plugin names.
2. A profile map and an `output_style` with legacy ids: the same.
3. A team config and a repository file with legacy ids: not written; the selection reads them through the alias; `zygo config check` prints one warning for each.
4. An approvals file with a version row of `act101:act-lite` and a source row of `act101:structured-dialog`: the twin rows exist; the default style is delivered with no question.
5. A user entry `[[marketplace]] name = "act101"` with a source and an enabled `act101:act101`: the entry is not changed; `act101:act101` is delivered after its approval row; no built-in pre-approval applies to it.
6. An enabled `act101:act101` with no user entry: the entry of MK§6.8 is written one time; a second run writes nothing.
7. A user entry `act101` with a ref and no source: the source is added.
8. A second run of the rewrite changes no file (the file times and bytes stay).
9. Two commands at the same moment: one rewrite, no lost line (the lock).
10. A store with only `act101` entries and no network: the launch runs the core, prints `plugins missing (offline): <names>`, and removes no file.
11. The resolved selection reaches its consumers: the launch delivery, `zygo plugins list` and `zygo doctor` show `zygo:` ids for a legacy config.

The other acceptance items:

12. `sh scripts/build-marketplace.sh` gives a tree that `zygo plugin check` accepts (MK-1).
13. A build with a pin file pre-approves each default plugin of that tree; a build with no file pre-approves none and still syncs by the ref (MK-2).
14. `rg -n 'act101-ai/act101' .github scripts crates` finds only the legacy entry constant of MK§6.8 and its tests (MK-2, MK-5).
15. The table of MK§6.6 for Claude Code and OpenCode (MK-4).
16. The workflow tests of MK-5; no job reads `ACT101_TOKEN`.
17. The prerelease run of MK§10 item 6 (MK-6).

## 12. Risks

- **A developer build asks for approvals.** It has no pin file (MK§6.5). The tests do not depend on it.
- **The first release in this flow.** A defect in the `marketplace` job stops a release. The prerelease run of MK§10 item 6 finds it first.
- **The act101 choice of existing users.** The rewrite adds a user marketplace entry with the old pin (MK§6.8). That pin gets no later update from zygo; the user runs `zygo marketplace update act101`.
- **A new install with `act`.** It has no act101 plugin from zygo (MK-C3). act-lite is delivered until act101 is installed; its program is not installed, so the launch prints the missing-command line of §15.3.
- **The `main` branch of act-lite is a root of trust** *(2026-12-08, design.md §4.6)*. Each zygo user receives the head of `main` of `act101-ai/act-lite` with no question (the built-in source approval). The review of an act-lite change in a zygo pull request goes away. The limits: a branch ruleset for `main` (no force push, no deletion), one CI step in act-lite that runs `zygo plugin check plugin`, and the rule that `main` holds a `plugin.json` version only when that release exists.
- **act-lite cannot be read or fails the check at a pin move** *(2026-12-08, design.md §4.9)*. The launch prints `plugins: partial` and goes on, with the earlier external copy when the store holds one, else with no act-lite (`zygo plugins list` shows `zygo:act-lite (not synced)`); the next launch tries again. A store that holds only the vendored copy of an older zygo gets the approval lines of PS§6.11 until the next launch that reads act-lite replaces it. With no network the store is not changed (`plugins: offline`).
- **Deploy key loss.** The key can write the marketplace. The tag rule and the pinned commit limit the harm: a released binary reads only its pinned commit.

## Changes

| Date | Rows | Change |
|---|---|---|
| 2026-12-07 | D15 to D22 (proposed) | First version of this design. |
| 2026-12-07 | D15 to D22 (approved); D23 to D31 | Approved. Dated notes in the base specs (§15.1, §15.3, §15.5, §15.7, §15.9), PS, NP and PH. Premises MK-P1 to MK-P3 recorded in `docs/premises.md`; the pin module is `zygo_config::marketplace_pin` (D24). |
| 2026-12-08 | MK§4, MK§5, MK§6.1 (Layout, Manifest), MK§6.2, MK§6.3, MK§6.5, MK§6.9, MK§6.10, MK§7, MK§12 | Phase 11 nodes MP-1 to MP-5 (design.md §4) and node SP-1: act-lite is an external `git-subdir` entry of `act101-ai/act-lite` (folder `plugin`) in place of a vendored copy; the built-in source approval delivers it; a moved marketplace pin resolves each external plugin again; the pin check needs no act-lite block. This replaces D16 (MK§6.2). |
| 2026-12-09 | MK§6.2 | Backlog remediation, node C5. Note: phase 11 node MP-5 removed the act-lite copy `marketplace/plugins/act-lite/`, its pin `marketplace/act-lite.pin` and the script `scripts/vendor-act-lite.sh`. The text of the earlier rows stays. |
| 2026-12-21 | MK§6.1 (Tags), MK§6.4, MK§6.5, MK§6.10 | Portable agent capabilities D12 & D40: distinguish semantic-version compatibility minimum policy (`v<version>`: inclusive minimum, same major, including major zero) from resolved tag/commit/digest evidence. Independent marketplace-only updates publish under immutable `marketplace-v*` tags (`scripts/publish-marketplace.sh --marketplace-only`) without binary release, binary-tag collision, or zygo CI. Under D40, `first_party::is_first_party` keeps compiled-in `marketplace_pin::builtin()` (+ `LEGACY`) digests for privileged host rights (`SESSION_FILES`, `WORK_UNITS`, `IDLE`, `hook_owner`); changed digests of `zygo-workspace`, `zygo-work`, or `zygo-mail` do not acquire those rights without a zygo release. |
| 2026-12-27 | MK§6.4, MK§6.5, MK§6.10 | Portable agent capabilities D42: the tree of the built-in marketplace `zygo` is exactly the commit that the binary pins; D12 does not apply to it (it applies to its external entries). Its plugins need no approval. A launch of a build with a pin does not deliver a copy from another commit. A marketplace-only publication thus changes the tree for no released binary. D40 does not change. |
