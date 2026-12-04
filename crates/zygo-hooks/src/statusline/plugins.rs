//! The HUD segment seam of the plugin host (plugin host design PH§6.3 row "HUD segment"; PH§6.5 fourth item): the
//! segments of the session's plugins and the line `plugin <name> off: faults`. The render places and drops them
//! (`render::render`).

use std::io::Read;
use std::path::Path;

use serde::Serialize;
use zygo_core::esc;
use zygo_core::module::order::LINE_2;
use zygo_core::module::Line;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_plugin_host::session::Session;
use zygo_plugin_host::{Call, Outcome, Point, Reply};
use zygo_proxy::client::SessionStatus;

use super::render::{HudData, Outcome as FetchOutcome};

/// The file in the session directory that names each plugin whose off line a render has shown, one name a line.
pub const OFF_SHOWN_FILE: &str = "statusline-plugins-off";

/// The most bytes of `OFF_SHOWN_FILE` that are read; a larger file counts as no name shown.
const OFF_SHOWN_CAP: u64 = 64 * 1024;

/// The status payload of a segment call (`segment.render`, as JSON text): the HUD data of the render that has a
/// text form. The plan and the plan report stay in the frame.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct StatusPayload {
    pub status: Option<SessionStatus>,
    pub stale: bool,
    pub outcome: FetchOutcome,
    pub work: Option<String>,
    pub worktree: Option<String>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub branch: Option<String>,
    pub profile: Option<String>,
    pub effort: Option<String>,
    pub trimmed_bytes: Option<u64>,
    pub phase: Option<String>,
    pub member_name: Option<String>,
    pub unread: Option<usize>,
    pub run_time: Option<u64>,
    pub team_host: Option<String>,
    pub update: Option<String>,
    pub now: u64,
    pub in_run: bool,
}

impl StatusPayload {
    pub fn of(d: &HudData) -> StatusPayload {
        StatusPayload {
            status: d.status.clone(),
            stale: d.stale,
            outcome: d.outcome,
            work: d.work.clone(),
            worktree: d.worktree.clone(),
            ahead: d.ahead,
            behind: d.behind,
            branch: d.branch.clone(),
            profile: d.profile.clone(),
            effort: d.effort.clone(),
            trimmed_bytes: d.trimmed_bytes,
            phase: d.phase.clone(),
            member_name: d.member_name.clone(),
            unread: d.unread,
            run_time: d.run_time,
            team_host: d.team_host.clone(),
            update: d.update.clone(),
            now: d.now,
            in_run: d.in_run,
        }
    }
}

/// One segment of a plugin: its contribution name, its text after the scrub, its drop priority (a higher number is
/// dropped first) and its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSegment {
    pub name: String,
    pub text: String,
    pub drop: u32,
    pub line: Line,
}

/// The segments of the session's plugins, in the order of PH§6.3: each contribution to `Point::Segment` of a plugin
/// that is on, called with the payload and the width W. A segment that gives nothing or only white space, that traps
/// or that misses 50 ms is absent (PH§6.5). The text passes the scrub of the HUD (`esc`, H-C6). A name of the fixed
/// layout of line 2 (`order::LINE_2`) is on line 2; any other name is on line 1.
pub fn plugin_segments(s: &mut Session, payload: &StatusPayload, width: u16) -> Vec<PluginSegment> {
    let status = serde_json::to_string(payload).unwrap_or_else(|_| "{}".into());
    let contributions = s.contributions(Point::Segment, &|t| crate::toggle_on(s, t));
    let mut out = Vec::new();
    for c in contributions {
        let call = Call::Segment { status: status.clone(), width: u32::from(width) };
        let Outcome::Contributed(Reply::Segment(Some(seg))) = s.call(&c, call) else { continue };
        let text = esc(seg.text.trim());
        if text.is_empty() {
            continue;
        }
        let line = if LINE_2.iter().any(|g| g.contains(&c.name.as_str())) { Line::Two } else { Line::One };
        out.push(PluginSegment { name: c.name, text, drop: seg.drop, line });
    }
    out
}

/// The off lines of this render (PH§6.5 fourth item): `plugin <m>:<p> off: faults` for each plugin of the set that
/// faults turned off and whose line no earlier render showed. The names shown go to `OFF_SHOWN_FILE`; when that write
/// fails, a later render shows the line again.
pub fn off_lines(s: &Session, session_dir: &Path) -> Vec<String> {
    let off: Vec<_> = s.active().plugins.iter().filter(|p| s.is_off(&p.name)).collect();
    if off.is_empty() {
        return Vec::new();
    }
    let path = session_dir.join(OFF_SHOWN_FILE);
    let mut shown = read_shown(&path);
    let mut lines = Vec::new();
    for p in off {
        if !shown.contains(&p.name) {
            lines.push(format!("plugin {} off: faults", p.label()));
            shown.push(p.name.clone());
        }
    }
    if !lines.is_empty() {
        let mut text = shown.join("\n");
        text.push('\n');
        super::data::write_atomic(&path, text.as_bytes());
    }
    lines
}

/// The names of `OFF_SHOWN_FILE`: a regular file (no link) of at most `OFF_SHOWN_CAP` bytes; else none.
fn read_shown(path: &Path) -> Vec<String> {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return Vec::new() };
    if !meta.file_type().is_file() || meta.len() > OFF_SHOWN_CAP {
        return Vec::new();
    }
    let mut text = String::new();
    match std::fs::File::open(path).and_then(|f| f.take(OFF_SHOWN_CAP).read_to_string(&mut text)) {
        Ok(_) => text.lines().filter(|l| !l.is_empty()).map(str::to_string).collect(),
        Err(_) => Vec::new(),
    }
}

/// The plugin seam of one render: with the session's plugins (`crate::plugin_session`), the off lines first, so the
/// third fault of this render shows its line on the next render, then the segments of `d` at the width `width`. With
/// no plugin, `d` does not change.
pub fn apply(d: &mut HudData, session_dir: &Path, paths: &Paths, width: u16) {
    apply_with(d, session_dir, paths, || width);
}

/// [`apply`] with the width from `width`, called only when the session has plugins.
pub fn apply_with(d: &mut HudData, session_dir: &Path, paths: &Paths, width: impl FnOnce() -> u16) {
    let Some(mut s) = crate::plugin_session(&SessionDir::new(session_dir.to_path_buf()), paths) else { return };
    d.plugin_lines = off_lines(&s, session_dir);
    d.plugins = plugin_segments(&mut s, &StatusPayload::of(d), width());
}
