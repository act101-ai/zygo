# token-hygiene Work Graph

<!-- work-graph -->

**Goal:** Expand `zygo-shaping` with `js-test`, declarative O-C9 TOML filters, and user/approved-repo filter files; add missed-savings and `--daily` reporting to `zygo usage`; deliver secret-redacted `zygo learn` over transcripts and opt-in `0600` live capture; enable `mimalloc` (`no_thp`) on `musl`; and decode Windows OEM/ANSI console code pages.
**Authority:** design.md; decisions.md; `docs/specs/2026-11-24-output-shaping-design.md`; `docs/specs/2026-12-03-plugin-host-design.md`
**Run:** parallel=3 · worktrees=.worktrees/token-hygiene/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target, with a name filter where the target is large; no full-suite or package-wide run — `CLAUDE.md`
- Each test finishes in 10 s or less — `CLAUDE.md`
- Format: `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` pass — `CLAUDE.md`
- A test that loads a default-set plugin builds the plugin first with `sh scripts/build-plugins.sh zygo-shaping` — `CLAUDE.md`
- `learn.capture` follows the configuration scope rule across team, user, repository, profile, loadout pane, launch flag and session verb layers — `CLAUDE.md`; D12
- `usage.db` holds closed-list command names and byte counts only, never raw command inputs, paths or tool outputs — design.md §4.2; D11
- Every text field written by live friction capture or emitted by `zygo learn` passes secret redaction first and fails closed on a block, timeout or error — design.md §4.4; D4; D5; D12
- `zygo-shaping` declares zero host filesystem and git rights; custom user and approved `.zygo/filters.toml` rules arrive through its launch plugin config snapshot — design.md §4.1; D10

## Verification floor

- Plugins: `sh scripts/build-plugins.sh zygo-shaping` and `cargo test --manifest-path plugins/Cargo.toml --all`
- Rust: `cargo fmt --all --check`, `cargo fmt --manifest-path plugins/Cargo.toml --all --check`, then `cargo test --locked --no-fail-fast -p <crate>` for each changed crate: `zygo-core`, `zygo-results`, `zygo-config`, `zygo-usage`, `zygo-redact`, `zygo-proxy`, `zygo-work`, `zygo-mcp`, `zygo-hooks`, `zygo-plugins`, `zygo-launch`, `zygo-scan`, `zygo`
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| TH-1 | Cross-platform Windows OEM/ANSI console code-page text decoder in `zygo-core`, wired into `Stored::text` and host subprocess readers (D13) · 3 🥟 | — | DONE | implementation | 7ea72d63; acceptance pass |
| TH-2 | Linux `musl` global allocator (`mimalloc` with `no_thp`) in `zygo` binary keeping unwind panic recovery intact (D13) · 1 🥟 | TH-1 | DONE | mechanical | 20a9182d; acceptance pass |
| TH-3 | Core shaping text-reuse guard for non-placed filters, structured machine-output flag exclusions, and `JsTest` runner classification (D8, D9) · 3 🥟 | — | DONE | implementation | 2e349dda; acceptance pass |
| TH-4 | Declarative O-C9 TOML filter engine and `js-test` (`vitest` and `jest`) runner view in `zygo-shaping` (D3, D7, D9, D10) · 5 🥟 | TH-3 | DONE | implementation | dc2ba3cb; acceptance pass |
| TH-5 | First-party declarative TOML filter wave in `zygo-shaping` (12 build, install, lint, infra and CI filters) with real fixtures and 20% savings check (D3, D9) · 5 🥟 | TH-4 | DONE | implementation | a786f33f; acceptance pass |
| TH-6 | User `filters.toml` and `zygo workspace approve`-gated `.zygo/filters.toml`, `zygo config check` validation, and launch snapshot into `[plugin.zygo-shaping]` (D6, D10) · 5 🥟 | TH-2, TH-4 | DONE | judgment | b41bd37b; acceptance pass |
| TH-7 | Scoped `learn.capture` setting across all eight configuration layers, `zygo config check` validation, and launch resolution (D5, D12) · 3 🥟 | TH-1, TH-6 | DONE | implementation | c0a80b27; acceptance pass |
| TH-8 | Additive `untrimmed` usage table, carry-priced missed-savings query, and `--daily` UTC rollup query in `zygo-usage` (D11) · 3 🥟 | TH-3 | DONE | implementation | fe9d4375; acceptance pass |
| TH-9 | Trim-hook `untrimmed` observation writes and `zygo usage` missed-savings breakdown plus `--daily` text and JSON output (D11) · 2 🥟 | TH-5, TH-8 | DONE | implementation | 8d29cc72; acceptance pass |
| TH-10 | Secret-redacted `0600` `LearnStore`, Claude Code and OpenCode transcript CLI-correction scanner, and proxy `content_redaction` token capture (D4, D5, D12) · 5 🥟 | TH-7 | DONE | judgment | 2aec8ed6; acceptance pass |
| TH-11 | Live hook and MCP friction capture for `cli_correction`, `guard_friction`, and `shaper_readback` when `learn.capture` is on (D5, D12) · 3 🥟 | TH-9, TH-10 | DONE | implementation | 419486a2; acceptance pass |
| TH-12 | `zygo learn` CLI (`--all`, `--since`, `--min-occurrences`, `--output`, `--json`, `clear`, `capture`), `--learn-capture` launch flag, `/zygo:learn` slash verb, and `zygo gc` cleanup (D4, D5, D12) · 5 🥟 | TH-2, TH-6, TH-9, TH-11 | DONE | implementation | 598e9afe; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-16 | Graph created from design.md (12 nodes, 43 🥟). |
| 2026-12-17 | completion review: 77901c07 |
