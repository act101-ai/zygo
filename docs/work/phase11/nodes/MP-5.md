# MP-5 — The zygo marketplace tree lists act-lite as an external entry of `act101-ai/act-lite`, and the zygo repository holds no act-lite copy

**Spec:** design.md §4.1, §4.3, §4.7, §4.8, §4.11; `docs/specs/2026-12-07-zygo-marketplace-design.md` MK§6.1, MK§6.2, MK§6.3
**Files:** `marketplace/marketplace.head.json`, `marketplace/plugins/act-lite/` (deleted), `marketplace/act-lite.pin` (deleted), `marketplace/README.md`, `scripts/build-marketplace.sh`, `scripts/test-build-marketplace.sh`, `scripts/ci/scope.py`, `scripts/ci/scope_test.py`, `.github/workflows/release.yml` (the comment of the job `marketplace`), `CLAUDE.md` (the marketplace and fixtures bullets)
**Consumes:** `zygo_plugins::check::ExternalSource` (MP-1), `zygo_plugins::snapshot::approval_of` (MP-2), `zygo_config::marketplace_pin::pinned_names` (MP-3), `zygo_core::session_dir::SessionDir::plugin_set` (ST-1)
**Produces:** —
**Seams:** `sh scripts/build-marketplace.sh` (the tree in `target/marketplace/`); `zygo plugin check <tree>`; `pin_digests render <tree> <ref> <commit>`
**Acceptance:** `sh scripts/test-build-marketplace.sh` → `test-build-marketplace: all passed`, with cases that show: (1) the tree has no folder `plugins/act-lite`, and `zygo plugin check` accepts the tree; (2) the manifest has the entry `act-lite` with the source `{"source": "git-subdir", "url": "https://github.com/act101-ai/act-lite.git", "path": "plugin"}` and the entry `structured-dialog` with its `github` source; (3) the plugin folders of the tree are the manifest entries that have a relative source, and no other; (4) each external entry has a description, and none has a `version`, a `ref` or a `sha`; (5) `pin_digests render` on the tree exits 0 and writes one block for each built plugin with code and no block for act-lite; (6) a folder `act-lite` among the built plugins makes the build fail and leaves no tree
**Premises:** the upstream descriptions, read from `plugin/.claude-plugin/plugin.json` of `act101-ai/act-lite` and `.claude-plugin/plugin.json` of `act101-ai/structured-dialog` on their default branches (public; read-only). Readable → write each text as it is; not readable → write the texts of this contract (read 2026-12-08, below).

**The defect: act-lite reaches users only through a zygo pull request and a zygo release (backlog line "Marketplacing"; D16 of `docs/work/phase7/decisions.md`).** The zygo repository holds a copy of the act-lite plugin at one tag (`marketplace/plugins/act-lite/`, `marketplace/act-lite.pin`: `v1.3.11`). `scripts/build-marketplace.sh` needs the copy and puts it in the tree (`build-marketplace.sh:42-49`). A new act-lite version needs a run of the vendor script, a pull request and a zygo release (D32 did this for `v1.3.9`).

Required:

- `marketplace/marketplace.head.json` lists `act-lite` with the source of design.md §4.3: no `version`, no `ref`, no `sha`.
- `marketplace/plugins/act-lite/` and `marketplace/act-lite.pin` are deleted. `scripts/build-marketplace.sh` needs neither and copies no act-lite folder. The rule that a built plugin folder cannot have a name that the head lists stays (`build-marketplace.sh:68-72`); the rule for the name `act-lite` (`build-marketplace.sh:53`) is that general rule now.
- `scripts/test-build-marketplace.sh`: the check that the tag of `act-lite.pin` equals `act_lite` of `fixtures/act-lite/languages.json` (case 3, lines 69-76) goes. The pin case (3b) no longer counts 7 blocks: it compares the block names with the built plugins that have code.
- `crates/zygo-config/data/marketplace.toml` does not change: act-lite stays in `default_on`.
- `marketplace/README.md`: the row of `act-lite` says that it is an external entry of `act101-ai/act-lite`. `CLAUDE.md`: the line `marketplace/` names no act-lite copy and no vendor script. The comment of the job `marketplace` in `.github/workflows/release.yml:23` names no act-lite copy. The job steps do not change.
- `scripts/ci/scope.py` and `scripts/ci/scope_test.py`: the comment and the test list that name the copy and its pin (`scope.py:207`, `scope_test.py:1374-1377`) name the files that exist.

**Backlog line "MK-1 (2026-12-07)": the description and the version of the entry `structured-dialog` are unchecked.** `marketplace/marketplace.head.json` holds a description that the implementer of MK-1 wrote, and no `version`. Required, by design.md §4.3: an external entry with no `sha` has no `version`, because the sync refuses a source whose `plugin.json` version differs from the entry version (`crates/zygo-plugins/src/sync.rs:898-902`), so a `version` would stop each newer upstream version. The description of each external entry is the upstream `plugin.json` description at the time of this node. No later check compares the texts: the release reads no repository outside zygo's own (MK-G3). Case 4 of the Acceptance holds the rule for `version`.

The texts read on 2026-12-08:

- act-lite (`v1.3.11`): "AST-aware code queries, code-health and dependency analysis for AI agents across 43 languages: skeletons, symbols, repository outlines, definitions, references and callers; structural patterns, hotspots and duplicated code; and file dependency graphs, cycles, coupling and impact, over MCP."
- structured-dialog (`v0.1.1`): "An output style for low-cost dialog between an operator and an agent: conclusion first, playback of what changed, visible open issues, one question with a default, causal order."

**Not changed by this node.** The installers (`scripts/install.sh`, `scripts/install.ps1`) still install the act-lite program with act-lite's own installer. `fixtures/act-lite/` stays. `scripts/accept/MK-1.sh` and `scripts/accept/MK-2.sh` are the records of closed nodes; no CI job runs them.

**For the release node.** The first marketplace tag with the external entry proves the flow on the real repositories: after the tag, one launch of the new binary on a store of the release before it must deliver `zygo:act-lite` with an `origin` and no question. A prerelease tag can show this before v0.9.1, as MK§10 item 6 did for the first publish.
