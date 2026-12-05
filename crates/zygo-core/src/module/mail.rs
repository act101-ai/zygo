//! The `[features]` key `mail` and the declarations of the segments `name` and `mail` (HC§6.2 rule 2). The module
//! `mail` moved out of the binary into the plugin `zygo-mail` of the default set (plugin host design PH§6.1, PH§6.13;
//! PH-21): the plugin gives the MCP tools `mail_send`, `mail_read` and `mail_list`, the verb `mail` and the text of the
//! segments `name` and `mail`; its manifest names this key as its `toggle` (D21). The key keeps its default and its
//! sources. The frame keeps the declarations of the two segments ([`SEGMENTS`]), because the layout and drop checks,
//! the color settings and the drop rule read them without a plugin; `plugins/zygo-mail/zygo/plugin.toml` lists the
//! same table. The verb `mail` stays a core verb of `base` (its command line, `watch` and `sync`, PH-22 and PH-23).

use super::{Line, SegDecl, Slot, ToggleKey, ViewUse, OPEN};

/// The plugin of the default set that replaces the module `mail`.
pub(super) const PLUGIN: &str = "zygo-mail";

pub(super) const TOGGLE: ToggleKey = ToggleKey { key: "mail", default: true, profile: false, view: ViewUse::Both, session: false };

/// The tools of the plugin (WA-3.5, FM§6.14).
pub(super) const SEND: &str = "mail_send";
pub(super) const READ: &str = "mail_read";
pub(super) const LIST: &str = "mail_list";

/// The segments of the plugin: pinned, on line 1, graded by A-9 (FM§6.14).
pub(super) static SEGMENTS: [SegDecl; 2] = [
    SegDecl { name: "name", gate: OPEN, line: Line::One, pinned: true, slots: &[Slot { name: "name", default: "bold" }], capability: "A-9" },
    SegDecl { name: "mail", gate: OPEN, line: Line::One, pinned: true, slots: &[Slot { name: "mail", default: "yellow" }], capability: "A-9" },
];
