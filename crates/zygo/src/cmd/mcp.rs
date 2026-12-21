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
    let session = SessionDir::from_env();
    if agent.spec().id == "agy"
        && !session.as_ref().is_some_and(|sd| {
            let locked = std::fs::File::open(sd.root.join(zygo_core::session_dir::PID_FILE))
                .is_ok_and(|file| matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
            locked && zygo_core::session_view::SessionView::load(sd).is_ok_and(|view| view.agent == agent)
        })
    {
        super::print_err("zygo mcp: a live AGY session is required\n");
        return ExitCode::ConfigInvalid as i32;
    }
    let ctx = match McpCtx::resolve(agent, &paths, std::env::current_dir().ok(), session) {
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
    // The plugin tools (PH§6.3): in a session, the active set of its `plugins.json`; outside a session, the selection
    // of the user config, as for a plugin verb (PH-16: the tool `compact` of `zygo-compact` is listed outside a
    // session too). The scratch folder of the second lives until the server ends.
    // A session folder with no `plugins.json` (a launch of a zygo before PH-7, or a folder set by hand) is outside a
    // session here.
    let launched = ctx.session_dir.as_ref().is_some_and(|sd| sd.plugins_json().is_file());
    let (plugins, _scratch) = if launched {
        (tools::plugin::open(&ctx, &paths, tools::plugin::git_builder()), None)
    } else {
        match super::plugin_verbs::open(&paths, None, &|| super::plugin_verbs::local_merged(&paths)) {
            Some(p) => {
                let (session, scratch) = p.into_parts();
                (Some(session), scratch)
            }
            None => (None, None),
        }
    };
    let served = tools::build_with_plugins(&ctx, tools::results::tools, tools::work::tools, plugins).and_then(|t| {
        if agent.spec().id == "agy" {
            zygo_mcp::server::serve_agy_recorded(&t, std::io::stdin().lock(), std::io::stdout().lock(), &calls, ctx.session_dir.as_ref().unwrap())
        } else {
            serve_recorded(agent, &t, std::io::stdin().lock(), std::io::stdout().lock(), &calls)
        }
    });
    match served {
        Ok(()) => 0,
        Err(e) => {
            super::print_err(&format!("zygo mcp: {e:#}\n"));
            1
        }
    }
}
