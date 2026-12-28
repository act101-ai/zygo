//! The OpenCode CLI shim (K§6.1.1): the `zygo opencode` flags, their conversion to launch options, and the shim row.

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
pub(crate) struct LaunchOpenCode {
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

/// The global flags of `fixtures/opencode/help/opencode.txt` that print or act once. Its subcommands come from
/// `ClientSpec::subcommand`; `mini` is the one that is an interactive session.
const OPENCODE_ONCE: &[&str] = &["-h", "--help", "-v", "--version", "--completions", "--wizard"];
const ONE_SHOT: OneShot = OneShot { flags: OPENCODE_ONCE, commands: &[], values: &[], one_dash: false };

/// The OpenCode row of the shim table (K§6.1.1).
pub(crate) const SHIM: Shim = Shim { id: zygo_launch::client::opencode::ID, member_launch_opts, resume_flags, one_shot: ONE_SHOT };

/// The client of this shim: the launch adapter's id read as a client of `Agent::ALL`.
pub(crate) fn this_client() -> Agent {
    zygo_launch::client::opencode::ID.parse().expect("the shim's ID is the id of a client of Agent::ALL")
}

/// Convert the wrapper selector while retaining the last effective selection.
pub(crate) fn normalize_resume(args: &mut Vec<String>) {
    let agent = this_client();
    let all = zygo_workspace::args::occurrences(agent, args);
    let end =
        all.iter().find(|o| o.name == "--resume" && o.tokens.len() > 1 && args[o.tokens.end - 1] == "--").map_or(args.len(), |o| o.tokens.end - 1);
    let occurrences = zygo_workspace::args::occurrences(agent, &args[..end]);
    let selections: Vec<_> = occurrences.iter().filter(|o| matches!(o.name, "--resume" | "--session" | "--continue")).collect();
    if !selections.iter().any(|o| o.name == "--resume") {
        return;
    }
    let last = selections.len() - 1;
    let mut output = Vec::with_capacity(args.len());
    let mut at = 0;
    while at < args.len() {
        let token = &args[at];
        let group: Vec<_> = selections.iter().enumerate().filter(|(_, o)| o.tokens.start == at).collect();
        if group.is_empty() {
            output.push(token.clone());
            at += 1;
            continue;
        }
        if token.starts_with("--") {
            let (n, occurrence) = group[0];
            if n == last {
                output.push(if occurrence.name == "--resume" { token.replacen("--resume", "--session", 1) } else { token.clone() });
                output.extend(args[at + 1..occurrence.tokens.end].iter().cloned());
            }
            at = occurrence.tokens.end;
            continue;
        }
        let mut rebuilt = String::from("-");
        let body = &token[1..];
        let mut skip_value = false;
        for (offset, letter) in body.char_indices() {
            let rest = &body[offset + letter.len_utf8()..];
            let flag = agent.spec().arg_flags.iter().find(|f| f.names.iter().any(|name| *name == format!("-{letter}")));
            let attached = (agent.spec().cluster_value)(flag.map(|f| f.arity), letter, rest);
            let selected = group.iter().find(|(_, o)| matches!((letter, o.name), ('c', "--continue") | ('s', "--session")));
            let keep = selected.is_none_or(|(n, _)| *n == last);
            if keep {
                rebuilt.push(letter);
                if attached.is_some() {
                    rebuilt.push_str(rest);
                }
            } else if let Some((_, occurrence)) = selected {
                skip_value |= occurrence.tokens.end > at + 1;
            }
            if attached.is_some() {
                break;
            }
        }
        if rebuilt.len() > 1 {
            output.push(rebuilt);
        }
        at += 1 + usize::from(skip_value);
    }
    *args = output;
}

/// `zygo opencode`: launches OpenCode (§8.2); returns the process exit code.
pub(crate) fn run(a: &LaunchOpenCode) -> i32 {
    let cwd = match std::env::current_dir() {
        Ok(c) => c,
        Err(e) => {
            print_err(&format!("zygo opencode: cannot read the current directory: {e}\n"));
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

pub(crate) fn launch_opts(a: &LaunchOpenCode, env: Env, cwd: PathBuf, paths: Paths) -> Result<LaunchOpts, String> {
    let compact = match a.compact.as_deref() {
        None => None,
        Some(v) => match parse_window(v) {
            Some(Change::Set(w)) => Some(w),
            _ => return Err(bad_compact(this_client().spec().verb, v)),
        },
    };
    if a.output_style.as_deref().is_some_and(|v| v != "none" && zygo_config::style_name::StyleName::parse(v).is_none()) {
        return Err("zygo opencode: --output-style expects none or a style name".into());
    }
    if a.work_size.as_deref().is_some_and(|v| !zygo_config::work_size::valid_selector(v)) {
        return Err("zygo opencode: --work-size expects none or a qualified work size id".into());
    }
    let learn_capture = parse_learn_capture_flag(this_client().spec().verb, a.learn_capture.as_deref())?;
    let role_effort = parse_role_effort_flags(this_client().spec().verb, &a.role_effort)?;
    let mut o = LaunchOpts::new(env, cwd, paths);
    o.args = a.rest.clone();
    normalize_resume(&mut o.args);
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
fn saved_launch(a: &LaunchOpenCode) -> zygo_workspace::state::Launch {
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

/// The `zygo opencode` flags of a saved member launch (AU45, AU32), and the saved pin (R§7.4).
pub(crate) fn launch_open_code_of(rec: &MemberRecord) -> LaunchOpenCode {
    let l = &rec.launch;
    LaunchOpenCode {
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

/// W§8.2 step 2: the launch options of the saved launch of `rec` ([`launch_open_code_of`] mapped by [`launch_opts`]).
fn member_launch_opts(rec: &MemberRecord, resumed: bool, env: Env, cwd: PathBuf, paths: Paths) -> Result<LaunchOpts, String> {
    let mut opts = launch_opts(&launch_open_code_of(rec), env, cwd, paths)?;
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

/// D7: the `zygo opencode` flags of the resume command of `rec`, from [`launch_open_code_of`]: `--profile`, `--server`,
/// `--compact`, `--yolo` in that order, each when set; then the saved agent arguments.
fn resume_flags(rec: &MemberRecord) -> ResumeFlags {
    let l = launch_open_code_of(rec);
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
    use zygo_proxy::client::WindowArg;

    use super::*;

    fn args(compact: Option<&str>) -> LaunchOpenCode {
        LaunchOpenCode {
            profile: Some("p1".into()),
            server: Some("https://example.invalid".into()),
            transport: None,
            output_style: None,
            work_size: None,
            role_effort: vec![],
            compact: compact.map(String::from),
            compact_cleared: false,
            statusline_program: None,
            learn_capture: None,
            yolo: true,
            name: None,
            worktree: None,
            definition: None,
            tmux: false,
            no_tmux: false,
            rest: vec!["run".into(), "x".into()],
        }
    }

    fn opts(a: &LaunchOpenCode) -> Result<zygo_launch::LaunchOpts, String> {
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
        launch_opts(a, Env::default(), p("w"), paths)
    }

    #[test]
    fn transport_saved_launch_round_trip() {
        let input = LaunchOpenCode { transport: Some(zygo_core::Transport::LocalOnly), ..args(None) };
        let mut rec = MemberRecord::new(this_client());
        rec.launch = saved_launch(&input);
        rec.launch.pane_transport = Some(zygo_core::Transport::Proxy);
        assert_eq!(launch_open_code_of(&rec).transport, input.transport);
        assert!(resume_flags(&rec).0.contains(&("transport", Some("local-only".into()))));
        let base = opts(&input).unwrap();
        let restored = member_launch_opts(&rec, true, base.env, base.cwd, base.paths).unwrap();
        assert_eq!(restored.transport, input.transport);
        assert_eq!(restored.pane_transport, Some(zygo_core::Transport::Proxy));
    }

    #[test]
    fn work_size_saved_launch_and_resume_flags() {
        let input = LaunchOpenCode { work_size: Some("mk:sizing:points".into()), ..args(None) };
        let mut rec = MemberRecord::new(this_client());
        rec.launch = saved_launch(&input);
        rec.launch.pane_work_size = Some("mk:sizing:units".into());
        assert_eq!(launch_open_code_of(&rec).work_size.as_deref(), Some("mk:sizing:points"));
        assert!(resume_flags(&rec).0.contains(&("work-size", Some("mk:sizing:points".into()))));
        rec.launch.work_size = None;
        assert!(!resume_flags(&rec).0.iter().any(|(k, _)| *k == "work-size"));
        assert!(opts(&LaunchOpenCode { work_size: Some("bad".into()), ..args(None) }).is_err());
    }

    #[test]
    fn launch_opts_maps_flags() {
        let o = opts(&args(Some("600k"))).unwrap();
        assert_eq!(o.profile.as_deref(), Some("p1"));
        assert_eq!(o.server.as_deref(), Some("https://example.invalid"));
        assert_eq!(o.args, ["run", "x"]);
        assert!(o.yolo);
        assert!(!o.pool_member);
        assert_eq!(o.compact, Some(WindowArg::Tokens(600_000)));
        assert_eq!(opts(&args(Some("off"))).unwrap().compact, Some(WindowArg::Off));
        assert_eq!(opts(&args(None)).unwrap().compact, None);
    }

    #[test]
    fn launch_opts_rejects_a_bad_compact() {
        for v in ["on", "12x"] {
            assert_eq!(opts(&args(Some(v))).err(), Some(bad_compact("opencode", v)));
        }
    }

    #[test] // SL§6.6: the flag (a loadout pane's saved value arrives as it) reaches the launch options, the saved launch and the resume command
    fn statusline_program_flag_reaches_the_options_the_saved_launch_and_the_resume_flags() {
        let a = LaunchOpenCode { statusline_program: Some("ranch-hub".into()), ..args(None) };
        assert_eq!(opts(&a).unwrap().statusline_program.as_deref(), Some("ranch-hub"));
        assert_eq!(opts(&args(None)).unwrap().statusline_program, None);
        assert_eq!(saved_launch(&a).statusline_program.as_deref(), Some("ranch-hub"));
        let mut r = MemberRecord::new(this_client());
        r.launch.statusline_program = Some("ranch-hub".into());
        assert_eq!(launch_open_code_of(&r).statusline_program.as_deref(), Some("ranch-hub"));
        assert_eq!(resume_flags(&r).0, [("statusline-program", Some("ranch-hub".to_string()))]);
    }

    #[test]
    fn bad_compact_text() {
        assert_eq!(bad_compact("opencode", "on"), "zygo opencode: bad --compact value `on`: use <tokens>, <n>k or <n>m from 100k to 10m, or off");
    }

    #[test]
    fn saved_launch_keeps_the_flags_as_typed() {
        let s = saved_launch(&args(Some("600k")));
        assert_eq!(s.kind, "opencode".parse::<zygo_core::Agent>().unwrap());
        assert_eq!((s.profile.as_deref(), s.server.as_deref(), s.compact.as_deref()), (Some("p1"), Some("https://example.invalid"), Some("600k")));
        assert_eq!((s.yolo, s.pool, s.config_dir.as_deref()), (true, false, None));
        assert_eq!(s.args, ["run", "x"]);
    }

    #[test]
    fn learn_capture_flag_reaches_launch_opts_and_rejects_bad_values() {
        assert_eq!(opts(&args(None)).unwrap().learn_capture, None);
        assert_eq!(opts(&LaunchOpenCode { learn_capture: Some("on".into()), ..args(None) }).unwrap().learn_capture, Some(true));
        assert_eq!(opts(&LaunchOpenCode { learn_capture: Some("off".into()), ..args(None) }).unwrap().learn_capture, Some(false));
        let e = opts(&LaunchOpenCode { learn_capture: Some("maybe".into()), ..args(None) }).err().unwrap();
        assert!(e.contains("--learn-capture") && e.contains("on or off"), "{e}");
    }

    #[test]
    fn learn_capture_round_trips_through_saved_launch_launch_of_and_resume_flags() {
        let on = LaunchOpenCode { learn_capture: Some("on".into()), ..args(None) };
        let off = LaunchOpenCode { learn_capture: Some("off".into()), ..args(None) };
        let s_on = saved_launch(&on);
        let s_off = saved_launch(&off);
        let mut rec = MemberRecord::new(this_client());
        assert_eq!(launch_open_code_of(&rec).learn_capture, None);
        rec.launch = s_on.clone();
        assert_eq!(launch_open_code_of(&rec).learn_capture.as_deref(), Some("on"));
        assert_eq!(opts(&launch_open_code_of(&rec)).unwrap().learn_capture, Some(true));
        assert_eq!(
            resume_flags(&rec).0,
            [
                ("profile", Some("p1".into())),
                ("server", Some("https://example.invalid".into())),
                ("learn-capture", Some("on".to_string())),
                ("yolo", None),
            ]
        );
        rec.launch = s_off;
        assert_eq!(launch_open_code_of(&rec).learn_capture.as_deref(), Some("off"));
        assert_eq!(opts(&launch_open_code_of(&rec)).unwrap().learn_capture, Some(false));
        assert_eq!(
            resume_flags(&rec).0,
            [
                ("profile", Some("p1".into())),
                ("server", Some("https://example.invalid".into())),
                ("learn-capture", Some("off".to_string())),
                ("yolo", None),
            ]
        );
    }
}
