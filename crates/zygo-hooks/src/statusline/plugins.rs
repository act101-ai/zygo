//! The HUD segment seam of the plugin host (plugin host design PH§6.3 row "HUD segment"; PH§6.5 fourth item): the
//! segments of the session's plugins and the line `plugin <name> off: faults`. The render places and drops them
//! (`render::render`).
//!
//! A segment of `PLUGIN_SEGMENTS` (the line 1 segments of `zygo-hud`, PH§6.13, D31) gives its runs: a JSON array of
//! `[style, text]` pairs, where a style is a color slot of its declaration or `=` and a color value of SL§6.4. Any
//! other segment gives one text in the slot of its name.

use std::io::Read;
use std::path::Path;

use serde::Serialize;
use zygo_core::esc;
use zygo_core::module::order::LINE_2;
use zygo_core::module::{segment, segment_plugin, Line};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::statusline::Color;
use zygo_plugin_host::session::Session;
use zygo_plugin_host::{Call, Outcome, Point, Reply};
use zygo_proxy::client::SessionStatus;

use super::render::{ClientUpdate, HudData, IconSet, Outcome as FetchOutcome};

/// The file in the session directory that names each plugin whose off line a render has shown, one name a line.
pub const OFF_SHOWN_FILE: &str = "statusline-plugins-off";

/// The most bytes of `OFF_SHOWN_FILE` that are read; a larger file counts as no name shown.
const OFF_SHOWN_CAP: u64 = 64 * 1024;

/// The status payload of a segment call (`segment.render`, as JSON text, [`StatusPayload::text`]): the HUD data of
/// the render that has a text form, and the icon set of the render (`nerd` or `plain`). The plan and the plan report
/// are the data of the line 2 segments of `zygo-work` (PH-24); the frame keeps the cut of the report sentence.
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota: Option<super::render::Quota>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota_five_left: Option<u8>,
    pub phase: Option<String>,
    pub member_name: Option<String>,
    pub unread: Option<usize>,
    pub run_time: Option<u64>,
    pub team_host: Option<String>,
    pub update: Option<String>,
    pub client_update: Option<ClientUpdate>,
    pub now: u64,
    pub in_run: bool,
    pub icons: &'static str,
    pub plan: Option<zygo_work::plan::Plan>,
    pub report: Option<zygo_work::plan_report::Report>,
}

impl StatusPayload {
    /// The payload of `d` with the Nerd icon set.
    pub fn of(d: &HudData) -> StatusPayload {
        StatusPayload::with_icons(d, IconSet::Nerd)
    }

    /// The payload of `d` for a render with the icon set `icons`.
    pub fn with_icons(d: &HudData, icons: IconSet) -> StatusPayload {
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
            quota: d.quota,
            quota_five_left: d.quota_five_left,
            phase: d.phase.clone(),
            member_name: d.member_name.clone(),
            unread: d.unread,
            run_time: d.run_time,
            team_host: d.team_host.clone(),
            update: d.update.clone(),
            client_update: d.client_update.clone(),
            now: d.now,
            in_run: d.in_run,
            icons: match icons {
                IconSet::Nerd => "nerd",
                IconSet::Plain => "plain",
            },
            plan: d.plan.clone(),
            report: d.report.clone(),
        }
    }

    /// The JSON text of the payload. A status float that JSON cannot hold (`spend_usd`, `cache_read_share`) is the
    /// text `NaN`, `inf` or `-inf`, so a segment sees the value of today's render.
    pub fn text(&self) -> String {
        let Ok(mut v) = serde_json::to_value(self) else { return "{}".into() };
        if let (Some(s), Some(obj)) = (&self.status, v.get_mut("status").and_then(serde_json::Value::as_object_mut)) {
            for (key, x) in [("spend_usd", s.spend_usd), ("cache_read_share", s.cache_read_share)] {
                let word = match x {
                    Some(f) if f.is_nan() => "NaN",
                    Some(f) if f == f64::INFINITY => "inf",
                    Some(f) if f == f64::NEG_INFINITY => "-inf",
                    _ => continue,
                };
                obj.insert(key.to_string(), serde_json::Value::String(word.to_string()));
            }
        }
        v.to_string()
    }
}

/// One segment of a plugin: its contribution name, its text after the scrub, its drop priority (a higher number is
/// dropped first) and its line. A segment of `PLUGIN_SEGMENTS` also has its runs, each (style, text) after the
/// scrub, and its text is the text of its runs; any other segment has no run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSegment {
    pub name: String,
    pub text: String,
    pub drop: u32,
    pub line: Line,
    pub runs: Vec<(String, String)>,
}

/// The runs of the reply `text` of the segment `name` of `PLUGIN_SEGMENTS`: a JSON array of at least one
/// `[style, text]` pair, each style a color slot of the declaration of `name` or `=` and a color value of SL§6.4,
/// each text after the scrub (`esc`, H-C6). `None` for any other reply: the segment is absent.
pub fn moved_runs(name: &str, text: &str) -> Option<Vec<(String, String)>> {
    let decl = segment(name)?;
    let runs: Vec<(String, String)> = serde_json::from_str(text).ok()?;
    if runs.is_empty() {
        return None;
    }
    let word_ok = |style: &str| match style.strip_prefix('=') {
        Some(fixed) => Color::parse(fixed).is_ok(),
        None => decl.slots.iter().any(|s| s.name == style),
    };
    // D21: `<style> on <style>` gives a foreground and a background.
    let style_ok = |style: &str| match style.split_once(" on ") {
        Some((fg, bg)) => word_ok(fg) && word_ok(bg),
        None => word_ok(style),
    };
    runs.into_iter().map(|(style, text)| style_ok(&style).then(|| (style, esc(&text)))).collect()
}

/// The segments of the session's plugins, in the order of PH§6.3: each contribution to `Point::Segment` of a plugin
/// that is on, called with the payload and the width W. A segment that gives nothing or only white space, that traps
/// or that misses 50 ms is absent (PH§6.5). The text passes the scrub of the HUD (`esc`, H-C6). A name of the fixed
/// layout of line 2 (`order::LINE_2`) is on line 2; any other name is on line 1.
pub fn plugin_segments(s: &mut Session, payload: &StatusPayload, width: u16) -> Vec<PluginSegment> {
    plugin_segments_until(s, payload, width, None)
}

pub(crate) fn plugin_segments_until(
    s: &mut Session,
    payload: &StatusPayload,
    width: u16,
    deadline: Option<std::time::Instant>,
) -> Vec<PluginSegment> {
    let status = payload.text();
    let contributions = s.contributions(Point::Segment, &|t| crate::toggle_on(s, t));
    let mut out = Vec::new();
    for c in contributions {
        if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
            break;
        }
        let call = Call::Segment { status: status.clone(), width: u32::from(width) };
        let Outcome::Contributed(Reply::Segment(Some(seg))) = s.call(&c, call) else { continue };
        if segment_plugin(&c.name).is_some() {
            let Some(runs) = moved_runs(&c.name, &seg.text) else { continue };
            let text = runs.iter().map(|(_, t)| t.as_str()).collect();
            let line = segment(&c.name).map_or(Line::One, |d| d.line);
            out.push(PluginSegment { name: c.name, text, drop: seg.drop, line, runs });
            continue;
        }
        let text = esc(seg.text.trim());
        if text.is_empty() {
            continue;
        }
        let line = if LINE_2.iter().any(|g| g.contains(&c.name.as_str())) { Line::Two } else { Line::One };
        out.push(PluginSegment { name: c.name, text, drop: seg.drop, line, runs: Vec::new() });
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
/// third fault of this render shows its line on the next render, then the segments of `d` at the width `width`, with
/// the Nerd icon set. With no plugin, `d` does not change.
pub fn apply(d: &mut HudData, session_dir: &Path, paths: &Paths, width: u16) {
    apply_with(d, session_dir, paths, || (width, IconSet::Nerd));
}

/// [`apply`] with the width and the icon set of the render from `render`, called only when the session has plugins.
pub fn apply_with(d: &mut HudData, session_dir: &Path, paths: &Paths, render: impl FnOnce() -> (u16, IconSet)) {
    apply_with_deadline(d, session_dir, paths, None, render);
}

/// [`apply_with`] bounded by `deadline`: returns immediately if the deadline has passed, and checks remaining budget
/// before each segment call.
pub(crate) fn apply_with_deadline(
    d: &mut HudData,
    session_dir: &Path,
    paths: &Paths,
    deadline: Option<std::time::Instant>,
    render: impl FnOnce() -> (u16, IconSet),
) {
    if deadline.is_some_and(|end| std::time::Instant::now() >= end) {
        return;
    }
    let sd = SessionDir::new(session_dir.to_path_buf());
    let Some(mut s) = crate::plugin_session(&sd, paths) else { return };
    d.plugins_missing |= default_not_loaded(&s);
    d.plugin_lines = off_lines(&s, session_dir);
    if deadline.is_some_and(|end| std::time::Instant::now() >= end) {
        return;
    }
    let (width, icons) = render();
    d.plugins = plugin_segments_until(&mut s, &StatusPayload::with_icons(d, icons), width, deadline);
}

/// D68: a plugin of the default set (`DEFAULT_SET`) in the session's set did not load at this open (its line ends
/// `plugin off`), or the engine did not start.
fn default_not_loaded(s: &Session) -> bool {
    let lines = s.lines();
    lines.iter().any(|l| l.starts_with("plugins: ") && l.ends_with("plugins off"))
        || s.active().plugins.iter().filter(|p| zygo_plugin_host::DEFAULT_SET.contains(&p.name.as_str())).any(|p| {
            let head = format!("plugin {}: ", p.label());
            lines.iter().any(|l| l.starts_with(&head) && l.ends_with("plugin off"))
        })
}

/// Test seam (feature `test-hooks`; no other build has it): the segments of `PLUGIN_SEGMENTS` from the plugins of the
/// default set built from `plugins/` (`sh scripts/build-plugins.sh`, into `$ZYGO_PLUGINS_DIR`, else `target/plugins`
/// of this repository). A test of the HUD that gives no session's plugins renders with them
/// (`render::Hud::moved`), so it holds the bytes of a launch with the default set (plugin host design PH§6.13). The
/// plugin is compiled once in each process and called with no deadline.
#[cfg(feature = "test-hooks")]
pub mod test_default_set {
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, OnceLock};

    use zygo_core::module::{declared, plugin_owner, segment_plugin, Contribution as Kind, PLUGIN_SEGMENTS};
    use zygo_plugin_host::{
        Call, Contribution, Epoch, Host, HostOpts, LoadedSet, Manifest, MemoryFaults, MemoryLog, Outcome, PluginSource, Point, Reply,
    };

    use super::{moved_runs, StatusPayload};

    thread_local! {
        /// Set by [`without`]: this thread renders as a build with no seam.
        static OFF: Cell<bool> = const { Cell::new(false) };
    }

    /// `f` on this thread with the seam off: a segment that the session's plugins did not give is absent, as in a
    /// build without `test-hooks`.
    pub fn without<T>(f: impl FnOnce() -> T) -> T {
        let before = OFF.replace(true);
        let out = f();
        OFF.set(before);
        out
    }

    /// The folder of the built plugins: `$ZYGO_PLUGINS_DIR`, else `target/plugins` of this repository.
    pub fn built_dir() -> PathBuf {
        match std::env::var_os("ZYGO_PLUGINS_DIR") {
            Some(d) if !d.is_empty() => PathBuf::from(d),
            _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"),
        }
    }

    /// The runs of the segment `name` for `payload` at the width `width`, as the built plugin gives them
    /// (`moved_runs`); `None` for a name that is not of `PLUGIN_SEGMENTS`, with the seam off, or when the segment has
    /// no content.
    pub fn runs(name: &str, payload: &StatusPayload, width: u16) -> Option<Vec<(String, String)>> {
        if OFF.get() {
            return None;
        }
        let plugin = segment_plugin(name)?;
        let c = Contribution { plugin: plugin.to_string(), point: Point::Segment, name: name.to_string() };
        let call = Call::Segment { status: payload.text(), width: u32::from(width) };
        let outcome = loaded().ok()?.lock().unwrap_or_else(|e| e.into_inner()).call(&c, call);
        match outcome {
            Outcome::Contributed(Reply::Segment(Some(seg))) => moved_runs(name, &seg.text),
            _ => None,
        }
    }

    /// The text of the session-text sentence `name` of a plugin of the set (the sentences of `PLUGIN_DECLS`, PH-24), as
    /// the built plugin gives it; `None` with the seam off, for a name of no such sentence, or when the call gives none.
    /// `session_text::mechanics_with` reads it for a declared plugin sentence that the session's plugins did not give.
    pub fn sentence(name: &str) -> Option<String> {
        if OFF.get() || !sentences().contains(&name) {
            return None;
        }
        let c = Contribution { plugin: WORK.to_string(), point: Point::Sentence, name: name.to_string() };
        match loaded().ok()?.lock().unwrap_or_else(|e| e.into_inner()).call(&c, Call::Sentence { facts: "{}".into() }) {
            Outcome::Contributed(Reply::Sentence(Some(text))) => Some(zygo_core::esc(text.trim())).filter(|t| !t.is_empty()),
            _ => None,
        }
    }

    /// The plugin of the moved sentences: each declared sentence of `PLUGIN_DECLS` is of `zygo-work` (PH-24).
    const WORK: &str = "zygo-work";

    /// The declared sentences of `PLUGIN_DECLS`.
    fn sentences() -> Vec<&'static str> {
        declared(Kind::Sentence).into_iter().filter(|n| plugin_owner(Kind::Sentence, n).is_some()).collect()
    }

    /// The plugins of `PLUGIN_SEGMENTS`, loaded once in this process, with their segments and, for `zygo-work`, the
    /// moved sentences. A plugin that is not built, or that does not load, stops the test with a line that names the
    /// build command.
    fn loaded() -> Result<&'static Mutex<LoadedSet>, &'static str> {
        static SET: OnceLock<Result<Mutex<LoadedSet>, String>> = OnceLock::new();
        SET.get_or_init(load).as_ref().map_err(String::as_str)
    }

    /// The fault of the default set: `None` when the built set loads, else the line that names the folder and the
    /// build command. `zygo doctor` prints it, and no seam call panics (a missing set gives no segment).
    pub fn fault() -> Option<String> {
        loaded().err().map(str::to_string)
    }

    /// Loads the set; a file that is missing or bad, or a plugin that does not load, is an `Err` with the line.
    fn load() -> Result<Mutex<LoadedSet>, String> {
        let dir = built_dir();
        let not_built = |what: String| format!("default set: not built in {} ({what}); run `sh scripts/build-plugins.sh`", dir.display());
        {
            let sources = PLUGIN_SEGMENTS
                .iter()
                .map(|(plugin, _, _)| {
                    let folder = dir.join(plugin);
                    let read = |rel: &str| std::fs::read(folder.join(rel)).map_err(|e| not_built(format!("{}: {e}", folder.join(rel).display())));
                    // The built manifest: the load checks the component against it (PH§6.7).
                    let manifest: Manifest =
                        toml::from_slice(&read("zygo/plugin.toml")?).map_err(|e| not_built(format!("{plugin}: plugin.toml: {e}")))?;
                    let wasm = read("zygo/plugin.wasm")?;
                    // The precompiled cache names a file by its digest: the plugin and the hash and size of its bytes.
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    std::hash::Hash::hash(&wasm, &mut h);
                    let digest = format!("{}{:016x}{}", plugin.replace('-', ""), std::hash::Hasher::finish(&h), wasm.len());
                    Ok(PluginSource { marketplace: zygo_plugin_host::first_party::TEST_MARKETPLACE.into(), manifest, wasm, digest })
                })
                .collect::<Result<Vec<_>, String>>()?;
            let host = Host::new(HostOpts { log: Arc::new(MemoryLog::default()), epoch: Epoch::Manual }).expect("the plugin engine");
            // One precompiled file for each built plugin, shared by the test processes (as the `trim` seam does).
            let cache = zygo_plugin_host::cache::Cache::new(&dir.with_file_name("plugins-cwasm"));
            let set = host.load_set_cached(sources, &cache, Box::new(MemoryFaults::default()));
            if !set.lines.is_empty() {
                return Err(format!("default set: the built set in {} did not load: {:?}", dir.display(), set.lines));
            }
            Ok(Mutex::new(set))
        }
    }
}

#[cfg(test)]
mod tests {
    use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
    use zygo_core::statusline::Settings;
    use zygo_proxy::client::SessionStatus;

    use super::*;
    use crate::statusline::render::{render, ColorMode, RenderEnv};

    #[test] // PH§6.16: a reply of a moved segment that is not runs of its declaration is absent; texts are scrubbed
    fn moved_runs_take_only_the_slots_of_the_declaration_and_fixed_colors() {
        assert_eq!(
            moved_runs("ctx", r#"[["ctx","a"],["ctx.window","b"]]"#),
            Some(vec![("ctx".into(), "a".into()), ("ctx.window".into(), "b".into())])
        );
        assert_eq!(moved_runs("bar", r#"[["=dim green","x"],["=dim","y"]]"#).map(|r| r.len()), Some(2));
        assert_eq!(moved_runs("ctx", r#"[["ctx","a\u001b[31mb\nc"]]"#), Some(vec![("ctx".into(), "a\\u{1b}[31mb\\nc".into())]));
        for bad in ["", "ctx", "[]", "{}", r#"[["model","a"]]"#, r#"[["=nope","a"]]"#, r#"[["ctx"]]"#, r#"[["ctx",1]]"#, r#"[["=dim\u001b","a"]]"#] {
            assert_eq!(moved_runs("ctx", bad), None, "{bad:?}");
        }
        // D21: `<style> on <style>`, each side a slot of the declaration or a fixed color.
        assert_eq!(moved_runs("quota", r#"[["quota.low on quota.mid","▀"],["=bright-black on quota.high","▀"]]"#).map(|r| r.len()), Some(2));
        for bad in [r#"[["quota.low on model","▀"]]"#, r#"[["quota.low on =nope","▀"]]"#, r#"[["nope on quota.low","▀"]]"#] {
            assert_eq!(moved_runs("quota", bad), None, "{bad:?}");
        }
        assert_eq!(moved_runs("alpha", r#"[["alpha","a"]]"#), None, "not a declared segment");
    }

    #[test] // a status float that JSON cannot hold reaches the segment as a text
    fn the_payload_text_names_a_float_json_cannot_hold() {
        let d = HudData {
            status: Some(SessionStatus { spend_usd: Some(f64::NAN), cache_read_share: Some(f64::NEG_INFINITY), ..Default::default() }),
            ..Default::default()
        };
        let v: serde_json::Value = serde_json::from_str(&StatusPayload::with_icons(&d, IconSet::Plain).text()).unwrap();
        assert_eq!(v["status"]["spend_usd"], "NaN");
        assert_eq!(v["status"]["cache_read_share"], "-inf");
        assert_eq!(v["icons"], "plain");
        let fine = HudData { status: Some(SessionStatus { spend_usd: Some(3.41), ..Default::default() }), ..Default::default() };
        let v: serde_json::Value = serde_json::from_str(&StatusPayload::of(&fine).text()).unwrap();
        assert_eq!(v["status"]["spend_usd"], 3.41);
        assert_eq!(v["icons"], "nerd");
    }

    /// A session folder whose `plugins.json` names the built `zygo-hud` when `hud` is true, else no plugin.
    fn session(t: &std::path::Path, hud: bool) -> (SessionDir, Paths) {
        let paths = Paths {
            config_file: t.join("config.toml"),
            cache_dir: t.join("cache"),
            data_dir: t.join("data"),
            sessions_dir: t.join("cache/sessions"),
            marketplaces_dir: t.join("cache/marketplaces"),
            plugin_store: t.join("data/plugins"),
            approvals_file: t.join("data/approvals.toml"),
            usage_db: t.join("data/usage.db"),
        };
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        let dir = SessionDir::new(paths.sessions_dir.join("S1"));
        dir.create().unwrap();
        let plugins = if hud {
            vec![ActivePlugin {
                name: "zygo-hud".into(),
                marketplace: "zygo-default-set".into(),
                version: "1.0.0".into(),
                digest: "hud-test".into(),
                interface: 1,
                toggle: None,
                store_dir: test_default_set::built_dir().join("zygo-hud"),
                config: String::new(),
            }]
        } else {
            Vec::new()
        };
        ActiveSet { set_id: "set".into(), plugins, toggles: Vec::new() }.save(&dir).unwrap();
        (dir, paths)
    }

    fn data() -> HudData {
        HudData {
            status: Some(SessionStatus {
                model: Some("claude-opus-4.7".into()),
                used_context: Some(196_000),
                context_window: Some(1_000_000),
                spend_usd: Some(3.41),
                requests_total: Some(3),
                requests_priced: Some(3),
                ..Default::default()
            }),
            branch: Some("main".into()),
            ahead: Some(2),
            run_time: Some(5_400),
            ..Default::default()
        }
    }

    #[test] // D68: a plugin of the default set that does not load in the hook sets the notice; a plugin of the set
            // that is not of the default set does not
    fn a_default_plugin_that_does_not_load_sets_the_notice() {
        let t = tempfile::tempdir().unwrap();
        let (dir, paths) = session(t.path(), false);
        let broken = |name: &str| ActivePlugin {
            name: name.into(),
            marketplace: "act101".into(),
            version: "1.0.0".into(),
            digest: "none".into(),
            interface: 1,
            toggle: None,
            store_dir: t.path().join("no-such-store").join(name),
            config: String::new(),
        };
        ActiveSet { set_id: "set".into(), plugins: vec![broken("other")], toggles: Vec::new() }.save(&dir).unwrap();
        let mut d = data();
        apply_with(&mut d, &dir.root, &paths, || (200, IconSet::Plain));
        assert!(!d.plugins_missing);
        ActiveSet { set_id: "set".into(), plugins: vec![broken("zygo-hud")], toggles: Vec::new() }.save(&dir).unwrap();
        let mut d = data();
        apply_with(&mut d, &dir.root, &paths, || (200, IconSet::Plain));
        assert!(d.plugins_missing);
    }

    #[test] // PH§6.13, D31: the session's `zygo-hud` gives the line 1 segments; without it the frame shows none of them
    fn the_line_1_segments_come_from_the_sessions_zygo_hud() {
        let t = tempfile::tempdir().unwrap();
        let (dir, paths) = session(t.path(), true);
        let mut d = data();
        apply_with(&mut d, &dir.root, &paths, || (200, IconSet::Plain));
        let names: Vec<&str> = d.plugins.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["work", "model", "ctx", "bar", "spend", "runtime", "git", "percent"]);
        assert!(d.plugins.iter().all(|p| !p.runs.is_empty() && p.line == Line::One), "{:?}", d.plugins);
        assert!(d.plugin_lines.is_empty(), "{:?}", d.plugin_lines);

        let env = RenderEnv { icons: IconSet::Plain, color: ColorMode::Ansi256, width: 200, force_panic: false };
        let s = Settings::default();
        // The runs of the session's plugin and those of the test seam are the same bytes.
        let from_session = test_default_set::without(|| render(&d, &env, &s));
        assert_eq!(from_session, render(&data(), &env, &s));
        assert!(from_session.contains("\x1b[35mopus-4.7"), "{from_session:?}");

        // No `zygo-hud` in the session: the frame alone, with no segment of the plugin.
        let t2 = tempfile::tempdir().unwrap();
        let (dir2, paths2) = session(t2.path(), false);
        let mut bare = data();
        apply_with(&mut bare, &dir2.root, &paths2, || (200, IconSet::Plain));
        assert!(bare.plugins.is_empty());
        let frame = test_default_set::without(|| render(&bare, &RenderEnv { color: ColorMode::Off, ..env }, &s));
        assert_eq!(frame, "zygo");
    }
}
