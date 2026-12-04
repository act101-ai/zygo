# PH-9 — A plugin's MCP tool is listed and called through `zygo mcp`; a fault is an error result that names the plugin

**Size:** 5 🥟
**Spec:** plugin host design PH§6.3 (row "MCP tool"; order and gate rules), PH§6.2 (instances: the MCP server keeps a pool), PH§6.5 (second item); D6, D16
**Files:** `crates/zygo-mcp/src/tools/mod.rs`, `crates/zygo-mcp/src/tools/plugin.rs`, `crates/zygo-mcp/src/server.rs`, `crates/zygo-mcp/src/lib.rs`, `crates/zygo-mcp/tests/plugin_tools.rs`
**Consumes:** `Session::open` (PH-7), `Session::contributions` (PH-7), `Session::call` (PH-7), `Point` (PH-1), `Call` (PH-1), `Outcome` (PH-1)
**Produces:** `zygo_mcp::tools::plugin::PluginTool` (a `Tool` for one plugin contribution)
**Seams:** `build_with` (`crates/zygo-mcp/src/tools/mod.rs:23`) and the MCP server (test target `plugin_tools`, with a session directory whose `plugins.json` names test components in a local store).
**Acceptance:** `cargo test --locked -p zygo-mcp --test plugin_tools` → zero failures, with a test for each of: a plugin tool is in `tools/list` with the plugin's schema, at its place in `order::TOOLS` when the name is listed there and after the core tools otherwise; `tools/call` returns the plugin's result; a trap or deadline gives an error result that names the plugin and the server keeps serving; the gate of the tool's toggle hides it; a session with no `plugins.json` lists the tools of today
**Premises:** the pool size is the builder's (PH§10). The `tools/list` goldens (`crates/zygo-mcp/tests/golden/tools_list/`) do not change: no default-set plugin exists yet.
