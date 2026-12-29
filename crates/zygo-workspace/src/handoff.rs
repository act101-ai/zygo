//! Durable state for a session handoff.

use std::io;
use zygo_core::session_dir::SessionDir;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Attempt {
    old_id: String,
    nonce: String,
    last_confirmed_step: String,
    #[serde(default)]
    phase: String,
    #[serde(default)]
    manual_action: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Clear,
    Resume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    Manual,
}

#[cfg(unix)]
fn private(file: &std::fs::File) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.mode() & 0o077 != 0 || metadata.uid() != unsafe { libc::geteuid() } {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid handoff attempt file"));
    }
    Ok(())
}

#[cfg(unix)]
fn lock(dir: &SessionDir) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    dir.check_handoff_dir()?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(dir.root.join("handoff-attempt.lock"))?;
    private(&file)?;
    file.lock()?;
    Ok(file)
}

#[cfg(unix)]
fn load(dir: &SessionDir) -> io::Result<Option<Attempt>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(dir.root.join("handoff-attempt.json"))
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    private(&file)?;
    let mut data = Vec::new();
    file.take(16385).read_to_end(&mut data)?;
    if data.len() > 16384 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "handoff attempt is too large"));
    }
    serde_json::from_slice(&data).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(unix)]
fn save(dir: &SessionDir, state: &Attempt) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let path = dir.root.join(format!(".handoff-attempt-{}", ulid::Ulid::generate()));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
        serde_json::to_writer(&mut file, state).map_err(io::Error::other)?;
        file.flush()?;
        file.sync_all()?;
        std::fs::rename(&path, dir.root.join("handoff-attempt.json"))?;
        std::fs::File::open(&dir.root)?.sync_all()
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}

#[cfg(unix)]
#[derive(serde::Serialize, serde::Deserialize)]
struct Owner {
    expiry: u64,
    old_id: String,
    nonce: String,
}

#[cfg(unix)]
fn now() -> io::Result<u64> {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).map_err(io::Error::other)
}

#[cfg(unix)]
fn owner(dir: &SessionDir) -> io::Result<Option<Owner>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(dir.root.join("handoff-owner"))
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    private(&file)?;
    let mut data = Vec::new();
    file.take(16385).read_to_end(&mut data)?;
    if data.len() > 16384 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "handoff owner too large"));
    }
    serde_json::from_slice(&data).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(unix)]
fn matches_owner(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<bool> {
    let now = now()?;
    Ok(owner(dir)?.is_some_and(|o| o.expiry > now && o.expiry <= now.saturating_add(90) && o.old_id == id && o.nonce == nonce))
}

/// Reserve the session for a deferred handoff.
#[cfg(unix)]
pub fn reserve(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<bool> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let _lock = lock(dir)?;
    let now = now()?;
    if let Some(o) = owner(dir)? {
        if o.expiry > now {
            return Ok(false);
        }
        std::fs::remove_file(dir.root.join("handoff-owner"))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(dir.root.join("handoff-owner"))?;
    let result = (|| {
        serde_json::to_writer(&mut file, &Owner { expiry: now.saturating_add(90), old_id: id.into(), nonce: nonce.into() })
            .map_err(io::Error::other)?;
        file.flush()?;
        file.sync_all()
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(dir.root.join("handoff-owner"));
    }
    result.map(|()| true)
}

/// Check whether a handoff owns the session. Errors keep it reserved.
#[cfg(unix)]
pub fn reserved(root: &std::path::Path) -> bool {
    let dir = SessionDir::new(root.to_path_buf());
    (|| -> io::Result<bool> {
        let _lock = lock(&dir)?;
        Ok(owner(&dir)?.is_some_and(|o| o.expiry > now().unwrap_or(0)))
    })()
    .unwrap_or(true)
}

/// Release only the matching handoff owner.
#[cfg(unix)]
pub fn release(dir: &SessionDir, id: &str, nonce: &str) {
    let _ = (|| -> io::Result<()> {
        let _lock = lock(dir)?;
        if owner(dir)?.is_some_and(|o| o.old_id == id && o.nonce == nonce) {
            std::fs::remove_file(dir.root.join("handoff-owner"))?;
        }
        Ok(())
    })();
}

#[cfg(not(unix))]
pub fn reserved(_root: &std::path::Path) -> bool {
    false
}
#[cfg(not(unix))]
pub fn release(_dir: &SessionDir, _id: &str, _nonce: &str) {}

/// Confirm a successor only while the matching clear attempt still owns the session.
#[cfg(unix)]
pub fn confirm(dir: &SessionDir, new_id: &str) -> io::Result<Option<String>> {
    let _lock = lock(dir)?;
    let Some(state) = load(dir)? else { return Ok(None) };
    if state.nonce.is_empty() || state.last_confirmed_step != "clear_enter" || !matches_owner(dir, &state.old_id, &state.nonce)? {
        return Ok(None);
    }
    zygo_core::handoff::confirm(dir, &state.old_id, &state.nonce, new_id)
}

#[cfg(not(unix))]
pub fn confirm(_: &SessionDir, _: &str) -> io::Result<Option<String>> {
    Ok(None)
}

/// Return whether both clear key operations have been confirmed.
#[cfg(unix)]
pub fn sent_clear(dir: &SessionDir, old_id: &str, nonce: &str) -> io::Result<bool> {
    let _lock = lock(dir)?;
    Ok(load(dir)?
        .is_some_and(|state| !nonce.is_empty() && state.old_id == old_id && state.nonce == nonce && state.last_confirmed_step == "clear_enter"))
}

#[cfg(not(unix))]
pub fn sent_clear(_dir: &SessionDir, _old_id: &str, _nonce: &str) -> io::Result<bool> {
    Ok(false)
}

#[cfg(unix)]
#[doc(hidden)]
pub fn display_manual_notice(program: &std::path::Path, socket: &std::path::Path, target: &str, text: &str) -> bool {
    let mut command = std::process::Command::new(program);
    command.arg("-S").arg(socket).args(["display-message", "-l", "-d", "30000", "-t", target, "--", text]);
    crate::mux::tmux::run_bounded(command, std::time::Duration::from_secs(2)).is_ok_and(|output| output.status.is_some_and(|status| status.success()))
}

/// Report a manual recovery through the supplied non-input notice facility.
#[cfg(unix)]
pub fn notice_manual_with(dir: &SessionDir, id: &str, nonce: &str, display: impl FnOnce(&str) -> bool) -> io::Result<bool> {
    let _lock = lock(dir)?;
    let Some(state) = load(dir)? else { return Ok(false) };
    if state.phase != "manual"
        || nonce.is_empty()
        || state.nonce != nonce
        || (state.old_id != id && zygo_core::handoff::current(dir)?.as_deref() != Some(id))
    {
        return Ok(false);
    }
    let step = match state.last_confirmed_step.as_str() {
        "none" | "text" | "clear_enter" | "resume_text" | "resume_enter" => state.last_confirmed_step.as_str(),
        _ => "unknown",
    };
    let action = match step {
        "none" | "text" => "clear and resume manually",
        "clear_enter" => "start or check the successor and resume manually",
        "resume_text" | "resume_enter" => "check whether the successor received the resume and continue manually",
        _ => "inspect the state and continue manually",
    };
    let file = zygo_core::handoff::confirmed_snapshot(dir, id).ok().flatten().unwrap_or_else(|| dir.root.join("handoff.md"));
    let path = zygo_core::esc(&file.to_string_lossy());
    let text = format!(
        "Handoff needs manual action. Last confirmed step: {step}. Check the prompt for unsent text; inspect {path}; {action}. Do not retry keys."
    );
    drop(_lock);
    Ok(display(&text))
}

/// Return a pending manual notice for the main hook.
#[cfg(unix)]
pub fn pending_manual_notice(dir: &SessionDir, id: &str) -> io::Result<Option<String>> {
    let nonce = {
        let _lock = lock(dir)?;
        let Some(state) = load(dir)? else { return Ok(None) };
        if state.phase != "manual" || (state.old_id != id && zygo_core::handoff::confirmed(dir, id)?.as_deref() != Some(state.nonce.as_str())) {
            return Ok(None);
        }
        state.nonce
    };
    let mut result = None;
    notice_manual_with(dir, id, &nonce, |text| {
        result = Some(text.to_owned());
        true
    })?;
    Ok(result)
}

#[cfg(not(unix))]
pub fn pending_manual_notice(_: &SessionDir, _: &str) -> io::Result<Option<String>> {
    Ok(None)
}

/// Show a manual recovery notice without sending terminal input.
#[cfg(unix)]
pub fn notice_manual(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<bool> {
    use crate::mux::Multiplexer;
    use crate::state::{Phase, Store};
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use zygo_core::{paths::Paths, session_view::SessionView};

    notice_manual_with(dir, id, nonce, |text| {
        let Ok(view) = SessionView::load(dir) else { return false };
        let Some(member) = view.workspace.map(|w| w.member).filter(|m| !m.direct) else {
            return std::fs::OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NOCTTY | libc::O_CLOEXEC)
                .open("/dev/tty")
                .and_then(|mut tty| writeln!(tty, "\r\n{text}\r"))
                .is_ok();
        };
        let store = Store::open(&Paths::from_env(), &member.ws_id);
        let Ok(_op) = store.op_lock() else { return false };
        let Ok(Some(ws)) = store.read() else { return false };
        if ws.phase != Phase::Up {
            return false;
        }
        let Some(record) = ws.members.get(&member.pane) else { return false };
        let Ok(root) = dir.root.canonicalize() else { return false };
        if record.direct || store.live_session(record).and_then(|p| p.canonicalize().ok()).as_ref() != Some(&root) {
            return false;
        }
        let Some(socket) = ws.tmux_socket.as_ref() else { return false };
        let mux = crate::mux::open("tmux".into(), Some(socket.clone()));
        if mux.socket_path(&ws.tmux_session).ok().as_ref() != Some(socket)
            || mux.show_session_option(&ws.tmux_session, "@zygo-ws").ok().flatten().as_deref() != Some(member.ws_id.as_str())
        {
            return false;
        }
        let Ok(panes) = mux.list_panes(&ws.tmux_session) else { return false };
        let Ok(panes) = panes.iter().map(|p| crate::mux::parse_pane_line(p)).collect::<Result<Vec<_>, _>>() else { return false };
        let mut targets = panes.into_iter().map(|(_, pane)| pane).filter(|pane| pane.key == member.pane);
        let Some(target) = targets.next() else { return false };
        if targets.next().is_some()
            || mux.show_pane_option(&target.id, "@zygo-pane").ok().flatten().as_deref() != Some(member.pane.as_str())
            || mux.display(&target.id, "#{pane_dead}").ok().as_deref() != Some("0")
        {
            return false;
        }
        display_manual_notice(std::path::Path::new("tmux"), socket, &target.id, text)
    })
}

#[cfg(not(unix))]
pub fn notice_manual(_: &SessionDir, _: &str, _: &str) -> io::Result<bool> {
    Ok(false)
}

/// Record an uncertain delivery before releasing the matching owner.
#[cfg(unix)]
pub fn manual(dir: &SessionDir, id: &str, nonce: &str, step: Step) -> io::Result<()> {
    let _lock = lock(dir)?;
    let Some(owner) = owner(dir)? else { return Ok(()) };
    if owner.nonce != nonce || !matches_owner(dir, &owner.old_id, nonce)? {
        return Ok(());
    }
    if (step == Step::Clear && id != owner.old_id)
        || (step == Step::Resume && (id == owner.old_id || zygo_core::handoff::current(dir)?.as_deref() != Some(id)))
    {
        return Ok(());
    }
    let mut state = match load(dir)? {
        Some(state) if state.old_id == owner.old_id && state.nonce == nonce && state.phase != "complete" && state.phase != "resume_enter" => state,
        Some(state) if step == Step::Clear && state.phase == "manual" && state.old_id != owner.old_id && state.nonce != nonce => Attempt {
            old_id: owner.old_id.clone(),
            nonce: nonce.into(),
            last_confirmed_step: "none".into(),
            phase: String::new(),
            manual_action: String::new(),
        },
        None if step == Step::Clear => Attempt {
            old_id: owner.old_id.clone(),
            nonce: nonce.into(),
            last_confirmed_step: "none".into(),
            phase: String::new(),
            manual_action: String::new(),
        },
        _ => return Ok(()),
    };
    state.phase = "manual".into();
    state.manual_action = format!(
        "Last confirmed step: {}. Inspect the prompt for unsent text and {} before continuing manually; do not retry keys.",
        state.last_confirmed_step,
        dir.root.join("handoff.md").display()
    );
    save(dir, &state)?;
    std::fs::remove_file(dir.root.join("handoff-owner"))?;
    Ok(())
}

#[cfg(not(unix))]
pub fn manual(_dir: &SessionDir, _id: &str, _nonce: &str, _step: Step) -> io::Result<()> {
    Ok(())
}

/// Check whether clear still awaits a verified successor.
#[cfg(unix)]
pub fn clear_pending(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<bool> {
    let _lock = lock(dir)?;
    let Some(state) = load(dir)? else { return Ok(false) };
    if state.old_id != id || state.nonce != nonce || state.phase != "clear_enter" || !matches_owner(dir, id, nonce)? {
        return Ok(false);
    }
    if let Some(current) = zygo_core::handoff::current(dir)? {
        if current != id && zygo_core::handoff::confirmed(dir, &current)?.as_deref() == Some(nonce) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(not(unix))]
pub fn clear_pending(_dir: &SessionDir, _id: &str, _nonce: &str) -> io::Result<bool> {
    Ok(false)
}

/// Record a missing startup without racing a confirmed successor.
#[cfg(unix)]
pub fn clear_timeout(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<()> {
    let _lock = lock(dir)?;
    let Some(mut state) = load(dir)? else { return Ok(()) };
    if state.old_id != id || state.nonce != nonce || state.phase != "clear_enter" || !matches_owner(dir, id, nonce)? {
        return Ok(());
    }
    let current = zygo_core::handoff::current(dir)?;
    if let Some(current) = current.as_deref() {
        if current != id && zygo_core::handoff::confirmed(dir, current)?.as_deref() == Some(nonce) {
            return Ok(());
        }
    }
    state.phase = "manual".into();
    state.manual_action = format!(
        "Last confirmed step: {}. Inspect the prompt for unsent text and {} before continuing manually; do not retry keys.",
        state.last_confirmed_step,
        dir.root.join("handoff.md").display()
    );
    save(dir, &state)?;
    std::fs::remove_file(dir.root.join("handoff-owner"))?;
    Ok(())
}

#[cfg(not(unix))]
pub fn clear_timeout(_dir: &SessionDir, _id: &str, _nonce: &str) -> io::Result<()> {
    Ok(())
}

/// Check whether a submitted successor prompt still awaits its callback.
#[cfg(unix)]
pub fn submission_pending(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<bool> {
    let _lock = lock(dir)?;
    let Some(state) = load(dir)? else { return Ok(false) };
    Ok(state.phase == "resume_enter"
        && state.nonce == nonce
        && state.old_id != id
        && matches_owner(dir, &state.old_id, nonce)?
        && zygo_core::handoff::current(dir)?.as_deref() == Some(id))
}

#[cfg(not(unix))]
pub fn submission_pending(_dir: &SessionDir, _id: &str, _nonce: &str) -> io::Result<bool> {
    Ok(false)
}

/// Record a missing callback without racing a successful completion.
#[cfg(unix)]
pub fn submission_timeout(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<()> {
    let _lock = lock(dir)?;
    let Some(mut state) = load(dir)? else { return Ok(()) };
    if state.phase != "resume_enter"
        || state.nonce != nonce
        || state.old_id == id
        || !matches_owner(dir, &state.old_id, nonce)?
        || zygo_core::handoff::current(dir)?.as_deref() != Some(id)
    {
        return Ok(());
    }
    state.phase = "manual".into();
    state.manual_action = format!(
        "Last confirmed step: {}. Inspect the prompt for unsent text and {} before continuing manually; do not retry keys.",
        state.last_confirmed_step,
        dir.root.join("handoff.md").display()
    );
    save(dir, &state)?;
    std::fs::remove_file(dir.root.join("handoff-owner"))?;
    Ok(())
}

#[cfg(not(unix))]
pub fn submission_timeout(_dir: &SessionDir, _id: &str, _nonce: &str) -> io::Result<()> {
    Ok(())
}

/// Find the active owner of a confirmed successor.
#[cfg(unix)]
pub fn successor_owner(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<Option<String>> {
    let _lock = lock(dir)?;
    let Some(state) = load(dir)? else { return Ok(None) };
    if state.phase != "clear_enter"
        || state.nonce != nonce
        || state.old_id == id
        || !matches_owner(dir, &state.old_id, nonce)?
        || zygo_core::handoff::confirmed(dir, id)?.as_deref() != Some(nonce)
    {
        return Ok(None);
    }
    Ok(Some(state.old_id))
}

#[cfg(not(unix))]
pub fn successor_owner(_dir: &SessionDir, _id: &str, _nonce: &str) -> io::Result<Option<String>> {
    Ok(None)
}

/// Complete only the confirmed successor's submitted prompt.
#[cfg(unix)]
pub fn complete(dir: &SessionDir, id: &str, text: &str) -> io::Result<bool> {
    let owner_id = {
        let _lock = lock(dir)?;
        let Some(mut state) = load(dir)? else { return Ok(false) };
        if text != RESUME_PROMPT
            || id.is_empty()
            || id == state.old_id
            || state.phase != "resume_enter"
            || state.last_confirmed_step != "resume_enter"
            || !matches_owner(dir, &state.old_id, &state.nonce)?
            || zygo_core::handoff::confirmed(dir, id)?.as_deref() != Some(state.nonce.as_str())
        {
            return Ok(false);
        }
        state.phase = "complete".into();
        state.last_confirmed_step = "complete".into();
        state.manual_action.clear();
        save(dir, &state)?;
        (state.old_id, state.nonce)
    };
    release(dir, &owner_id.0, &owner_id.1);
    Ok(true)
}

#[cfg(not(unix))]
pub fn complete(_dir: &SessionDir, _id: &str, _text: &str) -> io::Result<bool> {
    Ok(false)
}

/// Send a clear only to the live, opted-in workspace pane.
#[cfg(unix)]
pub fn send(dir: &SessionDir, id: &str, nonce: &str, step: Step) -> Outcome {
    use crate::mux::Multiplexer;
    use crate::state::{Phase, Store};
    use std::os::unix::fs::OpenOptionsExt;
    use std::time::{Duration, SystemTime};
    use zygo_core::{paths::Paths, session_view::SessionView};

    fn run(dir: &SessionDir, id: &str, nonce: &str, step: Step) -> Option<Outcome> {
        let old_id = match step {
            Step::Clear => id.to_owned(),
            Step::Resume => successor_owner(dir, id, nonce).ok()??,
        };
        let view = SessionView::load(dir).ok()?;
        if view.agent.as_str() != zygo_core::Agent::DEFAULT.spec().id {
            return None;
        }
        let member = view.workspace?.member;
        if member.direct {
            return None;
        }
        let store = Store::open(&Paths::from_env(), &member.ws_id);
        let _op = store.op_lock().ok()?;
        let ws = store.read().ok()??;
        if ws.phase != Phase::Up {
            return None;
        }
        let record = ws.members.get(&member.pane)?;
        if record.direct || store.live_session(record)?.canonicalize().ok()? != dir.root.canonicalize().ok()? {
            return None;
        }
        let socket = ws.tmux_socket.as_ref()?;
        let mux = crate::mux::open("tmux".into(), Some(socket.clone()));
        if mux.socket_path(&ws.tmux_session).ok()? != *socket {
            return None;
        }
        if mux.show_session_option(&ws.tmux_session, "@zygo-ws").ok()?? != member.ws_id {
            return None;
        }
        let panes = mux.list_panes(&ws.tmux_session).ok()?;
        let parsed = panes.iter().map(|p| crate::mux::parse_pane_line(p)).collect::<Result<Vec<_>, _>>().ok()?;
        let mut found = parsed.into_iter().map(|(_, pane)| pane).filter(|p| p.key == member.pane);
        let target = found.next()?.id;
        if found.next().is_some() {
            return None;
        }
        let wake_path = store.dir().join("mail").join(&member.pane).join("wake.lock");
        let wake = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(wake_path)
            .ok()?;
        private(&wake).ok()?;
        wake.try_lock().ok()?;
        {
            let _owner_lock = lock(dir).ok()?;
            if !matches_owner(dir, &old_id, nonce).ok()? {
                return None;
            }
        }
        if std::env::var_os("TMUX").is_some() {
            mux.switch_client(&ws.tmux_session).ok()?;
        }
        let mut entered = false;
        let expected_text = match step {
            Step::Clear => "/clear",
            Step::Resume => RESUME_PROMPT,
        };
        let typed_prompt = format!("❯ {expected_text}");
        let mut ready = || {
            let expected = if entered { typed_prompt.as_str() } else { "❯" };
            let poll = !entered;
            let deadline = std::time::Instant::now() + Duration::from_secs(8);
            loop {
                let check = || {
                    if !matches_owner(dir, &old_id, nonce).unwrap_or(false) {
                        return false;
                    }
                    let authorized = match step {
                        Step::Clear => zygo_core::handoff::claimed(dir, id, nonce).unwrap_or(false),
                        Step::Resume => zygo_core::handoff::confirmed(dir, id).ok().flatten().as_deref() == Some(nonce),
                    };
                    if !authorized {
                        return false;
                    }
                    let Ok(root) = dir.root.canonicalize() else { return false };
                    if store.live_session(record).and_then(|p| p.canonicalize().ok()).as_ref() != Some(&root) {
                        return false;
                    }
                    if mux.socket_path(&ws.tmux_session).ok().as_ref() != Some(socket) {
                        return false;
                    }
                    if mux.show_session_option(&ws.tmux_session, "@zygo-ws").ok().flatten().as_deref() != Some(member.ws_id.as_str()) {
                        return false;
                    }
                    if mux.show_pane_option(&target, "@zygo-pane").ok().flatten().as_deref() != Some(member.pane.as_str()) {
                        return false;
                    }
                    if mux.display(&target, "#{pane_dead}|#{pane_current_command}").ok().as_deref() != Some("0|claude") {
                        return false;
                    }
                    if crate::mail::wake::sender_ready_at(&dir.root, SystemTime::now(), Duration::from_secs(2)) != crate::mail::wake::Ready::Idle {
                        return false;
                    }
                    let mut command = std::process::Command::new("tmux");
                    command.arg("-S").arg(socket).args(["capture-pane", "-p", "-t", &target]);
                    let Ok(output) = crate::mux::tmux::run_bounded(command, Duration::from_secs(2)) else { return false };
                    if !output.status.is_some_and(|s| s.success()) {
                        return false;
                    }
                    let prompts: Vec<_> = output.stdout.lines().map(str::trim).filter(|line| line.starts_with('❯')).collect();
                    prompts.as_slice() == [expected]
                };
                if check() {
                    entered = true;
                    return true;
                }
                if !poll || std::time::Instant::now() >= deadline {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        Some(match step {
            Step::Clear => send_with(dir, id, nonce, &mux, &target, &mut ready),
            Step::Resume => send_resume_with(dir, &old_id, id, nonce, &mux, &target, &mut ready),
        })
    }
    let outcome = run(dir, id, nonce, step).unwrap_or(Outcome::Manual);
    if outcome == Outcome::Manual {
        let _ = manual(dir, id, nonce, step);
    }
    outcome
}

#[cfg(not(unix))]
pub fn send(_dir: &SessionDir, _id: &str, _nonce: &str, _step: Step) -> Outcome {
    Outcome::Manual
}

/// The only text sent to a confirmed successor.
pub const RESUME_PROMPT: &str = "Read the zygo handoff file named at session start. Check the current state and continue the operator's work.";

/// Send the successor prompt once while the caller holds the workspace and mail locks.
#[cfg(unix)]
pub fn send_resume_with<M: crate::mux::Multiplexer>(
    dir: &SessionDir,
    old_id: &str,
    new_id: &str,
    nonce: &str,
    mux: &M,
    target: &str,
    mut ready: impl FnMut() -> bool,
) -> Outcome {
    fn run<M: crate::mux::Multiplexer>(
        dir: &SessionDir,
        old_id: &str,
        new_id: &str,
        nonce: &str,
        mux: &M,
        target: &str,
        ready: &mut impl FnMut() -> bool,
    ) -> io::Result<Outcome> {
        let _lock = lock(dir)?;
        let Some(mut state) = load(dir)? else { return Ok(Outcome::Manual) };
        if state.old_id != old_id
            || state.nonce != nonce
            || state.phase != "clear_enter"
            || !matches_owner(dir, old_id, nonce)?
            || zygo_core::handoff::confirmed(dir, new_id)?.as_deref() != Some(nonce)
        {
            return Ok(Outcome::Manual);
        }
        state.manual_action = format!(
            "Inspect the prompt for unsent text and {} before continuing manually; do not retry keys.",
            dir.root.join("handoff.md").display()
        );
        state.phase = "resume_pending".into();
        save(dir, &state)?;
        if !ready() {
            return Ok(Outcome::Manual);
        }
        state.phase = "attempting_resume_text".into();
        save(dir, &state)?;
        if mux.send_keys_literal(target, RESUME_PROMPT).is_err() {
            return Ok(Outcome::Manual);
        }
        state.last_confirmed_step = "resume_text".into();
        state.phase = "resume_text".into();
        save(dir, &state)?;
        if !matches_owner(dir, old_id, nonce)? || zygo_core::handoff::confirmed(dir, new_id)?.as_deref() != Some(nonce) || !ready() {
            return Ok(Outcome::Manual);
        }
        state.phase = "attempting_resume_enter".into();
        save(dir, &state)?;
        if mux.send_enter(target).is_err() {
            return Ok(Outcome::Manual);
        }
        state.last_confirmed_step = "resume_enter".into();
        state.phase = "resume_enter".into();
        save(dir, &state)?;
        Ok(Outcome::Sent)
    }
    let outcome = run(dir, old_id, new_id, nonce, mux, target, &mut ready).unwrap_or(Outcome::Manual);
    if outcome == Outcome::Manual {
        let _ = manual(dir, new_id, nonce, Step::Resume);
    }
    outcome
}

/// Run the clear sequence with a caller-verified target and readiness check.
/// The caller must hold the mail wake and workspace operation locks throughout.
#[cfg(unix)]
pub fn send_with<M: crate::mux::Multiplexer>(
    dir: &SessionDir,
    id: &str,
    nonce: &str,
    mux: &M,
    target: &str,
    mut ready: impl FnMut() -> bool,
) -> Outcome {
    fn run<M: crate::mux::Multiplexer>(
        dir: &SessionDir,
        id: &str,
        nonce: &str,
        mux: &M,
        target: &str,
        ready: &mut impl FnMut() -> bool,
    ) -> io::Result<Outcome> {
        let _lock = lock(dir)?;
        if load(dir)?.is_some_and(|state| !matches!(state.phase.as_str(), "complete" | "manual") || state.old_id == id || state.nonce == nonce)
            || !zygo_core::handoff::claimed(dir, id, nonce)?
        {
            return Ok(Outcome::Manual);
        }
        let mut state = Attempt {
            old_id: id.into(),
            nonce: nonce.into(),
            last_confirmed_step: "none".into(),
            phase: "manual".into(),
            manual_action: format!(
                "Delivery may be ambiguous. Inspect the prompt and {} before continuing manually; do not retry keys.",
                dir.root.join("handoff.md").display()
            ),
        };
        save(dir, &state)?;
        if !ready() {
            return Ok(Outcome::Manual);
        }
        state.phase = "attempting_text".into();
        save(dir, &state)?;
        if mux.send_keys_literal(target, "/clear").is_err() {
            return Ok(Outcome::Manual);
        }
        state.last_confirmed_step = "text".into();
        state.phase = "text".into();
        save(dir, &state)?;
        if !zygo_core::handoff::claimed(dir, id, nonce)? || !ready() {
            return Ok(Outcome::Manual);
        }
        state.phase = "attempting_enter".into();
        save(dir, &state)?;
        if mux.send_enter(target).is_err() {
            return Ok(Outcome::Manual);
        }
        state.last_confirmed_step = "clear_enter".into();
        state.phase = "clear_enter".into();
        save(dir, &state)?;
        Ok(Outcome::Sent)
    }
    run(dir, id, nonce, mux, target, &mut ready).unwrap_or(Outcome::Manual)
}
