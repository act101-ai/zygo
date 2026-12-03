//! Feature toggles (§15.4). Every toggle defaults to `true`, but `workspace_tool` defaults to `false` (workspaces design AU65).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Features {
    pub results: bool,
    pub work_units: bool,
    pub compact_tool: bool,
    /// The MCP tool `workspace_down` (workspaces design AU65). Default `false`. `profile::validate` refuses
    /// `workspace_tool` in a profile (`not a feature key`), and the MCP server applies no profile: it reads this value
    /// from the merged config only. `Merged::apply_profile` itself does not refuse the key.
    pub workspace_tool: bool,
    /// The mail tools and the session mail item (M§8, M§8a). Default true; the consumer applies them only in a workspace member.
    pub mail: bool,
    pub redaction: RedactionFeatures,
}

impl Default for Features {
    fn default() -> Self {
        Features { results: true, work_units: true, compact_tool: true, workspace_tool: false, mail: true, redaction: RedactionFeatures::default() }
    }
}

impl Features {
    /// The value of the module toggle `key` (FM§6.3); `None` for a key with no field.
    pub fn toggle(&self, key: &str) -> Option<bool> {
        match key {
            "results" => Some(self.results),
            "work_units" => Some(self.work_units),
            "compact_tool" => Some(self.compact_tool),
            "workspace_tool" => Some(self.workspace_tool),
            "mail" => Some(self.mail),
            _ => None,
        }
    }

    /// Sets the module toggle `key` to `on` (FM§6.3); `false`, and no change, for a key with no field.
    pub fn set_toggle(&mut self, key: &str, on: bool) -> bool {
        let field = match key {
            "results" => &mut self.results,
            "work_units" => &mut self.work_units,
            "compact_tool" => &mut self.compact_tool,
            "workspace_tool" => &mut self.workspace_tool,
            "mail" => &mut self.mail,
            _ => return false,
        };
        *field = on;
        true
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RedactionFeatures {
    pub secrets: bool,
    pub content: bool,
}

impl Default for RedactionFeatures {
    fn default() -> Self {
        RedactionFeatures { secrets: true, content: true }
    }
}
