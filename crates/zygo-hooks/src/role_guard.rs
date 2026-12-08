use std::path::PathBuf;
use std::time::Instant;

use serde_json::{json, Value};
use zygo_core::hook::{HookInput, HookOutput};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_plugin_host::session::{Session, SessionOpts};
use zygo_plugin_host::{Call, GitBuilder, Outcome, Reply};

/// The core's seam of the hook `role-guard` (§8.3, lead quick-edit design L§6.1, L§6.4, L§6.12; PH-24). The hook
/// itself is the hook `role-guard` of the plugin `zygo-work`: the run record of an `execute-work` call, the lead edit
/// decision and its refusal with the `guard` line. The seam reads the session view (the main role and the lead edit
/// limit, L§6.1, L-D8) and the folders of zygo's own data, and gives them to the plugin as the facts of the call
/// (`work-units.facts`), with the time left of the deadline; then it returns the plugin's reply. A call with no
/// session folder, or with no plugin hook `role-guard` in the session, gives no output.
pub fn run(input: &HookInput) -> anyhow::Result<HookOutput> {
    guard_in(input, SessionDir::from_env().as_ref())
}

/// `run` with the session directory given, so tests do not read the environment. The deadline of the git calls and
/// the file reads is 5 s from here (L§6.5), under the plugin's hook limit.
pub fn guard_in(input: &HookInput, dir: Option<&SessionDir>) -> anyhow::Result<HookOutput> {
    guard_at(input, dir, Instant::now() + zygo_work::lead_edit::BOUND)
}

/// `guard_in` with the deadline given. The folders of zygo's own data are those of the environment
/// (`Paths::own_data`).
pub fn guard_at(input: &HookInput, dir: Option<&SessionDir>, deadline: Instant) -> anyhow::Result<HookOutput> {
    guard_roots(input, dir, deadline, &Paths::from_env().own_data())
}

/// `guard_at` with the folders of zygo's own data given (`own`). The session directory `dir` is one more such folder
/// (L§6.4 step 3b).
pub fn guard_roots(input: &HookInput, dir: Option<&SessionDir>, deadline: Instant, own: &[PathBuf]) -> anyhow::Result<HookOutput> {
    let Some(dir) = dir else { return Ok(HookOutput::None) };
    if ActiveSet::load(dir).is_none_or(|s| s.plugins.is_empty()) {
        return Ok(HookOutput::None);
    }
    // No readable view: the limit is 0 (L§6.1, L-D8); a view value above its range is read as 0 (L§6.7).
    let view = SessionView::load(dir).ok();
    let main_role = view.as_ref().is_none_or(|v| v.effective_role.as_deref() == Some(v.main_role.as_str()));
    let limit = view.map_or([0, 0], |v| v.lead_edit_limit());
    let own: Vec<PathBuf> = own.iter().cloned().chain(std::iter::once(dir.root.clone())).collect();
    let left = deadline.saturating_duration_since(Instant::now()).as_millis().min(u128::from(u64::MAX)) as u64;
    let facts = json!({"main_role": main_role, "limit": limit, "own": own, "deadline_ms": left});
    // The hook's git runs through `git-ext` with the core's repository-query builder; `git.run` is not used.
    let git: GitBuilder = crate::no_git();
    let opts = SessionOpts { work_facts: Some(facts.to_string()), ..Default::default() };
    let mut session = Session::open_with(dir, &Paths::from_env(), git, opts);
    let (hooks, dropped) = session.first_party_hooks("zygo-work", "role-guard");
    for line in &dropped {
        zygo_core::hook::error_line(line);
    }
    let event = input.event.clone().unwrap_or_default();
    let mut out = HookOutput::None;
    for c in &hooks {
        let Outcome::Contributed(Reply::Hook(Some(text))) = session.call(c, Call::Hook { event: event.clone(), payload: input.raw.to_string() })
        else {
            continue;
        };
        if let Some(e) = text.strip_prefix('\n') {
            anyhow::bail!("{e}");
        }
        let v: Value = serde_json::from_str(&text).map_err(|e| anyhow::anyhow!("plugin hook role-guard: the reply is not JSON: {e}"))?;
        if let Some(m) = zygo_plugin_host::hook_reply::object(v["reply"].clone()) {
            out = HookOutput::Json(Value::Object(m));
        }
    }
    Ok(out)
}
