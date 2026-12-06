//! The `[features]` key `workspace_tool` and the name of its tool (HC§6.2 rule 2). The module `workspace_tool` moved
//! out of the binary into the plugin `zygo-workspace` of the default set (plugin host design PH§6.1, PH§6.13; PH-23):
//! the plugin gives the MCP tool `workspace_down`, and its manifest names this key as its `toggle` (D21). The key
//! keeps its default and its sources. The tool keeps a core row (`crates/zygo-mcp/src/tools/workspace_down.rs`): its
//! text with no session, and the gate of a pane member (`Need::SessionDir`, `Need::View`, `Need::PaneMember`).

use super::{ToggleKey, ViewUse};

pub(super) const TOGGLE: ToggleKey = ToggleKey { key: "workspace_tool", default: false, profile: false, view: ViewUse::No, session: false };

/// The tool of the plugin (WA-4.1, FM§6.14).
pub(super) const DOWN: &str = "workspace_down";
