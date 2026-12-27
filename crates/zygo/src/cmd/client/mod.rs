//! The CLI shims (K§6.1.1): one module per client, and the shim table that reaches a shim from a saved member launch.

use std::path::PathBuf;
use std::sync::Mutex;

use zygo_core::paths::Paths;
use zygo_core::{Agent, ClientSpec};
use zygo_launch::env::Env;
use zygo_launch::{ApprovalCallback, LaunchOpts};
use zygo_plugins::select::{PluginId, Selection};
use zygo_workspace::state::MemberRecord;

use super::approval_callback;
use super::plugins::{approve_one, AnswerIo, Asked};
use super::update::PromptIo;
use super::verbs::VerbCtx;

pub mod agy;
pub mod claude_code;
pub mod opencode;

/// The flags of a resume command in a shim's order, each with its value (`None`: a flag with no value), and the
/// saved agent arguments.
pub(crate) type ResumeFlags = (Vec<(&'static str, Option<String>)>, Vec<String>);

/// The arguments that make a client print or act once and end (auto-tmux design §4.1).
#[derive(Clone, Copy)]
pub(crate) struct OneShot {
    /// The flags that print or act once.
    pub(crate) flags: &'static [&'static str],
    /// The subcommands that are not an interactive session, besides those of `ClientSpec::subcommand`.
    pub(crate) commands: &'static [&'static str],
    /// The flags with a value that the client's argument table does not hold.
    pub(crate) values: &'static [&'static str],
    /// The client takes one dash for a long flag name too.
    pub(crate) one_dash: bool,
}

/// One client's CLI shim, for a start from a saved member launch (K§6.1.1).
pub(crate) struct Shim {
    /// The client id of this row (`ClientSpec::id`).
    pub(crate) id: &'static str,
    /// W§8.2 step 2: the launch options of the saved launch of `rec`; the `bool` is true when the launch resumes the
    /// member's agent session.
    pub(crate) member_launch_opts: fn(&MemberRecord, bool, Env, PathBuf, Paths) -> Result<LaunchOpts, String>,
    /// D7: the `zygo <verb>` flags and agent arguments of the resume command of `rec`.
    pub(crate) resume_flags: fn(&MemberRecord) -> ResumeFlags,
    pub(crate) one_shot: OneShot,
}

/// The shim table: one row per client of `Agent::ALL`, keyed by client id.
pub(crate) const SHIMS: &[Shim] = &[agy::SHIM, claude_code::SHIM, opencode::SHIM];

/// The shim of `agent`, from its row of [`SHIMS`].
pub(crate) fn shim_for(agent: Agent) -> &'static Shim {
    let id = agent.spec().id;
    SHIMS.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("client {id}: no row in the shim table (test the_shim_table_has_one_row_per_client)"))
}

/// Translate the effective saved name to its native identifier in the selected workspace.
/// Unknown identifiers and selectors without an identifier stay as typed.
pub(crate) fn resolve_selection(ws: &zygo_workspace::state::Workspace, kind: Agent, args: &mut Vec<String>) -> Result<(), String> {
    if kind == opencode::this_client() {
        opencode::normalize_resume(args);
    }
    let end = if kind == opencode::this_client() {
        zygo_workspace::args::occurrences(kind, args)
            .iter()
            .find(|o| o.name == "--session" && o.tokens.len() > 1 && args[o.tokens.end - 1] == "--")
            .map_or(args.len(), |o| o.tokens.end - 1)
    } else {
        args.len()
    };
    let (_, Some(query), _) = zygo_workspace::selection::effective(kind, &args[..end]) else { return Ok(()) };
    let Some(occurrence) = zygo_workspace::args::occurrences(kind, &args[..end])
        .into_iter()
        .rev()
        .find(|o| matches!(o.name, "--resume" | "--conversation" | "--session" | "--continue"))
    else {
        return Ok(());
    };
    let replace = |args: &mut Vec<String>, id: &str| {
        let index = occurrence.tokens.end - 1;
        if occurrence.tokens.len() > 1 {
            args[index] = id.to_string();
        } else if let Some(prefix) = args[index].strip_suffix(&query) {
            args[index] = format!("{prefix}{id}");
        }
    };
    match zygo_workspace::selection::saved(ws, kind, &query) {
        Ok(Some(identity)) => replace(args, &identity.agent_session),
        Ok(None) => {}
        Err(ids) => {
            let retries = ids
                .iter()
                .map(|id| {
                    let mut retry = args.clone();
                    replace(&mut retry, id);
                    let words = retry.iter().map(|v| super::member::shell_word(std::ffi::OsStr::new(v))).collect::<Vec<_>>().join(" ");
                    format!("  zygo {} -- {words}", kind.spec().verb)
                })
                .collect::<Vec<_>>()
                .join("\n");
            return Err(format!(
                "zygo {}: selection `{}` is ambiguous; retry with a session identifier:\n{retries}",
                kind.spec().verb,
                zygo_core::esc(&query)
            ));
        }
    }
    Ok(())
}

/// PS§6.11: the approval question of an interactive launch of the client `spec`, for each shim. `term` gives the
/// terminal state (`ZYGO_TEST_ASSUME_TTY=1` under `test-hooks`, else stdin and stderr); the answer is read from the
/// process's terminal.
pub(crate) fn connect_approval(spec: &ClientSpec, opts: &mut LaunchOpts, term: &dyn PromptIo) {
    let env = |k: &str| opts.env.get(k).map(Into::into);
    let approve = approval_callback(spec, &opts.args, &env, term.is_tty(), opts.paths.clone(), terminal_answer);
    opts.approve = approve;
}

/// The streams of the approval question at the process's terminal, with the stop record of the launcher.
pub fn terminal_answer() -> AnswerIo {
    AnswerIo::terminal_with(zygo_launch::stop_recorded)
}

/// PS§6.11, PS-D20 (f): the approval callback of an interactive launch. For each id in order: the question of
/// `approve_one` at a terminal; "yes" gives the result line, any other answer gives no line (the gate prints its
/// line), a failure gives one line `zygo: <error>`. A stop signal ends the questions.
pub fn launch_callback(paths: Paths, io: AnswerIo) -> ApprovalCallback {
    let io = Mutex::new(io);
    Box::new(move |ids: &[PluginId], sel: &Selection| {
        let mut g = io.lock().unwrap_or_else(|e| e.into_inner());
        let AnswerIo { input, prompt, stop } = &mut *g;
        let ctx = VerbCtx { slash: false, save: false, session_dir: None, paths: paths.clone() };
        let mut lines = vec![];
        for id in ids {
            if stop() {
                break;
            }
            match approve_one(&ctx, sel, id, false, true, input.as_mut(), prompt.as_mut(), &**stop) {
                Ok(Asked::Approved(l)) => lines.push(l),
                Ok(_) => {}
                Err(e) => lines.push(format!("zygo: {}", zygo_core::esc(&e.to_string()))),
            }
            if stop() {
                break;
            }
        }
        lines
    })
}

/// Parses `--learn-capture <on|off>` for `claude` and `opencode` (D12).
pub(crate) fn parse_learn_capture_flag(agent: &str, raw: Option<&str>) -> Result<Option<bool>, String> {
    match raw {
        None => Ok(None),
        Some("on") => Ok(Some(true)),
        Some("off") => Ok(Some(false)),
        Some(v) => Err(format!("zygo {agent}: bad --learn-capture value `{}`: use on or off", zygo_core::esc(v))),
    }
}

/// Parses repeatable `--role-effort role=level` flags into a map (D15, D17).
pub(crate) fn parse_role_effort_flags(agent: &str, raw: &[String]) -> Result<std::collections::BTreeMap<String, zygo_core::RoleEffort>, String> {
    let mut map = std::collections::BTreeMap::new();
    for item in raw {
        let Some((role, level)) = item.split_once('=') else {
            return Err(format!("zygo {agent}: --role-effort expects role=level, got `{}`", zygo_core::esc(item)));
        };
        if !zygo_core::role_effort::is_builtin_role(role) {
            return Err(format!("zygo {agent}: --role-effort unknown built-in role `{}`", zygo_core::esc(role)));
        }
        let effort: zygo_core::RoleEffort = level
            .parse()
            .map_err(|_| format!("zygo {agent}: --role-effort expects low, medium or high for `{role}`, got `{}`", zygo_core::esc(level)))?;
        map.insert(role.to_string(), effort);
    }
    Ok(map)
}

/// Extracts valid session role effort overrides from a saved member record without discarding unrelated overrides.
pub(crate) fn member_role_effort_override(rec: &MemberRecord) -> std::collections::BTreeMap<String, zygo_core::RoleEffort> {
    rec.overrides
        .as_ref()
        .and_then(|v| serde_json::from_value::<zygo_core::overrides::Overrides>(v.clone()).ok())
        .map(|o| o.parsed_role_effort())
        .unwrap_or_default()
}

/// K§6.2.7: a client is listed by `zygo --help` and `zygo doctor` only when its descriptor is supported.
pub fn listed(spec: &ClientSpec) -> bool {
    spec.supported
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_core::registry::{table_faults, Words};

    #[test]
    fn opencode_wrapper_resume_preserves_selection_boundaries() {
        let cases: &[(&[&str], &[&str])] = &[
            (&["--resume", "one"], &["--session", "one"]),
            (&["--resume=one"], &["--session=one"]),
            (&["--resume", "one", "--session", "two"], &["--session", "two"]),
            (&["-s", "one", "--resume=two"], &["--session=two"]),
            (&["--resume=one", "--continue"], &["--continue"]),
            (&["--prompt", "--resume=one", "--", "--resume=two"], &["--prompt", "--resume=one", "--", "--resume=two"]),
            (&["-vcs", "one", "--resume=two"], &["-v", "--session=two"]),
            (&["--resume", "--", "--resume=two"], &["--session", "--", "--resume=two"]),
        ];
        let workspace = zygo_workspace::state::Workspace::new("workspace");
        for (input, expected) in cases {
            let mut args: Vec<String> = input.iter().map(|s| (*s).into()).collect();
            resolve_selection(&workspace, opencode::this_client(), &mut args).unwrap();
            assert_eq!(args, *expected);
        }
    }

    #[test] // K§6.1.1: one shim row per client of Agent::ALL, as the adapter table has
    fn the_shim_table_has_one_row_per_client() {
        let rows: Vec<&str> = SHIMS.iter().map(|s| s.id).collect();
        let declared: Vec<&str> = Agent::ALL.iter().map(|a| a.spec().id).collect();
        let words = Words { entry: "client", table: "shim", set: "Agent::ALL" };
        assert_eq!(table_faults(&words, &declared, &rows), Vec::<String>::new());
        for a in Agent::ALL {
            assert_eq!(rows.iter().filter(|r| **r == a.spec().id).count(), 1, "{a}");
            assert_eq!(shim_for(a).id, a.spec().id, "{a}");
        }
        assert_eq!(rows.len(), Agent::COUNT);
    }

    #[test] // PS§6.11, review M2: the one connection of both shims; an assumed terminal (ZYGO_TEST_ASSUME_TTY=1)
    fn connect_approval_only_an_interactive_launch_gets_the_callback() {
        let t = tempfile::tempdir().unwrap();
        let p = |s: &str| t.path().join(s);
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
        let tty = super::super::update::Terminal::new(true);
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
        let (cc, oc) = (claude_code::this_client().spec(), opencode::this_client().spec());
        let cases = [
            (cc, s(&[]), true),
            (cc, s(&["-p"]), false),
            (cc, s(&["--print"]), false),
            (oc, s(&[]), true),
            // Review finding F2: OpenCode's print mode is `run`; its `-p` is `--password`.
            (oc, s(&["run", "task"]), false),
            (oc, s(&["-p", "x"]), true),
        ];
        for (spec, args, want) in cases {
            let mut o = LaunchOpts::new(Env::default(), p("w"), paths.clone());
            o.args = args.clone();
            connect_approval(spec, &mut o, &tty);
            assert_eq!(o.approve.is_some(), want, "{} {args:?}", spec.id);
        }
    }
}
