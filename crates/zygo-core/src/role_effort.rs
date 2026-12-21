use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

/// The built-in roles that carry default reasoning effort (D15).
pub const BUILTIN_ROLES: [&str; 7] = ["lead", "design", "plan", "triage", "review", "code", "read"];

/// Returns `true` when `role` is one of [`BUILTIN_ROLES`].
pub fn is_builtin_role(role: &str) -> bool {
    BUILTIN_ROLES.contains(&role)
}

/// Reasoning effort level for a zygo-owned role (D15, D17).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoleEffort {
    Low,
    #[default]
    Medium,
    High,
}

impl RoleEffort {
    /// D15 default effort for a built-in role: `high` for `triage`, `medium` for all others.
    pub fn default_for(role: &str) -> Self {
        match role {
            "triage" => Self::High,
            _ => Self::Medium,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

impl fmt::Display for RoleEffort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RoleEffort {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            _ => Err("must be low, medium or high"),
        }
    }
}
