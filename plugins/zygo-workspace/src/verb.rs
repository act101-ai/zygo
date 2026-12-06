//! The verbs of the plugin (PH-23): `ls`, `workspace` (the status), `down` and `up`. The core keeps the
//! command line of each (its help text, its place, its slash command) and calls the verb with its form first: `cli`
//! or `slash`, then `save` or `-` (the `--save` flag of a verb call), then the tokens after the verb.
//!
//! A verb that gives a text (`ls`, `workspace`) ends with code 0 and the text on stdout, or with its error on stderr:
//! code 2 for a usage error, 1 for any other. The core shows the reply as it shows a core verb's result
//! (`crates/zygo/src/cmd/mod.rs` `finish`). `up` and `down` write their own lines as they go and give their exit code.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::anyhow;

use crate::admin;
use crate::zc::Config;
use crate::zcore::esc;
use crate::zcore::paths::Paths;

/// The reply of a verb call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerbOut {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

/// A usage error of a verb: exit code 2 (the core's `UsageError`).
#[derive(Debug)]
pub struct UsageError(pub String);

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UsageError {}

/// The facts a verb reads from its caller: the forms, the folder, the environment and the config. On the build
/// machine a test gives them; in the component each is a host import.
pub struct Ctx<'a> {
    pub slash: bool,
    pub save: bool,
    pub paths: Paths,
    pub cwd: std::io::Result<PathBuf>,
    pub env: &'a dyn Fn(&str) -> Option<std::ffi::OsString>,
    /// The built-in and user layers of the config (`core-config` scope `user`).
    pub user_config: &'a dyn Fn() -> Result<Config, String>,
    pub tmux: PathBuf,
    /// The running zygo binary (`spawn.zygo-path`).
    pub zygo: std::io::Result<PathBuf>,
    /// The session folder of the call (`<sessions>/<id>`); `None` outside a session.
    pub session_dir: Option<PathBuf>,
}

/// The `tmux` of every workspace verb: the program the host finds (`sys::program`), else a path that cannot exist
/// (D2), so no call runs another `tmux`.
pub fn tmux_program() -> PathBuf {
    crate::sys::program("tmux").unwrap_or_else(|| PathBuf::from(NO_TMUX_PATH))
}

/// An absolute path that cannot exist (`/dev/null` is not a folder): the `tmux` when none is found (D2).
pub const NO_TMUX_PATH: &str = "/dev/null/tmux";

/// An error of a verb whose lines are shown as they are, one per line (the core's `EscapedLines`): code 3.
#[derive(Debug)]
pub struct Lines(pub String);

impl std::fmt::Display for Lines {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Lines {}

/// The reply of a verb that gives a text: code 0 and the text; code 2 for a [`UsageError`], 3 for [`Lines`], 1 for any
/// other error, with its text on stderr.
pub fn reply(r: anyhow::Result<String>) -> VerbOut {
    match r {
        Ok(stdout) => VerbOut { stdout, ..VerbOut::default() },
        Err(e) => {
            let code = if e.downcast_ref::<UsageError>().is_some() {
                2
            } else if e.downcast_ref::<Lines>().is_some() {
                3
            } else {
                1
            };
            VerbOut { stderr: e.to_string(), code, ..VerbOut::default() }
        }
    }
}

/// The form and the `--save` flag of a call, and the tokens after the verb; `None` for an argument list that the core
/// does not give.
pub fn split(args: &[String]) -> Option<(bool, bool, &[String])> {
    let slash = match args.first()?.as_str() {
        "cli" => false,
        "slash" => true,
        _ => return None,
    };
    let save = match args.get(1)?.as_str() {
        "save" => true,
        "-" => false,
        _ => return None,
    };
    Some((slash, save, &args[2..]))
}

/// `zygo ls` and `/zygo:ls` (W§12): (D6) no `--save` and no argument, then each `ListRow` with its `Display`, joined
/// by `\n`, or `no workspaces`. `admin::list` handles a missing tmux itself and never fails.
pub fn ls(ctx: &Ctx<'_>, args: &[String]) -> anyhow::Result<String> {
    if ctx.save || !args.is_empty() {
        return Err(UsageError("ls takes no arguments".into()).into());
    }
    let rows = admin::list(&ctx.paths, &ctx.tmux);
    if rows.is_empty() {
        return Ok("no workspaces".to_string());
    }
    Ok(rows.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"))
}

/// The D10 text of a folder that cannot be read, without the `zygo: ` prefix.
pub fn cwd_error(e: &std::io::Error) -> String {
    format!("cannot read the current folder: {}", esc(&e.to_string()))
}

/// `zygo workspace` and `/zygo:workspace` (W§12): (D6) no `--save` and no argument, then `admin::status` with the
/// current folder (D10) and `ZYGO_WORKSPACE`. `zygo workspace approve` stays in the core
/// (`crates/zygo/src/cmd/workspace_approve.rs`): this plugin loads only when its own approval reads.
pub fn workspace(ctx: &Ctx<'_>, args: &[String]) -> anyhow::Result<String> {
    if ctx.save || !args.is_empty() {
        return Err(UsageError("workspace takes no arguments".into()).into());
    }
    let cwd = ctx.cwd.as_ref().map_err(|e| anyhow!(cwd_error(e)))?;
    admin::status(&ctx.paths, cwd, (ctx.env)("ZYGO_WORKSPACE").as_deref())
}

/// The D10 text of a zygo binary that cannot be found, without the `zygo: ` prefix.
pub fn exe_error(e: &std::io::Error) -> String {
    format!("cannot find the zygo binary: {}", esc(&e.to_string()))
}

/// The exit code of a config that does not load (`zygo_core::exit::ExitCode::ConfigInvalid`).
pub const CONFIG_INVALID: i32 = 11;

/// The arguments of `zygo down` as the core gives them: `--now`, `--timeout <dur>`, `--wait`, `--all`, `-- <name>`,
/// each at most once, in that order. `None` for any other list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownArgs {
    pub now: bool,
    pub timeout: Option<String>,
    pub wait: bool,
    pub all: bool,
    pub name: Option<String>,
}

impl DownArgs {
    /// The tokens of `self`, as the core passes them.
    pub fn tokens(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.now {
            v.push("--now".to_string());
        }
        if let Some(t) = &self.timeout {
            v.extend(["--timeout".to_string(), t.clone()]);
        }
        if self.wait {
            v.push("--wait".to_string());
        }
        if self.all {
            v.push("--all".to_string());
        }
        if let Some(n) = &self.name {
            v.extend(["--".to_string(), n.clone()]);
        }
        v
    }

    /// The arguments of `tokens` ([`DownArgs::tokens`]).
    pub fn parse(tokens: &[String]) -> Option<DownArgs> {
        let mut a = DownArgs::default();
        let mut it = tokens.iter().map(String::as_str).peekable();
        if it.peek() == Some(&"--now") {
            a.now = true;
            it.next();
        }
        if it.peek() == Some(&"--timeout") {
            it.next();
            a.timeout = Some(it.next()?.to_string());
        }
        if it.peek() == Some(&"--wait") {
            a.wait = true;
            it.next();
        }
        if it.peek() == Some(&"--all") {
            a.all = true;
            it.next();
        }
        if it.peek() == Some(&"--") {
            it.next();
            a.name = Some(it.next()?.to_string());
        }
        it.next().is_none().then_some(a)
    }
}

/// `zygo down` (W§9.3), the CLI form: the `--timeout` value (D4), the user config (D3), the folder and the binary
/// (D10), then `down::run` on `out` and `err`. The target is `--all`, else the name, else the folder.
pub fn down_cli(ctx: &Ctx<'_>, args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let Some(a) = DownArgs::parse(args) else {
        let _ = writeln!(err, "zygo down: not a call of the core");
        return 2;
    };
    let timeout = match a.timeout.as_deref() {
        None => None,
        Some(v) => match crate::zc::parse_duration(v) {
            Some(d) => Some(d),
            None => {
                let _ = writeln!(err, "zygo: bad --timeout value {}: use <n>s, <n>m, <n>h or <n>d", esc(v));
                return 2;
            }
        },
    };
    let config = match (ctx.user_config)() {
        Ok(c) => c,
        Err(e) => {
            let _ = writeln!(err, "zygo down: {}", esc(&e));
            return CONFIG_INVALID;
        }
    };
    let cwd = match &ctx.cwd {
        Ok(d) => d.clone(),
        Err(e) => {
            let _ = writeln!(err, "zygo: {}", cwd_error(e));
            return 1;
        }
    };
    let zygo = match &ctx.zygo {
        Ok(p) => p.clone(),
        Err(e) => {
            let _ = writeln!(err, "zygo: {}", exe_error(e));
            return 1;
        }
    };
    let opts = cli_opts(&a, timeout, cwd, zygo, ctx.paths.clone(), config, ctx.env, ctx.tmux.clone());
    crate::down::run(&opts, out, err)
}

/// The slash arguments of the `down` row (FM§6.7, D37).
const DOWN_SLASH_ARGS: &str = "[--now]";

/// The largest `view.json` that is read.
const VIEW_MAX: u64 = 1 << 20;

/// The `view.json` of the session folder `sd` as JSON, read with no link followed and no FIFO waited on
/// (`read_session_file`; in the component `sessions.read`); `None` when it is missing, a link, not a regular file,
/// larger than 1 MiB or not JSON.
fn view_of(sd: &Path) -> Option<serde_json::Value> {
    let id = sd.file_name()?.to_str()?;
    let bytes = crate::zcore::session_dir::read_session_file(sd.parent()?, id, "view.json", VIEW_MAX).ok()??;
    if bytes.len() as u64 > VIEW_MAX {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

/// The workspace id of the membership marker of the session folder `sd` by the hook rule (`verb_member` of the core):
/// `None` unless `env("ZYGO_WORKSPACE")` is set and not empty, then the marker of `view.json` ([`view_of`]) when its
/// workspace id and pane key pass AU84.
pub fn verb_member(sd: &Path, env: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Option<String> {
    if !env("ZYGO_WORKSPACE").is_some_and(|v| !v.is_empty()) {
        return None;
    }
    let v = view_of(sd)?;
    let m = v.get("workspace")?.get("member")?;
    let (ws, pane) = (m.get("ws_id")?.as_str()?, m.get("pane")?.as_str()?);
    (crate::identity::valid_ws_id(ws) && crate::identity::valid_pane_key(pane)).then(|| ws.to_string())
}

/// The id of the session folder `sd` (`zygo_work::hooks::session_id`): the `session` of its `view.json`, or the folder
/// name when the view does not load.
fn session_id(sd: &Path) -> String {
    let folder = || sd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match view_of(sd) {
        Some(v) => v.get("session").and_then(|s| s.as_str()).map(str::to_string).unwrap_or_else(folder),
        None => folder(),
    }
}

/// The `zygo_session` of the slash form (D5, D8): `ZYGO_SESSION` when it is not empty, else the session id of `sd`
/// when that is not empty, else the session folder's name when that is not empty, else `None`.
pub fn session_of(env: &dyn Fn(&str) -> Option<std::ffi::OsString>, sd: Option<&Path>) -> Option<std::ffi::OsString> {
    let folder_name = |d: &Path| d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    env("ZYGO_SESSION").filter(|v| !v.is_empty()).or_else(|| {
        let d = sd?;
        let id = session_id(d);
        let id = if id.is_empty() { folder_name(d) } else { id };
        (!id.is_empty()).then(|| std::ffi::OsString::from(id))
    })
}

/// The `DownOpts` of the CLI form; `env` gives `TMUX`, `TMUX_PANE` and `ZYGO_SESSION`. An empty `ZYGO_SESSION` is no
/// session id (D8), so it also does not detach.
#[allow(clippy::too_many_arguments)]
pub fn cli_opts(
    a: &DownArgs,
    timeout: Option<std::time::Duration>,
    cwd: PathBuf,
    zygo: PathBuf,
    paths: Paths,
    config: Config,
    env: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    tmux: PathBuf,
) -> crate::down::DownOpts {
    let target = if a.all {
        crate::down::DownTarget::All
    } else {
        match &a.name {
            Some(n) => crate::down::DownTarget::Name(n.clone()),
            None => crate::down::DownTarget::Cwd,
        }
    };
    crate::down::DownOpts {
        target,
        now: a.now,
        timeout,
        wait: a.wait,
        cwd,
        zygo,
        tmux,
        tmux_env: env("TMUX"),
        tmux_pane: env("TMUX_PANE"),
        zygo_session: env("ZYGO_SESSION").filter(|v| !v.is_empty()),
        proc_probe: crate::down::proc_identity,
        paths,
        config,
    }
}

/// The `DownOpts` of the slash form (D5): the target is the marker of the session folder by the hook rule
/// ([`verb_member`]; `None` without one), never the cwd; `wait` is always `false` and `timeout` is `None`.
pub fn slash_opts(ctx: &Ctx<'_>, now: bool, cwd: PathBuf, zygo: PathBuf, config: Config) -> crate::down::DownOpts {
    let sd = ctx.session_dir.as_deref();
    crate::down::DownOpts {
        target: crate::down::DownTarget::Session(sd.and_then(|d| verb_member(d, ctx.env))),
        now,
        timeout: None,
        wait: false,
        cwd,
        zygo,
        tmux: ctx.tmux.clone(),
        tmux_env: (ctx.env)("TMUX"),
        tmux_pane: (ctx.env)("TMUX_PANE"),
        zygo_session: session_of(ctx.env, sd),
        proc_probe: crate::down::proc_identity,
        paths: ctx.paths.clone(),
        config,
    }
}

/// `/zygo:down [--now]` (D5, OP11, AU18): the workspace of this session's membership marker, never the cwd. The
/// current folder is read only when the zygo path is relative (D10). `down::run` writes to two buffers; the reply is
/// their text without the `zygo: ` prefix of each line ([`down_reply`]), an error when the code is not 0 ([`Lines`]).
pub fn down_slash(ctx: &Ctx<'_>, args: &[String]) -> anyhow::Result<String> {
    if ctx.save || args.iter().any(|a| a != "--now") {
        return Err(UsageError(format!("usage: /zygo:down {DOWN_SLASH_ARGS}")).into());
    }
    let now = args.iter().any(|a| a == "--now");
    let zygo = ctx.zygo.as_ref().map_err(|e| anyhow!(exe_error(e)))?.clone();
    let cwd = if zygo.is_absolute() { PathBuf::new() } else { ctx.cwd.as_ref().map_err(|e| anyhow!(cwd_error(e)))?.clone() };
    let config = (ctx.user_config)().map_err(|e| anyhow!("down: {}", esc(&e)))?;
    let opts = slash_opts(ctx, now, cwd, zygo, config);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = crate::down::run(&opts, &mut out, &mut err);
    let text = down_reply(&String::from_utf8_lossy(&out), &String::from_utf8_lossy(&err));
    if code == 0 {
        Ok(text)
    } else {
        Err(Lines(text).into())
    }
}

/// The D5 reply: `out`, then `err` (a `\n` between them when `out` does not end in one), trailing white space removed,
/// and a leading `zygo: ` removed from each line (the hook adds its own prefix).
pub fn down_reply(out: &str, err: &str) -> String {
    let mut all = out.to_string();
    if !all.is_empty() && !all.ends_with('\n') && !err.is_empty() {
        all.push('\n');
    }
    all.push_str(err);
    all.trim_end().lines().map(|l| l.strip_prefix("zygo: ").unwrap_or(l)).collect::<Vec<_>>().join("\n")
}

/// The arguments of `zygo up` as the core gives them: `--loadout <l>`, `--reset`, `--no-attach`, `--all`, `-- <name>`,
/// each at most once, in that order (`crates/zygo/src/cmd/up.rs` `UpArgs::tokens`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpArgs {
    pub name: Option<String>,
    pub loadout: Option<String>,
    pub reset: bool,
    pub no_attach: bool,
    pub all: bool,
}

impl UpArgs {
    /// The tokens of `self`, as the core passes them.
    pub fn tokens(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(l) = &self.loadout {
            v.extend(["--loadout".to_string(), l.clone()]);
        }
        for (on, flag) in [(self.reset, "--reset"), (self.no_attach, "--no-attach"), (self.all, "--all")] {
            if on {
                v.push(flag.to_string());
            }
        }
        if let Some(n) = &self.name {
            v.extend(["--".to_string(), n.clone()]);
        }
        v
    }

    /// The arguments of `tokens` ([`UpArgs::tokens`]).
    pub fn parse(tokens: &[String]) -> Option<UpArgs> {
        let mut a = UpArgs::default();
        let mut it = tokens.iter().map(String::as_str).peekable();
        if it.peek() == Some(&"--loadout") {
            it.next();
            a.loadout = Some(it.next()?.to_string());
        }
        for (flag, field) in [("--reset", &mut a.reset), ("--no-attach", &mut a.no_attach), ("--all", &mut a.all)] {
            if it.peek() == Some(&flag) {
                *field = true;
                it.next();
            }
        }
        if it.peek() == Some(&"--") {
            it.next();
            a.name = Some(it.next()?.to_string());
        }
        it.next().is_none().then_some(a)
    }
}

/// The reads of `zygo up` beyond [`Ctx`]: in the component each is a host import or a fact of the host.
pub struct UpReads<'a> {
    /// The team read (`core-config.team-max-members`): the `[limits] max_members` that `up` uses and the lines of the
    /// read.
    pub team: &'a dyn Fn() -> Result<(u32, Vec<String>), String>,
    /// `core-config.user-sets`: the user config file sets the dotted key.
    pub user_sets: &'a dyn Fn(&str) -> Result<bool, String>,
    /// The environment that the tmux server of a new workspace gets (zygo's own: `inherit_env` in the component).
    pub vars: std::collections::BTreeMap<std::ffi::OsString, std::ffi::OsString>,
    /// WS§6.3 item 1: the `systemd-run` program (`sys::program`), `None` when not found.
    pub systemd_run: Option<PathBuf>,
}

/// R§9.4 bullet 1, FX-17: the `config check` rule `limits.max_members` on the `max_members` that `up` uses; `Some` is
/// the stderr line.
pub fn max_members_line(config: &Config) -> Option<String> {
    crate::zc::check::limits_members(config).first().map(|v| format!("zygo: {v}; nothing started"))
}

/// The `UpOpts` of the CLI form; `env` gives `TMUX`, `ZYGO_SESSION` and `XDG_RUNTIME_DIR`. `ZYGO_SESSION` goes to the
/// library as it is, an empty value too (D8): the library counts an empty value as set for each "inside an agent"
/// decision (AU64, AU95).
#[allow(clippy::too_many_arguments)]
pub fn up_opts(
    a: &UpArgs,
    cwd: PathBuf,
    zygo: PathBuf,
    paths: Paths,
    config: Config,
    env: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    tmux: PathBuf,
    reads: &UpReads,
) -> crate::up::UpOpts {
    crate::up::UpOpts {
        name: a.name.clone(),
        loadout: a.loadout.clone(),
        reset: a.reset,
        no_attach: a.no_attach,
        cwd,
        zygo,
        tmux,
        tmux_env: env("TMUX"),
        zygo_session: env("ZYGO_SESSION"),
        vars: reads.vars.clone(),
        paths,
        config,
        default_loadout_set: false,
        git: None,
        runtime_dir: env("XDG_RUNTIME_DIR").map(PathBuf::from),
        systemd_run: reads.systemd_run.clone(),
        proc_dir: None,
    }
}

/// `zygo up` (W§12, W§8), the CLI form after the core's OP5 check and update check: the user config (D3), the team
/// `[limits] max_members` (R§9.4) with its 1-32 range (exit 1, FX-17), the folder and the binary (D10), then `up::run`
/// or, with `--all`, `up::run_all` (which refuses a name, `--loadout` and `--reset` itself). `[workspace]
/// default_loadout` chooses only when the user config file sets it (R§10).
pub fn up_cli(ctx: &Ctx<'_>, reads: &UpReads<'_>, args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let Some(a) = UpArgs::parse(args) else {
        let _ = writeln!(err, "zygo up: not a call of the core");
        return 2;
    };
    let mut config = match (ctx.user_config)() {
        Ok(c) => c,
        Err(e) => {
            let _ = writeln!(err, "zygo up: {}", esc(&e));
            return CONFIG_INVALID;
        }
    };
    match (reads.team)() {
        Ok((max_members, lines)) => {
            for l in &lines {
                let _ = writeln!(err, "{l}");
            }
            config.limits.max_members = max_members;
        }
        Err(e) => {
            let _ = writeln!(err, "zygo up: team config not read ({}); [limits] max_members from user config", esc(&e));
        }
    }
    if let Some(line) = max_members_line(&config) {
        let _ = writeln!(err, "{line}");
        return 1;
    }
    let cwd = match &ctx.cwd {
        Ok(d) => d.clone(),
        Err(e) => {
            let _ = writeln!(err, "zygo: {}", cwd_error(e));
            return 1;
        }
    };
    let zygo = match &ctx.zygo {
        Ok(p) => p.clone(),
        Err(e) => {
            let _ = writeln!(err, "zygo: {}", exe_error(e));
            return 1;
        }
    };
    let default_loadout_set = (reads.user_sets)("workspace.default_loadout").unwrap_or(false);
    let opts = crate::up::UpOpts { default_loadout_set, ..up_opts(&a, cwd, zygo, ctx.paths.clone(), config, ctx.env, ctx.tmux.clone(), reads) };
    if a.all {
        crate::up::run_all(&opts, out, err)
    } else {
        crate::up::run(&opts, std::ffi::OsStr::new("git"), out, err)
    }
}
