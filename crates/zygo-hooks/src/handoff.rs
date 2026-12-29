//! Threshold notifications for the main conversation.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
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
        || input.raw.get("source").and_then(|v| v.as_str()) == Some(zygo_core::module::tools::COMPACT)
    {
        return Ok(None);
    }
    if let Some(id) = input.raw.get("session_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        dir.set_handoff_main(id)?;
        if let Some(c) = client(dir) {
            let _ = c.start_conversation(id);
        }
        if input.raw.get("source").and_then(|v| v.as_str()) == Some("clear") {
            if let Some(nonce) = zygo_core::handoff::confirmed(dir, id)? {
                schedule(dir, id, &nonce, zygo_workspace::handoff::Step::Resume)?;
            }
        }
    }
    Ok(None)
}

fn prepared(dir: &SessionDir, id: &str) -> bool {
    zygo_core::handoff::prepared(dir, id).unwrap_or(false)
}

/// Add a threshold notice without changing other hooks' replies.
pub fn on_event(input: &HookInput, dir: &SessionDir) -> anyhow::Result<HookOutput> {
    let Some(id) = main_id(input, dir) else { return Ok(HookOutput::None) };
    if input.event.as_deref() == Some("PreToolUse")
        && input.tool_name.as_deref()
            == Some((Agent::DEFAULT.spec().mcp_tool)(zygo_core::module::tools::SERVER, zygo_core::module::tools::HANDOFF).as_str())
    {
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
    if input.event.as_deref() == Some("Stop") {
        if let Some(nonce) = zygo_core::handoff::stopped(dir, id)? {
            schedule(dir, id, &nonce, zygo_workspace::handoff::Step::Clear)?;
            return Ok(HookOutput::None);
        }
    }
    if input.event.as_deref() == Some("PreToolUse") {
        if let Some(text) = zygo_workspace::handoff::pending_manual_notice(dir, id)? {
            return Ok(HookOutput::Json((input.agent.spec().hook_output)(&HookReply::Context { event: "PreToolUse", text: &text })));
        }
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

#[cfg(unix)]
#[derive(serde::Serialize, serde::Deserialize)]
struct Scheduled {
    id: String,
    nonce: String,
    hook_pid: u32,
    #[serde(default)]
    resume: bool,
}

#[cfg(unix)]
fn schedule_name(id: &str, nonce: &str) -> String {
    let mut hash = DefaultHasher::new();
    id.hash(&mut hash);
    nonce.hash(&mut hash);
    format!("handoff-job-{:016x}", hash.finish())
}

/// Publish one deferred clear before starting its child process.
#[cfg(unix)]
pub fn schedule(dir: &SessionDir, id: &str, nonce: &str, step: zygo_workspace::handoff::Step) -> anyhow::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use std::process::Stdio;
    let valid = match step {
        zygo_workspace::handoff::Step::Clear => zygo_core::handoff::claimed(dir, id, nonce)?,
        zygo_workspace::handoff::Step::Resume => zygo_workspace::handoff::successor_owner(dir, id, nonce)?.is_some(),
    };
    if !valid {
        return Ok(());
    }
    dir.check_handoff_dir()?;
    let name = schedule_name(id, nonce);
    let path = dir.root.join(&name);
    let temp = dir.root.join(format!(".{name}.{}", std::process::id()));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?;
    let result = (|| -> anyhow::Result<bool> {
        serde_json::to_writer(
            &mut file,
            &Scheduled { id: id.into(), nonce: nonce.into(), hook_pid: std::process::id(), resume: step == zygo_workspace::handoff::Step::Resume },
        )?;
        file.flush()?;
        file.sync_all()?;
        match std::fs::hard_link(&temp, &path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
            Err(e) => return Err(e.into()),
        }
        std::fs::File::open(&dir.root)?.sync_all()?;
        Ok(true)
    })();
    let _ = std::fs::remove_file(temp);
    if result? {
        if step == zygo_workspace::handoff::Step::Clear && !zygo_workspace::handoff::reserve(dir, id, nonce)? {
            return Ok(());
        }
        let spawned = (|| -> anyhow::Result<()> {
            std::process::Command::new(std::env::current_exe()?)
                .arg("handoff-send")
                .arg(&dir.root)
                .arg(id)
                .arg(nonce)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            Ok(())
        })();
        if spawned.is_err() {
            let _ = zygo_workspace::handoff::manual(dir, id, nonce, step);
            let _ = zygo_workspace::handoff::notice_manual(dir, id, nonce);
        }
        spawned?;
    }
    Ok(())
}

#[cfg(not(unix))]
pub fn schedule(_dir: &SessionDir, _id: &str, _nonce: &str, _step: zygo_workspace::handoff::Step) -> anyhow::Result<()> {
    Ok(())
}

/// Consume a published job once, after its originating hook process has exited.
#[cfg(unix)]
pub fn run_scheduled(dir: &SessionDir, id: &str, nonce: &str) -> anyhow::Result<()> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::time::{Duration, Instant};
    dir.check_handoff_dir()?;
    let name = schedule_name(id, nonce);
    let file =
        std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC).open(dir.root.join(&name))?;
    let m = file.metadata()?;
    anyhow::ensure!(m.is_file() && m.nlink() == 1 && m.mode() & 0o077 == 0 && m.uid() == unsafe { libc::geteuid() }, "invalid handoff schedule");
    let mut data = Vec::new();
    file.take(16385).read_to_end(&mut data)?;
    anyhow::ensure!(data.len() <= 16384, "handoff schedule too large");
    let job: Scheduled = serde_json::from_slice(&data)?;
    anyhow::ensure!(job.id == id && job.nonce == nonce && job.hook_pid > 1 && job.hook_pid <= i32::MAX as u32, "handoff schedule mismatch");
    let _claim = match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(dir.root.join(format!("{name}.claimed"))) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let rc = unsafe { libc::kill(job.hook_pid as i32, 0) };
        if rc != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            break;
        }
        if Instant::now() >= deadline {
            let step = if job.resume { zygo_workspace::handoff::Step::Resume } else { zygo_workspace::handoff::Step::Clear };
            let _ = zygo_workspace::handoff::manual(dir, id, nonce, step);
            let _ = zygo_workspace::handoff::notice_manual(dir, id, nonce);
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let step = if job.resume { zygo_workspace::handoff::Step::Resume } else { zygo_workspace::handoff::Step::Clear };
    let outcome = zygo_workspace::handoff::send(dir, id, nonce, step);
    if outcome == zygo_workspace::handoff::Outcome::Manual {
        let _ = zygo_workspace::handoff::notice_manual(dir, id, nonce);
    }
    if outcome == zygo_workspace::handoff::Outcome::Sent {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let pending = if job.resume {
                zygo_workspace::handoff::submission_pending(dir, id, nonce)
            } else {
                zygo_workspace::handoff::clear_pending(dir, id, nonce)
            };
            if !pending.unwrap_or(true) {
                break;
            }
            if Instant::now() >= deadline {
                if job.resume {
                    let _ = zygo_workspace::handoff::submission_timeout(dir, id, nonce);
                } else {
                    let _ = zygo_workspace::handoff::clear_timeout(dir, id, nonce);
                }
                let _ = zygo_workspace::handoff::notice_manual(dir, id, nonce);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Ok(())
}

#[cfg(not(unix))]
pub fn run_scheduled(_dir: &SessionDir, _id: &str, _nonce: &str) -> anyhow::Result<()> {
    Ok(())
}
