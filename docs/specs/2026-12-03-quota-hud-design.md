# zygo: seven-day quota HUD (P6-6) — design

**Status:** proposed 2026-12-03 (D1)
**Date:** 2026-12-03
**Ledger:** `docs/work/quota-hud/decisions.md` (rows `D<n>`)
**Frame:** the Phase 6 design `docs/specs/2026-12-03-phase-6-design.md` (`P6§n`): P6§7 and the decision P6-D7. This document expands P6§7 and replaces it as the authority for P6-6.
**Base specs:** `docs/specs/2026-11-21-statusline-hud-design.md` (`H§n`), `docs/specs/2026-11-30-status-line-design.md` (`SL§n`), `docs/specs/2026-12-03-auth-providers-design.md` (`A§n`), `docs/specs/2026-11-25-client-model-design.md` (`K§n`). `Q§n` is a section of this document; `PQn` are its premises.

Each decision cites its ledger row. Rows `By operator` are the operator's decisions; rows `By author` are recommendations for the gate. Code references are `file:line` at commit `5c2f1ef6` (`design/auth-providers`, 2026-12-03).

This document does not plan work nodes. A later planning step adds them to `docs/work/phase6/graph.md`.

---

## 1. Intent

A Claude subscription has a seven-day quota. Today the operator cannot see how much of it is left without leaving the session. A long execute run can then stop part way when the quota ends.

The quota HUD adds one gauge to line 1 of the status line. The gauge shows the share of the seven-day quota that is left, and the time to the next reset. The operator reads it before a long run and decides if the run fits.

Claude Code already gives the data. Its status-line payload (the JSON object on the hook's stdin) holds `rate_limits.seven_day.used_percentage` and `rate_limits.seven_day.resets_at`. zygo only draws it.

## 2. Goals

- **Q-G1.** In a Claude Code session in login mode, line 1 shows the seven-day quota that is left: `7d ▰▰▰▱▱ 60% left · resets in 2d04h`.
- **Q-G2.** The bar drains: a full bar is a fresh quota (D2).
- **Q-G3.** The bar has three color levels by the quota that is left: green, yellow, red (D3). The operator can change each color.
- **Q-G4.** In a narrow pane the reset countdown goes first. The percentage stays, with the word `left`.
- **Q-G5.** The gauge is absent outside login mode, and when the percentage is absent or not valid.
- **Q-G6.** The gauge refreshes with each regular HUD input. zygo adds no request and no file for it.

## 3. Non-goals

- Polling, a local token estimate or any other source of quota data (P6§7).
- Quota enforcement: zygo never stops or slows a request because of the quota (P6§7).
- The five-hour window (`rate_limits.five_hour`). P6§7 names only the seven-day window.
- The quota in `zygo status`. That verb gets no client payload, so it has no quota data.
- The quota for a `codex` or `grok` login (A§5.6, A§5.6a). Those clients send no such payload.
- OpenCode. zygo writes no status surface for OpenCode (SL§6.9).
- A change to the context bar or its colors.

## 4. Terms

- **Login mode:** a Claude Code launch that keeps Claude Code's own login (A§4, A§5.4). The other mode is key mode.
- **Payload:** the JSON object that Claude Code writes to the stdin of `zygo hook statusline` at each refresh (H§7.1).
- **Used percentage (U):** `rate_limits.seven_day.used_percentage` of the payload: the share of the seven-day quota that is used, 0 to 100.
- **Left percentage (L):** the integer share that is left: `L = round_half_up(100 − U)`, 0 to 100.
- **Reset time (R):** `rate_limits.seven_day.resets_at` of the payload: the Unix time in seconds when the quota resets (PQ1).
- **Gauge:** the two new line 1 segments `quota` and `quota.reset` (Q§5.1).

## 5. Behaviour

### 5.1 Segments (D4, D5)

The gauge is two declared line 1 segments of the module `statusline` (`crates/zygo-core/src/module/statusline.rs:24-55`). Both have the open gate and the capability `A-9` (SL§6.1). Neither is pinned.

| Id | Text | Slots and defaults |
|---|---|---|
| `quota` | `7d <bar> <L>% left` | `quota.low` `green`, `quota.mid` `yellow`, `quota.high` `red` |
| `quota.reset` | `· resets in <time>` | `quota.reset` `dim` |

- **Coupled segments.** `quota.reset` shows only while `quota` shows. When `quota` is removed for width, `quota.reset` goes with it. This is the rule of `bar` and `percent` with `ctx` (SL§6.1 rule 6).
- **One text form.** Each segment has one text form (SL§6.1 rule 5).
- **Widths.** `quota` is at most 18 cells (`7d ▰▰▰▰▰ 100% left`). `quota.reset` is at most 18 cells for a reset under 100 days.

### 5.2 Layout and drop order (D4, D5)

The default layout gets one new group after the context group:

```rust
pub const LINE_1: &[&[&str]] = &[
    &["phase", "name", "mail", "work", "worktree"],
    &["model", "profile"],
    &["ctx", "bar", "threshold"],
    &["quota", "quota.reset"],   // new
    &["tokens"],
    // … unchanged
];
```

The default drop order (`LINE_1_DROPS`, `crates/zygo-core/src/module/order.rs:103-122`) gets two ids:

- `quota.reset` is first: rank 1, before `update`. P6§7 says that the countdown goes first.
- `quota` goes after `spend` and before `profile`. The gauge is the reason to look before a long run, so it stays longer than the token, cache and spend detail. The model and the context stay longer than the gauge.

The SL§6.3 rules do not change. A user whose `line1` is set and does not hold `quota` does not see the gauge. That user adds it with `zygo statusline line1 …`.

### 5.3 Data (D9, D10)

`zygo hook statusline` reads the gauge data from the payload of each run (`crates/zygo-hooks/src/statusline/data.rs:416-430`, `Input::of`).

- **U** is valid when it is a JSON number, it is finite, and `0 ≤ U ≤ 100`. Another value, or no value, gives no gauge (P6§7).
- **R** is valid when it is a JSON integer and `R > now`. `now` is the clock of `collect` (`HudData.now`). An absent, invalid or expired R gives no `quota.reset`. The `quota` segment still shows (P6§7).
- **Login mode.** The gauge shows only when the status line data says that the session is in login mode. AP-11 of the P6-7 work graph adds that fact to the status line data (A§5.8, row "Status line"). With no status data at all, the mode is not known, and the gauge does not show.
- **No cache.** The payload never reaches `statusline.json` (H AU4). The gauge uses the payload of the current run only. Thus it refreshes with each regular HUD input, and zygo adds no polling (P6§7).
- **Stale data.** The gauge does not come from the proxy. When the status data is stale, the gauge keeps its colors. The `2` style of SL§6.1 rule 8 does not apply to it.

`HudData` (`crates/zygo-hooks/src/statusline/render.rs:51-100`) gets one field: `quota: Option<Quota>`, where `Quota { left: u8, resets_at: Option<u64> }`. `compose` sets it from the payload only in login mode. A `None` drops both segments (H§6.8).

### 5.4 The bar and its colors (D2, D3, D6, D8)

The bar has 5 cells, as the context bar (`BAR_CELLS`, `render.rs:556`). It uses the filled and empty glyphs of the icon set: `▰` and `▱` in the Nerd set, `■` and `□` in the plain set (`render.rs:228-274`).

**Filled cells.** The filled cells show what is left: `filled = round_half_up(L × 5 ÷ 100)`, at least 1 when `L > 0`, at most 5. Integer form: `min(5, max(L > 0, (2 × L × 5 + 100) ÷ 200))`. A full bar is a fresh quota (D2).

**Level.** The level comes from L (D3):

| L | Level | Slot of the filled cells | Default |
|---|---|---|---|
| more than 40 | low use | `quota.low` | `green` |
| 15 to 40 | mid use | `quota.mid` | `yellow` |
| less than 15 | high use | `quota.high` | `red` |

The slot names follow `bar.low`, `bar.mid` and `bar.high`: the name says how much is used. A green bar thus means the same on both bars: little is used.

**Other runs.**

- The empty cells are dim with the color of the level, when at least one cell is filled. With no filled cell they are dim only. This is the context bar rule (`render.rs:781-802`, SL§6.4).
- The label `7d` and the text `<L>% left` print in the default foreground.
- The levels (40 and 15) and the style of the label, the text and the empty cells are fixed. They are not slots. SL§6.4 "Fixed and not in a slot" gets them.
- In `NO_COLOR` mode no color prints. The glyphs and the text still show.

**Examples** (Nerd set; the reset 2 days and 4 hours away):

| U | L | Line 1 part | Level |
|---|---|---|---|
| 0 | 100 | `7d ▰▰▰▰▰ 100% left · resets in 2d04h` | green |
| 40 | 60 | `7d ▰▰▰▱▱ 60% left · resets in 2d04h` | green |
| 70 | 30 | `7d ▰▰▱▱▱ 30% left · resets in 2d04h` | yellow |
| 90 | 10 | `7d ▰▱▱▱▱ 10% left · resets in 2d04h` | red |
| 100 | 0 | `7d ▱▱▱▱▱ 0% left · resets in 2d04h` | red |

### 5.5 The reset countdown (D7)

`quota.reset` prints `· resets in <time>`. `<time>` is `run_time_text(R − now)` (`render.rs:336-347`), the run-time form of the HUD:

- below 1 hour: `<m>m`, for example `42m`;
- below 1 day: `<h>h<mm>m`, for example `5h07m`;
- else: `<D>d<hh>h`, for example `2d04h`.

The HUD thus has one form for a duration. P6§7 drew `2d 4h`; this design uses `2d04h` for that reason.

### 5.6 Width (D5)

The `fit` rule of H§6.7 does not change (`render.rs:1036-1048`). It removes whole segments in the drop order until line 1 fits. With the default order:

1. `quota.reset` goes first. The line keeps `7d ▰▰▰▱▱ 60% left`.
2. The other segments go in the order of SL§6.1, with `quota` after `spend`.
3. When `quota` goes, `quota.reset` is already gone.

The percentage keeps the word `left` in each width (P6§7).

### 5.7 Preview and verb

- **Preview.** The sample of `zygo doctor` (`crates/zygo-hooks/src/statusline/preview.rs:14`) gets `quota: Some(Quota { left: 60, resets_at: Some(<now> + 2 d 4 h) })` and a status in login mode. Thus each segment of the layout has content (SL§10).
- **Verb.** `zygo statusline` needs no change. Its `not shown:` line and its color form read the declarations.
- **Config check.** `[statusline.colors]` accepts the four new slots by the declarations. A slot name check needs no change.

### 5.8 Clients (D11)

| Client | Gauge | Reason |
|---|---|---|
| Claude Code | yes, in login mode | It sends the payload (PQ1). |
| OpenCode | no | zygo writes no status surface for OpenCode (SL§6.9). OpenCode has no Claude login (A§5.4). |

**Conformance.** Capability A-9 gets one criterion in `docs/conformance/capabilities.toml`:

| Id | Text | Claude Code | OpenCode |
|---|---|---|---|
| A-9.12 | The seven-day subscription quota that is left shows on the client's status surface in login mode. | met | not-met: zygo writes no status surface for OpenCode, and OpenCode has no Claude login |

The Antigravity assessment (`docs/conformance/assessment/antigravity.toml`) gets a `not-met` row for A-9.12: it has no Claude login.

## 6. Seams

- **Declarations:** `crates/zygo-core/src/module/statusline.rs` (two `SegDecl` rows) and `crates/zygo-core/src/module/order.rs` (`LINE_1`, `LINE_1_DROPS`). The order-list test of SL§6.1 covers them.
- **Payload read:** `Input::of` and `compose` in `crates/zygo-hooks/src/statusline/data.rs`. Unit tests drive them with payload maps; no clock or file is read.
- **Render:** `HudData.quota`, two `SEGMENTS` rows, and the functions `quota()` and `quota_reset()` in `crates/zygo-hooks/src/statusline/render.rs`. Tests in `crates/zygo-hooks/tests/statusline_render.rs` build `HudData` directly.
- **Preview:** `sample()` in `crates/zygo-hooks/src/statusline/preview.rs`.
- **Premise dump:** the `ZYGO_TEST_HUD_DUMP` dump (`data.rs:657-668`) adds the value of `rate_limits` to its record, for PQ1.
- **Proxy:** no change. `response_headers` (`crates/zygo-proxy/src/forward.rs:132-155`) already passes each upstream header but the hop-by-hop, `PROVIDER_ONLY`, `x-zygo-*` and serve `ACCOUNT` sets. The rate-limit headers that Claude Code reads thus reach it. PQ1 confirms this live.
- **Conformance:** the criterion A-9.12, its grades and test links. `docs/conformance.md` and `docs/conformance.json` are written again with `ZYGO_WRITE_CONFORMANCE=1`.
- **Base specs:** SL§6.1 (two table rows), SL§6.3 (the default `line1` and `drop`), SL§6.4 (the fixed quota levels) and H§6.2 get dated notes that point here. P6§7 gets a note that this document replaces it.
- **Dependency:** AP-11 (P6-7) must be done first. It puts the login mode into the status line data.

## 7. Premises

Each premise is a live run on the pinned Claude Code, with its record in `fixtures/claude-code/hud/` and a row in `docs/premises.md`. PQ1 uses the operator's Claude login, as AP-1 does.

- **PQ1. The quota in the payload through the proxy.** Claude Code in login mode, with its requests through the zygo proxy, sends `rate_limits.seven_day.used_percentage` and `rate_limits.seven_day.resets_at` in the status-line payload. The run records the shape of both values and the rate-limit header names of one response. Record: `fixtures/claude-code/hud/pq1-rate-limits.json`, with the values replaced by their JSON types and ranges.
  - Pass: U is a number from 0 to 100, and R is an integer of Unix seconds.
  - Fail, R in another form (for example an RFC 3339 text): `Input::of` reads that form; a new ledger row records it.
  - Fail, no `rate_limits` through the proxy: the proxy's response headers are checked against a direct run; a new ledger row records the cause and the fix.

Any premise outcome that changes this design is a new ledger row.

## 8. Alternatives rejected

- **A bar that fills like the context bar** (the share used). The operator chose the draining bar of P6§7 (D2).
- **One color, with no levels.** The gauge must warn before a long run; red below 15% gives that warning at a glance (D3).
- **One segment with the countdown inside.** The fit removes whole segments only (H§6.7). The countdown can go first only when it is its own segment.
- **10 bar cells, as P6§7 drew.** The context bar has 5 cells, and line 1 is short of width in a split pane. Five cells show each 20% step.
- **The form `2d 4h` of P6§7.** The HUD already has one duration form, `2d04h`. Two forms would cost the reader a second look.
- **A cache of the last payload.** The payload never reaches the cache (H AU4). A cached quota could also be out of date with no sign of it.
- **The quota from the proxy's response headers.** It would add a second source and a store. Claude Code already gives the value (P6§7: no polling, no estimate).

## 9. Acceptance

P6§7 names the cases: 0%, 40% and 100% used, missing inputs, a narrow pane, and absence outside login mode.

Commands:

- `cargo test -p zygo-hooks --test statusline_render` → pass. It covers:
  - U = 0, 40 and 100: the text, the filled cells and the slot of each example of Q§5.4;
  - the level edges: L = 41 green, L = 40 and L = 15 yellow, L = 14 red;
  - L > 0 with less than half a cell gives one filled cell; L = 0 gives none;
  - a narrow width drops `quota.reset` first and keeps `<L>% left`;
  - a narrower width drops `quota` after `spend`, and `quota.reset` never shows without `quota`;
  - a color override of `quota.mid` applies; `NO_COLOR` prints no escape;
  - the plain icon set uses `■` and `□`;
  - stale status data does not dim the gauge.
- `cargo test -p zygo-hooks --test statusline_data` → pass. It covers:
  - no `rate_limits`, no `seven_day`, U absent, U a text, U below 0, U above 100: no gauge;
  - R absent, R not an integer, R at or before `now`: `quota` without `quota.reset`;
  - key mode, and no status data: no gauge;
  - the payload values never reach `statusline.json`.
- `cargo test -p zygo-hooks --lib` → pass: the preview sample gives each segment content.
- `cargo test -p zygo-core --lib` → pass: the order-list test with the two new ids.
- `cargo test -p zygo-core --test conformance` → pass, with A-9.12 in the tree.
- `cargo test -p zygo-scan --test forbidden_content` → pass.
- The PQ1 record exists in `fixtures/claude-code/hud/`, and `docs/premises.md` has its row.
