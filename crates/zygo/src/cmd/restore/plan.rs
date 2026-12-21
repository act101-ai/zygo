//! The restore plan (zygo-restore design §4.3, §4.4, §6, D5, D6, D12, D13, D14): from the records, the tmux windows to
//! make, the attach commands, the print lines and the records to delete. The plan reads the world only through
//! [`World`] and starts nothing, so a test checks the command lines with no tmux and no terminal.

use std::path::{Path, PathBuf};

use zygo_core::restore_record::RestoreRecord;
use zygo_core::{esc, Agent};
use zygo_launch::client::adapter_for;
use zygo_launch::launcher::resume_argv;

/// The tmux server and the tmux session of a restored window (D15). `socket` `None`: tmux's own server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub socket: Option<PathBuf>,
    /// The tmux session name, `zygo-<name>`.
    pub session: String,
    /// The workspace id that owns a session that restore makes on the workspace's own socket (`@zygo-ws`, as `zygo up`
    /// sets it), so a later `zygo up` does not refuse the session as not owned.
    pub owner: Option<String>,
}

/// What the plan reads from outside.
pub trait World {
    /// The zygo program that each window runs.
    fn zygo(&self) -> &Path;
    /// The tmux program of the attach commands.
    fn tmux(&self) -> &Path;
    /// True when the agent no longer has the session of `rec` (D6): its transcript is gone.
    fn transcript_gone(&self, rec: &RestoreRecord) -> bool;
    fn folder_exists(&self, folder: &Path) -> bool;
    /// The branch that `folder` is on now.
    fn branch(&self, folder: &Path) -> Option<String>;
    /// The tmux server and session of `rec` (D15).
    fn target(&self, rec: &RestoreRecord) -> Target;
}

/// One window to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    /// The zygo session id of the record that this window resumes.
    pub record: String,
    pub name: String,
    pub folder: PathBuf,
    /// The command of the window: 2 or more items, so tmux runs no shell.
    pub argv: Vec<String>,
}

/// The windows of one tmux session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub target: Target,
    pub windows: Vec<Window>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RestorePlan {
    /// With tmux: one group for each tmux session, in the order of first use. Empty without tmux.
    pub groups: Vec<Group>,
    /// One attach command for each group.
    pub attach: Vec<Vec<String>>,
    /// Without tmux (D14): one resume command line for each session, with its record id.
    pub commands: Vec<(String, String)>,
    /// One-line notes: a new session, another branch, a session that is not resumed.
    pub notes: Vec<String>,
    /// The records to delete: the agent no longer has the session (D6).
    pub gone: Vec<String>,
}

/// How [`command_line`] quotes: a POSIX shell, or `cmd.exe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quote {
    Posix,
    Cmd,
}

impl Quote {
    pub fn native() -> Quote {
        if cfg!(windows) {
            Quote::Cmd
        } else {
            Quote::Posix
        }
    }
}

/// The plan for `records`. A record whose launcher is alive is not resumed (D13).
pub fn plan(records: &[RestoreRecord], alive: &dyn Fn(&RestoreRecord) -> bool, has_tmux: bool, world: &dyn World) -> RestorePlan {
    let mut p = RestorePlan::default();
    for rec in records {
        let id = esc(&rec.zygo_session);
        if alive(rec) {
            p.notes.push(format!("zygo restore: {id} is running; not resumed"));
            continue;
        }
        let Ok(agent) = rec.agent.parse::<Agent>() else {
            p.notes.push(format!("zygo restore: {id}: unknown agent `{}`; not resumed", esc(&rec.agent)));
            continue;
        };
        if rec.agent_session.is_some() && world.transcript_gone(rec) {
            p.notes.push(format!("zygo restore: {id}: {} no longer has the session; record deleted", agent.spec().id));
            p.gone.push(rec.zygo_session.clone());
            continue;
        }
        if !world.folder_exists(&rec.folder) {
            p.notes.push(format!("zygo restore: {id}: the folder {} is gone; not resumed", esc(&rec.folder.display().to_string())));
            continue;
        }
        if rec.agent_session.is_none() {
            p.notes.push(format!("zygo restore: {id}: no agent session id was recorded; starts a new session in the same folder"));
        }
        if let Some(b) = &rec.branch
            && world.branch(&rec.folder).as_deref() != Some(b.as_str())
        {
            p.notes.push(format!("zygo restore: {id}: the session ran on branch {}; the folder is on another branch", esc(b)));
        }
        let argv = resume_command(rec, agent, world.zygo());
        if !has_tmux {
            p.commands.push((rec.zygo_session.clone(), command_line(&rec.folder, &argv, Quote::native())));
            continue;
        }
        let window = Window { record: rec.zygo_session.clone(), name: window_name(rec), folder: rec.folder.clone(), argv };
        let target = world.target(rec);
        match p.groups.iter_mut().find(|g| g.target == target) {
            Some(g) => g.windows.push(window),
            None => p.groups.push(Group { target, windows: vec![window] }),
        }
    }
    p.attach = p.groups.iter().map(|g| attach_command(world.tmux(), &g.target)).collect();
    p
}

/// The window name: the agent and the end of the session id, which a person tells apart.
fn window_name(rec: &RestoreRecord) -> String {
    let id = &rec.zygo_session;
    let tail: String = id.chars().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{}-{tail}", rec.agent)
}

/// `tmux [-S <socket>] attach -t =<session>`.
pub fn attach_command(tmux: &Path, t: &Target) -> Vec<String> {
    let mut v = vec![tmux.display().to_string()];
    if let Some(s) = &t.socket {
        v.extend(["-S".to_string(), s.display().to_string()]);
    }
    v.extend(["attach".to_string(), "-t".to_string(), format!("={}", t.session)]);
    v
}

/// Strips `--session-id <val>` / `--session-id=<val>` from `args` so a restore can pass `--resume=<id>` instead of
/// replaying an initial-creation `--session-id` flag.
fn strip_session_id_flag(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--session-id" {
            i += 2;
            continue;
        }
        if a.starts_with("--session-id=") {
            i += 1;
            continue;
        }
        out.push(a.clone());
        i += 1;
    }
    out
}

/// The command that runs the recorded launch again (D12): `env ZYGO_RESTORE_OF=<id> [<VAR>=<account>] <zygo> <verb> [--profile <p>] [--
/// <args>]`, where the arguments hold the agent's resume argument for the recorded agent session id. Any recorded
/// `--session-id` creation flag is rewritten to the agent's resume argument. No id: the arguments as recorded, which
/// start a new session.
pub fn resume_command(rec: &RestoreRecord, agent: Agent, zygo: &Path) -> Vec<String> {
    let adapter = adapter_for(agent, zygo.to_path_buf());
    let cleaned = strip_session_id_flag(&rec.args);
    let args = match &rec.agent_session {
        Some(id) if !adapter.has_session_arg(&cleaned) => resume_argv(adapter.as_ref(), &cleaned, id).0,
        _ => cleaned,
    };
    let spec = agent.spec();
    // D19: the window tells the launch which record it resumes, so the launch closes it after it writes its own.
    // A window in the tmux session of a running workspace inherits `ZYGO_WORKSPACE`, which would make the launch a pane
    // member with no record; the unset keeps the launch direct.
    let mut v: Vec<String> = ["env", "-u", "ZYGO_WORKSPACE"]
        .map(String::from)
        .into_iter()
        .chain([format!("{}={}", zygo_launch::restore::RESTORE_OF_ENV, rec.zygo_session)])
        .collect();
    // A record with no account ran under the agent's default folder: the unset keeps the restoring shell's own variable
    // out, so the launch and `transcript_gone` (which reads `<home>/.claude`) use the same folder.
    match (spec.config_dir_env, &rec.account) {
        (Some(var), Some(account)) => v.push(format!("{var}={}", account.display())),
        (Some(var), None) => v.extend(["-u".to_string(), var.to_string()]),
        _ => {}
    }
    v.extend([zygo.display().to_string(), spec.verb.to_string()]);
    if let Some(p) = &rec.profile {
        v.extend(["--profile".to_string(), p.clone()]);
    }
    if let Some(name) = &rec.name {
        v.extend(["--name".to_string(), name.clone()]);
    }
    v.extend(rec.flags.iter().cloned());
    if !args.is_empty() {
        v.push("--".to_string());
        v.extend(args);
    }
    v
}

/// The line that a person runs without tmux (D14): `cd <folder> && <command>`.
pub fn command_line(folder: &Path, argv: &[String], q: Quote) -> String {
    let words: Vec<String> = argv.iter().map(|w| word(w, q)).collect();
    match q {
        Quote::Posix => format!("cd {} && {}", word(&folder.display().to_string(), q), words.join(" ")),
        Quote::Cmd => {
            // `cmd.exe` has no `env` program: the leading `env VAR=value ...` becomes one `set "VAR=value" && ` each.
            let (set, rest) = match argv {
                [e, rest @ ..] if e == "env" => {
                    let (mut set, mut i) = (String::new(), 0);
                    // `-u VAR` becomes `set "VAR=" && ` (an empty value removes the variable in `cmd.exe`).
                    while i < rest.len() {
                        if rest[i] == "-u" && i + 1 < rest.len() {
                            set.push_str(&format!("set \"{}=\" && ", rest[i + 1]));
                            i += 2;
                        } else if rest[i].contains('=') {
                            set.push_str(&format!("set \"{}\" && ", rest[i]));
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    (set, &rest[i..])
                }
                _ => (String::new(), argv),
            };
            let rest: Vec<String> = rest.iter().map(|w| word(w, q)).collect();
            format!("cd /d {} && {}{}", word(&folder.display().to_string(), q), set, rest.join(" "))
        }
    }
}

/// One shell word: bare when it holds only safe characters, else quoted for `q`.
pub fn word(w: &str, q: Quote) -> String {
    if !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:@%+,\\".contains(c) && (q == Quote::Cmd || c != '\\')) {
        return w.to_string();
    }
    match q {
        Quote::Posix => format!("'{}'", w.replace('\'', "'\\''")),
        Quote::Cmd => format!("\"{}\"", w.replace('"', "\"\"")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_core::restore_record::RestoreRecord;

    struct W {
        gone: bool,
        folder: bool,
        branch: Option<String>,
    }

    impl World for W {
        fn zygo(&self) -> &Path {
            Path::new("/bin/zygo")
        }
        fn tmux(&self) -> &Path {
            Path::new("/bin/tmux")
        }
        fn transcript_gone(&self, _: &RestoreRecord) -> bool {
            self.gone
        }
        fn folder_exists(&self, _: &Path) -> bool {
            self.folder
        }
        fn branch(&self, _: &Path) -> Option<String> {
            self.branch.clone()
        }
        fn target(&self, rec: &RestoreRecord) -> Target {
            let name = rec.folder.file_name().unwrap().to_string_lossy().into_owned();
            Target { socket: None, session: format!("zygo-{name}"), owner: None }
        }
    }

    fn rec(id: &str, agent: &str, folder: &str) -> RestoreRecord {
        RestoreRecord {
            zygo_session: id.into(),
            agent: agent.into(),
            agent_session: Some("abc".into()),
            account: None,
            profile: None,
            folder: folder.into(),
            branch: None,
            args: vec![],
            launcher_pid: 1,
            launcher_token: None,
            started: 1,
            ending: None,
            written: 1,
            flags: vec![],
            resuming: None,
            agent_pid: None,
            agent_token: None,
            name: None,
            transport_override: None,
            style_override: None,
            work_size_override: None,
            role_effort_override: Default::default(),
        }
    }

    fn ok() -> W {
        W { gone: false, folder: true, branch: None }
    }

    fn never(_: &RestoreRecord) -> bool {
        false
    }

    #[test]
    fn claude_resume_command_has_the_resume_argument_profile_and_account() {
        let mut r = rec("S1", "claude-code", "/w/a");
        r.profile = Some("fast".into());
        r.account = Some("/acct".into());
        r.args = vec!["--model".into(), "x".into()];
        let a = resume_command(&r, "claude-code".parse::<Agent>().unwrap(), Path::new("/bin/zygo"));
        assert_eq!(
            a,
            [
                "env",
                "-u",
                "ZYGO_WORKSPACE",
                "ZYGO_RESTORE_OF=S1",
                "CLAUDE_CONFIG_DIR=/acct",
                "/bin/zygo",
                "claude",
                "--profile",
                "fast",
                "--",
                "--resume=abc",
                "--model",
                "x"
            ]
        );
    }

    #[test]
    fn a_record_with_no_account_unsets_the_config_dir_variable() {
        let a = resume_command(&rec("S1", "claude-code", "/w/a"), "claude-code".parse::<Agent>().unwrap(), Path::new("/bin/zygo"));
        assert_eq!(a[..6], ["env", "-u", "ZYGO_WORKSPACE", "ZYGO_RESTORE_OF=S1", "-u", "CLAUDE_CONFIG_DIR"], "{a:?}");
    }

    #[test]
    fn the_recorded_launch_flags_come_back_before_the_agent_arguments() {
        let mut r = rec("S1", "opencode", "/w/a");
        r.flags = vec!["--role-effort".into(), "code=high".into(), "--yolo".into(), "--compact".into(), "off".into()];
        let a = resume_command(&r, "opencode".parse::<Agent>().unwrap(), Path::new("/bin/zygo"));
        assert_eq!(a[a.len() - 7..], ["--role-effort", "code=high", "--yolo", "--compact", "off", "--", "--session=abc"], "{a:?}");
    }

    #[test]
    fn a_user_session_argument_is_kept_and_not_doubled() {
        let mut r = rec("S1", "claude-code", "/w/a");
        r.args = vec!["--resume=abc".into()];
        let a = resume_command(&r, "claude-code".parse::<Agent>().unwrap(), Path::new("/bin/zygo"));
        assert_eq!(a, ["env", "-u", "ZYGO_WORKSPACE", "ZYGO_RESTORE_OF=S1", "-u", "CLAUDE_CONFIG_DIR", "/bin/zygo", "claude", "--", "--resume=abc"]);
    }

    #[test]
    fn opencode_resume_uses_the_session_argument() {
        let r = rec("S1", "opencode", "/w/a");
        let a = resume_command(&r, "opencode".parse::<Agent>().unwrap(), Path::new("/bin/zygo"));
        assert_eq!(a, ["env", "-u", "ZYGO_WORKSPACE", "ZYGO_RESTORE_OF=S1", "/bin/zygo", "opencode", "--", "--session=abc"]);
    }

    #[test]
    fn a_record_with_no_agent_session_starts_new_and_says_so() {
        let mut r = rec("S1", "opencode", "/w/a");
        r.agent_session = None;
        let p = plan(&[r], &never, true, &ok());
        assert_eq!(p.groups[0].windows[0].argv, ["env", "-u", "ZYGO_WORKSPACE", "ZYGO_RESTORE_OF=S1", "/bin/zygo", "opencode"]);
        assert!(p.notes.iter().any(|n| n.contains("starts a new session")), "{:?}", p.notes);
    }

    #[test]
    fn a_gone_claude_transcript_deletes_the_record_with_one_line() {
        let p = plan(&[rec("S1", "claude-code", "/w/a")], &never, true, &W { gone: true, ..ok() });
        assert_eq!(p.gone, ["S1"]);
        assert!(p.groups.is_empty());
        assert_eq!(p.notes.len(), 1);
    }

    #[test]
    fn another_branch_gives_one_line_with_the_recorded_branch() {
        let mut r = rec("S1", "claude-code", "/w/a");
        r.branch = Some("feature-x".into());
        let p = plan(&[r.clone()], &never, true, &W { branch: Some("main".into()), ..ok() });
        assert_eq!(p.groups.len(), 1);
        assert!(p.notes.iter().any(|n| n.contains("feature-x")), "{:?}", p.notes);
        let same = plan(&[r], &never, true, &W { branch: Some("feature-x".into()), ..ok() });
        assert!(same.notes.is_empty(), "{:?}", same.notes);
    }

    #[test]
    fn a_live_launcher_is_not_resumed() {
        let p = plan(&[rec("S1", "claude-code", "/w/a")], &|_| true, true, &ok());
        assert!(p.groups.is_empty() && p.commands.is_empty() && p.gone.is_empty());
        assert!(p.notes[0].contains("is running"));
    }

    #[test]
    fn a_missing_folder_keeps_the_record() {
        let p = plan(&[rec("S1", "claude-code", "/w/a")], &never, true, &W { folder: false, ..ok() });
        assert!(p.groups.is_empty() && p.gone.is_empty());
        assert!(p.notes[0].contains("is gone"));
    }

    #[test]
    fn an_unknown_agent_is_not_resumed() {
        let p = plan(&[rec("S1", "nope", "/w/a")], &never, true, &ok());
        assert!(p.groups.is_empty() && p.gone.is_empty());
        assert!(p.notes[0].contains("unknown agent"));
    }

    #[test]
    fn windows_group_by_tmux_session_with_one_attach_line_each() {
        let rs = [rec("S1", "claude-code", "/w/a"), rec("S2", "opencode", "/w/a"), rec("S3", "claude-code", "/w/b")];
        let p = plan(&rs, &never, true, &ok());
        assert_eq!(p.groups.len(), 2);
        assert_eq!(p.groups[0].windows.len(), 2);
        assert_eq!(p.attach, [["/bin/tmux", "attach", "-t", "=zygo-a"], ["/bin/tmux", "attach", "-t", "=zygo-b"]]);
    }

    #[test]
    fn a_socket_goes_into_the_attach_command() {
        let t = Target { socket: Some("/run/u/zygo/tmux-1.sock".into()), session: "zygo-a".into(), owner: None };
        assert_eq!(attach_command(Path::new("tmux"), &t), ["tmux", "-S", "/run/u/zygo/tmux-1.sock", "attach", "-t", "=zygo-a"]);
    }

    #[test]
    fn without_tmux_each_session_gets_one_resume_line_and_no_group() {
        let rs = [rec("S1", "claude-code", "/w/a b"), rec("S2", "opencode", "/w/c")];
        let p = plan(&rs, &never, false, &ok());
        assert!(p.groups.is_empty() && p.attach.is_empty());
        assert_eq!(p.commands.len(), 2);
        if cfg!(unix) {
            assert_eq!(
                p.commands[0].1,
                "cd '/w/a b' && env -u ZYGO_WORKSPACE ZYGO_RESTORE_OF=S1 -u CLAUDE_CONFIG_DIR /bin/zygo claude -- --resume=abc"
            );
        }
    }

    #[test]
    fn the_windows_line_uses_cmd_quoting_and_set() {
        let argv: Vec<String> =
            ["env", "-u", "ZYGO_WORKSPACE", "ZYGO_RESTORE_OF=S1", "CLAUDE_CONFIG_DIR=C:\\a b", "C:\\z\\zygo.exe", "claude", "--", "--resume=abc"]
                .map(String::from)
                .to_vec();
        assert_eq!(
            command_line(Path::new("C:\\w x"), &argv, Quote::Cmd),
            "cd /d \"C:\\w x\" && set \"ZYGO_WORKSPACE=\" && set \"ZYGO_RESTORE_OF=S1\" && set \"CLAUDE_CONFIG_DIR=C:\\a b\" && C:\\z\\zygo.exe claude -- --resume=abc"
        );
    }

    #[test]
    fn a_quote_in_a_word_is_closed_and_reopened() {
        assert_eq!(word("it's", Quote::Posix), "'it'\\''s'");
        assert_eq!(word("", Quote::Posix), "''");
    }
}
