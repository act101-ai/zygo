//! The Antigravity CLI shim (K§6.1.1): the `zygo agy` flags, their conversion to launch options, and the shim row.

use std::path::PathBuf;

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
pub(crate) struct LaunchAgy {
    #[arg(long)]
    pub(crate) profile: Option<String>,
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
    #[arg(long)]
    pub(crate) compact: Option<String>,
    /// The work graph program that line 2 of the status line shows (SL§6.6)
    #[arg(long)]
    pub(crate) statusline_program: Option<String>,
    /// Live friction capture: on or off
    #[arg(long, value_name = "on|off")]
    pub(crate) learn_capture: Option<String>,
    /// A stored `zygo compact on` of a saved member (`ws::compact_cleared`); never a flag.
    #[arg(skip)]
    pub(crate) compact_cleared: bool,
    #[arg(long)]
    pub(crate) yolo: bool,
    #[arg(long)]
    pub(crate) name: Option<String>,
    /// Start in a linked checkout, with an optional name.
    #[arg(long, num_args = 0..=1, default_missing_value = "")]
    pub(crate) worktree: Option<String>,
    /// R§7.4: the saved pin of a `ws run` start; never a flag.
    #[arg(skip)]
    pub(crate) definition: Option<zygo_config::repo_def::Pin>,
    /// Run in a tmux window and attach to it (the setting `auto_tmux` is the default)
    #[arg(long, conflicts_with = "no_tmux")]
    pub(crate) tmux: bool,
    /// Run in this terminal, with no tmux
    #[arg(long = "no-tmux")]
    pub(crate) no_tmux: bool,
    #[arg(last = true)]
    pub(crate) rest: Vec<String>,
}

const AGY_ONCE: &[&str] = &["-h", "-help", "--help", "-version", "--version"];
/// The `Available subcommands:` of `fixtures/agy/help.txt` but `agentview`, which is an interactive view.
pub const AGY_COMMANDS: &[&str] = &[
    "acp",
    "agent",
    "agents",
    "changelog",
    "conversations",
    "help",
    "install",
    "login",
    "logout",
    "mcp",
    "mic-serve",
    "models",
    "plugin",
    "plugins",
    "remote-control",
    "server",
    "update",
    "usage",
];
/// The agy flags with a value that its argument table does not hold.
const AGY_VALUES: &[&str] = &["-i", "--prompt-interactive", "--hub-port"];
const ONE_SHOT: OneShot = OneShot { flags: AGY_ONCE, commands: AGY_COMMANDS, values: AGY_VALUES, one_dash: true };

/// The Antigravity row of the shim table (K§6.1.1).
pub(crate) const SHIM: Shim = Shim { id: zygo_launch::client::agy::ID, member_launch_opts, resume_flags, one_shot: ONE_SHOT };

/// The client of this shim: the launch adapter's id read as a client of `Agent::ALL`.
pub(crate) fn this_client() -> Agent {
    zygo_launch::client::agy::ID.parse().expect("the shim's ID is the id of a client of Agent::ALL")
}

/// `zygo agy`: launches Antigravity (§8.2); returns the process exit code.
pub(crate) fn run(a: &LaunchAgy) -> i32 {
    let cwd = match std::env::current_dir() {
        Ok(c) => c,
        Err(e) => {
            print_err(&format!("zygo agy: cannot read the current directory: {e}\n"));
            return 1;
        }
    };
    match launch_opts(a, Env::from_process(), cwd, Paths::from_env()) {
        Ok(mut opts) => {
            let choice = auto_tmux::Choice {
                agent: this_client(),
                flag: (a.tmux || a.no_tmux).then_some(a.tmux),
                name: a.name.as_deref(),
                profile: a.profile.as_deref(),
                args: &a.rest,
            };
            if let Some(code) = auto_tmux::maybe_wrap(&choice, &opts.cwd, &opts.paths) {
                return code;
            }
            connect_approval(this_client().spec(), &mut opts, &terminal());
            let launch = saved_launch(a);
            let kind = launch.kind;
            member::launch_hand(&|z| adapter_for(kind, z), opts, launch, a.name.clone())
        }
        Err(m) => {
            print_err(&format!("{m}\n"));
            2
        }
    }
}

pub(crate) fn launch_opts(a: &LaunchAgy, env: Env, cwd: PathBuf, paths: Paths) -> Result<LaunchOpts, String> {
    let compact = match a.compact.as_deref() {
        None => None,
        Some(v) => match parse_window(v) {
            Some(Change::Set(w)) => Some(w),
            _ => return Err(bad_compact(this_client().spec().verb, v)),
        },
    };
    if a.output_style.as_deref().is_some_and(|v| v != "none" && zygo_config::style_name::StyleName::parse(v).is_none()) {
        return Err("zygo agy: --output-style expects none or a style name".into());
    }
    if a.work_size.as_deref().is_some_and(|v| !zygo_config::work_size::valid_selector(v)) {
        return Err("zygo agy: --work-size expects none or a qualified work size id".into());
    }
    let learn_capture = parse_learn_capture_flag(this_client().spec().verb, a.learn_capture.as_deref())?;
    let role_effort = parse_role_effort_flags(this_client().spec().verb, &a.role_effort)?;
    let mut o = LaunchOpts::new(env, cwd, paths);
    o.args = a.rest.clone();
    o.worktree = a.worktree.clone();
    o.tmux = (a.tmux || a.no_tmux).then_some(a.tmux);
    o.profile = a.profile.clone();
    o.server = a.server.clone();
    o.transport = a.transport;
    o.output_style = a.output_style.clone();
    o.work_size = a.work_size.clone();
    o.role_effort = role_effort;
    o.compact = compact;
    o.statusline_program = a.statusline_program.clone();
    o.learn_capture = learn_capture;
    o.compact_cleared = a.compact_cleared;
    o.yolo = a.yolo;
    o.definition = a.definition.clone();
    Ok(o)
}

/// The saved launch of a hand-started member (W§8.4, AU45): every flag as typed, the arguments after `--`.
fn saved_launch(a: &LaunchAgy) -> zygo_workspace::state::Launch {
    zygo_workspace::state::Launch {
        profile: a.profile.clone(),
        server: a.server.clone(),
        transport: a.transport,
        output_style: a.output_style.clone(),
        work_size: a.work_size.clone(),
        role_effort: parse_role_effort_flags(this_client().spec().verb, &a.role_effort).unwrap_or_default(),
        compact: a.compact.clone(),
        statusline_program: a.statusline_program.clone(),
        learn_capture: parse_learn_capture_flag(this_client().spec().verb, a.learn_capture.as_deref()).ok().flatten(),
        yolo: a.yolo,
        args: a.rest.clone(),
        ..zygo_workspace::state::Launch::new(this_client())
    }
}

/// The `zygo agy` flags of a saved member launch (AU45, AU32), and the saved pin (R§7.4).
pub(crate) fn launch_agy_of(rec: &MemberRecord) -> LaunchAgy {
    let l = &rec.launch;
    LaunchAgy {
        profile: l.profile.clone(),
        server: l.server.clone(),
        transport: l.transport,
        output_style: l.output_style.clone(),
        work_size: l.work_size.clone(),
        role_effort: l.role_effort.iter().map(|(r, e)| format!("{r}={e}")).collect(),
        compact: super::super::ws::effective_compact(rec),
        statusline_program: l.statusline_program.clone(),
        learn_capture: l.learn_capture.map(|b| if b { "on" } else { "off" }.to_string()),
        compact_cleared: super::super::ws::compact_cleared(rec),
        yolo: l.yolo,
        name: None,
        worktree: None,
        definition: l.definition.clone(),
        tmux: false,
        no_tmux: false,
        rest: l.args.clone(),
    }
}

/// W§8.2 step 2: the launch options of the saved launch of `rec` ([`launch_agy_of`] mapped by [`launch_opts`]).
fn member_launch_opts(rec: &MemberRecord, resumed: bool, env: Env, cwd: PathBuf, paths: Paths) -> Result<LaunchOpts, String> {
    let mut opts = launch_opts(&launch_agy_of(rec), env, cwd, paths)?;
    opts.pane_transport = rec.launch.pane_transport;
    opts.pane_output_style = rec.launch.pane_output_style.clone();
    opts.pane_work_size = rec.launch.pane_work_size.clone().map(toml::Value::String);
    opts.pane_role_effort = rec.launch.pane_role_effort.clone();
    if resumed {
        opts.session_output_style = rec.overrides.as_ref().and_then(|v| v.get("output_style")).and_then(|v| v.as_str()).map(str::to_owned);
        opts.session_work_size = rec.overrides.as_ref().and_then(|v| v.get("work_size")).and_then(|v| v.as_str()).map(str::to_owned);
        opts.session_role_effort = member_role_effort_override(rec);
    }
    Ok(opts)
}

/// D7: the `zygo agy` flags of the resume command of `rec`, from [`launch_agy_of`]: `--profile`, `--server`,
/// `--compact`, `--yolo` in that order, each when set; then the saved agent arguments.
fn resume_flags(rec: &MemberRecord) -> ResumeFlags {
    let l = launch_agy_of(rec);
    let mut named = Vec::new();
    if let Some(p) = l.profile {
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

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        launch: LaunchAgy,
    }

    #[test]
    fn agy_flags_reach_launch_and_saved_member() {
        let a =
            Cli::try_parse_from(["zygo", "--transport", "local-only", "--output-style", "mk:plug:brief", "--", "--model", "native"]).unwrap().launch;
        let root = tempfile::tempdir().unwrap();
        let paths = Paths::from_env();
        let opts = launch_opts(&a, Env::default(), root.path().into(), paths).unwrap();
        assert_eq!(opts.transport, Some(zygo_core::Transport::LocalOnly));
        assert_eq!(opts.output_style.as_deref(), Some("mk:plug:brief"));
        assert_eq!(opts.args, ["--model", "native"]);
        let saved = saved_launch(&a);
        assert_eq!(saved.transport, opts.transport);
        assert_eq!(saved.output_style, opts.output_style);
        assert_eq!(saved.args, opts.args);
    }

    #[test]
    fn work_size_saved_launch_and_resume_flags() {
        let a = Cli::try_parse_from(["zygo", "--work-size", "mk:sizing:points"]).unwrap().launch;
        let mut rec = MemberRecord::new(this_client());
        rec.launch = saved_launch(&a);
        rec.launch.pane_work_size = Some("mk:sizing:units".into());
        assert_eq!(launch_agy_of(&rec).work_size.as_deref(), Some("mk:sizing:points"));
        assert!(resume_flags(&rec).0.contains(&("work-size", Some("mk:sizing:points".into()))));
        rec.launch.work_size = None;
        assert!(!resume_flags(&rec).0.iter().any(|(k, _)| *k == "work-size"));
        let bad = Cli::try_parse_from(["zygo", "--work-size", "bad"]).unwrap().launch;
        assert!(launch_opts(&bad, Env::default(), PathBuf::from("w"), Paths::from_env()).is_err());
    }
}
