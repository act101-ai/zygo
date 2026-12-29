//! The Claude Code CLI shim (K§6.1.1): the `zygo claude` flags, their conversion to launch options, and the shim row.

use std::path::{Path, PathBuf};

use clap::Args;
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_launch::client::adapter_for;
use zygo_launch::env::Env;
use zygo_launch::LaunchOpts;
use zygo_workspace::state::MemberRecord;

use super::super::auto_tmux;
use super::super::compact::{parse_window, Change};
use super::super::{bad_compact, member, print_err, terminal};
use super::{connect_approval, member_role_effort_override, parse_learn_capture_flag, parse_role_effort_flags, OneShot, ResumeFlags, Shim};

#[derive(Args)]
pub(crate) struct Launch {
    /// Model profile
    #[arg(long)]
    pub(crate) profile: Option<String>,
    /// Removed (auth providers design A§5.8): the flag exits 2 with the pin form; kept hidden only for that line.
    #[arg(long, hide = true)]
    pub(crate) passthrough: bool,
    /// Server URL
    #[arg(long)]
    pub(crate) server: Option<String>,
    /// Model transport: proxy or local-only.
    #[arg(long)]
    pub(crate) transport: Option<zygo_core::Transport>,
    /// Output style selector
    #[arg(long)]
    pub(crate) output_style: Option<String>,
    /// Work-size definition selector, or none
    #[arg(long)]
    pub(crate) work_size: Option<String>,
    /// Per-role reasoning effort override: role=level (repeatable)
    #[arg(long = "role-effort", value_name = "role=level")]
    pub(crate) role_effort: Vec<String>,
    /// Compaction window in tokens, or off
    #[arg(long)]
    pub(crate) compact: Option<String>,
    /// The work graph program that line 2 of the status line shows (SL§6.6)
    #[arg(long)]
    pub(crate) statusline_program: Option<String>,
    /// Handoff threshold in turns, or off.
    #[arg(long)]
    pub(crate) handoff: Option<String>,
    /// Live friction capture: on or off
    #[arg(long, value_name = "on|off")]
    pub(crate) learn_capture: Option<String>,
    /// A stored `zygo compact on` of a saved member (`ws::compact_cleared`); never a flag.
    #[arg(skip)]
    pub(crate) compact_cleared: bool,
    /// Skip permission prompts
    #[arg(long)]
    pub(crate) yolo: bool,
    /// Claude Code config directory (sets CLAUDE_CONFIG_DIR)
    #[arg(long)]
    pub(crate) config_dir: Option<String>,
    /// Member name in a workspace pane (M§6)
    #[arg(long)]
    pub(crate) name: Option<String>,
    /// Start in a linked checkout, with an optional name.
    #[arg(long, num_args = 0..=1, default_missing_value = "")]
    pub(crate) worktree: Option<String>,
    /// R§7.4: the saved pin of a `ws run` start; never a flag.
    #[arg(skip)]
    pub(crate) definition: Option<zygo_config::repo_def::Pin>,
    /// R§9.5, A§5.8: the saved `pool` of a `ws run` start (`LaunchOpts::pool_member`); never a flag.
    #[arg(skip)]
    pub(crate) pool_member: bool,
    /// Run in a tmux window and attach to it (the setting `auto_tmux` is the default)
    #[arg(long, conflicts_with = "no_tmux")]
    pub(crate) tmux: bool,
    /// Run in this terminal, with no tmux
    #[arg(long = "no-tmux")]
    pub(crate) no_tmux: bool,
    /// Arguments passed to the agent
    #[arg(last = true)]
    pub(crate) rest: Vec<String>,
}

/// Claude Code: the flags that print or act once (`fixtures/claude-code/help.txt`, and the "(b)" rows of its argument
/// table), and the subcommands of its `Commands:` block. `attach` and `agents` are here too: the background daemon owns
/// those sessions.
const CLAUDE_ONCE: &[&str] = &["-h", "--help", "-v", "--version", "--init-only", "--bg", "--background", "--desktop", "--rewind-files"];
pub const CLAUDE_COMMANDS: &[&str] = &[
    "agents",
    "attach",
    "auth",
    "auto-mode",
    "doctor",
    "gateway",
    "import",
    "install",
    "logs",
    "mcp",
    "plugin",
    "plugins",
    "purge",
    "respawn",
    "rm",
    "setup-token",
    "stop",
    "kill",
    "ultrareview",
    "update",
    "upgrade",
];
const ONE_SHOT: OneShot = OneShot { flags: CLAUDE_ONCE, commands: CLAUDE_COMMANDS, values: &[], one_dash: false };

/// The Claude Code row of the shim table (K§6.1.1).
pub(crate) const SHIM: Shim = Shim { id: zygo_launch::client::claude_code::ID, member_launch_opts, resume_flags, one_shot: ONE_SHOT };

/// The client of this shim: the launch adapter's id read as a client of `Agent::ALL`.
pub(crate) fn this_client() -> Agent {
    zygo_launch::client::claude_code::ID.parse().expect("the shim's ID is the id of a client of Agent::ALL")
}

/// `zygo claude`: launches Claude Code (§8.2); returns the process exit code.
pub(crate) fn run(l: &Launch) -> i32 {
    let cwd = match std::env::current_dir() {
        Ok(c) => c,
        Err(e) => {
            print_err(&format!("zygo claude: cannot read the current directory: {e}\n"));
            return 1;
        }
    };
    match launch_opts(l, Env::from_process(), cwd, Paths::from_env()) {
        Ok(mut opts) => {
            let choice = auto_tmux::Choice {
                agent: this_client(),
                flag: (l.tmux || l.no_tmux).then_some(l.tmux),
                name: l.name.as_deref(),
                profile: l.profile.as_deref(),
                args: &l.rest,
            };
            if let Some(code) = auto_tmux::maybe_wrap(&choice, &opts.cwd, &opts.paths) {
                return code;
            }
            connect_approval(this_client().spec(), &mut opts, &terminal());
            let launch = saved_launch(l);
            let kind = launch.kind;
            member::launch_hand(&|z| adapter_for(kind, z), opts, launch, l.name.clone())
        }
        Err(m) => {
            print_err(&format!("{m}\n"));
            2
        }
    }
}

/// The line of the removed flag `--passthrough` (auth providers design A§5.8, A§9 item 3): exit 2, no session.
pub(crate) const PASSTHROUGH_REMOVED: &str =
    "zygo claude: --passthrough is removed; pin roles to the claude provider: [role.<name>] model = \"<model>@claude\" (zygo config check names each role)";

pub(crate) fn launch_opts(l: &Launch, mut env: Env, cwd: PathBuf, paths: Paths) -> Result<LaunchOpts, String> {
    if l.passthrough {
        return Err(PASSTHROUGH_REMOVED.into());
    }
    let compact = match l.compact.as_deref() {
        None => None,
        Some(v) => match parse_window(v) {
            Some(Change::Set(w)) => Some(w),
            _ => return Err(bad_compact(this_client().spec().verb, v)),
        },
    };
    if l.output_style.as_deref().is_some_and(|v| v != "none" && zygo_config::style_name::StyleName::parse(v).is_none()) {
        return Err("zygo claude: --output-style expects none or a style name".into());
    }
    if l.work_size.as_deref().is_some_and(|v| !zygo_config::work_size::valid_selector(v)) {
        return Err("zygo claude: --work-size expects none or a qualified work size id".into());
    }
    let learn_capture = parse_learn_capture_flag(this_client().spec().verb, l.learn_capture.as_deref())?;
    let role_effort = parse_role_effort_flags(this_client().spec().verb, &l.role_effort)?;
    if let Some(d) = l.config_dir.as_deref() {
        set_config_dir(&mut env, d, &cwd)?;
    }
    let mut o = LaunchOpts::new(env, cwd, paths);
    o.args = l.rest.clone();
    o.worktree = l.worktree.clone();
    o.tmux = (l.tmux || l.no_tmux).then_some(l.tmux);
    o.profile = l.profile.clone();
    o.pool_member = l.pool_member;
    o.server = l.server.clone();
    o.transport = l.transport;
    o.output_style = l.output_style.clone();
    o.work_size = l.work_size.clone();
    o.role_effort = role_effort;
    o.compact = compact;
    o.statusline_program = l.statusline_program.clone();
    o.learn_capture = learn_capture;
    o.handoff = l.handoff.clone();
    o.compact_cleared = l.compact_cleared;
    o.yolo = l.yolo;
    o.definition = l.definition.clone();
    Ok(o)
}

/// The saved launch of a hand-started member (W§8.4, AU45): every flag as typed, the arguments after `--`.
fn saved_launch(l: &Launch) -> zygo_workspace::state::Launch {
    zygo_workspace::state::Launch {
        profile: l.profile.clone(),
        server: l.server.clone(),
        transport: l.transport,
        output_style: l.output_style.clone(),
        work_size: l.work_size.clone(),
        role_effort: parse_role_effort_flags(this_client().spec().verb, &l.role_effort).unwrap_or_default(),
        compact: l.compact.clone(),
        handoff: l.handoff.clone(),
        statusline_program: l.statusline_program.clone(),
        learn_capture: parse_learn_capture_flag(this_client().spec().verb, l.learn_capture.as_deref()).ok().flatten(),
        yolo: l.yolo,
        config_dir: l.config_dir.clone(),
        args: l.rest.clone(),
        ..zygo_workspace::state::Launch::new(this_client())
    }
}

/// The `zygo claude` flags of a saved member launch (AU45): the saved fields, the AU32 compaction, at a resume no
/// `--config-dir` (AU61: `ws run` sets the saved `CLAUDE_CONFIG_DIR` itself), and the saved pin (R§7.4).
pub(crate) fn launch_of(rec: &MemberRecord, resumed: bool) -> Launch {
    let l = &rec.launch;
    Launch {
        profile: l.profile.clone(),
        passthrough: false,
        server: l.server.clone(),
        transport: l.transport,
        output_style: l.output_style.clone(),
        work_size: l.work_size.clone(),
        role_effort: l.role_effort.iter().map(|(r, e)| format!("{r}={e}")).collect(),
        compact: super::super::ws::effective_compact(rec),
        handoff: l.handoff.clone(),
        statusline_program: l.statusline_program.clone(),
        learn_capture: l.learn_capture.map(|b| if b { "on" } else { "off" }.to_string()),
        compact_cleared: super::super::ws::compact_cleared(rec),
        yolo: l.yolo,
        config_dir: if resumed { None } else { l.config_dir.clone() },
        name: None,
        worktree: None,
        definition: l.definition.clone(),
        pool_member: l.pool,
        tmux: false,
        no_tmux: false,
        rest: l.args.clone(),
    }
}

/// W§8.2 step 2: the launch options of the saved launch of `rec` ([`launch_of`] mapped by [`launch_opts`]).
fn member_launch_opts(rec: &MemberRecord, resumed: bool, env: Env, cwd: PathBuf, paths: Paths) -> Result<LaunchOpts, String> {
    let mut opts = launch_opts(&launch_of(rec, resumed), env, cwd, paths)?;
    opts.pane_transport = rec.launch.pane_transport;
    opts.pane_handoff = rec.launch.pane_handoff.clone();
    opts.pane_output_style = rec.launch.pane_output_style.clone();
    opts.pane_work_size = rec.launch.pane_work_size.clone().map(toml::Value::String);
    opts.pane_role_effort = rec.launch.pane_role_effort.clone();
    if resumed {
        opts.session_handoff = rec.handoff.clone();
        opts.session_output_style = rec.overrides.as_ref().and_then(|v| v.get("output_style")).and_then(|v| v.as_str()).map(str::to_owned);
        opts.session_work_size = rec.overrides.as_ref().and_then(|v| v.get("work_size")).and_then(|v| v.as_str()).map(str::to_owned);
        opts.session_role_effort = member_role_effort_override(rec);
    }
    Ok(opts)
}

/// D7: the `zygo claude` flags of the resume command of `rec`, from [`launch_of`] at a resume: `--profile`,
/// `--server`, `--compact`, `--yolo` in that order, each when set; then the saved agent arguments. A pool member's
/// pins have no flag (A§5.8): its resume command runs on the config's roles.
fn resume_flags(rec: &MemberRecord) -> ResumeFlags {
    let l = launch_of(rec, true);
    let mut named = Vec::new();
    if !l.pool_member
        && let Some(p) = l.profile
    {
        named.push(("profile", Some(p)));
    }
    if let Some(s) = l.server {
        named.push(("server", Some(s)));
    }
    if let Some(t) = l.transport {
        named.push(("transport", Some(t.to_string())));
    }
    if let Some(style) = l.output_style {
        named.push(("output-style", Some(style)));
    }
    if let Some(work_size) = l.work_size {
        named.push(("work-size", Some(work_size)));
    }
    for pair in l.role_effort {
        named.push(("role-effort", Some(pair)));
    }
    if let Some(c) = l.compact {
        named.push(("compact", Some(c)));
    }
    let handoff = rec.handoff.as_ref().filter(|v| zygo_config::handoff::resolve_handoff(&[("session", v)]).1.is_empty()).or(l.handoff.as_ref());
    if let Some(value) = handoff {
        named.push(("handoff", Some(value.clone())));
    }
    if let Some(p) = l.statusline_program {
        named.push(("statusline-program", Some(p)));
    }
    if let Some(lc) = l.learn_capture {
        named.push(("learn-capture", Some(lc)));
    }
    if l.yolo {
        named.push(("yolo", None));
    }
    (named, l.rest)
}

/// `--config-dir`: expands a leading `~`, makes a relative path absolute against `cwd` (not canonicalized), checks for a directory, and
/// sets `CLAUDE_CONFIG_DIR` in `env` (the flag wins).
fn set_config_dir(env: &mut Env, d: &str, cwd: &Path) -> Result<(), String> {
    const VAR: &str = "CLAUDE_CONFIG_DIR";
    let home = zygo_workspace::pool::home_in(|k| env.get(k).map(|v| v.to_os_string()));
    let dir = match zygo_workspace::pool::tilde(d, home.as_deref()) {
        Some(Ok(h)) => h,
        Some(Err(e)) => return Err(format!("zygo claude: --config-dir {d}: {e}")),
        None => cwd.join(d),
    };
    if !dir.is_dir() {
        return Err(format!("zygo claude: --config-dir {d}: not a directory"));
    }
    let dir = dir.into_os_string();
    if let Some(old) = env.get(VAR).filter(|v| !v.is_empty() && *v != dir) {
        print_err(&format!("zygo claude: --config-dir {} overrides {VAR}={}\n", dir.to_string_lossy(), old.to_string_lossy()));
    }
    let same = |n: &str| if cfg!(windows) { n.eq_ignore_ascii_case(VAR) } else { n == VAR };
    env.0.retain(|(k, _)| !k.to_str().is_some_and(same));
    env.0.push((VAR.into(), dir));
    Ok(())
}

#[cfg(test)]
mod tests {
    use zygo_proxy::client::WindowArg;

    use super::*;

    #[test]
    fn transport_saved_launch_round_trip() {
        let input = Launch { transport: Some(zygo_core::Transport::Proxy), ..args(None) };
        let mut rec = MemberRecord::new(this_client());
        rec.launch = saved_launch(&input);
        rec.launch.pane_transport = Some(zygo_core::Transport::LocalOnly);
        assert_eq!(launch_of(&rec, true).transport, input.transport);
        assert!(resume_flags(&rec).0.contains(&("transport", Some("proxy".into()))));
        let base = opts(&input).unwrap();
        let restored = member_launch_opts(&rec, true, base.env, base.cwd, base.paths).unwrap();
        assert_eq!(restored.transport, input.transport);
        assert_eq!(restored.pane_transport, Some(zygo_core::Transport::LocalOnly));
    }

    #[test]
    fn work_size_saved_launch_and_resume_flags() {
        let input = Launch { work_size: Some("mk:sizing:points".into()), ..args(None) };
        let mut rec = MemberRecord::new(this_client());
        rec.launch = saved_launch(&input);
        rec.launch.pane_work_size = Some("mk:sizing:units".into());
        assert_eq!(launch_of(&rec, true).work_size.as_deref(), Some("mk:sizing:points"));
        assert!(resume_flags(&rec).0.contains(&("work-size", Some("mk:sizing:points".into()))));
        rec.launch.work_size = None;
        assert!(!resume_flags(&rec).0.iter().any(|(k, _)| *k == "work-size"));
        assert!(opts(&Launch { work_size: Some("bad".into()), ..args(None) }).is_err());
    }

    #[test]
    fn launch_opts_keeps_the_tmux_flag_for_the_resume_command() {
        assert_eq!(opts(&args(None)).unwrap().tmux, None);
        assert_eq!(opts(&Launch { tmux: true, ..args(None) }).unwrap().tmux, Some(true));
        assert_eq!(opts(&Launch { no_tmux: true, ..args(None) }).unwrap().tmux, Some(false));
    }

    fn args(compact: Option<&str>) -> Launch {
        Launch {
            profile: Some("p".into()),
            passthrough: false,
            server: Some("https://s.invalid".into()),
            transport: None,
            output_style: None,
            work_size: None,
            role_effort: vec![],
            compact: compact.map(String::from),
            compact_cleared: false,
            statusline_program: None,
            handoff: None,
            learn_capture: None,
            yolo: true,
            config_dir: None,
            name: None,
            worktree: None,
            definition: None,
            pool_member: true,
            tmux: false,
            no_tmux: false,
            rest: vec!["-p".into(), "hi".into()],
        }
    }

    fn opts(l: &Launch) -> Result<zygo_launch::LaunchOpts, String> {
        opts_env(l, Env::default())
    }

    fn opts_env(l: &Launch, env: Env) -> Result<zygo_launch::LaunchOpts, String> {
        opts_cwd(l, env, PathBuf::from("w"))
    }

    fn opts_cwd(l: &Launch, env: Env, cwd: PathBuf) -> Result<zygo_launch::LaunchOpts, String> {
        let p = |s: &str| PathBuf::from(s);
        let paths = Paths {
            config_file: p("c"),
            cache_dir: p("k"),
            data_dir: p("d"),
            sessions_dir: p("s"),
            marketplaces_dir: p("m"),
            plugin_store: p("ps"),
            approvals_file: p("a"),
            usage_db: p("u"),
        };
        launch_opts(l, env, cwd, paths)
    }

    fn with_dir(dir: &str) -> Launch {
        Launch { config_dir: Some(dir.into()), ..args(None) }
    }

    fn env(rows: &[(&str, &str)]) -> Env {
        Env(rows.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect())
    }

    fn config_dir(o: &zygo_launch::LaunchOpts) -> Option<String> {
        o.env.get("CLAUDE_CONFIG_DIR").map(|v| v.to_string_lossy().into_owned())
    }

    #[test]
    fn config_dir_sets_env() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().to_string_lossy().into_owned();
        assert_eq!(config_dir(&opts(&with_dir(&d)).unwrap()).as_deref(), Some(d.as_str()));
        assert_eq!(config_dir(&opts(&args(None)).unwrap()), None);
    }

    #[test]
    fn config_dir_expands_tilde() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("maya")).unwrap();
        let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let e = env(&[(home, &t.path().to_string_lossy())]);
        let o = opts_env(&with_dir("~/maya"), e).unwrap();
        assert_eq!(config_dir(&o), Some(t.path().join("maya").to_string_lossy().into_owned()));
    }

    #[test]
    fn config_dir_bare_tilde_is_home() {
        let t = tempfile::tempdir().unwrap();
        let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let o = opts_env(&with_dir("~"), env(&[(home, &t.path().to_string_lossy())])).unwrap();
        assert_eq!(config_dir(&o), Some(t.path().to_string_lossy().into_owned()));
    }

    #[test]
    fn config_dir_relative_is_absolute_against_cwd() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join(".claude-x")).unwrap();
        let o = opts_cwd(&with_dir(".claude-x"), Env::default(), t.path().to_path_buf()).unwrap();
        assert_eq!(config_dir(&o), Some(t.path().join(".claude-x").to_string_lossy().into_owned()));
    }

    #[test]
    fn config_dir_ignores_relative_home() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("rel-home")).unwrap();
        let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let r = opts_cwd(&with_dir("~"), env(&[(home, "rel-home")]), t.path().to_path_buf());
        match r {
            Ok(o) => {
                let d = PathBuf::from(config_dir(&o).unwrap());
                assert!(d.is_absolute() && !d.starts_with(t.path().join("rel-home")) && !d.starts_with("rel-home"), "{d:?}");
            }
            Err(e) => assert_eq!(e, "zygo claude: --config-dir ~: no home directory"),
        }
    }

    #[test]
    fn config_dir_missing_is_an_error() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("absent").to_string_lossy().into_owned();
        let e = opts(&with_dir(&d)).err().unwrap();
        assert_eq!(e, format!("zygo claude: --config-dir {d}: not a directory"));
        let f = t.path().join("file");
        std::fs::write(&f, "").unwrap();
        assert!(opts(&with_dir(&f.to_string_lossy())).is_err());
    }

    #[test]
    fn config_dir_overrides_inherited() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().to_string_lossy().into_owned();
        let o = opts_env(&with_dir(&d), env(&[("CLAUDE_CONFIG_DIR", "/elsewhere"), ("PATH", "/bin")])).unwrap();
        assert_eq!(config_dir(&o).as_deref(), Some(d.as_str()));
        assert_eq!(o.env.0.iter().filter(|(k, _)| k == "CLAUDE_CONFIG_DIR").count(), 1);
        assert_eq!(o.env.get("PATH").map(|v| v.to_string_lossy().into_owned()).as_deref(), Some("/bin"));
    }

    #[test] // runtime `zygo compact on` is the top layer: a resume keeps native compaction, not the config layers
    fn a_stored_cleared_override_reaches_the_launcher_as_cleared() {
        use zygo_workspace::state::{CompactOverride, MemberRecord};
        let mut r = MemberRecord::new(this_client());
        r.launch.compact = Some("600k".into());
        r.compact = Some(CompactOverride::Cleared);
        let l = launch_of(&r, true);
        assert_eq!((l.compact.as_deref(), l.compact_cleared), (None, true));
        let o = opts(&l).unwrap();
        assert_eq!((o.compact, o.compact_cleared), (None, true));
        r.compact = Some(CompactOverride::Set("off".into()));
        let o = opts(&launch_of(&r, true)).unwrap();
        assert_eq!((o.compact, o.compact_cleared), (Some(WindowArg::Off), false));
        r.compact = None;
        assert!(!opts(&launch_of(&r, true)).unwrap().compact_cleared);
    }

    #[test]
    fn launch_opts_maps_flags() {
        let o = opts(&args(Some("600k"))).unwrap();
        assert_eq!(o.profile.as_deref(), Some("p"));
        assert!(o.pool_member);
        assert_eq!(o.server.as_deref(), Some("https://s.invalid"));
        assert_eq!(o.compact, Some(WindowArg::Tokens(600_000)));
        assert!(o.yolo);
        assert_eq!(o.args, ["-p", "hi"]);
        assert_eq!(opts(&args(Some("off"))).unwrap().compact, Some(WindowArg::Off));
        assert_eq!(opts(&args(None)).unwrap().compact, None);
        let off = Launch { pool_member: false, yolo: false, ..args(None) };
        let o = opts(&off).unwrap();
        assert!(!o.pool_member);
        assert!(!o.yolo);
    }

    #[test] // SL§6.6: the flag (a loadout pane's saved value arrives as it) reaches the launch options, the saved launch and the resume command
    fn statusline_program_flag_reaches_the_options_the_saved_launch_and_the_resume_flags() {
        let l = Launch { statusline_program: Some("ranch-hub".into()), ..args(None) };
        assert_eq!(opts(&l).unwrap().statusline_program.as_deref(), Some("ranch-hub"));
        assert_eq!(opts(&args(None)).unwrap().statusline_program, None);
        assert_eq!(saved_launch(&l).statusline_program.as_deref(), Some("ranch-hub"));
        let mut r = MemberRecord::new(this_client());
        r.launch.statusline_program = Some("ranch-hub".into());
        assert_eq!(launch_of(&r, true).statusline_program.as_deref(), Some("ranch-hub"));
        assert_eq!(opts(&launch_of(&r, false)).unwrap().statusline_program.as_deref(), Some("ranch-hub"));
        assert_eq!(resume_flags(&r).0, [("statusline-program", Some("ranch-hub".to_string()))]);
    }

    #[test] // A§5.8, A§9 item 3: `--passthrough` is refused with the pin form, before any launch option is made
    fn passthrough_is_refused_with_the_pin_form() {
        let e = opts(&Launch { passthrough: true, ..args(None) }).err().unwrap();
        assert_eq!(e, PASSTHROUGH_REMOVED);
        assert!(e.contains("pin roles to the claude provider"), "{e}");
    }

    #[test]
    fn saved_launch_keeps_the_flags_as_typed() {
        let l = Launch { compact: Some("600k".into()), config_dir: Some("~/cc".into()), ..args(None) };
        let s = saved_launch(&l);
        assert_eq!(s.kind, "claude-code".parse::<zygo_core::Agent>().unwrap());
        assert_eq!((s.profile.as_deref(), s.pool, s.server.as_deref()), (Some("p"), false, Some("https://s.invalid")));
        assert_eq!((s.compact.as_deref(), s.yolo, s.config_dir.as_deref()), (Some("600k"), true, Some("~/cc")));
        assert_eq!(s.args, ["-p", "hi"]);
    }

    #[test]
    fn learn_capture_flag_reaches_launch_opts_and_rejects_bad_values() {
        assert_eq!(opts(&args(None)).unwrap().learn_capture, None);
        assert_eq!(opts(&Launch { learn_capture: Some("on".into()), ..args(None) }).unwrap().learn_capture, Some(true));
        assert_eq!(opts(&Launch { learn_capture: Some("off".into()), ..args(None) }).unwrap().learn_capture, Some(false));
        let e = opts(&Launch { learn_capture: Some("maybe".into()), ..args(None) }).err().unwrap();
        assert!(e.contains("--learn-capture") && e.contains("on or off"), "{e}");
    }

    #[test]
    fn learn_capture_round_trips_through_saved_launch_launch_of_and_resume_flags() {
        let on = Launch { learn_capture: Some("on".into()), ..args(None) };
        let off = Launch { learn_capture: Some("off".into()), ..args(None) };
        let s_on = saved_launch(&on);
        let s_off = saved_launch(&off);
        let mut rec = MemberRecord::new(this_client());
        assert_eq!(launch_of(&rec, false).learn_capture, None);
        rec.launch = s_on.clone();
        assert_eq!(launch_of(&rec, true).learn_capture.as_deref(), Some("on"));
        assert_eq!(opts(&launch_of(&rec, false)).unwrap().learn_capture, Some(true));
        assert_eq!(
            resume_flags(&rec).0,
            [("profile", Some("p".into())), ("server", Some("https://s.invalid".into())), ("learn-capture", Some("on".to_string())), ("yolo", None),]
        );
        rec.launch = s_off;
        assert_eq!(launch_of(&rec, true).learn_capture.as_deref(), Some("off"));
        assert_eq!(opts(&launch_of(&rec, false)).unwrap().learn_capture, Some(false));
        assert_eq!(
            resume_flags(&rec).0,
            [("profile", Some("p".into())), ("server", Some("https://s.invalid".into())), ("learn-capture", Some("off".to_string())), ("yolo", None),]
        );
    }
}
