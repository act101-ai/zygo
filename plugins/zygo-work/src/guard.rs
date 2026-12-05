//! The guards of `zygo-work` (§13.4, FM§6.10; PH-24): `scope` and `trailers` judge a `PreToolUse` call; `claims`,
//! `repeat`, `dispositions` and `lead` have no `PreToolUse` check (they run from the `work` hook, the tool
//! `work_verdict` and the hook `role-guard`), so their guard call allows. The level is the core's: the core calls a
//! guard only when its level is known, and records and prints the verdict at the lower of the verdict's level and the
//! level in force (`crates/zygo-work/src/guards.rs` `plugin_event`).

use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::shell;
use crate::Host;

/// The level in force of a guard call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Monitor,
    Notify,
    Enforce,
}

/// The verdict of a guard call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Notify(String),
    Deny(String),
}

/// The facts of the guarded call that the core's guard seam gives (`work-units.facts`): the agent of the payload
/// (`main` for the lead), whether the payload has an `agent_id`, its folder, the session ID and the canonical temp
/// roots that the scope guard never judges (G9).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Facts {
    pub agent: String,
    pub has_agent_id: bool,
    pub cwd: PathBuf,
    pub session: String,
    #[serde(default)]
    pub temp_roots: Vec<PathBuf>,
}

/// The parts of the open unit (`work/<agent>.begin.json`) that the guards read.
#[derive(Debug, Clone, Deserialize)]
struct Begin {
    unit: String,
    #[serde(default)]
    files: Vec<String>,
}

/// The most bytes read of a message file (`zygo_work::log::TAIL_BYTES`, §13.3).
const TAIL_BYTES: u64 = 256 * 1024;

/// The guard `name` on the tool call `tool` with the input `input` (JSON text) at `level`.
pub fn check(host: &dyn Host, name: &str, tool: &str, input: &str, level: Level) -> Verdict {
    let text = match name {
        "scope" | "trailers" => {
            let Some(facts) = host.facts().and_then(|f| serde_json::from_str::<Facts>(&f).ok()) else { return Verdict::Allow };
            let tin: Value = serde_json::from_str(input).unwrap_or(Value::Null);
            let unit = open_unit(host, &facts.agent);
            if name == "scope" {
                scope_text(host, &facts, tool, &tin, unit.as_ref(), level)
            } else {
                trailers_text(host, &facts, tool, &tin, unit.as_ref())
            }
        }
        _ => None,
    };
    match text {
        None => Verdict::Allow,
        Some(t) if level == Level::Enforce => Verdict::Deny(t),
        Some(t) => Verdict::Notify(t),
    }
}

/// Path safety of an agent name (`zygo_work::log::check_agent`): 1 to 64 of `[A-Za-z0-9_-]`.
fn valid_agent(agent: &str) -> bool {
    !agent.is_empty() && agent.len() <= 64 && agent.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The open unit of `agent`; none when there is none or it does not parse (`zygo_work::log::open_unit`).
fn open_unit(host: &dyn Host, agent: &str) -> Option<Begin> {
    if !valid_agent(agent) {
        return None;
    }
    serde_json::from_slice(&host.read_session(&format!("work/{agent}.begin.json"))?).ok()
}

/// G9: a subagent's edit outside the files of its open unit.
fn scope_text(host: &dyn Host, f: &Facts, tool: &str, tin: &Value, unit: Option<&Begin>, level: Level) -> Option<String> {
    let edit_path = ["Edit", "Write", "NotebookEdit"]
        .iter()
        .any(|t| t.eq_ignore_ascii_case(tool))
        .then(|| ["file_path", "notebook_path"].iter().find_map(|k| tin.get(k)?.as_str()))
        .flatten();
    let (true, Some(b), Some(raw)) = (f.has_agent_id, unit, edit_path) else { return None };
    if b.files.is_empty() {
        return None;
    }
    let path = out_of_scope(host, &f.cwd.join(raw), &b.files, &f.temp_roots)?;
    let mut text = format!("zygo: `{path}` is not in this unit's files; if the change is needed, report it.");
    if level == Level::Enforce {
        text.push_str(" Ask the lead to widen the brief.");
    }
    Some(text)
}

/// §13.4: a commit message with no zygo trailers.
fn trailers_text(host: &dyn Host, f: &Facts, tool: &str, tin: &Value, unit: Option<&Begin>) -> Option<String> {
    let cmd = if tool.eq_ignore_ascii_case("Bash") { tin.get("command").and_then(Value::as_str) } else { None }?;
    let segs = shell::segments(cmd);
    let read_last = |p: &Path| host.read_tail(p, TAIL_BYTES);
    if !shell::commit_text(cmd, &segs, &f.cwd, &read_last).is_some_and(|m| shell::lacks_trailers(&m, unit.is_some())) {
        return None;
    }
    let u = unit.map_or("<unit>", |b| b.unit.as_str());
    Some(format!(
        "Add the commit trailers `Zygo-Session: {}` and, when your brief names a unit, `Zygo-Work: {u}`, each on its own line at the end of the message.",
        f.session
    ))
}

/// The path `p` with each symlink resolved as the OS would on a write: canonical where it exists, lexical inside the
/// part that does not exist. A symlink that does not resolve (dangling), the leaf included, is judged by its target:
/// its link text, resolved against the link's directory.
fn resolve(host: &dyn Host, p: &Path) -> PathBuf {
    resolve_in(host, PathBuf::new(), p, 0)
}

/// Symlink hops followed before a component is kept as it is (the OS stops with `ELOOP` there, so nothing is written).
const MAX_LINK_HOPS: u32 = 40;

/// [`resolve`] of `p` from `base`, a canonical path or empty; `hops` symlinks followed so far.
fn resolve_in(host: &dyn Host, base: PathBuf, p: &Path, hops: u32) -> PathBuf {
    let mut cur = base;
    for c in p.components() {
        match c {
            Component::Prefix(_) | Component::RootDir => cur.push(c),
            Component::CurDir => {}
            // `cur` is canonical while it exists, so its parent is the physical one; in the missing part, lexical.
            Component::ParentDir => {
                cur.pop();
            }
            Component::Normal(n) => {
                let next = cur.join(n);
                cur = match host.canonical(&next) {
                    Some(c) => c,
                    None => match host.read_link(&next) {
                        Some(target) if hops < MAX_LINK_HOPS => resolve_in(host, cur, &target, hops + 1),
                        _ => next,
                    },
                };
            }
        }
    }
    cur
}

/// The repository root holding `p`: the nearest ancestor with a `.git` entry, after resolving the nearest existing
/// ancestor (`zygo_work::hooks::repo_root`).
pub(crate) fn repo_root(host: &dyn Host, p: &Path) -> Option<PathBuf> {
    let start = p.ancestors().find_map(|a| host.canonical(a))?;
    start.ancestors().find(|a| host.exists(&a.join(".git"))).map(Path::to_path_buf)
}

/// G8, G9: `Some(<path>)` for the event text when `p` is not listed in `files` (relative to its own repository root, `/`
/// separated; absolute when it has no repository root); `None` when it is listed or under a temp root.
fn out_of_scope(host: &dyn Host, p: &Path, files: &[String], temp_roots: &[PathBuf]) -> Option<String> {
    let p = resolve(host, p);
    if temp_roots.iter().any(|r| p.starts_with(r)) {
        return None;
    }
    let Some(root) = p.parent().and_then(|d| repo_root(host, d)) else { return Some(p.display().to_string()) };
    let rel = p.strip_prefix(&root).ok()?;
    let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
    let listed = files.iter().any(|f| *f == rel || (f.ends_with('/') && rel.starts_with(f.as_str())));
    (!listed).then_some(rel)
}
