# MK-7 — The specs, the premises table and CLAUDE.md describe the zygo marketplace

**Size:** 2 🥟
**Capability:** implementation
**Spec:** MK§9 slice MK-7 (`docs/specs/2026-12-07-zygo-marketplace-design.md`); D15 to D21
**Files:** `docs/specs/2026-11-18-zygo-design.md` (dated notes at §15.1, §15.3, §15.5, §15.7, §15.9), `docs/specs/2026-12-01-plugin-sources-design.md`, `docs/specs/2026-12-01-navigation-plugin-choice-design.md` (NP§5, NP§6.1, NP§6.5), `docs/specs/2026-12-03-plugin-host-design.md` (one change row each), `docs/specs/2026-12-07-zygo-marketplace-design.md` (status: approved, D15 to D22), `CLAUDE.md` (the `fixtures/` line, the pin script, the `marketplace/` folder), `docs/premises.md` (rows MK-P1 to MK-P3), `docs/live-checks.md`; `scripts/accept/MK-7.sh` (new). Not `docs/work/phase7/graph.md`: the graph change of MK§9 slice MK-7 is done at planning (format §1: a node branch changes no graph file).
**Consumes:** `fixtures/zygo-marketplace/MK-P3.json` (MK-1), `fixtures/zygo-marketplace/MK-P2.json` (MK-4), `fixtures/zygo-marketplace/MK-P1.json` (MK-6): the premise records
**Produces:** a `docs/premises.md` row for each of MK-P1, MK-P2 and MK-P3 with its record; a dated amendment with its ledger row id in each spec section that MK§9 slice MK-7 names.
**Seams:** `scripts/check-premises.sh`; the conformance test of `zygo-core`.
**Acceptance:** `sh scripts/accept/MK-7.sh` → exit 0; the script runs `sh scripts/check-premises.sh`, `cargo test --locked -p zygo-core --test conformance` and `cargo test --locked -p zygo-scan --test forbidden_content`, then `rg -n 'pin-builtin-marketplace|act101-approved|fixtures/act101-marketplace' CLAUDE.md docs/premises.md docs/live-checks.md` must find nothing. Each test takes at most 10 seconds.
**Premises:** `scripts/check-premises.sh` needs a row and a record for a premise that a node recorded as "not run": it accepts a row with the result "not run" → as written; it refuses → the row states "open" with the reason, as the premises table does for PH4, and the Log names it.
