# RL-1 — The workspace builds as version 0.9.1, and the global backlog holds no line that phase 11 closed

**Spec:** design.md §3.14; `CLAUDE.md` "Releases" (an odd patch number is a release of the project's own changes)
**Files:** `Cargo.toml`, `Cargo.lock`, `docs/backlog.md`
**Consumes:** —
**Produces:** —
**Seams:** `cargo metadata` of the workspace; the text of `docs/backlog.md`
**Acceptance:** `cargo metadata --locked --no-deps --format-version 1 | jq -e 'all(.packages[]; .version == "0.9.1")'` → prints `true` and exits 0 (`--locked` fails when `Cargo.lock` does not agree with `Cargo.toml`)

**Version.** The workspace version is `0.8.5` (`Cargo.toml:23`, `[workspace.package]`). Each member takes it with `version.workspace = true` (each `crates/*/Cargo.toml` and `tools/test-edits/Cargo.toml`), so `cargo metadata` gives one version, `0.8.5`, for all packages. The bump to 0.8.5 (commit `3f039a0b`) changed `Cargo.toml` and `Cargo.lock` only. No other tracked file outside `docs/work/` holds `0.8.5`: `plugins/` has its own workspace with no shared version, and no doc, fixture or script names the release version. The release workflow compares the tag with this value (`.github/workflows/release.yml`, step "Tag matches the crate version", in the `marketplace` job).

Required behaviour: `Cargo.toml:23` is `version = "0.9.1"`, and `Cargo.lock` holds `0.9.1` for each workspace member and no other change. No other file changes for the version.

**Backlog.** `docs/backlog.md` loses each line that a phase 11 node closed and each line that phase 11 dropped: the lines listed in the `docs/work/phase11/decisions.md` rows named "closed by" (the lead gives the final list at execution). A line that a node closed only in part stays, with the open part. No other line changes.

**Depends:** all other phase 11 nodes.

RL-1 deletes from `docs/backlog.md` each line that a `DONE` node of phase 11 closed, as that node's contract names it.

D102: RL-1 also depends on AL-1, the act-lite plugin check.
