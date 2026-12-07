# QH-7 — The `zygo doctor` preview shows the quota block

**Size:** 2 🥟
**Spec:** quota HUD design Q§5.7 (preview, verb, config check), Q§6 (row "Preview"), Q§9 (`zygo-hooks --lib` item); D13; SL§10
**Files:** `crates/zygo-hooks/src/statusline/preview.rs` (`sample()`, its tests), `scripts/accept/QH-7.sh` (new); a golden or expected text of the preview in `crates/zygo/tests/` only if one holds the sample's line 1
**Consumes:** `Quota` (QH-5), `HudData.quota` (QH-5), `quota` (QH-6), `quota.reset` (QH-6)
**Produces:** `sample()` holds `quota: Some(Quota { left: 60, resets_at: Some(now + 2 d 4 h) })` and a status with `main_provider_kind: Some(ProviderKind::Claude)`; the preview line 1 shows `7d ▰▰▰▱▱ 60% left · resets in 2d04h` in place of the spend; the doctor output lists `spend` as not shown in the sample
**Seams:** `sample()` and the preview lines (pure; no clock, no file, no environment).
**Acceptance:** `sh scripts/accept/QH-7.sh` → exit 0; the script runs `sh scripts/build-plugins.sh zygo-hud` and `cargo test --locked -p zygo-hooks --lib preview_`; the call must run one test or more. `preview_sample_gives_each_segment_content` gives content to each segment of the layout but `spend` (cleared by the quota, D13) and `stale` (as today), and a test checks the quota part of line 1.
**Premises:** `zygo statusline` needs no change: its `not shown:` line and its color form read the declarations (Q§5.7). The sample keeps `stale: false` and `outcome: Suspended`.
**Corrections to Q§6:** none; `sample()` is `crates/zygo-hooks/src/statusline/preview.rs:14` as cited. The sample's doc comment ("Each segment of line 1 … has content") gets the `spend` exception.
