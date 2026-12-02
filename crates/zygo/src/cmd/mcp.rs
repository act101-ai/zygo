use zygo_core::{exit::ExitCode, paths::Paths, session_dir::SessionDir, Agent};
use zygo_mcp::{serve_recorded, tools, Clock, McpCtx, ToolCalls};

/// The line of `zygo mcp` with no `--agent`: the ids of `Agent::ALL`, joined by `|`.
pub fn agent_required_line() -> String {
    let ids: Vec<&str> = Agent::ALL.iter().map(|a| a.spec().id).collect();
    format!("zygo mcp: --agent {} is required\n", ids.join("|"))
}

pub fn run(agent: Option<Agent>) -> i32 {
    let Some(agent) = agent else {
        super::print_err(&agent_required_line());
        return ExitCode::Usage as i32;
    };
    let paths = Paths::from_env();
    let ctx = match McpCtx::resolve(agent, &paths, std::env::current_dir().ok(), SessionDir::from_env()) {
        Ok(c) => c,
        Err(e) => {
            super::print_err(&format!("zygo mcp: {e:#}\n"));
            return ExitCode::ConfigInvalid as i32;
        }
    };
    // HC§6.9: one `tool_calls` row for each call of a declared tool, with the session id of the read-back write.
    let calls = ToolCalls::new(
        paths.usage_db.clone(),
        ctx.session_dir.as_ref().map(zygo_work::hooks::session_id),
        zygo_usage::store::HOOK_DB_BOUND,
        Clock::real(),
    );
    let served = tools::build(&ctx).and_then(|t| serve_recorded(agent, &t, std::io::stdin().lock(), std::io::stdout().lock(), &calls));
    match served {
        Ok(()) => 0,
        Err(e) => {
            super::print_err(&format!("zygo mcp: {e:#}\n"));
            1
        }
    }
}
