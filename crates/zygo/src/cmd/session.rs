//! `zygo session find <pid | folder>` (zygo-restore design §4.5, D8): name the zygo session of a folder on every
//! platform, and of a process on Linux. A number is a pid; anything else is a folder (write `./123` for a folder
//! named 123).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use zygo_core::esc;
use zygo_core::paths::Paths;
use zygo_core::restore_record::{RestoreRecord, RestoreStore};
use zygo_core::session_dir;

#[derive(clap::Args, Clone, Debug)]
pub struct SessionArgs {
    #[command(subcommand)]
    pub cmd: SessionCmd,
}

#[derive(clap::Subcommand, Clone, Debug)]
pub enum SessionCmd {
    /// Name the session of a process (Linux) or the sessions of a folder
    Find {
        /// A process id, or a folder: the sessions of that folder and of the folders under it
        target: String,
    },
}

/// One session found by a folder lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub zygo_session: String,
    pub agent_session: Option<String>,
    pub account: Option<PathBuf>,
    pub folder: PathBuf,
    pub live: bool,
}

/// The records whose folder is `folder` or under it (whole path components: `/a/b` does not hold `/a/bc`). `live`
/// says whether a zygo session has a live session directory.
pub fn find_in(records: &[RestoreRecord], live: &dyn Fn(&str) -> bool, folder: &Path) -> Vec<Found> {
    let mut found: Vec<Found> = records
        .iter()
        .filter(|r| r.folder.starts_with(folder))
        .map(|r| Found {
            zygo_session: r.zygo_session.clone(),
            agent_session: r.agent_session.clone(),
            account: r.account.clone(),
            folder: r.folder.clone(),
            live: live(&r.zygo_session),
        })
        .collect();
    found.sort_by(|a, b| a.zygo_session.cmp(&b.zygo_session));
    found
}

/// The folder of a lookup as an absolute path: a relative one starts at `cwd`; `.` and `..` are resolved, through
/// the file system when the folder exists and by text when it does not (a record can name a deleted folder).
fn absolute(arg: &str, cwd: &Path) -> PathBuf {
    let joined = cwd.join(arg);
    if let Ok(real) = joined.canonicalize() {
        return zygo_core::paths::plain(&real);
    }
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

pub fn run(a: &SessionArgs) -> i32 {
    let SessionCmd::Find { target } = &a.cmd;
    let cwd = std::env::current_dir().unwrap_or_default();
    let mut out = String::new();
    let mut err = String::new();
    let code = find(&Paths::from_env(), &cwd, target, &mut out, &mut err);
    super::print_out(&out);
    super::print_err(&err);
    code
}

/// The verb with its inputs given. Exit 0 when something is found; 1 when nothing is.
pub fn find(paths: &Paths, cwd: &Path, target: &str, out: &mut String, err: &mut String) -> i32 {
    match target.parse::<i32>() {
        Ok(pid) => find_pid(pid, out, err),
        Err(_) => find_folder(paths, cwd, target, out, err),
    }
}

fn find_folder(paths: &Paths, cwd: &Path, target: &str, out: &mut String, err: &mut String) -> i32 {
    let folder = absolute(target, cwd);
    let records = RestoreStore::at(paths).list();
    let live = |id: &str| session_dir::live(&paths.sessions_dir.join(id));
    let mut found = find_in(&records, &live, &folder);
    // Also include live workspace pane members whose pane cwd or workspace main_root matches `folder`.
    let mut seen: std::collections::HashSet<String> = found.iter().map(|f| f.zygo_session.clone()).collect();
    let target_canon = std::fs::canonicalize(&folder).unwrap_or_else(|_| folder.clone());
    for (_, res) in zygo_workspace::state::list_all(paths) {
        let Ok(ws) = res else { continue };
        for (pane_key, m) in &ws.members {
            let Some(sid) = m.zygo_session.as_deref() else { continue };
            if seen.contains(sid) || !live(sid) {
                continue;
            }
            let pane_folder = ws.saved_panes().find(|p| p.key == *pane_key).map(|p| p.cwd.clone()).unwrap_or_else(|| ws.main_root.clone());
            let pf_canon = std::fs::canonicalize(&pane_folder).unwrap_or_else(|_| pane_folder.clone());
            if pf_canon.starts_with(&target_canon) {
                seen.insert(sid.to_string());
                found.push(Found {
                    zygo_session: sid.to_string(),
                    agent_session: m.agent_session.clone(),
                    account: m.config_dir.clone(),
                    folder: pane_folder,
                    live: true,
                });
            }
        }
    }
    if found.is_empty() {
        let _ = writeln!(err, "zygo session find: no session in {}", esc(&folder.display().to_string()));
        return 1;
    }
    let head = ["SESSION", "AGENT SESSION", "ACCOUNT", "FOLDER", "STATE"].map(String::from);
    let rows: Vec<[String; 5]> = found
        .iter()
        .map(|f| {
            [
                esc(&f.zygo_session),
                f.agent_session.as_deref().map_or("-".into(), esc),
                f.account.as_ref().map_or("-".into(), |a| esc(&a.display().to_string())),
                esc(&f.folder.display().to_string()),
                (if f.live { "live" } else { "restorable" }).into(),
            ]
        })
        .collect();
    let width: Vec<usize> = (0..5).map(|i| std::iter::once(&head).chain(rows.iter()).map(|r| r[i].chars().count()).max().unwrap_or(0)).collect();
    for row in std::iter::once(&head).chain(rows.iter()) {
        let line: Vec<String> = row.iter().zip(&width).map(|(c, w)| format!("{c:<w$}")).collect();
        let _ = writeln!(out, "{}", line.join("  ").trim_end());
    }
    0
}

/// The session in the environment text of a process: the value of `ZYGO_SESSION`, when it is not empty.
pub fn session_of_environ(environ: &[u8]) -> Option<String> {
    environ
        .split(|b| *b == 0)
        .find_map(|kv| kv.strip_prefix(b"ZYGO_SESSION="))
        .filter(|v| !v.is_empty())
        .map(|v| String::from_utf8_lossy(v).into_owned())
}

#[cfg(target_os = "linux")]
fn find_pid(pid: i32, out: &mut String, err: &mut String) -> i32 {
    // The most ancestors that one walk reads.
    const MAX_DEPTH: usize = 64;
    if pid <= 0 || !Path::new(&format!("/proc/{pid}")).exists() {
        let _ = writeln!(err, "zygo session find: no process {pid}");
        return 1;
    }
    let mut at = pid;
    for _ in 0..MAX_DEPTH {
        if let Some(id) = std::fs::read(format!("/proc/{at}/environ")).ok().and_then(|e| session_of_environ(&e)) {
            let _ = writeln!(out, "{}", esc(&id));
            return 0;
        }
        match zygo_hooks::bg::parent_of(at) {
            Some(p) if p > 1 => at = p,
            _ => break,
        }
    }
    let _ = writeln!(err, "zygo session find: process {pid} is not in a zygo session");
    1
}

#[cfg(not(target_os = "linux"))]
fn find_pid(_pid: i32, _out: &mut String, err: &mut String) -> i32 {
    let _ = writeln!(err, "zygo session find: a lookup by process id is not supported on this platform; give a folder");
    zygo_core::exit::ExitCode::Usage as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environ_is_split_on_nul() {
        assert_eq!(session_of_environ(b"A=1\0ZYGO_SESSION=abc\0B=2\0").as_deref(), Some("abc"));
        assert_eq!(session_of_environ(b"A=1\0ZYGO_SESSION=\0"), None);
        assert_eq!(session_of_environ(b"XZYGO_SESSION=abc\0"), None);
    }
}
