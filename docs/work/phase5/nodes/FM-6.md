# FM-6 — The Responses parse of the `compact` tool reads the constant of the registry

**Spec:** feature-modules-design FM§6.5 (items 3, 4, 5; item 1 is built by HC-8 and item 2 by FM-9), FM§9 (the `window.rs` row); host-contract-design HC§6.11 ("P5-13 decides it"); acceptance item 11 (item 10 is proven by the test of HC-8); roadmap row P5-13
**Files:** `crates/zygo-proxy/src/window.rs`
**Consumes:** `COMPACT` (HC-6), `mcp_tool` (HC-8), `SERVER` (HC-8)
**Produces:** —
**Acceptance:** `cargo test --locked -p zygo-proxy` → zero failures, with: a new unit test `window_names_the_tool_by_its_constant` in `window.rs` that reads the source of the file and finds, outside its `#[cfg(test)]` module, no string literal whose value is `compact` or ends with `__compact` (item 11); `crates/zygo-proxy/tests/window.rs`, `responses_window.rs`, `client_tool_names.rs` and each other target of `crates/zygo-proxy/tests/` with no changed file. `responses_compact_tool` (`window.rs:116-125`) builds its suffix from `tools::COMPACT`; its form (`mcp__<server>__compact`, with `<server>` ending in `zygo`) stays in the proxy and does not come from a client descriptor (FM§6.5 item 3). No text that names a tool inside a sentence is changed (FM§6.5 item 4: the sites of `session_text.rs`, `pre_compact.rs`, the mail texts, the marker texts, the guard texts, `down.rs:102`).
**Premises:** the test of FM§13 item 10 (`mcp_server(mcp_tool("zygo", t), t)` is `Some("zygo")` for each client and each declared tool) exists in `crates/zygo-core/tests/client_tools.rs` (HC-8): yes → this node adds nothing for item 10; no → the node adds that test there and names it in its pull request. A proxy test fails after the change: the change is wrong → the node corrects the code and changes no expected value. The scanner of HC-9 flags `window.rs` after the change: the literal is the tool → it reads the constant; not the case → done. The executor cannot run `cargo test` → the default is that the node is not done.

## Plan
