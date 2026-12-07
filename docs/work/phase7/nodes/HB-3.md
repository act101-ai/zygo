# HB-3 — The built-in act101 pin holds the digest of the fixed `zygo-work` plugin

**Size:** 1 🥟 (waits on the operator)
**Capability:** judgment (an outward-facing step: another repository, a tag)
**Spec:** design.md §4; D3, D10; PH§6.10 steps 1 to 4 (`docs/specs/2026-12-03-plugin-host-design.md:246`); `.github/workflows/release.yml:21-29`
**Files:** `crates/zygo-plugins/data/act101-approved.toml`, `crates/zygo-config/data/marketplace.toml`, `fixtures/act101-marketplace/`, `scripts/accept/HB-3.sh` (new)
**Consumes:** —
**Produces:** the `[[approval]]` row `marketplace = "act101"`, `plugin = "zygo-work"`, `digest = <sha256 of the HB-2 build>` and the marketplace pin `ref`/`commit` of the new act101 tag, as written by `sh scripts/pin-builtin-marketplace.sh <tag>`.
**Seams:** `scripts/pin-builtin-marketplace.sh` (`<tag>` and `--check`); the compiled-in approvals of `crates/zygo-plugins/src/builtin.rs`.
**Acceptance:** `sh scripts/accept/HB-3.sh` → exit 0; the script runs `sh scripts/pin-builtin-marketplace.sh --check` and `cargo test --locked -p zygo-plugins --test builtin` (1 test or more), then builds `zygo-work` in the checkout (`sh scripts/build-plugins.sh zygo-work`) and checks that the pinned `zygo-work` digest equals the digest of that build; it deletes `plugins/target/` at the end.
**Premises:** the act101 change and tag exist: they do not → the node first adds one `open` row for the operator: "Publish the `zygo-work` build of HB-2 to act101 and tag it: by a run of the release `plugins` job before v0.6.7 (it runs only on a `v*` tag, `release.yml:4`), or by a change opened by hand; reply with the act101 tag." The node waits; no other node waits on it except HB-12. The operator gives a tag → run the pin script with it and the Acceptance. The operator decides that the pin ships after v0.6.7 → a replacing row for the HB-12 dependency (the node is `DROPPED` with that row as evidence, and the item 3 fix ships in the plugin at the next pin). The pin script also moves the other first-party digests when act101 holds newer builds: each digest that changes other than `zygo-work` → record it in the Log; the Acceptance still decides.
