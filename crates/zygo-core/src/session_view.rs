use serde::{Deserialize, Serialize};

use crate::session_dir::{write_atomic, SessionDir};
use crate::Agent;

/// The most bytes `SessionView::load` reads from `view.json`: 1 MiB (SL-8 L4). zygo writes a few KiB.
pub const VIEW_MAX: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionView {
    pub session: String,
    pub agent: Agent,
    pub main_role: String,
    pub effective_role: Option<String>,
    pub role_prompt: Option<String>,
    pub user_prompt: Option<String>,
    pub profile: Option<String>,
    pub profile_prompt: Option<String>,
    pub work_item: Option<WorkItemView>,
    pub legend: Vec<LegendEntry>,
    pub disabled_roles: Vec<String>,
    pub work_units: bool,
    pub results: bool,
    #[serde(default = "default_true")]
    pub compact_tool: bool,
    pub navigation: bool,
    /// The delivered navigation plugin of the launch: `act101` or `act-lite` (navigation plugin choice design NP§6.3);
    /// `None` without navigation. A view with `navigation` true and no name (a `view.json` without the field) reads as
    /// act-lite (NP-C3). `None` writes no key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation_plugin: Option<String>,
    #[serde(default = "default_trim_threshold")]
    pub trim_threshold_bytes: u64,
    #[serde(default = "default_head_lines")]
    pub head_lines: u32,
    #[serde(default = "default_tail_lines")]
    pub tail_lines: u32,
    /// `[results] shape` of the launch (output shaping O§9, O§11); `true` for a `view.json` without the field.
    #[serde(default = "default_true")]
    pub shape: bool,
    /// Set by the launcher for a workspace member (AU58, AU72); `None` for every other launch
    /// and for a `view.json` without the field.
    #[serde(default)]
    pub workspace: Option<ViewWorkspace>,
    /// The repository top level of the launch directory, where `work_verdict` runs git (decision records D§13 item 6);
    /// `None` when the launcher holds no top level: outside a repository, git failed or passed its time bound, a non-UTF-8
    /// path, or a `view.json` without the field (an older launcher).
    #[serde(default)]
    pub repo_root: Option<String>,
    /// `[features] mail` of the launch (M§8, M§8a): item 8 of the session text; `false` for a `view.json` without the field.
    #[serde(default)]
    pub mail: bool,
    /// `[limits] lead_edit_lines` of the launch (lead quick-edit design L§6.7); 40 for a `view.json` without the field.
    #[serde(default = "default_lead_edit_lines")]
    pub lead_edit_lines: u32,
    /// `[limits] lead_edit_files` of the launch (L§6.7); 5 for a `view.json` without the field.
    #[serde(default = "default_lead_edit_files")]
    pub lead_edit_files: u32,
    /// The version of the zygo launcher that wrote the view (client model design K§6.5.5, K§6.6): the HUD compares
    /// `update.json` `latest` with it. `None` for a `view.json` without the field (an older launcher); writes no key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zygo_version: Option<String>,
    /// The client version that the launcher read with `<program> --version` (§7.2 `agent_version`, K§6.6); `None` when
    /// the probe gave no version and for a `view.json` without the field; writes no key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_version: Option<String>,
    /// The flag `[update.clients.<id>] announce` of the session's client at launch (client model design K§6.5.4
    /// "Flag", phase 5 D91): the HUD, `zygo status`, `zygo doctor` show the client update notice only when it is on.
    /// `false` for a `view.json` without the field; writes no key when `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub announce_client_updates: bool,
    /// The `statusline` object of the launch (status line design SL§6.5 "Session form"): only the valid keys of user
    /// config `[statusline]`, written by the launcher. `None` when user config sets no valid key, and for a `view.json`
    /// without the field; writes no key. Any JSON value loads; the hook reads it through
    /// `crate::statusline::Settings::read`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statusline: Option<serde_json::Value>,
    /// The `default_on` plugins of the selection (`<marketplace>:<plugin>`) that the launch did not load: no store
    /// copy, or a zygo part refused or not compiled (D68). The HUD ends line 1 with a notice when it is not empty.
    /// Empty for a `view.json` without the field; writes no key when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins_missing: Vec<String>,
    /// The top-level fields of `view.json` that this zygo does not know; a save puts them back, so a read, change and
    /// save of the view (the member hooks, H1) keeps the fields of a newer zygo (the AU78 pattern of `workspace.json`).
    /// `workspace`, its `member`, its `resume_note` and each `interrupted` entry keep theirs the same way (R5).
    #[serde(flatten)]
    pub extra: UnknownFields,
}

/// Each field that has a serde default holds that default; `agent` is `Agent::DEFAULT`; every other field is empty or `false`.
impl Default for SessionView {
    fn default() -> Self {
        SessionView {
            session: String::new(),
            agent: Agent::DEFAULT,
            main_role: String::new(),
            effective_role: None,
            role_prompt: None,
            user_prompt: None,
            profile: None,
            profile_prompt: None,
            work_item: None,
            legend: Vec::new(),
            disabled_roles: Vec::new(),
            work_units: false,
            results: false,
            compact_tool: default_true(),
            navigation: false,
            navigation_plugin: None,
            trim_threshold_bytes: default_trim_threshold(),
            head_lines: default_head_lines(),
            tail_lines: default_tail_lines(),
            shape: default_true(),
            workspace: None,
            repo_root: None,
            mail: false,
            lead_edit_lines: default_lead_edit_lines(),
            lead_edit_files: default_lead_edit_files(),
            zygo_version: None,
            agent_version: None,
            announce_client_updates: false,
            statusline: None,
            plugins_missing: Vec::new(),
            extra: UnknownFields::default(),
        }
    }
}

/// The fields of a `view.json` object that this zygo does not know (the AU78 pattern of `workspace.json`). Only a load
/// fills it and a save writes it back. Its map is private and the type has no setter, and no code adds a key. The
/// type still derives a public `Deserialize`, so code could build a value by deserializing a map whose key is a known
/// field name; `save` would then write that key twice and `load` would refuse the file (duplicate field). A literal of
/// another crate takes the empty value with `..Default::default()` (H1 review round 2 R6, round 3 S5).
///
/// Another crate cannot read the map field (E0616, private field):
///
/// ```compile_fail,E0616
/// let _ = zygo_core::session_view::SessionView::default().extra.0.is_empty();
/// ```
///
/// ```
/// let v = zygo_core::session_view::SessionView { session: "s".into(), ..Default::default() };
/// assert_eq!(v.extra, Default::default());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UnknownFields(serde_json::Map<String, serde_json::Value>);

fn default_true() -> bool {
    true
}

fn default_trim_threshold() -> u64 {
    16384
}

fn default_head_lines() -> u32 {
    60
}

fn default_tail_lines() -> u32 {
    20
}

/// The highest `[limits] lead_edit_lines` (lead quick-edit design L§6.7).
pub const LEAD_EDIT_LINES_MAX: u32 = 1000;
/// The highest `[limits] lead_edit_files` (L§6.7).
pub const LEAD_EDIT_FILES_MAX: u32 = 50;

fn default_lead_edit_lines() -> u32 {
    40
}

fn default_lead_edit_files() -> u32 {
    5
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkItemView {
    pub unit: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegendEntry {
    pub role: String,
    pub description: String,
    pub custom: bool,
}

/// The membership marker that the launcher records (workspaces design AU58).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub ws_id: String,
    pub pane: String,
    /// The member name (M§6, M§9a), written by the launcher; none for an unnamed member and in an older view. A value
    /// that is not a string reads as none (AU78, ML-7 review round 1, F5).
    #[serde(default, deserialize_with = "lenient_name", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `true` for a direct member (automatic enlistment, E AU1): `pane` is its member key, on no pane. Absent means
    /// `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub direct: bool,
    #[serde(flatten)]
    pub extra: UnknownFields,
}

/// A string is kept; any other JSON value reads as none (the form of `MemberRecord.name` in zygo-workspace).
fn lenient_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => Some(s),
        _ => None,
    })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubagentRef {
    pub agent_id: String,
    pub agent_type: String,
    #[serde(flatten)]
    pub extra: UnknownFields,
}

/// The inputs of the resume note (W§9.4, AU72).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ResumeNote {
    pub clean_stop: bool,
    pub interrupted: Vec<SubagentRef>,
    pub closed_units: Vec<String>,
    /// The agent session that these inputs belong to: the id that `ws run` resumes, or none for a fresh start (W§9.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_session: Option<String>,
    #[serde(flatten)]
    pub extra: UnknownFields,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewWorkspace {
    pub member: Member,
    pub resume_note: Option<ResumeNote>,
    #[serde(flatten)]
    pub extra: UnknownFields,
}

impl SessionView {
    /// Lead quick-edit design L§6.8: quick edit is on for this view when the client has the rule, the effective role
    /// is the main role, and the two limits are not 0.
    pub fn lead_quick_edit(&self) -> bool {
        self.agent.spec().lead_quick_edit && self.effective_role.as_deref() == Some(self.main_role.as_str()) && !self.lead_edit_limit().contains(&0)
    }

    /// The lead edit limit that the hook and the session text use: `[lead_edit_lines, lead_edit_files]`, with a value
    /// above its range (L§6.7: 1000 lines, 50 files) read as 0. The launcher writes values of a checked config, so a
    /// value above the range is not the launcher's, and 0 refuses each lead edit.
    pub fn lead_edit_limit(&self) -> [u32; 2] {
        let in_range = |value: u32, max: u32| if value > max { 0 } else { value };
        [in_range(self.lead_edit_lines, LEAD_EDIT_LINES_MAX), in_range(self.lead_edit_files, LEAD_EDIT_FILES_MAX)]
    }

    /// The copy of the module toggle `key` in the view (FM§6.3); `None` for a key that the view does not hold.
    pub fn toggle(&self, key: &str) -> Option<bool> {
        match key {
            "results" => Some(self.results),
            "work_units" => Some(self.work_units),
            "compact_tool" => Some(self.compact_tool),
            "mail" => Some(self.mail),
            _ => None,
        }
    }

    /// Sets the copy of the module toggle `key` to `on` (FM§6.3); `false`, and no change, for a key that the view does
    /// not hold.
    pub fn set_toggle(&mut self, key: &str, on: bool) -> bool {
        let field = match key {
            "results" => &mut self.results,
            "work_units" => &mut self.work_units,
            "compact_tool" => &mut self.compact_tool,
            "mail" => &mut self.mail,
            _ => return false,
        };
        *field = on;
        true
    }

    /// Reads `view.json`. A FIFO does not make the read wait: on unix the open is `O_NONBLOCK`, and a FIFO is the
    /// error `<path>: is a FIFO`; every other entry gives the result of a plain read (`O_NONBLOCK` is cleared before
    /// it). A link is refused: on unix the open is `O_NOFOLLOW`, so a link is an open error; elsewhere `refuse_link` checks
    /// `symlink_metadata` before the open. A file larger than `VIEW_MAX`
    /// (1 MiB) is the error `<path>: larger than <VIEW_MAX> bytes`; the read stops one byte past the cap (SL-8 L4, D2,
    /// 2026-12-07; this reverses FIX-22 "a link is followed, no size cap"). Because of the `O_NONBLOCK`
    /// open, for a device that waits at open, such as a tty with no carrier, the wait moves from the open to the
    /// read; the read result is unchanged.
    pub fn load(dir: &SessionDir) -> anyhow::Result<Self> {
        Self::read(dir, false)
    }

    /// `load` that follows a link, with the same `O_NONBLOCK`, FIFO check and `VIEW_MAX` cap. Only the member
    /// `SessionStart` uses it, to print the session text when `view.json` is a link; the member part still refuses
    /// the link (D2).
    pub fn load_through_link(dir: &SessionDir) -> anyhow::Result<Self> {
        Self::read(dir, true)
    }

    fn read(dir: &SessionDir, follow: bool) -> anyhow::Result<Self> {
        use std::io::Read;
        let path = dir.view_json();
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let nofollow = if follow { 0 } else { libc::O_NOFOLLOW };
            options.custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC | nofollow);
        }
        #[cfg(not(unix))]
        if !follow {
            refuse_link(&path)?;
        }
        let mut f = options.open(&path).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileTypeExt;
            use std::os::unix::io::AsRawFd;
            if f.metadata()?.file_type().is_fifo() {
                anyhow::bail!("{}: is a FIFO", path.display());
            }
            let fd = f.as_raw_fd();
            // SAFETY: `fd` is the open descriptor of `f`, which lives for the call.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            if flags == -1 {
                return Err(std::io::Error::last_os_error().into());
            }
            // SAFETY: `fd` is the open descriptor of `f`, which lives for the call.
            if unsafe { libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK) } == -1 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        let mut bytes = Vec::new();
        f.by_ref().take(VIEW_MAX + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > VIEW_MAX {
            anyhow::bail!("{}: larger than {VIEW_MAX} bytes", path.display());
        }
        let mut view: SessionView = serde_json::from_slice(&bytes)?;
        // Status line design SL§6.2: the removed key `statusline_style` is not kept, so a save does not write it.
        view.extra.0.remove("statusline_style");
        Ok(view)
    }

    /// Unique temp file, then rename.
    pub fn save(&self, dir: &SessionDir) -> anyhow::Result<()> {
        write_atomic(&dir.view_json(), &serde_json::to_vec(self)?)
    }
}

/// The link check of `SessionView::load` on a system without `O_NOFOLLOW`: a link, also a dangling one, is the error
/// `<path>: is a link`; a regular file and a missing path pass (the open reports a missing path). The check and the open
/// are two steps: a link made between them is followed, and the `VIEW_MAX` cap still bounds the read (J5, D4).
#[cfg_attr(unix, allow(dead_code))]
fn refuse_link(path: &std::path::Path) -> anyhow::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => anyhow::bail!("{}: is a link", path.display()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::Member;
    use serde_json::json;

    const WS: &str = "0123456789abcdef";
    const KEY: &str = "kabcdefgh";

    #[test] // E§6: absent means false
    fn enlist_marker_direct_defaults_false() {
        let m: Member = serde_json::from_value(json!({"ws_id": WS, "pane": KEY})).unwrap();
        assert!(!m.direct);
        assert_eq!(m, Member { ws_id: WS.into(), pane: KEY.into(), ..Member::default() });
    }

    #[test]
    fn enlist_marker_direct_round_trips() {
        let m = Member { ws_id: WS.into(), pane: KEY.into(), name: Some("phase-5".into()), direct: true, ..Member::default() };
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v, json!({"ws_id": WS, "pane": KEY, "name": "phase-5", "direct": true}));
        assert_eq!(serde_json::from_value::<Member>(v).unwrap(), m);
    }

    #[test] // a pane member: the bytes are those of a view before the field existed
    fn enlist_marker_without_direct_is_written_as_before() {
        let m = Member { ws_id: WS.into(), pane: KEY.into(), name: Some("lead".into()), ..Member::default() };
        assert_eq!(serde_json::to_string(&m).unwrap(), r#"{"ws_id":"0123456789abcdef","pane":"kabcdefgh","name":"lead"}"#);
    }

    #[cfg(unix)]
    fn dir_with_view(tmp: &tempfile::TempDir) -> crate::session_dir::SessionDir {
        let dir = crate::session_dir::SessionDir::new(tmp.path().to_path_buf());
        dir.create().unwrap();
        dir
    }

    #[cfg(unix)]
    fn valid_view_bytes() -> Vec<u8> {
        serde_json::to_vec(&super::SessionView::default()).unwrap()
    }

    #[cfg(unix)]
    #[test] // SL-8 L4: a link is refused, also one to a device that never ends
    fn load_refuses_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = dir_with_view(&tmp);
        let _ = std::fs::remove_file(dir.view_json());
        std::os::unix::fs::symlink("/dev/zero", dir.view_json()).unwrap();
        let e = super::SessionView::load(&dir).unwrap_err().to_string();
        assert!(e.starts_with(&format!("{}: ", dir.view_json().display())), "{e}");
        let target = tmp.path().join("real.json");
        std::fs::write(&target, valid_view_bytes()).unwrap();
        std::fs::remove_file(dir.view_json()).unwrap();
        std::os::unix::fs::symlink(&target, dir.view_json()).unwrap();
        assert!(super::SessionView::load(&dir).is_err());
        // The member `SessionStart` reads the session text through a link, with the same cap and FIFO check.
        assert!(super::SessionView::load_through_link(&dir).is_ok());
    }

    #[cfg(unix)]
    #[test] // J5: the link check refuses a link, also a dangling one; a regular file and a missing path pass
    fn link_check_refuses_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real.json");
        std::fs::write(&real, valid_view_bytes()).unwrap();
        assert!(super::refuse_link(&real).is_ok());
        assert!(super::refuse_link(&tmp.path().join("missing.json")).is_ok());
        let link = tmp.path().join("link.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let e = super::refuse_link(&link).unwrap_err().to_string();
        assert_eq!(e, format!("{}: is a link", link.display()));
        let dangling = tmp.path().join("dangling.json");
        std::os::unix::fs::symlink(tmp.path().join("gone.json"), &dangling).unwrap();
        assert!(super::refuse_link(&dangling).is_err());
    }

    #[cfg(unix)]
    #[test] // SL-8 L4: one byte over the cap is refused, the cap itself is read
    fn load_refuses_a_file_over_the_cap() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = dir_with_view(&tmp);
        let mut ok = valid_view_bytes();
        ok.resize(super::VIEW_MAX as usize, b' ');
        std::fs::write(dir.view_json(), &ok).unwrap();
        assert!(super::SessionView::load(&dir).is_ok());
        ok.push(b' ');
        std::fs::write(dir.view_json(), &ok).unwrap();
        let e = super::SessionView::load(&dir).unwrap_err().to_string();
        assert!(e.contains("larger than"), "{e}");
    }
}
