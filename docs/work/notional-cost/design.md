# notional-cost: unified notional cost for exit stats and `zygo usage` — design

Program `notional-cost`. Decisions: `decisions.md` in this folder. Size: 5 🥟.

## 1. Intent

When a session runs on Claude Code passthrough (`claude`), another subscription provider (`codex`, `grok`), or a team server, `zygo` records `estimated_usd = 0.0` in the `requests` table of `usage.db` (auth providers A-D28; team server §7.2 / H-C5). The live HUD already calculates and displays public list-price **notional** spend (`≈$X.XX`), but once the session exits—and whenever the operator runs `zygo usage`—cost collapses to `$0.0000`.

Operators want to know the dollar cost of their token usage whether money is being billed per-token via API keys or covered by a subscription. This program gives `zygo` one unified cost model across the exit summary and `zygo usage` (D2), computed at read time from catalog prices without weakening A-D28 or team-server price privacy (D3), and aligned with the HUD's unpriced and partially priced indicators (D4).

## 2. Goals

- **G1.** Report one unified cost figure everywhere—session exit summary and `zygo usage` (default summary, `by role and model`, `--daily`, `--plugins`, and `--json`)—prefixed with `≈` in text whenever any subscription/passthrough (`passthrough = true`) or team (`token_label IS NOT NULL`) request is included (D2).
- **G2.** Compute notional cost at read time from the merged catalog with a built-in catalog fallback for stripped team rows, while preserving `requests.estimated_usd = 0.0` in `usage.db` for subscription and team rows so historical data is priced retroactively and A-D28 / §7.2 stay intact (D3).
- **G3.** In local interactive launches, hand the proxy's final `SessionStatus` spend to the exit summary on shutdown so local exit stats match the live HUD's exact per-request 5-minute / 1-hour cache-write split (D5).
- **G4.** Surface unpriced and partially priced token-bearing requests with `$?` and `$X+` (or `≈$?` and `≈$X+` when notional) across both exit stats and `zygo usage`, matching HUD AU15 (D4), and expose `cost_notional` and `cost_unpriced` in `zygo usage --json` (D3, D6).

## 3. Non-goals

- Writing non-zero `estimated_usd` into SQLite `requests` rows for subscription/passthrough or team-synced traffic (A-D28 and §7.2 / H-C5 remain unchanged).
- Splitting billed vs. notional into two separate dollar numbers in text or JSON output (the operator chose one unified figure, D2).
- Changing `zygo usage --modules`, `estimated spend avoided` carry pricing, or HUD `spend_text` formatting.
- Adding new SQLite columns or bumping `SCHEMA_VERSION` in `usage.db`.
- Sending a second control HTTP request to a team server on session exit to fetch live spend (violates S3 single-call exit bound).

## 4. Behaviour and interfaces

### 4.1 Shared catalog price lookup

`zygo-config` provides the single catalog pricing lookup used by both `zygo-launch` and `zygo`:

- **Model lookup:** match `model` by catalog row `id`; if absent, fall back to the first catalog row with a route whose `upstream_model` equals `model`. Failure prevented: direct vendor model IDs sent in passthrough failing to resolve when a catalog row maps them as `upstream_model`. Cost: one linear scan over the small catalog slice only on a miss.
- **Route price lookup:** on the matched model row, take the price table of `provider` when `provider` is non-empty and has a price; otherwise take the row's first route with a price.
- **Built-in fallback:** if the merged catalog has no priced route for `(model, provider)` (for example a team-mode catalog whose team layer stripped prices from built-in models), fall back to the cached built-in catalog compiled into the binary. Failure prevented: team-session rows printing `≈$?` on built-in models. Cost: one `OnceLock` initialization of the built-in catalog on first miss.
- **Row pricing (`Prices::row_cost`):** stored `requests` rows keep one total `cache_write_tokens` count without the 5-minute / 1-hour split. DB-only pricing passes `cache_write_5m = Some(cache_write_tokens)` and `cache_write_1h = None` into `Prices::cost` so 5-minute cache writes are priced at `cache_write_5m` (when defined, else `cache_write`) and long-context tiers apply when `input + cache_read + cache_write > long_context.above` (D5, matching O§6.3).

### 4.2 Unified cost model and display formatting (D2, D4, D6)

Every cost-bearing rollup (the exit summary, `zygo usage` total, each `by role and model` row, each `--daily` day, and each `--plugins` group) computes:

- `estimated_usd: f64` — unified sum of billed row costs and read-time notional row costs across priced requests (non-finite or negative values are treated as unpriced / `0.0`).
- `cost_notional: bool` — `true` when at least one request in the group is a subscription/passthrough row (`passthrough = true`) or a team row (`token_label IS NOT NULL`).
- `requests_with_tokens: u64` — count of requests in the group with `input_tokens + output_tokens + cache_read_tokens + cache_write_tokens > 0` (matching AU15).
- `cost_unpriced: u64` — of `requests_with_tokens`, count of requests that had no price (D6).

Per-row classification during DB-based aggregation:
1. A row with `!passthrough && token_label.is_none()` is a **billed** row: it adds `estimated_usd` (if finite and `>= 0.0`). If it has tokens, it counts as priced when `estimated_usd > 0.0` or when the catalog has a price for `(model, provider)` (handling zero-rate routes without misclassifying them as unpriced); otherwise it increments `cost_unpriced`.
2. A row with `passthrough || token_label.is_some()` is a **notional** row (sets `cost_notional = true`): if `estimated_usd` is finite and `> 0.0`, it adds `estimated_usd` and counts as priced; otherwise it looks up notional prices via §4.1 and prices the row with `Prices::row_cost`. If no price exists or the result is non-finite, it adds `0.0` and, when the row has tokens, increments `cost_unpriced`.

Text formatting (four decimals, matching existing exit stats and `zygo usage`):
- `requests_with_tokens == 0` → `$0.0000` (or `≈$0.0000` if `cost_notional`).
- `cost_unpriced == requests_with_tokens` (none priced, `requests_with_tokens > 0`) → `$?` (or `≈$?` if `cost_notional`).
- `0 < cost_unpriced < requests_with_tokens` (partially priced) → `$X.XXXX+` (or `≈$X.XXXX+` if `cost_notional`).
- `cost_unpriced == 0` (all priced) → `$X.XXXX` (or `≈$X.XXXX` if `cost_notional`).

In colored exit summaries, `≈` is styled dim (`\x1b[2m≈\x1b[0m`) directly before the bold dollar form (`\x1b[1m…\x1b[0m`), matching HUD H§6.4. Plain exit summaries and `zygo usage` emit no ANSI escapes.

### 4.3 Local proxy handoff to exit summary (D5)

- `ProxyHandle` in `zygo-proxy` gains `shutdown_and_status(self, session: &str) -> Option<SessionStatus>`, which shuts down the server, joins the server thread, closes and flushes the usage sink, and reads `SessionState::status()` for `session`. Existing `ProxyHandle::shutdown(self)` stays unchanged.
- In `zygo-launch`, local shutdown calls `shutdown_and_status` before releasing the session `pid` lock (preserving U3 and drop-safety on early returns/panics) and passes the returned `Option<SessionStatus>` to `exit_summary::collect_and_format`. Serve-mode shutdown makes no extra HTTP call and passes `None`.
- When `live_status` reports `requests_total > 0` with a finite non-negative `spend_usd`:
  - Exit summary takes `estimated_usd = spend_usd`, `requests_with_tokens = requests_total`, and `cost_unpriced = requests_total.saturating_sub(requests_priced)` (preserving the proxy's exact 5m/1h cache-write split and `long_context` tier).
  - `cost_notional` is derived from the session's stored `requests` rows (`any(|r| r.passthrough || r.token_label.is_some())`), falling back to `live_status.spend_notional == Some(true)` only when no rows were read. Failure prevented: a `Key`-mode session with a `codex` subscription subagent silently losing `≈`, or a `Login`-mode session routed solely to API keys falsely showing `≈`. Cost: one indexed read of the session's rows already performed on exit.
- When `live_status` is `None` or reports `requests_total == 0` (serve mode, or tests inserting directly into `usage.db`), exit summary computes the cost rollup from the session's `requests` rows using §4.2.

### 4.4 `zygo usage` integration (D2, D3, D4, D6)

- `zygo-usage` extends `Summary`, `RoleModel`, `DailyRow`, and `PluginSetUsage` with `cost_notional: bool`, `requests_with_tokens: u64`, and `cost_unpriced: u64` (all `#[serde(default)]`), and accepts an optional per-row pricing callback `Fn(&str, &str, u64, u64, u64, u64) -> Option<f64>` (model, provider, input, output, cache_read, cache_write) plus a price-existence check (or single row-pricer callback) in `report`, `daily_report`, and `plugin_sets` so `zygo-usage` keeps zero dependency on `zygo-config`.
- `zygo usage` passes the merged catalog's notional row pricer (from §4.1). When user config fails to load (`catalog.is_none()`), the pricer returns `None` so passthrough/team rows with tokens count in `cost_unpriced` and display `≈$?` / `≈$X+` rather than failing the command.
- **Text outputs:**
  - Default summary: `estimated cost: <formatted>` and each `by role and model` line ends with `<formatted>`.
  - `--daily`: each day line replaces `${:.4}` with `<formatted>`.
  - `--plugins`: each plugin-set group and each `with` / `without` plugin summary replaces `${:.4}` with `<formatted>`.
- **JSON outputs (`--json`):**
  - Default summary top-level, each `by_role_model` item, each `days` item (`--daily`), and each `plugin_sets` item (`--plugins`) emits unified `estimated_usd: f64`, `cost_notional: bool`, and `cost_unpriced: u64`. Existing JSON keys stay intact and backwards-compatible.
- Existing `zygo usage` tests that insert unpriced rows (such as `m-a` with `estimated_usd = 0.0` and tokens > 0) update their expected cost text to `$?` per D4; pure zero-request tests stay `$0.0000`.

## 5. Seams for testing

- **Catalog pricing (`zygo-config`):** `Catalog::find_model`, `Catalog::route_prices`, `Catalog::notional_prices`, `builtin::catalog`, and `Prices::row_cost` tested directly with custom, built-in, `from_team`, upstream-model alias, `cache_write_5m`, and `long_context` fixtures.
- **Proxy shutdown handoff (`zygo-proxy`):** `ProxyHandle::shutdown_and_status` exercised against a local fake upstream in login mode with a 5m/1h `cache_creation` split, verifying exact final `spend_usd`, `requests_total`, and `requests_priced` while `requests.estimated_usd` in SQLite remains `0.0`.
- **Usage aggregation (`zygo-usage`):** `Store::report`, `Store::daily_report`, and `query::plugin_sets` tested directly on in-memory / temp SQLite databases with pure API, pure passthrough, mixed, team-synced, unpriced, partially priced, and zero-token rows.
- **Exit summary (`zygo-launch`):**
  - Unit seam: `exit_summary::resolve_session_cost` and `exit_summary::format_summary` (plain and colored ANSI output).
  - Integration seam: `Launcher::run` on a TTY with both DB-injected passthrough rows and a real end-to-end HTTP request through the launcher's local proxy to a local mock upstream verifying `guard.finish()` → `live_status` → exit summary output.
- **CLI usage reports (`zygo`):** `cmd::usage::run` tested across default, `--session`, `--since`, `--daily`, `--plugins`, and `--json` for API-key, passthrough, mixed, team, unpriced, partially priced, and broken-config cases.

## 6. Alternatives rejected

- **Separate billed and notional amounts (`$0.0500 + ≈$0.3715` / `notional_usd`):** Rejected by operator in favor of one unified cost figure prefixed with `≈` whenever notional traffic is included (D2, D3).
- **Writing notional cost into `requests.estimated_usd` at proxy time (reversing A-D28):** Rejected because it leaves historical rows in `usage.db` at `$0.0000`, breaks A-D28 and team-server privacy invariants (§7.2), and still requires read-time fallback for team rows anyway (D3).
- **Keeping `$0.0000` for unpriced models:** Rejected because an unlisted or newly released model looks free instead of unpriced; matching HUD `$?` / `$X+` keeps all surfaces consistent (D4).
- **Fetching team `SessionStatus` over HTTP on exit:** Rejected because it violates the S3 single-call exit timeout bound against a stalled server; read-time built-in catalog pricing covers team sessions offline.
- **Using `cache_write` (1-hour rate) for DB-only fallback rows:** Rejected because it over-states 5-minute Anthropic cache writes by 60% relative to the HUD and contradicts O§6.3's 5-minute write-rate rule (D5).

## 7. Acceptance

- `cargo test -p zygo-config` → passes, covering catalog lookup, built-in fallback, `upstream_model` fallback, and `Prices::row_cost` (5m + `long_context`).
- `cargo test -p zygo-proxy --test claude_kind` → passes, including `shutdown_and_status` returning exact final notional spend while stored subscription rows keep `estimated_usd == 0.0`.
- `cargo test -p zygo-usage` → passes, covering unified cost, `cost_notional`, and `cost_unpriced` in `report`, `daily_report`, and `plugin_sets`.
- `cargo test -p zygo-launch --lib exit_summary && cargo test -p zygo-launch --test exit_summary` → passes, including passthrough, mixed, unpriced (`$?`/`≈$?`), partial (`+`), team fallback, and a live local-proxy e2e launch test.
- `cargo test -p zygo --test usage_doctor --test usage_plugins` → passes, covering unified notional cost, `≈`, `$?`/`+`, and `--json` (`estimated_usd`, `cost_notional`, `cost_unpriced`) across default, `--daily`, and `--plugins`.
- `cargo fmt --all --check && cargo test --workspace --locked --no-fail-fast` → passes with 0 failures.

## Changes

- **D7 (2026-12-19):** In §4.2 item 1, for a billed row (`!passthrough && token_label.is_none()`) with `estimated_usd == 0.0` and tokens, treat the row as priced only when the catalog `row_cost` computes `0.0` (a zero-rate route); non-zero fallback prices count in `cost_unpriced` so unpriced billed rows on built-in or custom routes display `$?` (consistent with D4).
- **D7 (2026-12-19):** In §4.3, when `usage.db` returned zero rows (`summary.requests == 0`) while `live_status` resolved `requests_with_tokens > 0`, render `<N> request(s) · <cost>` from the resolved `live_status` spend instead of `0 requests`.
