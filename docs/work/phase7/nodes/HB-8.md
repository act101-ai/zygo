# HB-8 — The cost of a long prompt on a GPT `openai` route uses the vendor's long-prompt price

**Size:** 1 🥟 (the page check can reduce it to no row)
**Capability:** implementation
**Spec:** design.md §2 item 7, §5; D7
**Files:** `crates/zygo-config/data/catalog.toml`, `crates/zygo-config/tests/prices.rs`
**Consumes:** —
**Produces:** for each GPT model whose own vendor price page states the tier: `long_context = { above = 272000, input = 2 × input, output = 1.5 × output, cache_read = 2 × cache_read, cache_write = … }` on its `openai` route (the values the page gives), a comment that cites the page URL, and `verified_on` = the check date; the `codex` routes stay unpriced.
**Seams:** `defaults().catalog` and `Prices::cost` (`crates/zygo-config/tests/prices.rs`).
**Acceptance:** `cargo test --locked -p zygo-config --test prices` → exit 0; `builtin_long_context_tier_is_the_haiku_row_only` (line 395) becomes a test of the set of rows with a tier (the Haiku row and each GPT row that the page check confirmed); a cost case shows that 272,001 input tokens take the tier and 272,000 do not, for one confirmed GPT row.
**Premises:** the vendor page check, one per GPT model of the catalog (design.md §5). Outcomes: the page states the tier → the row gets it; the page does not state it → no tier, and the Log names the model and the page; no page can be read (no network access in the node) → an `open` row for the operator with the list of models and URLs, and the node waits; no model is confirmed → the node changes only the test name and comment to state the checked set, and the backlog line closes with the evidence.
