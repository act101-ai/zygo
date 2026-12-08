# zygo: seven-day quota HUD (P6-6) — design

**Status:** approved 2026-12-06 (D1); proposed 2026-12-03; amended 2026-12-06 with the operator's decisions D13 and D14 and the author's proposals D15 to D19: the spend block depends on the provider kind of the main role.
**Date:** 2026-12-03
**Ledger:** `docs/work/quota-hud/decisions.md` (rows `D<n>`)
**Frame:** the Phase 6 design `docs/specs/2026-12-03-phase-6-design.md` (`P6§n`): P6§7 and the decision P6-D7. This document expands P6§7 and replaces it as the authority for P6-6.
**Base specs:** `docs/specs/2026-11-21-statusline-hud-design.md` (`H§n`), `docs/specs/2026-11-30-status-line-design.md` (`SL§n`), `docs/specs/2026-12-03-auth-providers-design.md` (`A§n`), `docs/specs/2026-11-25-client-model-design.md` (`K§n`). `Q§n` is a section of this document; `PQn` are its premises.

Each decision cites its ledger row. Rows `By operator` are the operator's decisions; rows `By author` are recommendations for the gate. Code references are `file:line` at commit `5c2f1ef6` (`design/auth-providers`, 2026-12-03); the references that the amendment of 2026-12-06 adds are `file:line` at commit `418b169e` (`phase-7`).

**Amendment of 2026-12-06.** The operator decided that the HUD spend block depends on the auth provider (D13). A subscription kind (`claude` or `codex`) shows the seven-day quota in place of spend. Kind `api-key` shows spend, as before. This replaces the login-mode gate (D15), adds the Codex data source (D16, PQ2), and removes the Codex non-goal. Sections 1 to 9 carry the change.

This document does not plan work nodes. A later planning step adds them to `docs/work/phase6/graph.md`.

---

## 1. Intent

A Claude or Codex subscription has a seven-day quota. Today the operator cannot see how much of it is left without leaving the session. A long execute run can then stop part way when the quota ends.

The spend block of line 1 depends on the auth provider of the session (D13). With a subscription login (`claude` or `codex`), the block is the seven-day quota gauge: the share that is left, and the time to the next reset. With an API key (`api-key`), the block is the spend, as before (H AU15). The gauge takes the place of the spend segment. It is not an addition next to it.

The operator reads the gauge before a long run and decides if the run fits.

The data differs by kind (D16):

- `claude`: Claude Code gives it. Its status-line payload (the JSON object on the hook's stdin) holds `rate_limits.seven_day.used_percentage` and `rate_limits.seven_day.resets_at`. zygo only draws it.
- `codex`: the proxy reads it from the `x-codex-primary-*` and `x-codex-secondary-*` headers of each served Codex response. The proxy keeps the seven-day window in the session. The status reply gives it to the HUD.

## 2. Goals

- **Q-G1.** In a Claude Code session whose main role has a subscription kind (`claude` or `codex`), line 1 shows the seven-day quota that is left in place of the spend: `7d ▰▰▰▱▱ 60% left · resets in 2d04h` (D13).
- **Q-G2.** The bar drains: a full bar is a fresh quota (D2).
- **Q-G3.** The bar has three color levels by the quota that is left: green, yellow, red (D3). The operator can change each color.
- **Q-G4.** In a narrow pane the reset countdown goes first. The percentage stays, with the word `left`.
- **Q-G5.** The gauge is absent when the main role has kind `api-key`, when the kind is not known, and when the percentage is absent or not valid. In the last two cases the spend shows (Q-G7).
- **Q-G6.** The gauge refreshes with each regular HUD input. zygo adds no request for it, and no file. For `codex` the proxy keeps the last values in memory, in the session (D16).
- **Q-G7.** The block is never empty when the spend has a value. A subscription kind with no valid quota data shows the spend (D17).
- **Q-G8.** A session with several kinds shows the kind and the quota of the main role only (D18).

## 3. Non-goals

- Polling, a local token estimate or any other source of quota data (P6§7). The Codex response headers (D16) are not polling: the proxy reads them on responses that it serves anyway.
- Quota enforcement: zygo never stops or slows a request because of the quota (P6§7).
- The five-hour window (`rate_limits.five_hour`, and the Codex window of another length than 10080 minutes). The operator confirmed 2026-12-06: the HUD shows only the seven-day bar (D14).
  *(Note 2026-12-07, D21: reversed for kind `claude`. The HUD shows the five-hour window as the foreground half of a stacked bar when colors are on; see Q§5.4. The Codex window of another length than 10080 minutes stays a non-goal: Codex stays seven-day only.)*
- The quota in `zygo status`. That verb gets no client payload, so it has no quota data.
- The quota for a `grok` login (A§5.6a). Grok has no known quota data. (The `codex` kind is in scope since 2026-12-06: D13, D16.)
- A change to the spend segment. It keeps its text, its place in the default layout and its drop rank, and shows when the gauge does not (D13).
- OpenCode. zygo writes no status surface for OpenCode (SL§6.9).
- A change to the context bar or its colors.

## 4. Terms

- **Main kind:** the provider kind of the session's main role: `main_provider_kind` of the session status (A§5.8, D15). It is `claude`, `codex`, `api-key` or another kind, or unknown.
- **Subscription kind:** a main kind for which `ProviderKind::is_subscription()` is true: `claude` and `codex` (`crates/zygo-config/src/provider_kind.rs:39`).
- **Quota block:** the segments `quota` and `quota.reset` (the gauge). **Spend block:** the segment `spend`. A line 1 shows one of the two blocks (D13).
- **Payload:** the JSON object that Claude Code writes to the stdin of `zygo hook statusline` at each refresh (H§7.1).
- **Used percentage (U):** the share of the seven-day quota that is used, 0 to 100. For `claude`: `rate_limits.seven_day.used_percentage` of the payload. For `codex`: the `x-codex-<window>-used-percent` header of the seven-day window (Q§5.3).
- **Left percentage (L):** the integer share that is left: `L = round_half_up(100 − U)`, 0 to 100.
- **Reset time (R):** the Unix time in seconds when the quota resets. For `claude`: `rate_limits.seven_day.resets_at` of the payload (PQ1). For `codex`: the `x-codex-<window>-reset-at` header of the seven-day window (PQ2).
- **Seven-day window (Codex):** the one of the `primary` and `secondary` windows whose `-window-minutes` header is 10080 (D16).
- **Gauge:** the quota block: the two new line 1 segments `quota` and `quota.reset` (Q§5.1).

## 5. Behaviour

### 5.1 Segments (D5, D13)

The gauge is two declared line 1 segments of the module `statusline` (`crates/zygo-core/src/module/statusline.rs:24-55`). Both have the open gate and the capability `A-9` (SL§6.1). Neither is pinned.

| Id | Text | Slots and defaults |
|---|---|---|
| `quota` | `7d <bar> <L>% left` | `quota.low` `green`, `quota.mid` `yellow`, `quota.high` `red` |
| `quota.reset` | `· resets in <time>` | `quota.reset` `dim` |

- **Exclusive with spend.** `spend` and `quota` never show together. With a subscription kind and valid quota data, `quota` shows and `spend` does not. Else `spend` shows and the gauge does not (Q§5.3, D13, D17). `compose` sets this: it clears the spend data when the quota is set. The exclusion is not a drop rule of `fit`.
- **Coupled segments.** `quota.reset` shows only while `quota` shows. When `quota` is removed for width, `quota.reset` goes with it. This is the rule of `bar` and `percent` with `ctx` (SL§6.1 rule 6).
- **One text form.** Each segment has one text form (SL§6.1 rule 5).
- **Widths.** `quota` is at most 18 cells (`7d ▰▰▰▰▰ 100% left`). `quota.reset` is at most 18 cells for a reset under 100 days.

### 5.2 Layout and drop order (D5, D13)

The gauge takes the place of the `spend` segment (D13, superseding the position of D4). The `spend` group of the default layout gets the two quota ids. No new group is added:

```rust
pub const LINE_1: &[&[&str]] = &[
    &["phase", "name", "mail", "work", "worktree"],
    &["model", "profile"],
    &["ctx", "bar", "threshold"],
    &["tokens"],
    &["spend", "quota", "quota.reset"],   // the quota ids are new; `spend` and `quota` never both show
    &["cache"],
    // … unchanged
];
```

The default drop order (`LINE_1_DROPS`, `crates/zygo-core/src/module/order.rs:103-122`) gets two ids:

- `quota.reset` is first: rank 1, before `update`. P6§7 says that the countdown goes first.
- `quota` has the drop rank of `spend`: it goes right after `spend` in the list, before `profile`. The two never show together, so one rank serves the block (D13, superseding the drop rank of D5). The gauge thus stays longer than the token and cache detail. The model and the context stay longer than the gauge.

The SL§6.3 rules do not change. A user whose `line1` is set and does not hold `quota` does not see the gauge. That user adds it with `zygo statusline line1 …`. That user sees the spend, when `line1` holds `spend`, and nothing for a subscription kind that has no `spend` entry.

### 5.3 Data (D9, D10, D15, D16, D17, D18)

**The kind.** The kind that counts is the main kind: `main_provider_kind` of the session status (D15). `Session::reply()` sets it (`crates/zygo-proxy/src/session.rs:390-392`): the kind of the first usable candidate of the main role. The field is in `SessionStatus` (`crates/zygo-proxy/src/client.rs:96-99`). The HUD reads it in `crates/zygo-hooks/src/statusline/data.rs:139-145` (`StatusPart.main_provider_kind`, the cached form of the status).

- **Status path.** The HUD reads the status with `SessionClient::status()` (`data.rs:739`), which calls the route `GET /v1/zygo/sessions/{id}/status` (`routes.rs:41`). The route handler calls `Session::reply()` (`crates/zygo-proxy/src/routes.rs:255-259`), so the reply carries the kind. The method `Session::status()` (`session.rs:397-443`) sets `main_provider_kind` to `None`: it is the base of `reply()`, and the HUD does not call it. No change is needed for the kind. The new Codex quota fields must be set in `status()`, so that `reply()` carries them through `..self.status()`.
- **Mixed sessions.** Only the main role's kind and quota count (D18). A session with the lead on `claude` and the code role on `codex` (`fixtures/codex-login/live.json`) shows the quota of the lead. The `codex` headers of the code role never reach the gauge when the main kind is `claude`. A main role on `codex` shows the Codex quota, whichever role answers.
- **Unknown kind.** The kind is `None` with no status data, with a proxy older than the field, and with a kind that the reader does not know (`known_kind`, `client.rs`). The gauge does not show. The spend shows when it has a value.
- **Login mode no longer gates.** The login-mode gate of D9 is replaced (D15). The login mode covers only the Claude login and misses `codex`. AP-11 is not a dependency of the gauge any more.

**The block by kind (D13, D17).**

| Main kind | Block |
|---|---|
| `claude`, with valid quota data | the gauge |
| `codex`, with valid quota data | the gauge |
| `claude` or `codex`, no valid quota data | the spend (D17) |
| `api-key` | the spend |
| unknown, or no status data | the spend |
| another kind (for example `grok`) | the spend |

**Data of `claude` (D16, PQ1).** `zygo hook statusline` reads U and R from the payload of each run (`crates/zygo-hooks/src/statusline/data.rs:416-430`, `Input::of`).

**Data of `codex` (D16, PQ2).** The proxy reads the Codex rate-limit headers on each Codex response that it serves, at the provider stage. The names are in `fixtures/codex-login/requests.json`: `x-codex-primary-*` and `x-codex-secondary-*`, each with `-used-percent`, `-reset-at`, `-reset-after-seconds` and `-window-minutes`.

- The proxy picks the window whose `-window-minutes` is 10080 (seven days). When both windows have 10080, the primary window wins. When neither has 10080, there is no Codex quota: the session keeps no value, and the HUD shows the spend (D17).
- The proxy stores the used percent and the reset time of that window in the session. A later response with the headers replaces them. A response without the headers (for example an error) leaves the stored values as they are.
- The session status carries them as two new fields of `SessionStatus`: `quota_used_percent` (a number) and `quota_resets_at` (Unix seconds). Both are optional and skipped when absent, as `main_provider`. A reader that does not know them ignores them.
- The proxy reads headers only. It adds no request, and it never stops or slows a request because of the quota.
- Only a response of a `codex` kind route is read. The proxy stores values for the session, whichever role used the route. The HUD uses them only when the main kind is `codex` (D18).

**Validity.**

- **U** is valid when it is a number (for the header: text that parses as a finite number), it is finite, and `0 ≤ U ≤ 100`. Another value, or no value, gives no gauge. The spend shows (D17).
- **R** is valid when it is an integer (for the header: text of digits) and `R > now`. `now` is the clock of `collect` (`HudData.now`). An absent, invalid or expired R gives no `quota.reset`. The `quota` segment still shows (P6§7).

**Caching and stale data.**

- **`claude`: no cache.** The payload never reaches `statusline.json` (H AU4). The gauge uses the payload of the current run only. Thus it refreshes with each regular HUD input (P6§7).
- **`codex`: proxy data.** The Codex values come with the status reply, as the spend does. They follow the stale rules of the status data (SL§6.1 rule 8): the gauge is dim when the status data is stale. The values may be cached with the status in `statusline.json`, as the other status fields are. They are not payload data.
- **Stale `claude` data.** The `claude` gauge does not come from the proxy. When the status data is stale, it keeps its colors. The `2` style of SL§6.1 rule 8 does not apply to it.

`HudData` (`crates/zygo-hooks/src/statusline/render.rs:51-100`) gets one field: `quota: Option<Quota>`, where `Quota { left: u8, resets_at: Option<u64> }`. `compose` sets it from the payload when the main kind is `claude`, and from the status fields when the main kind is `codex`. When `quota` is set, `compose` clears the spend data. A `None` drops both gauge segments (H§6.8) and leaves the spend as it is.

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

**Stacked bar (2026-12-07, D21).** With colors on, the Nerd icon set and a valid `rate_limits.five_hour.used_percentage` (kind `claude`; the hook gives the five-hour percent left to the plugin as `quota_five_left`), the bar is stacked. The label is `5h/7d`. Each of the 5 cells is the upper half block `▀`: its foreground is the 5-hour fill (the same fill rule as above, from the five-hour L), its background the 7-day fill. A filled half takes the slot of its own window's level (`quota.low`, `quota.mid`, `quota.high`); an empty half is the fixed gray `bright-black`. The text `<L>% left` and the reset countdown are the 7-day values. The 7-day-only bar above shows when colors are off, with the plain icon set, with no valid five-hour value, and for kind `codex`. A plugin run style may be `<style> on <style>`: the color of the second is the background. Premise: Claude Code passes SGR background codes (`4x`, `10x`, `48;5;n`) through; the pinned fixtures verify only foreground colors (`docs/live-checks.md` P-HUD-1/PH1), so the background is not yet verified live.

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
2. The other segments go in the order of SL§6.1, with `quota` at the rank of `spend`.
3. When `quota` goes, `quota.reset` is already gone.

The percentage keeps the word `left` in each width (P6§7).

### 5.7 Preview and verb

- **Preview.** The sample of `zygo doctor` (`crates/zygo-hooks/src/statusline/preview.rs:14`) gets `quota: Some(Quota { left: 60, resets_at: Some(<now> + 2 d 4 h) })` and a status with main kind `claude`. Thus each segment of the layout has content (SL§10). The sample cannot show `spend` and `quota` together; it shows the quota block, and the doctor output lists `spend` as not shown in the sample (D13).
- **Verb.** `zygo statusline` needs no change. Its `not shown:` line and its color form read the declarations.
- **Config check.** `[statusline.colors]` accepts the four new slots by the declarations. A slot name check needs no change.

### 5.8 Clients (D11, D19)

| Client | Gauge | Reason |
|---|---|---|
| Claude Code | yes, with a subscription main kind | It sends the payload for `claude` (PQ1). The proxy gives the Codex quota for `codex` (PQ2). |
| OpenCode | no | zygo writes no status surface for OpenCode (SL§6.9). |

The Codex client (`zygo codex`) is not a launch target. The `codex` kind is a provider that Claude Code can route to through the proxy. The HUD is the Claude Code status line.

**Conformance.** Capability A-9 gets one criterion in `docs/conformance/capabilities.toml`:

| Id | Text | Claude Code | OpenCode |
|---|---|---|---|
| A-9.12 | The seven-day subscription quota that is left shows on the client's status surface when the main role's provider is a subscription (`claude` or `codex`). | met | not-met: zygo writes no status surface for OpenCode |

The text of 2026-12-03 said "in login mode". D19 replaces it, because the gate is the main kind (D15). The grades do not change. OpenCode is not-met for the reason that zygo writes no status surface for it (SL§6.9). Its reason no longer cites the Claude login, because a `codex` main role is a subscription too.

The Antigravity assessment (`docs/conformance/assessment/antigravity.toml`) gets a `not-met` row for A-9.12: it has no status surface that zygo writes.

## 6. Seams

- **Declarations:** `crates/zygo-core/src/module/statusline.rs` (two `SegDecl` rows) and `crates/zygo-core/src/module/order.rs` (`LINE_1`, `LINE_1_DROPS`). The order-list test of SL§6.1 covers them.
- **Payload read (`claude`):** `Input::of` and `compose` in `crates/zygo-hooks/src/statusline/data.rs`. Unit tests drive them with payload maps; no clock or file is read.
- **Status read (`codex`, kind):** `StatusPart` and the status conversion in `data.rs` carry `quota_used_percent` and `quota_resets_at` with the other status fields. `compose` picks the source by `main_provider_kind` and clears the spend when the quota is set.
- **Render:** `HudData.quota`, two `SEGMENTS` rows, and the functions `quota()` and `quota_reset()` in `crates/zygo-hooks/src/statusline/render.rs`. Tests in `crates/zygo-hooks/tests/statusline_render.rs` build `HudData` directly.
- **Preview:** `sample()` in `crates/zygo-hooks/src/statusline/preview.rs`.
- **Premise dump:** the `ZYGO_TEST_HUD_DUMP` dump (`data.rs:657-668`) adds the value of `rate_limits` to its record, for PQ1.
- **Proxy, `claude`:** no change. `response_headers` (`crates/zygo-proxy/src/forward.rs:132-155`) already passes each upstream header but the hop-by-hop, `PROVIDER_ONLY`, `x-zygo-*` and serve `ACCOUNT` sets. The rate-limit headers that Claude Code reads thus reach it. PQ1 confirms this live.
- **Proxy, `codex` (D16):** a change.
  - `crates/zygo-proxy/src/forward.rs`: read the `x-codex-primary-*` and `x-codex-secondary-*` headers of each served response of a `codex` kind route, pick the window of 10080 minutes, and store the used percent and the reset time in the session.
  - `crates/zygo-proxy/src/session.rs`: the live state holds the two values; `status()` sets them (`reply()` keeps them through `..self.status()`).
  - `crates/zygo-proxy/src/client.rs`: `SessionStatus` gets `quota_used_percent` and `quota_resets_at`.
  - Tests of the proxy build a response with the headers: both windows, only one at 10080, none at 10080, a text that is not a number, and a response without the headers.
- **Status path:** `routes.rs` `status` calls `Session::reply()`, which carries `main_provider_kind` (Q§5.3). No change is needed for the kind.
- **Conformance:** the criterion A-9.12 with the text of D19, its grades and test links. `docs/conformance.md` and `docs/conformance.json` are written again with `ZYGO_WRITE_CONFORMANCE=1`.
- **Base specs:** SL§6.1 (two table rows), SL§6.3 (the default `line1` and `drop`), SL§6.4 (the fixed quota levels) and H§6.2 get dated notes that point here. P6§7 gets a note that this document replaces it.
- **Dependency:** none on AP-11 any more (D15). The field `main_provider_kind` is in the status line data already (`data.rs:139-145`). The Codex quota needs the proxy change above.

## 7. Premises

Each premise is a live run on a pinned agent, with its record in the fixtures and a row in `docs/premises.md`. PQ1 runs on the pinned Claude Code, with its record in `fixtures/claude-code/hud/`, and uses the operator's Claude login, as AP-1 does. PQ2 runs on the pinned Codex, with its record in `fixtures/codex-login/`.

- **PQ1. The quota in the payload through the proxy.** Claude Code in login mode, with its requests through the zygo proxy, sends `rate_limits.seven_day.used_percentage` and `rate_limits.seven_day.resets_at` in the status-line payload. The run records the shape of both values and the rate-limit header names of one response. Record: `fixtures/claude-code/hud/pq1-rate-limits.json`, with the values replaced by their JSON types and ranges.
  - Pass: U is a number from 0 to 100, and R is an integer of Unix seconds.
  - Fail, R in another form (for example an RFC 3339 text): `Input::of` reads that form; a new ledger row records it.
  - Fail, no `rate_limits` through the proxy: the proxy's response headers are checked against a direct run; a new ledger row records the cause and the fix.

- **PQ2. The Codex rate-limit headers through the proxy (D16).** A live Codex run through the zygo proxy, with the operator's Codex login, gets responses with the `x-codex-primary-*` and `x-codex-secondary-*` headers. The run records, for each of `used-percent`, `reset-at`, `reset-after-seconds` and `window-minutes` of both windows: the type of the value (the header text form and the number it parses to), its range, and the window minutes of the primary and the secondary window. Record: `fixtures/codex-login/pq2-rate-limits.json`, with the values replaced by types and ranges (the window minutes are kept as values: they are not private).
  - Pass: one window has `window-minutes` 10080, `used-percent` parses to a number from 0 to 100, and `reset-at` parses to an integer of Unix seconds.
  - Fail, `reset-at` in another form (for example an RFC 3339 text): the proxy reads that form; a new ledger row records it.
  - Fail, no window at 10080, or no headers through the proxy: there is no Codex quota. The `codex` gauge does not ship, and a new ledger row records the cause and the fix. The `claude` gauge and the spend block rule stand.

Any premise outcome that changes this design is a new ledger row.

## 8. Alternatives rejected

- **A bar that fills like the context bar** (the share used). The operator chose the draining bar of P6§7 (D2).
- **One color, with no levels.** The gauge must warn before a long run; red below 15% gives that warning at a glance (D3).
- **One segment with the countdown inside.** The fit removes whole segments only (H§6.7). The countdown can go first only when it is its own segment.
- **10 bar cells, as P6§7 drew.** The context bar has 5 cells, and line 1 is short of width in a split pane. Five cells show each 20% step.
- **The form `2d 4h` of P6§7.** The HUD already has one duration form, `2d04h`. Two forms would cost the reader a second look.
- **A cache of the last payload.** The payload never reaches the cache (H AU4). A cached quota could also be out of date with no sign of it.
- **The `claude` quota from the proxy's response headers.** It would add a second source and a store. Claude Code already gives the value (P6§7: no polling, no estimate). The `codex` quota has no other source, so the proxy reads its headers (D16).
- **The gauge as an addition next to the spend.** The operator decided that the block is the quota for a subscription kind and the spend for an API key (D13). A subscription has no price (A-D28), so the spend is a notional figure there.
- **The login mode as the gate.** It covers only the Claude login and misses `codex` (D15).
- **A gauge of the five-hour window beside the seven-day bar.** The operator confirmed the seven-day window only (D14).
- **A gauge for a mixed session from each role's kind.** One block shows one main role (D18).

## 9. Acceptance

P6§7 names the cases: 0%, 40% and 100% used, missing inputs, a narrow pane, and absence outside a subscription kind.

Commands:

- `cargo test -p zygo-hooks --test statusline_render` → pass. It covers:
  - U = 0, 40 and 100: the text, the filled cells and the slot of each example of Q§5.4;
  - the level edges: L = 41 green, L = 40 and L = 15 yellow, L = 14 red;
  - L > 0 with less than half a cell gives one filled cell; L = 0 gives none;
  - a narrow width drops `quota.reset` first and keeps `<L>% left`;
  - a narrower width drops `quota` after `spend`, and `quota.reset` never shows without `quota`;
  - a color override of `quota.mid` applies; `NO_COLOR` prints no escape;
  - with the gauge set, `spend` does not show; with no gauge, `spend` shows (D13, D17);
  - the plain icon set uses `■` and `□`;
  - stale status data does not dim the `claude` gauge, and dims the `codex` gauge.
- `cargo test -p zygo-hooks --test statusline_data` → pass. It covers:
  - no `rate_limits`, no `seven_day`, U absent, U a text, U below 0, U above 100: no gauge;
  - R absent, R not an integer, R at or before `now`: `quota` without `quota.reset`;
  - main kind `claude`: the gauge comes from the payload, and `spend` is cleared;
  - main kind `codex`: the gauge comes from the status fields, and the payload `rate_limits` is ignored;
  - main kind `api-key`, `grok`, unknown, and no status data: no gauge, and `spend` stays;
  - a subscription kind with no valid quota data: `spend` stays (D17);
  - a mixed session: the main kind decides (D18);
  - the payload values never reach `statusline.json`.
- `cargo test -p zygo-proxy` → pass for the new tests of the Codex headers (Q§6), and for the status reply that carries `main_provider_kind` and the quota fields. The tests run offline with a stub upstream; no live call.
- `cargo test -p zygo-hooks --lib` → pass: the preview sample gives each segment content.
- `cargo test -p zygo-core --lib` → pass: the order-list test with the two new ids.
- `cargo test -p zygo-core --test conformance` → pass, with A-9.12 in the tree.
- `cargo test -p zygo-scan --test forbidden_content` → pass.
- The PQ1 record exists in `fixtures/claude-code/hud/`, the PQ2 record exists at `fixtures/codex-login/pq2-rate-limits.json`, and `docs/premises.md` has a row for each.

## Changes

- 2026-12-06: The ledger State cells now have the work-graph tool's form. D5 is replaced by D13: from D5, the two segments `quota` and `quota.reset` and their coupling (as `bar` and `percent` with `ctx`, Q§5.1) stand; D13 keeps rank 1 for `quota.reset`. D9 is replaced by D15: from D9, the payload read at each run without a cache stands for kind `claude` (Q§5.3). D11 is replaced by D19, which keeps the grades. D12 stands for `claude`; D16 adds PQ2. The question that each approval answered is in the git history of `docs/work/quota-hud/decisions.md`.
