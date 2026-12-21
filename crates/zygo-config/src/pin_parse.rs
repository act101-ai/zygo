//! The baseline pin of the built-in marketplace `zygo` (MK§6.5, D17, D12, D40): the baseline commit of the tag
//! `v<version>` and the compiled-in code digests of each default plugin that has code (used by
//! `first_party::is_first_party` for privileged first-party host rights under D40). Semantic-version compatibility
//! updates (D12) select newer compatible tags for non-privileged content without altering this compiled-in baseline
//! evidence. The release writes the pin file (`pin_digests render`); `build.rs` compiles the file that
//! `ZYGO_MARKETPLACE_PIN` names into the binary, and refuses a bad one. This file is also `#[path]`-included by
//! `build.rs`, so it uses `std` and `toml` only.

use std::collections::BTreeSet;

/// The marketplace name of the pin file.
pub const MARKETPLACE: &str = "zygo";

/// The `default_on` plugins that have no code (commands and skills only): the pin file holds no digest for them.
pub const NO_CODE: &[&str] = &["zygo"];

/// The `default_on` plugins that the marketplace lists with an external source: the pin file holds no digest for them.
pub const EXTERNAL: &[&str] = &["act-lite"];

/// A pin file, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// The tag, `v<version>`.
    pub git_ref: String,
    /// The commit of the tag: 40 lower-case hex characters.
    pub commit: String,
    /// `(plugin, digest)` in file order.
    pub approvals: Vec<(String, String)>,
}

/// Why a pin file is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinError {
    /// The text is not TOML of the pin form.
    Malformed(String),
    /// The ref is not `v<version>`.
    Ref { found: String, want: String },
    /// The commit is not 40 hex characters.
    Commit(String),
    /// An approval block is not of marketplace `zygo`, or its digest is not 64 hex characters, or its plugin repeats.
    Approval(String),
    /// A name of `pinned_names()` has no approval block.
    Missing(String),
}

impl std::fmt::Display for PinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PinError::Malformed(e) => write!(f, "the pin file is not valid: {e}"),
            PinError::Ref { found, want } => write!(f, "the pin ref is {found:?}; this build needs {want:?}"),
            PinError::Commit(c) => write!(f, "the pin commit {c:?} is not 40 hex characters"),
            PinError::Approval(e) => write!(f, "the pin approvals are not valid: {e}"),
            PinError::Missing(p) => write!(f, "the pin file has no digest for the default plugin {p}"),
        }
    }
}

impl std::error::Error for PinError {}

fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The `default_on` list of the built-in marketplace data file.
pub fn default_on() -> Vec<String> {
    let t: toml::Table = include_str!("../data/marketplace.toml").parse().expect("built-in marketplace is valid TOML");
    t.get("marketplace")
        .and_then(|m| m.as_array())
        .and_then(|m| m.first())
        .and_then(|m| m.get("default_on"))
        .and_then(|d| d.as_array())
        .map(|d| d.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// The `default_on` names that a pin file must hold: each name that is not in `NO_CODE` and not in `EXTERNAL`, in the
/// order of the data file.
pub fn pinned_names() -> Vec<String> {
    default_on().into_iter().filter(|p| !NO_CODE.contains(&p.as_str()) && !EXTERNAL.contains(&p.as_str())).collect()
}

/// Parses and checks the pin file `text` for the build of `version` (`CARGO_PKG_VERSION`, no `v`).
pub fn parse(text: &str, version: &str) -> Result<Pin, PinError> {
    let t: toml::Table = text.parse().map_err(|e: toml::de::Error| PinError::Malformed(e.message().to_string()))?;
    let get = |k: &str| t.get(k).and_then(|v| v.as_str()).ok_or_else(|| PinError::Malformed(format!("no string `{k}`")));
    let git_ref = get("ref")?.to_string();
    let want = format!("v{version}");
    if git_ref != want {
        return Err(PinError::Ref { found: git_ref, want });
    }
    let commit = get("commit")?.to_string();
    if !hex(&commit, 40) {
        return Err(PinError::Commit(commit));
    }
    let rows = match t.get("approval") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a.clone(),
        Some(_) => return Err(PinError::Malformed("`approval` is not an array of tables".into())),
    };
    let mut approvals = Vec::new();
    let mut seen = BTreeSet::new();
    for r in &rows {
        let s = |k: &str| r.get(k).and_then(|v| v.as_str()).ok_or_else(|| PinError::Approval(format!("an approval has no string `{k}`")));
        let (m, p, d) = (s("marketplace")?, s("plugin")?, s("digest")?);
        if m != MARKETPLACE {
            return Err(PinError::Approval(format!("{p}: marketplace {m:?}, not {MARKETPLACE:?}")));
        }
        if !hex(d, 64) {
            return Err(PinError::Approval(format!("{p}: the digest is not 64 hex characters")));
        }
        if !seen.insert(p.to_string()) {
            return Err(PinError::Approval(format!("{p}: two blocks")));
        }
        approvals.push((p.to_string(), d.to_string()));
    }
    for p in pinned_names() {
        if !seen.contains(&p) {
            return Err(PinError::Missing(p));
        }
    }
    Ok(Pin { git_ref: want, commit, approvals })
}
