# Phase 7 high backlog fixes — design

## 1. Intent

Close the open high lines of `backlog.md` (section "High (in progress)"), then prepare the release v0.6.7 (D10). Each fix is small and has a test. Where a fix changes a spec, the node writes a dated amendment in that spec section. The triage of 2026-12-06 checked each line against `phase-7` (d63ad5af).

## 2. Items

The 12 high lines give 11 open items and 1 refuted line. Items 5 and 6 share one node because both change `renew` (`crates/zygo-proxy/src/kind/codex.rs:316`).

| # | Backlog tag | Verdict | Fix | Spec amended | Row | Node |
|---|---|---|---|---|---|---|
| 1 | plugin-host:140 | refuted: fixed by a37a8e58 (fix pass 2) | none; the line moves to the closed section of `backlog.md` | — | — | — |
| 2 | phase5:99 | confirmed | `text_secret_loader` (`crates/zygo-plugin-host/src/session.rs:113-138`) adds the act-lite store pass through `zygo_redact::secret_pass::check` when `repo` is `Some`, as mail does (`crates/zygo-redact/src/secret_pass.rs:25-31`; outcome map as `crates/zygo-plugin-host/src/imports/ext.rs:191-195`). A store that cannot be read refuses: "secret check did not run". | SL§6.7 "Secret pass" (`docs/specs/2026-11-30-status-line-design.md:313`) | D2 | HB-1 |
| 3 | phase5:100 | confirmed | `store` also runs `secret(program)` after the text pass and refuses when the program holds a secret: `plugins/zygo-work/src/plan_report.rs:80-107`, mirror `crates/zygo-work/src/plan_report.rs:108-134`; verb path `plugins/zygo-work/src/verb.rs:240`. The plugin digest changes, so the act101 pin cycle follows (§4). | SL§6.7 "Secret pass" | D3 | HB-2, HB-3 |
| 4 | phase6:18 | confirmed | `zygo auth server add\|list\|rm` for `cfg.server.token`; `key_add`, `key_list`, `key_rm` and `keychain_name` take `(label, Option<&KeyRef>)`; `zygo auth list` prints a `server` line; a provider named `server` keeps its name; no `status`. | A§5.7 (`docs/specs/2026-12-03-auth-providers-design.md:142`) | D4 | HB-6 |
| 5 | phase6:52, phase6:68 | confirmed | Codex 0.173.0 locks `auth.lock`, zygo locks `auth.json.lock` (`codex.rs:61`). `renew` takes `auth.lock` (created 0600 when missing), then `auth.json.lock`, with a bounded wait that ends in `lock_failed`. Live premise PA7 (§5). | A§5.6 "Refresh", A§7 (PA7) | D5 | HB-4 |
| 6 | phase6:77 | confirmed | In `renew`, under the lock: `auth.json.zygo-recovery` is promoted when it parses and its access-token `exp` is later than that of `auth.json` (write back, then remove); else it is removed. A stale recovery file is removed after each good write back. `current()` takes the locked path when the recovery file exists (`codex.rs:290-300`, `:364-397`). | A§5.6 "Refresh" | D6 | HB-4 |
| 7 | phase6:41 | confirmed | A `long_context` tier on the GPT `openai` routes of `crates/zygo-config/data/catalog.toml`, only for a model whose own vendor price page states it; the catalog comment cites the page; `verified_on` is updated. Test `crates/zygo-config/tests/prices.rs:395-403` and a cost case 272,001 against 272,000 input tokens. Premise: the page check (§5). | — | D7 | HB-8 |
| 8 | phase5:187 | confirmed | `TOOL_CALL_STATS_SQL` (`crates/zygo-usage/src/query.rs:221`): `module` and `tool` become `''` unless `typeof() = 'text'`; `failed` is `COALESCE(SUM(ok = 0), 0)`. | — (implements HC§6.13 (1)) | — | HB-9 |
| 9 | phase6:21 | confirmed | `SessionState::status()` (`crates/zygo-proxy/src/session.rs:406-408`) uses `pin::parse(&r.model).model` (`crates/zygo-config/src/pin.rs:15`) for the catalog key and the shown model. | — | — | HB-10 |
| 10 | phase6:19 | confirmed | `Auto::set_reporting` (`crates/zygo-config/src/keys.rs:280-301`) reads the key file before the OS write; a read error leaves the OS store unchanged. A delete that fails after the OS write returns `Ok` with a stale-file report. `key_add` (`crates/zygo/src/cmd/auth.rs:269`) prints the true message with the file path, not `other`, and exits 1. | — | D8 | HB-5 |
| 11 | phase5:150 | confirmed | `Update::external` (`crates/zygo-plugins/src/marketplace.rs:378-388`) drops the `sha` filter. An entry moved when `repo`, `git_ref` or `sha` differs from the stored `Origin` (`crates/zygo-plugins/src/store.rs:65-72`). `Change` gets `old_source` and `new_source`. The update pin is written only for entries without `sha`. | PS§6.8 row `zygo marketplace update` (`docs/specs/2026-12-01-plugin-sources-design.md:224-232`) | D9 | HB-7 |
| 12 | phase5:180 | confirmed | `snapshot_delivery` (`crates/zygo-launch/src/adapter.rs:174`, the `Err` arm): after `plugins: partial`, push the `NotApplied` line of `style::choose(&req.selection.output_style, &[])`. | — (implements the PS§6.6 table) | — | HB-11 |

The node HB-12 prepares v0.6.7: the workspace version 0.6.6 becomes 0.6.7 in `Cargo.toml` and `Cargo.lock`. It makes no tag and no push.

## 3. Non-goals

- The medium, low and unsure lines of `backlog.md`.
- `zygo auth server status` (D4).
- A rollback of the OS key store write (D8).
- The release itself: the tag, the push and the release workflow run.

## 4. Release dependency: the act101 pin cycle

The fix of item 3 changes the first-party plugin `zygo-work`. Its digest is pinned in `crates/zygo-plugins/data/act101-approved.toml:37-38`. The new code reaches users only after the plugin cycle of PH§6.10 (`docs/specs/2026-12-03-plugin-host-design.md:246`):

1. The release `plugins` job builds the plugins and opens a change in the act101 repository (`.github/workflows/release.yml:21-29`).
2. The act101 change merges and act101 gets a tag. This is outside this repository.
3. `sh scripts/pin-builtin-marketplace.sh <tag>` writes the pin.
4. The zygo release ships the pin.

Steps 1 and 2 are outward-facing. HB-3 records them as an `open` row for the operator, then does step 3. HB-12 depends on HB-3, so v0.6.7 ships the pin. The `plugins` job runs only on a `v*` tag push (`release.yml:4`). So step 1 needs either a run before the v0.6.7 tag or a plugin change that the operator opens by hand. The `open` row of HB-3 asks for this choice.

## 5. Premises

- **PA7 (item 5).** Live, by the method of PA2 Part A (`docs/premises.md` row PA2): made-up tokens, a scratch `CODEX_HOME`, `CODEX_REFRESH_TOKEN_URL_OVERRIDE` at a recorder, `strace -f -e flock,fcntl` on Codex 0.173.0. Claim: while zygo holds `auth.lock`, Codex makes no refresh POST. Risk: when Codex uses `fcntl` locks, not `flock`, the lock call of the fix changes. A new row PA7 in `docs/premises.md` with its record in `fixtures/`. PA4 and PA6 are already names in the auth providers design, so the new id is PA7.
- **Vendor page check (item 7).** For each GPT model of the catalog, its own price page on the vendor site must state the long-prompt price (over 272K input tokens: 2x input and cache, 1.5x output). A model whose page does not state it gets no tier.
