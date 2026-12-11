use zygo_core::hook::{HookInput, HookOutput};
use zygo_core::session_dir::SessionDir;

/// The hook `execute-run` (lead quick-edit design L§6.12, status line design SL§6.8): a `Skill` call of the main loop
/// that starts `execute-work` writes the execute run record in the session directory. It gives no output. With no
/// session directory it does nothing. A write error is a C6 error.
pub fn run(input: &HookInput) -> anyhow::Result<HookOutput> {
    run_in(input, SessionDir::from_env().as_ref())
}

/// `run` with the session directory given, so tests do not read the environment.
pub fn run_in(input: &HookInput, dir: Option<&SessionDir>) -> anyhow::Result<HookOutput> {
    let Some(dir) = dir else { return Ok(HookOutput::None) };
    if input.has_agent_id || input.tool_name.as_deref() != Some("Skill") {
        return Ok(HookOutput::None);
    }
    let skill = input.tool_input.as_ref().and_then(|i| i.get("skill")).and_then(|s| s.as_str());
    if let Some(skill) = skill.filter(|s| zygo_work::run::is_execute_work(s)) {
        let cwd = input.raw.get("cwd").and_then(serde_json::Value::as_str);
        let args = input.tool_input.as_ref().and_then(|i| i.get("args")).and_then(|s| s.as_str());
        let from_args = args.and_then(|a| {
            let synthetic = format!("/{skill} {a}");
            crate::prompt::execute_work_graph_in(&synthetic, cwd)
        });
        let graph = from_args.or_else(|| zygo_work::run::run_graph(&dir.root));
        zygo_work::run::start_run(&dir.root, skill, graph.as_deref())?;
    }
    Ok(HookOutput::None)
}
