//! Auto-tmux (auto-tmux design §4): an interactive `zygo claude`, `zygo agy` or `zygo opencode` started outside tmux
//! runs in a window of a tmux session, and the terminal attaches through a grouped view. The window runs
//! `zygo ws wrap`, which takes the caller's environment from a private file.
//!
//! In a git repository the session is the workspace session `zygo-<name>`; elsewhere it is `zygo-<folder>` on tmux's
//! default server, with no workspace state. After the window exists the launch never runs a second time outside tmux.

use std::ffi::OsString;
use std::path::Path;

use zygo_core::client::Arity;
use zygo_core::paths::Paths;
use zygo_core::Agent;

use super::client::{shim_for, OneShot};

/// What the eligibility of a launch depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub unix: bool,
    /// `--tmux` is `Some(true)`, `--no-tmux` is `Some(false)`.
    pub flag: Option<bool>,
    /// The resolved `auto_tmux` setting; a flag is above it.
    pub auto_tmux: bool,
    pub stdin_tty: bool,
    pub stdout_tty: bool,
    /// The client's print or run mode.
    pub print: bool,
    /// A client command that prints or acts once and ends ([`is_one_shot`]).
    pub one_shot: bool,
    pub zygo_session: bool,
    /// `$TMUX` is set.
    pub in_tmux: bool,
    /// `Err` holds why tmux cannot be used.
    pub tmux: Result<(), String>,
}

/// What a launch does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Eligibility {
    Direct,
    Wrap,
    /// Print the line, then launch directly.
    Warn(String),
    /// Print the line, exit 1, start nothing.
    Fail(String),
}

/// Design §4.1 (D5, D6, D7, D10).
pub fn decide_eligibility(f: &Facts) -> Eligibility {
    let explicit = f.flag == Some(true);
    if !f.flag.unwrap_or(f.auto_tmux) {
        return Eligibility::Direct;
    }
    let blocker = if !f.unix {
        Some("native Windows has no tmux")
    } else if !(f.stdin_tty && f.stdout_tty) {
        Some("stdin and stdout are not both a terminal")
    } else if f.print {
        Some("this is a print or run launch")
    } else if f.one_shot {
        Some("this agent command prints or acts once and ends")
    } else if f.zygo_session {
        Some("ZYGO_SESSION is set (a launch inside a zygo agent)")
    } else if f.in_tmux {
        Some("this terminal is already in tmux")
    } else {
        None
    };
    if let Some(b) = blocker {
        return if explicit { Eligibility::Warn(format!("zygo: --tmux ignored: {b}")) } else { Eligibility::Direct };
    }
    match &f.tmux {
        Ok(()) => Eligibility::Wrap,
        Err(why) => stopped(explicit, why),
    }
}

/// A launch that would wrap and cannot, before its window exists (D10).
fn stopped(explicit: bool, why: &str) -> Eligibility {
    let why = why.strip_prefix("zygo: ").unwrap_or(why);
    if explicit {
        Eligibility::Fail(format!("zygo: {why}"))
    } else {
        Eligibility::Warn(format!("zygo: {why}; launching without tmux"))
    }
}

/// Whether `args` make the client print or act once and end, so that a tmux window would take the output away. A flag
/// value is never read as a flag or as a subcommand; nothing after `--` counts.
pub fn is_one_shot(agent: Agent, args: &[String]) -> bool {
    let spec = agent.spec();
    let OneShot { flags: once, commands, values, one_dash } = shim_for(agent).one_shot;
    if (spec.subcommand)(args).is_some_and(|(_, sub)| sub != "mini") {
        return true;
    }
    let mut positional = None;
    let mut tokens = args.iter().map(String::as_str).take_while(|a| *a != "--").peekable();
    while let Some(token) = tokens.next() {
        if token.len() < 2 || !token.starts_with('-') {
            positional.get_or_insert(token);
            continue;
        }
        let (name, attached) = token.split_once('=').map_or((token, false), |(n, _)| (n, true));
        let long = (one_dash && !name.starts_with("--") && name.len() > 2).then(|| format!("-{name}"));
        let name = long.as_deref().filter(|_| !once.contains(&name)).unwrap_or(name);
        if once.contains(&name) {
            return true;
        }
        if attached {
            continue;
        }
        match spec.arg_flags.iter().find(|f| f.names.contains(&name)).map(|f| f.arity) {
            Some(Arity::Required) => {
                tokens.next();
            }
            Some(Arity::Optional) => {
                tokens.next_if(|v| !v.starts_with('-'));
            }
            Some(Arity::Variadic) => while tokens.next_if(|v| !v.starts_with('-')).is_some() {},
            _ if values.contains(&name) => {
                tokens.next();
            }
            _ => {}
        }
    }
    positional.is_some_and(|p| commands.contains(&p))
}

/// The arguments of `zygo` for the window: `args` (the verb and after) without `--tmux` and `--no-tmux` before `--`.
/// tmux reads a final `;` of an argument as a command separator, so each one gets a `\`, which tmux removes.
pub fn forwarded(args: Vec<OsString>) -> Vec<OsString> {
    let mut agent_args = false;
    args.into_iter()
        .filter(|a| {
            agent_args |= a == "--";
            agent_args || (a != "--tmux" && a != "--no-tmux")
        })
        .map(tmux_word)
        .collect()
}

#[cfg(unix)]
fn tmux_word(a: OsString) -> OsString {
    use std::os::unix::ffi::OsStringExt;
    let mut b = a.into_vec();
    if b.last() == Some(&b';') {
        b.insert(b.len() - 1, b'\\');
    }
    OsString::from_vec(b)
}

#[cfg(not(unix))]
fn tmux_word(a: OsString) -> OsString {
    a
}

/// The parts of a client launch that the wrap reads.
pub struct Choice<'a> {
    pub agent: Agent,
    pub flag: Option<bool>,
    pub name: Option<&'a str>,
    pub profile: Option<&'a str>,
    /// The agent arguments.
    pub args: &'a [String],
}

/// Wraps the launch of this process into tmux when it is eligible. `Some(code)`: the launch is done, exit with `code`.
/// `None`: launch directly; the warning line, if any, is printed.
pub fn maybe_wrap(c: &Choice<'_>, cwd: &Path, paths: &Paths) -> Option<i32> {
    use std::io::IsTerminal;
    // A bad `--name` gets its line from the launch itself.
    if c.name.is_some_and(|n| !zygo_core::ids::valid_member_name(n)) {
        return None;
    }
    let mut f = Facts {
        unix: cfg!(unix),
        flag: c.flag,
        auto_tmux: true,
        stdin_tty: std::io::stdin().is_terminal(),
        stdout_tty: std::io::stdout().is_terminal(),
        print: c.agent.spec().is_print(c.args),
        one_shot: is_one_shot(c.agent, c.args),
        zygo_session: std::env::var_os("ZYGO_SESSION").is_some(),
        in_tmux: std::env::var_os("TMUX").is_some_and(|v| !v.is_empty()),
        tmux: Ok(()),
    };
    // The config is read only for a launch that the setting can change.
    if c.flag.is_none() && decide_eligibility(&f) == Eligibility::Wrap {
        f.auto_tmux = configured(c, cwd, paths)?;
    }
    match decide_eligibility(&f) {
        Eligibility::Direct => None,
        Eligibility::Warn(line) => said(&line),
        Eligibility::Fail(line) => {
            super::print_err(&format!("{line}\n"));
            Some(1)
        }
        Eligibility::Wrap => wrap(c, cwd, paths),
    }
}

fn said(line: &str) -> Option<i32> {
    super::print_err(&format!("{line}\n"));
    None
}

/// `resolve_auto_tmux` for the config and the profile of this launch, with its warnings printed. `None` when the config
/// does not load: the launch reports that.
fn configured(c: &Choice<'_>, cwd: &Path, paths: &Paths) -> Option<bool> {
    let top = zygo_workspace::up::find_checkout(cwd, zygo_workspace::up::GIT_BOUND, &paths.workspace_cache_dir()).ok().map(|(co, _, _)| co.top);
    let user = super::user_merged(paths).ok()?;
    // A server that gives no team config leaves the layer out; the launch reports an unreachable server.
    let team = user.config.server.url.is_some().then(|| super::verbs::team(&super::cli_ctx(), c.agent.spec().verb).ok().flatten()).flatten();
    let merged = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: top, team }).ok()?;
    let profile = if c.agent == super::client::agy::this_client() {
        c.profile.filter(|p| *p != "none").map(str::to_string)
    } else {
        zygo_config::profile::requested(&merged, c.profile)
    };
    let (on, warnings) = zygo_config::resolve_auto_tmux(&merged, profile.as_deref(), c.flag);
    for w in warnings {
        super::print_err(&format!("{w}\n"));
    }
    Some(on)
}

#[cfg(not(unix))]
fn wrap(_c: &Choice<'_>, _cwd: &Path, _paths: &Paths) -> Option<i32> {
    None
}

#[cfg(unix)]
fn wrap(c: &Choice<'_>, cwd: &Path, paths: &Paths) -> Option<i32> {
    match run::wrap(c, cwd, paths) {
        Ok(code) => code,
        Err(why) => match stopped(c.flag == Some(true), &why) {
            Eligibility::Fail(line) => {
                super::print_err(&format!("{line}\n"));
                Some(1)
            }
            Eligibility::Warn(line) => said(&line),
            Eligibility::Direct | Eligibility::Wrap => None,
        },
    }
}

/// Removes the environment file of a window whose launcher is gone, the staged one too.
pub(crate) fn discard_env(file: &Path) {
    let mut staged = file.as_os_str().to_os_string();
    staged.push(".tmp");
    let _ = std::fs::remove_file(staged);
    let _ = std::fs::remove_file(file);
}

/// What `ws wrap` found in its environment file.
pub(crate) enum Adopted {
    /// The process has the caller's environment now.
    Ready,
    /// The launcher gave up: the window must end.
    Cancelled,
    /// The launcher ended without it, or no file came in time.
    Missing,
}

/// Waits for the environment file `file`, deletes it and replaces the environment of this process with it. The pane
/// keeps its own tmux and terminal values. The launcher writes the file after the session and the workspace state are
/// ready, so the agent starts only then.
///
/// Call it before any thread starts.
#[cfg(unix)]
pub(crate) fn adopt_env(file: &Path) -> Adopted {
    run::adopt_env(file)
}

#[cfg(not(unix))]
pub(crate) fn adopt_env(_file: &Path) -> Adopted {
    Adopted::Missing
}

#[cfg(unix)]
pub(crate) use run::publish_exit;

#[cfg(not(unix))]
pub(crate) fn publish_exit(_file: &Path, _window: &str, _lines: &[String]) {}

#[cfg(unix)]
mod run {
    use std::ffi::{OsStr, OsString};
    use std::io::Write;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use zygo_core::esc;
    use zygo_core::paths::Paths;
    use zygo_workspace::enlist::{self, member_slug, LOCK_WAIT};
    use zygo_workspace::identity::{new_pane_key, slug};
    use zygo_workspace::mux::{self, Multiplexer, Mux, NewSession, NewWindow, SessionAnswer};
    use zygo_workspace::state::{MemberState, Phase, StateError, Store, Workspace};
    use zygo_workspace::{repair, snapshot, up};

    use super::{forwarded, Adopted, Choice};
    use crate::cmd::member;

    const WS_OPTION: &str = "@zygo-ws";
    const PANE_OPTION: &str = "@zygo-pane";
    /// How long a window waits for its environment file.
    const ENV_WAIT: Duration = Duration::from_secs(30);
    /// The age after which a file of an earlier launch is removed.
    const STALE: Duration = Duration::from_secs(60);
    /// The values that the pane, not the caller, owns.
    const OF_PANE: [&str; 5] = ["TMUX", "TMUX_PANE", "TERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION"];
    const SIZE: (u32, u32) = (200, 50);

    /// The signal that arrived while [`Signals`] holds them; 0: none.
    static SIGNAL: AtomicI32 = AtomicI32::new(0);

    extern "C" fn note_signal(sig: libc::c_int) {
        SIGNAL.store(sig, Ordering::SeqCst);
    }

    /// SIGINT, SIGHUP and SIGTERM are only noted while this lives, so that a launch that one of them stops can remove
    /// what it made (auto-tmux M7). A signal that was ignored stays ignored.
    struct Signals(Vec<(libc::c_int, libc::sigaction)>);

    impl Signals {
        fn hold() -> Signals {
            let mut old = Vec::new();
            for sig in [libc::SIGINT, libc::SIGHUP, libc::SIGTERM] {
                // SAFETY: both structs are zeroed plain data that `sigaction` reads or fills; the handler only stores
                // an atomic, which is async-signal-safe.
                unsafe {
                    let mut was: libc::sigaction = std::mem::zeroed();
                    if libc::sigaction(sig, std::ptr::null(), &mut was) != 0 || was.sa_sigaction == libc::SIG_IGN {
                        continue;
                    }
                    let mut new: libc::sigaction = std::mem::zeroed();
                    new.sa_sigaction = note_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
                    new.sa_flags = libc::SA_RESTART;
                    if libc::sigaction(sig, &new, std::ptr::null_mut()) == 0 {
                        old.push((sig, was));
                    }
                }
            }
            Signals(old)
        }

        fn got(&self) -> Option<i32> {
            Some(SIGNAL.load(Ordering::SeqCst)).filter(|s| *s != 0)
        }
    }

    impl Drop for Signals {
        fn drop(&mut self) {
            for (sig, was) in &self.0 {
                // SAFETY: `was` is what `sigaction` gave for this signal.
                unsafe { libc::sigaction(*sig, was, std::ptr::null_mut()) };
            }
        }
    }

    /// The window of this launch.
    struct Made {
        /// The workspace of the window; none outside a repository.
        ws_id: Option<String>,
        socket: PathBuf,
        session: String,
        window: u32,
        pane: String,
    }

    /// The environment file of one launch: mode 0600 in a folder of mode 0700. It is staged before anything is made in
    /// tmux and released after the window is ready.
    struct EnvFile {
        staged: PathBuf,
        path: PathBuf,
        /// The lock of the staged file, held while this process lives: the window that waits sees it end.
        _held: std::fs::File,
    }

    impl EnvFile {
        fn stage(dir: &Path) -> std::io::Result<EnvFile> {
            let name = format!("{}{}.env", new_pane_key(), new_pane_key());
            let (staged, path) = (dir.join(format!("{name}.tmp")), dir.join(name));
            let mut body = Vec::new();
            for (k, v) in zygo_workspace::env::cleaned(std::env::vars_os().collect()) {
                body.extend_from_slice(k.as_bytes());
                body.push(b'=');
                body.extend_from_slice(v.as_bytes());
                body.push(0);
            }
            let held = write_private(&staged, b"")?;
            held.lock()?;
            (&held).write_all(&body)?;
            Ok(EnvFile { staged, path, _held: held })
        }

        fn release(&self) -> std::io::Result<()> {
            std::fs::rename(&self.staged, &self.path)
        }

        /// An empty file tells a window that waits to end.
        fn cancel(&self) {
            let _ = write_private(&self.path, b"");
            let _ = std::fs::remove_file(&self.staged);
        }
    }

    fn write_private(path: &Path, body: &[u8]) -> std::io::Result<std::fs::File> {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        file.write_all(body)?;
        Ok(file)
    }

    /// The caller owns this fresh folder; it never removes other entries from it.
    struct ExitFolder(PathBuf);

    impl ExitFolder {
        fn create(file: &Path) -> std::io::Result<Self> {
            let dir = file.with_extension("exit");
            std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
            Ok(Self(dir))
        }

        fn show(&self, mux: &Mux, window: &str) {
            let Ok(body) = std::fs::read_to_string(self.0.join("ready")) else { return };
            let Some((id, lines)) = body.split_once('\n') else { return };
            if id != window || !valid_window(id) || (!lines.is_empty() && !lines.ends_with('\n')) || lines.contains('\0') {
                return;
            }
            let until = Instant::now() + Duration::from_secs(2);
            loop {
                match mux.window_exists(window) {
                    Ok(false) | Err(mux::MuxError::Gone { .. }) => {
                        super::super::print_err(lines);
                        return;
                    }
                    _ => {}
                }
                if Instant::now() >= until {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    impl Drop for ExitFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("ready"));
            let _ = std::fs::remove_file(self.0.join("tmp"));
            let _ = std::fs::remove_dir(&self.0);
        }
    }

    fn valid_window(window: &str) -> bool {
        window.strip_prefix('@').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    }

    /// Called by the clean wrapper before it closes the grouped views.
    pub(crate) fn publish_exit(file: &Path, window: &str, lines: &[String]) {
        if !valid_window(window) || lines.iter().any(|line| line.contains(['\n', '\r', '\0'])) {
            return;
        }
        let dir = file.with_extension("exit");
        let mut body = format!("{window}\n");
        for line in lines {
            body.push_str(line);
            body.push('\n');
        }
        let tmp = dir.join("tmp");
        if write_private(&tmp, body.as_bytes()).is_ok() {
            let _ = std::fs::rename(tmp, dir.join("ready"));
        }
    }

    /// Whether no launcher will release the environment file `file`: its staged file is gone or no longer locked.
    fn abandoned(file: &Path) -> bool {
        let mut staged = file.as_os_str().to_os_string();
        staged.push(".tmp");
        let gone = match std::fs::File::open(staged) {
            Ok(f) => f.try_lock().is_ok(),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
        // A release can come between the two looks.
        gone && !file.exists()
    }

    /// The folder of the environment files and locks, private, with the old files removed.
    fn wrap_dir(paths: &Paths) -> std::io::Result<PathBuf> {
        let dir = paths.cache_dir.join("wrap");
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        for e in std::fs::read_dir(&dir)?.flatten() {
            let old = e.metadata().ok().and_then(|m| m.modified().ok()).is_some_and(|t| t.elapsed().is_ok_and(|a| a > STALE));
            if old && e.path().extension().is_none_or(|x| x != "lock") {
                let _ = std::fs::remove_file(e.path());
            }
        }
        Ok(dir)
    }

    pub(super) fn adopt_env(file: &Path) -> Adopted {
        let until = Instant::now() + ENV_WAIT;
        let body = loop {
            match std::fs::read(file) {
                Ok(b) => break b,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && Instant::now() < until && !abandoned(file) => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(_) => return Adopted::Missing,
            }
        };
        let _ = std::fs::remove_file(file);
        if body.is_empty() {
            return Adopted::Cancelled;
        }
        let kept: Vec<(&str, OsString)> = OF_PANE.iter().filter_map(|k| Some((*k, std::env::var_os(k)?))).collect();
        let pane: Vec<OsString> = std::env::vars_os().map(|(k, _)| k).collect();
        // SAFETY: the caller runs before any thread starts, so no other thread reads the environment.
        unsafe {
            for k in pane {
                std::env::remove_var(k);
            }
            for row in body.split(|&b| b == 0) {
                if let Some(at) = row.iter().position(|&b| b == b'=').filter(|&at| at > 0) {
                    std::env::set_var(OsStr::from_bytes(&row[..at]), OsString::from_vec(row[at + 1..].to_vec()));
                }
            }
            for (k, v) in kept {
                std::env::set_var(k, v);
            }
        }
        Adopted::Ready
    }

    /// Makes the window and attaches: the exit code of the launch. `Ok(None)`: the launch itself has to refuse, so it
    /// stays direct. `Err` holds why no window was made; then nothing of this launch stays.
    pub(super) fn wrap(c: &Choice<'_>, cwd: &Path, paths: &Paths) -> Result<Option<i32>, String> {
        let tmux = super::super::find_tmux().ok_or("tmux is not found")?;
        match mux::open(tmux.clone(), None).version() {
            Ok(v) if v >= mux::MIN_VERSION => {}
            Ok((major, minor)) => return Err(format!("tmux {major}.{minor} is too old; 3.2 or later is needed")),
            Err(e) => return Err(format!("cannot read the tmux version: {}", esc(&e.to_string()))),
        }
        let term = std::env::var_os("TERM");
        if !term_usable(term.as_deref(), cwd) {
            let term = term.map_or_else(|| "(not set)".into(), |t| esc(&t.to_string_lossy()));
            return Err(format!("tmux cannot use the terminal type {term}"));
        }
        let signals = Signals::hold();
        let env = EnvFile::stage(&wrap_dir(paths).map_err(cannot_write)?).map_err(cannot_write)?;
        let made = match up::preflight(paths, &tmux, None, cwd) {
            Ok(target) => in_repository(c, cwd, paths, &tmux, target, &env),
            // Exit code 2 is no usable git repository; the tmux check passed above.
            Err(e) if e.code == 2 && c.name.is_none() => in_folder(cwd, paths, &tmux, &env),
            // `--name` needs a git repository: the launch prints that line.
            Err(e) if e.code == 2 => {
                let _ = std::fs::remove_file(&env.staged);
                return Ok(None);
            }
            Err(e) => Err(e.message),
        };
        if let Some(sig) = signals.got() {
            match &made {
                Ok(made) => give_up(paths, &mux::open(tmux, Some(made.socket.clone())), made, &env),
                Err(_) => {
                    let _ = std::fs::remove_file(&env.staged);
                }
            }
            return Ok(Some(128 + sig));
        }
        let made = made.inspect_err(|_| {
            let _ = std::fs::remove_file(&env.staged);
        })?;
        let mux = mux::open(tmux, Some(made.socket.clone()));
        let exit = match ExitFolder::create(&env.path) {
            Ok(exit) => exit,
            Err(e) => {
                env.cancel();
                return Err(cannot_write(e));
            }
        };
        let window = mux.display(&made.pane, "#{window_id}").ok().filter(|id| valid_window(id));
        if let Err(e) = env.release() {
            env.cancel();
            return Err(cannot_write(e));
        }
        // Held until the client ends: a hangup ends the client too, and this process then ends the view.
        let code = attach(&mux, &made, &signals);
        drop(signals);
        if let Some(window) = &window {
            exit.show(&mux, window);
        }
        Ok(Some(code))
    }

    /// Whether tmux can attach a client on a terminal of type `term`: it needs `clear`. `tput`, when there is one,
    /// answers for the type as tmux will; without it only the types that never can are refused.
    fn term_usable(term: Option<&OsStr>, cwd: &Path) -> bool {
        if term.is_none_or(|t| t.is_empty() || t == "dumb" || t == "unknown") {
            return false;
        }
        let tput = super::super::doctor::absolute_entries(std::env::var_os("PATH").as_deref())
            .and_then(|entries| which::which_in("tput", Some(entries), cwd).ok());
        let Some(tput) = tput else { return true };
        let null = std::process::Stdio::null;
        std::process::Command::new(tput).arg("clear").stdin(null()).stdout(null()).stderr(null()).status().map_or(true, |s| s.success())
    }

    fn cannot_write(e: std::io::Error) -> String {
        format!("cannot write the environment file of the window: {}", esc(&e.to_string()))
    }

    /// Ends the window of a launch that a signal stopped, before its environment was released.
    fn give_up(paths: &Paths, mux: &Mux, made: &Made, env: &EnvFile) {
        if let Some(id) = &made.ws_id {
            crate::cmd::ws::down_when_last(&Store::open(paths, id), mux, &made.socket, id, &made.pane);
        }
        env.cancel();
    }

    fn attach(mux: &Mux, made: &Made, signals: &Signals) -> i32 {
        let attached = mux.attach_grouped(&made.session, &mux::grouped_view_name(), made.window);
        if matches!(attached, Ok(0)) {
            return 0;
        }
        if let Some(sig) = signals.got() {
            return 128 + sig;
        }
        // An agent that ended cleanly before the attach took its window with it.
        let open = mux.list_panes(&made.session).map(|l| l.iter().any(|l| mux::parse_pane_line(l).is_ok_and(|p| p.1.id == made.pane)));
        if matches!(open, Ok(false)) || open.is_err_and(|e| e.is_gone()) {
            return 0;
        }
        let why = attached.err().map(|e| format!(": {}", esc(&e.to_string()))).unwrap_or_default();
        super::super::print_err(&format!(
            "zygo: cannot attach{why}; the agent runs in tmux session {}; attach with: tmux -S '{}' attach -t ={}\n",
            made.session,
            made.socket.display(),
            made.session
        ));
        1
    }

    /// `<zygo> ws wrap [--ws-id <id>] --env-file <file> -- <verb> ...`.
    fn window_argv(id: Option<&str>, env: &EnvFile) -> Vec<OsString> {
        let zygo = member::zygo_binary(&std::env::current_exe().and_then(std::fs::canonicalize));
        let mut v: Vec<OsString> = vec![zygo.into(), "ws".into(), "wrap".into()];
        if let Some(id) = id {
            v.extend(["--ws-id".into(), id.into()]);
        }
        v.push("--env-file".into());
        v.push(env.path.clone().into());
        v.push("--".into());
        v.extend(forwarded(std::env::args_os().skip(1).collect()));
        v
    }

    fn folder_name(p: &Path) -> String {
        p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// The socket of `session`, after the AU54 and AU62 checks.
    fn private_socket(mux: &Mux, session: &str) -> Result<PathBuf, String> {
        let socket = mux.socket_path(session).map_err(tmux_error)?;
        mux::check_path(&socket).map_err(|e| e.to_string())?;
        up::socket_is_private(&socket, false)?;
        Ok(socket)
    }

    fn tmux_error(e: mux::MuxError) -> String {
        format!("tmux: {}", esc(&e.to_string()))
    }

    fn pane_of(mux: &Mux, session: &str, window: u32) -> Result<String, String> {
        mux.display(&mux::window_target(session, window), "#{pane_id}").map_err(tmux_error)
    }

    /// Design §4.2: a window of the workspace session, made while the state lock is held. So two launches at one time
    /// make one session, and a window that closes at that moment cannot leave the workspace marked down.
    fn in_repository(c: &Choice<'_>, cwd: &Path, paths: &Paths, tmux: &Path, target: up::Target, env: &EnvFile) -> Result<Made, String> {
        let ws = target.state?;
        let store = Store::open(paths, &target.id);
        let config = super::super::user_config(paths).map_err(|e| esc(&e.to_string()))?;
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute());
        let systemd_run = super::super::doctor::absolute_entries(std::env::var_os("PATH").as_deref())
            .and_then(|entries| which::which_in("systemd-run", Some(entries), cwd).ok());
        let server =
            up::select_auto_tmux_server(ws.as_ref(), &config, &target.id, runtime.as_deref(), systemd_run.as_deref()).map_err(|e| e.message)?;
        let mux = server.open(tmux);
        let argv = window_argv(Some(&target.id), env);
        let folder = folder_name(&target.top);
        // The records of earlier wrapped launches that no saved pane holds.
        if let Some(keep) = zygo_config::parse_duration(&config.mail.keep) {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let _ = enlist::sweep_closed(&store, keep, now, enlist::WAIT);
        }
        let zygo = PathBuf::from(&argv[0]);
        let mut made: Option<Made> = None;
        let mut new_session: Option<String> = None;
        let written = store.update(LOCK_WAIT, &mut |ws| {
            let name = if ws.name.is_empty() { target.name.clone() } else { ws.name.clone() };
            let busy = match ws.phase {
                Phase::Building => Some("building"),
                Phase::Draining => Some("draining"),
                // `down` kills the session of a stopping workspace, a new window with it.
                Phase::Stopping => Some("stopping"),
                Phase::Up | Phase::Down => None,
            };
            if let Some(word) = busy {
                anyhow::bail!("workspace {name} is {word}");
            }
            let session = if ws.tmux_session.is_empty() { format!("zygo-{name}") } else { ws.tmux_session.clone() };
            // The mail name of a launch with no `--name` (auto-tmux M4), chosen in this write and kept on the pane until the
            // launch in it writes its record: a new name, or for the resume of a listed agent session its earlier name,
            // with its key when that is free, so that the pane gets that key and with it the mail.
            let resume = enlist::resume_of(c.agent, c.args);
            let derived = |ws: &mut Workspace, on_pane: &[String]| {
                if c.name.is_some() {
                    return (None, None);
                }
                if let Some(own) = resume.as_deref()
                    && let Some(r) = enlist::resumed(ws, c.agent, own).filter(|r| !r.held)
                {
                    let free = enlist::key_free(&store, ws, c.agent, own, &r.key, on_pane);
                    return (Some(r.name), free.then_some(r.key));
                }
                (enlist::next_name(ws, &enlist::name_candidates(&name, &target.id)), None)
            };
            let title = |member: &Option<String>| c.name.map(str::to_string).or_else(|| member.clone()).unwrap_or_else(|| member_slug(&folder));
            let (member_name, taken_key);
            let (window, pane) = match mux.session_exists(&session) {
                SessionAnswer::Exists => {
                    if mux.show_session_option(&session, WS_OPTION)?.as_deref() != Some(target.id.as_str()) {
                        anyhow::bail!("tmux session {session} exists and is not workspace {name}");
                    }
                    // `zygo restore` makes the session without them.
                    up::install_session_hooks(&mux, &session, &zygo, &target.id)?;
                    let mut on_pane = Vec::new();
                    for line in mux.list_panes(&session)? {
                        let id = mux::parse_pane_line(&line)?.1.id;
                        if let Ok(Some(k)) = mux.show_pane_option(&id, PANE_OPTION) {
                            on_pane.push(k);
                        }
                    }
                    (member_name, taken_key) = derived(ws, &on_pane);
                    let window_name = title(&member_name);
                    let w = mux.new_window(&NewWindow { session: &session, name: Some(&window_name), start_dir: cwd, argv: &argv, hold: false })?;
                    up::install_window_hooks(&mux, &session, &zygo, &target.id, w)?;
                    let pane = pane_of(&mux, &session, w).map_err(anyhow::Error::msg)?;
                    // Before the launch in the window reads its key: it waits for the environment file.
                    if let Some(k) = &taken_key {
                        mux.set_pane_option(&pane, PANE_OPTION, k)?;
                    }
                    (w, pane)
                }
                SessionAnswer::Gone => {
                    if let Some(key) = store.live_launcher(ws) {
                        if !repair::owned_views(&mux, &session, &target.id)?.is_empty() {
                            anyhow::bail!(repair::gone_views_line(&name, &session));
                        }
                        anyhow::bail!("workspace {name} runs on another tmux server (pane {key} is live)");
                    }
                    // Views that the gone session left would keep a grouped attach to the new one out.
                    repair::kill_owned_views(&mux, &session, &target.id)?;
                    (member_name, taken_key) = derived(ws, &[]);
                    let key = taken_key.clone().unwrap_or_else(new_pane_key);
                    let spec = NewSession {
                        name: &session,
                        start_dir: cwd,
                        width: SIZE.0,
                        height: SIZE.1,
                        env: &zygo_workspace::env::cleaned(std::env::vars_os().collect()),
                        argv: &argv,
                        owner: Some((&target.id, &key)),
                    };
                    let window_name = title(&member_name);
                    let w = mux.new_session(&spec).inspect_err(|_| {
                        // The command list can fail after it made the session.
                        if mux.show_session_option(&session, WS_OPTION).ok().flatten().as_deref() == Some(target.id.as_str()) {
                            let _ = mux.kill_session(&session);
                        }
                    })?;
                    new_session = Some(session.clone());
                    mux.rename_window(&session, w, &window_name)?;
                    up::install_workspace_hooks(&mux, &session, &zygo, &target.id, w, false)?;
                    let pane = pane_of(&mux, &session, w).map_err(anyhow::Error::msg)?;
                    if let Some(slice) = &server.slice
                        && !up::cgroup_ok(&mux, Path::new("/proc"), slice, &pane)
                    {
                        anyhow::bail!("the tmux server of {name} is not in slice {}", esc(slice));
                    }
                    // D12: the snapshot of the new session replaces the layout, so the saved panes that `up` could resume
                    // go aside first. No pane launcher is live here.
                    let resumable = |m: &MemberState| matches!(m, MemberState::Running | MemberState::Resumable);
                    if ws.panes.iter().any(|p| ws.members.get(&p.key).is_some_and(|m| resumable(&m.state))) {
                        ws.set_aside();
                    } else {
                        ws.windows.clear();
                        ws.panes.clear();
                    }
                    (w, pane)
                }
                SessionAnswer::Error { message } => anyhow::bail!("tmux: {}", esc(&message)),
            };
            if let Some(n) = &member_name {
                mux.set_pane_option(&pane, member::NAME_OPTION, n)?;
            }
            // A resumed record is a pane member from this write on, so no direct start takes it before the launch in the
            // window writes its own record.
            if let Some(m) = taken_key.as_ref().and_then(|k| ws.members.get_mut(k)) {
                m.direct = false;
            }
            let socket = private_socket(&mux, &session).map_err(anyhow::Error::msg)?;
            if ws.name.is_empty() {
                ws.name = name;
                ws.common_dir = target.common_dir.clone();
                ws.main_root = target.main_root.clone();
                ws.auto_enlisted = true;
            }
            ws.tmux_session = session.clone();
            ws.tmux_socket = Some(socket.clone());
            ws.slice = server.slice.clone();
            if ws.phase != Phase::Up {
                ws.phase = Phase::Up;
                ws.phase_since = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
            }
            ws.snapshot_seq += 1;
            made = Some(Made { ws_id: Some(target.id.clone()), socket, session, window, pane });
            Ok(())
        });
        match (written, made) {
            (Ok(state), Some(made)) => {
                // The new pane is in the saved layout at once, so a crash before the first hook loses nothing.
                let mux = mux::open(tmux.to_path_buf(), state.tmux_socket);
                let _ = snapshot::run(paths, &mux, &target.id, None, false, snapshot::OP_WAIT);
                Ok(made)
            }
            (result, _) => {
                env.cancel();
                if let Some(session) = new_session {
                    let _ = mux.kill_session(&session);
                }
                Err(match result {
                    Err(StateError::Refused(e)) => esc(&e.to_string()),
                    Err(e) => esc(&e.to_string()),
                    Ok(_) => "no window was made".into(),
                })
            }
        }
    }

    /// Design §4.5: a window of `zygo-<folder>` on tmux's default server.
    fn in_folder(cwd: &Path, paths: &Paths, tmux: &Path, env: &EnvFile) -> Result<Made, String> {
        let folder = slug(&folder_name(cwd));
        let session = format!("zygo-{folder}");
        let cannot_lock = |e: std::io::Error| format!("cannot lock {session}: {}", esc(&e.to_string()));
        let lock = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(wrap_dir(paths).map_err(cannot_lock)?.join(format!("{session}.lock")))
            .map_err(cannot_lock)?;
        lock.lock().map_err(cannot_lock)?;
        let mux = mux::open(tmux.to_path_buf(), None).keeping_detached();
        let argv = window_argv(None, env);
        let name = member_slug(&folder_name(cwd));
        let (window, created) = match mux.session_exists(&session) {
            SessionAnswer::Exists => {
                if mux.show_session_option(&session, WS_OPTION).map_err(tmux_error)?.is_some() {
                    return Err(format!("tmux session {session} belongs to a workspace"));
                }
                mux.set_session_option(&session, "destroy-unattached", "off").map_err(tmux_error)?;
                let spec = NewWindow { session: &session, name: Some(&name), start_dir: cwd, argv: &argv, hold: false };
                (mux.new_window(&spec).map_err(|e| (env.cancel(), tmux_error(e)).1)?, false)
            }
            SessionAnswer::Gone => {
                let vars = zygo_workspace::env::cleaned(std::env::vars_os().collect());
                let spec = NewSession { name: &session, start_dir: cwd, width: SIZE.0, height: SIZE.1, env: &vars, argv: &argv, owner: None };
                (mux.new_session(&spec).map_err(|e| (env.cancel(), tmux_error(e)).1)?, true)
            }
            SessionAnswer::Error { message } => return Err(format!("tmux: {}", esc(&message))),
        };
        let ready = || -> Result<Made, String> {
            if created {
                mux.rename_window(&session, window, &name).map_err(tmux_error)?;
            }
            mux.set_window_option(&mux::window_target(&session, window), "remain-on-exit", "off").map_err(tmux_error)?;
            let pane = pane_of(&mux, &session, window)?;
            Ok(Made { ws_id: None, socket: private_socket(&mux, &session)?, session: session.clone(), window, pane })
        };
        ready().inspect_err(|_| {
            env.cancel();
            if created {
                let _ = mux.kill_session(&session);
            }
        })
    }
}
