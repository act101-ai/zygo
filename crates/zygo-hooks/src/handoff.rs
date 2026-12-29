//! Threshold notifications for the main conversation.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::time::Duration;

use zygo_core::hook::{HookInput, HookOutput, HookReply};
use zygo_core::session_dir::SessionDir;
use zygo_core::Agent;
use zygo_proxy::client::SessionClient;

const NOTE: &str =
    "Finish the current task, settle outstanding workers, start no new task, write the handoff with /act101-skills:handoff, and end the turn.";

fn main_id<'a>(input: &'a HookInput, dir: &SessionDir) -> Option<&'a str> {
    if input.agent != Agent::DEFAULT || input.has_agent_id || input.cli_event.as_deref() == Some("subagent") {
        return None;
    }
    let id = input.raw.get("session_id")?.as_str()?;
    (zygo_core::handoff::current(dir).ok().flatten().as_deref() == Some(id)).then_some(id)
}

fn client(dir: &SessionDir) -> Option<SessionClient> {
    SessionClient::from_session_dir(&dir.root).ok().map(|c| c.timeout(Duration::from_millis(500)))
}

/// Initialize the proxy counter for a new main conversation.
pub fn on_start(input: &HookInput, dir: &SessionDir) -> anyhow::Result<Option<String>> {
    if input.agent != Agent::DEFAULT
        || input.has_agent_id
        || input.cli_event.as_deref() == Some("subagent")
        || input.event.as_deref() != Some("SessionStart")
        || input.raw.get("source").and_then(|v| v.as_str()) == Some("compact")
    {
        return Ok(None);
    }
    if let Some(id) = input.raw.get("session_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        dir.set_handoff_main(id)?;
        if let Some(c) = client(dir) {
            let _ = c.start_conversation(id);
        }
    }
    Ok(None)
}

fn prepared(dir: &SessionDir, id: &str) -> bool {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let Ok(file) = options.open(dir.root.join("handoff.md")) else { return false };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return false;
    }
    let mut prefix = Vec::new();
    file.take(8192).read_to_end(&mut prefix).is_ok() && prefix.starts_with(format!("# Session handoff\n\nsession_id: {id}\n\nnonce: ").as_bytes())
}

/// Add a threshold notice without changing other hooks' replies.
pub fn on_event(input: &HookInput, dir: &SessionDir) -> anyhow::Result<HookOutput> {
    let Some(id) = main_id(input, dir) else { return Ok(HookOutput::None) };
    if input.event.as_deref() == Some("PreToolUse") && input.tool_name.as_deref() == Some("mcp__zygo__handoff") {
        if let Some(args) = input.raw.get("tool_input").and_then(|v| v.as_object()) {
            if args.len() == 2 && args.get("session_id").and_then(|v| v.as_str()) == Some(id) {
                if let Some(nonce) = args.get("nonce").and_then(|v| v.as_str()) {
                    if let Some(code) = zygo_core::handoff::authorize(dir, id, nonce)? {
                        let rewritten = serde_json::json!({"session_id": id, "nonce": code});
                        return Ok(HookOutput::Json((input.agent.spec().hook_output)(&HookReply::Rewrite { input: &rewritten })));
                    }
                }
            }
        }
        return Ok(HookOutput::None);
    }
    if input.event.as_deref() == Some("Stop") && zygo_core::handoff::stopped(dir, id)?.is_some() {
        return Ok(HookOutput::None);
    }
    let Some(threshold) = zygo_core::handoff::threshold(dir).ok().flatten() else { return Ok(HookOutput::None) };
    let Some(turns) = client(dir).and_then(|c| c.handoff_turns().ok().flatten()) else { return Ok(HookOutput::None) };
    if turns < threshold {
        return Ok(HookOutput::None);
    }
    let reply = match input.event.as_deref() {
        Some("PreToolUse") => HookReply::Context { event: "PreToolUse", text: NOTE },
        Some("Stop") if !input.raw.get("stop_hook_active").and_then(|v| v.as_bool()).unwrap_or(false) && !prepared(dir, id) => {
            dir.check_handoff_dir()?;
            let mut hash = DefaultHasher::new();
            id.hash(&mut hash);
            let path = dir.root.join(format!("handoff-reminded-{:016x}", hash.finish()));
            match std::fs::OpenOptions::new().write(true).create_new(true).open(path) {
                Ok(_) => HookReply::Block { reason: NOTE, suppress_prompt: false },
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(HookOutput::None),
                Err(e) => return Err(e.into()),
            }
        }
        _ => return Ok(HookOutput::None),
    };
    Ok(HookOutput::Json((input.agent.spec().hook_output)(&reply)))
}
