//! The `[features]` key `compact_tool` (HC§6.2 rule 2). The module `compact_tool` moved out of the binary into the
//! plugin `zygo-compact` of the default set (plugin host design PH§6.1, PH§6.13; PH-16): the plugin gives the MCP
//! tool `compact`, and its manifest names this key as its `toggle` (D21). The key keeps its default and its sources.
//! The verb `compact-tool on|off`, which writes the key, stays a core verb of `base`: the user config is core state.

use super::{ToggleKey, ViewUse};

pub(super) const TOGGLE: ToggleKey = ToggleKey { key: "compact_tool", default: true, profile: true, view: ViewUse::Replaces, session: false };
