# agy proxy Work Graph

<!-- work-graph -->

**Goal:** `zygo agy` starts with no proxy and Gemini models; with an explicit profile it uses the zygo proxy with the models and the login or key of that profile, and a Google login never goes through the proxy.
**Authority:** design.md, docs/specs/2026-12-22-agy-proxy-design.md
**Run:** parallel=3 · worktrees=.worktrees/agy-proxy/ · disk-per-node=10G

## Global constraints

- The default launch has no proxy and native Gemini models; only an explicit auth profile turns the proxy on — D2
- No request, token or credential of a Google login reaches the proxy, a log or a fixture; zygo reads no login store — D3, D4
- Only an agy session starts agy with a Google login; each other test uses an empty HOME, no session bus and a made-up key — D7
- When proxy mode was asked for and cannot be proved, agy does not start; zygo never changes to native mode by itself — docs/specs/2026-12-22-agy-proxy-design.md (AP-G4).
- Each new setting rule resolves in one function at launch, and each layer has a precedence test — CLAUDE.md.
- No test uses a Google account, a real provider or the network; each test takes less than 10 seconds — docs/specs/2026-12-22-agy-proxy-design.md (AP§13.4).

## Verification floor

- Format: `cargo fmt --all --check`
- Changed crates: `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 cargo test --locked --no-fail-fast -p zygo-config -p zygo-core -p zygo-proxy -p zygo-launch -p zygo -p zygo-scan`
- CI plan: `python3 -m unittest discover -s scripts/ci -p '*_test.py'`
- Premise records: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| N1 | Prove with the real agy and a real Google login that gateway mode wins (5 🥟; a failure stops N6) | — | DONE | judgment | 55d3e08af; acceptance pass |
| N2 | A plain `zygo agy` is native, with no profile line and no leftover gateway (3 🥟) | — | DONE | implementation | 06c1f68aa; acceptance pass |
| N3 | One function resolves the mode of an agy launch; the config check refuses bad panes (5 🥟) | — | DONE | implementation | 9879efb10; acceptance pass |
| N4 | The proxy serves the role list with limits on the genai route (5 🥟) | — | DONE | implementation | 76e354af1; acceptance pass |
| N5 | Text and tool calls pass the genai route to a provider and back (13 🥟) | N4 | DONE | judgment | c4fd0b70d; acceptance pass |
| N6 | `zygo agy --profile <name>` starts agy on the proxy after the proof (20 🥟) | N1, N2, N3, N5 | DONE | judgment | fdb47b389; acceptance pass |
| N7 | Thinking passes the genai route and returns through the thought signature (8 🥟) | N5 | DONE | judgment | 323c0cfcf; acceptance pass |
| N8 | Titles and small requests are answered; web search is refused clearly (5 🥟) | N7 | DONE | implementation | 7ba46fb5c; acceptance pass |
| N9 | A conversation continues only in the mode that made it (13 🥟) | N6, N8 | DONE | judgment | 21171b499; acceptance pass |
| N10 | The live check with the real agy passes; the documents and grades are correct (8 🥟) | N9 | DONE | judgment | d8cf190ce; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-22 | Graph created from docs/specs/2026-12-22-agy-proxy-design.md. |
| 2026-12-22 | completion review: f5301b16c |
