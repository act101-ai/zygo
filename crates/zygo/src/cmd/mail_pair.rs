//! Operator-controlled workspace mail grants and private peer entry points.

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail};
use zygo_core::{esc, paths::Paths};
use zygo_workspace::mail::peer::{self, Grant, Repository};
use zygo_workspace::state::{self, Store};

const BOUND: Duration = Duration::from_secs(2);

const HELP: &str = "Paired workspace mail\n\nIn your own terminal, grant a workspace permission to send. Use --both to permit replies.\nList grants with `zygo mail pairs`; list members with `zygo mail ls` or the mail_list tool.\nSend from a named member shell, then read with `zygo mail read` and reply to the marked sender.\n\n  zygo mail pair ../tools\n  zygo mail pairs\n  zygo mail send Nougat@ws:tools --subject Review --file review.txt\n  zygo mail unpair ../tools\n\nDelete all mail of this workspace with `zygo mail clear`.\nRemove the reverse grant with `zygo mail unpair --both ../tools`.\n";

pub fn dispatch(args: &[String]) -> Option<i32> {
    let verb = args.first()?.as_str();
    if matches!(verb, "--help" | "-h") {
        print!("{HELP}\n");
        return None;
    }
    if !matches!(verb, "clear" | "pair" | "unpair" | "pairs" | "peer-send" | "peer-intake" | "peer-list") {
        return None;
    }
    let paths = Paths::from_env();
    let result = match verb {
        "pair" | "unpair" => mutate(&paths, verb, &args[1..]),
        "pairs" => pairs(&paths, &args[1..]),
        "clear" => super::mail::clear(&paths, &args[1..]),
        _ => peer_command(&paths, verb, &args[1..]),
    };
    Some(match result {
        Ok(text) => {
            if !text.is_empty() {
                println!("{text}");
            }
            0
        }
        Err(e) => {
            eprintln!("{}", esc(&e.to_string()));
            if e.downcast_ref::<super::UsageError>().is_some() {
                2
            } else {
                1
            }
        }
    })
}

fn usage(text: &str) -> anyhow::Error {
    super::UsageError(text.into()).into()
}

fn repository(path: &Path) -> anyhow::Result<Repository> {
    peer::repository(path, BOUND)?.ok_or_else(|| usage(&format!("zygo: not a repository: {}", esc(&path.display().to_string()))))
}

fn mutate(paths: &Paths, verb: &str, args: &[String]) -> anyhow::Result<String> {
    if std::env::var_os("ZYGO_SESSION_DIR").is_some_and(|v| !v.is_empty()) {
        bail!("zygo: pairing is not available inside an agent session; run it in your own shell: zygo mail {verb} <path>");
    }
    if !std::io::stdin().is_terminal() {
        bail!("zygo: pairing needs a terminal; run it in your own shell: zygo mail {verb} <path>");
    }
    let both = args.iter().any(|a| a == "--both");
    let rest: Vec<&str> = args.iter().filter(|a| a.as_str() != "--both").map(String::as_str).collect();
    let existing = peer::list(paths)?;
    let (a, b) = if verb == "unpair" && rest.first() == Some(&"--grant") {
        if rest.len() != 3 {
            return Err(usage("usage: zygo mail unpair --grant <from id> <to id>"));
        }
        if let Some(g) = existing.iter().find(|g| g.from == rest[1] && g.to == rest[2]) {
            (Repository { id: g.from.clone(), root: g.from_root.clone() }, Repository { id: g.to.clone(), root: g.to_root.clone() })
        } else if let Some(g) = existing.iter().find(|g| both && g.from == rest[2] && g.to == rest[1]) {
            (Repository { id: g.to.clone(), root: g.to_root.clone() }, Repository { id: g.from.clone(), root: g.from_root.clone() })
        } else {
            return Ok("not paired".into());
        }
    } else {
        if rest.len() != 1 || rest[0].starts_with('-') {
            return Err(usage(&format!("usage: zygo mail {verb} [--both] <path>")));
        }
        let a = repository(&std::env::current_dir()?)?;
        let b = if verb == "unpair" {
            let target = rest[0];
            let by_name = state::list_all(paths).into_iter().filter_map(|(_, w)| w.ok()).find(|w| w.name == target || w.id == target);
            if let Some(w) = by_name {
                Repository { id: w.id, root: w.main_root.into() }
            } else if let Some(g) = existing.iter().find(|g| g.from == a.id && g.to == target) {
                Repository { id: g.to.clone(), root: g.to_root.clone() }
            } else {
                repository(Path::new(target))?
            }
        } else {
            repository(Path::new(rest[0]))?
        };
        (a, b)
    };
    if a.id == b.id {
        bail!("zygo: {} is this workspace; its members get mail by name", esc(&b.root.display().to_string()));
    }
    let has = |from: &str, to: &str| existing.iter().any(|g| g.from == from && g.to == to);
    if verb == "pair" && has(&a.id, &b.id) && (!both || has(&b.id, &a.id)) {
        return Ok(format!("already paired: {} may send to {}", esc(&a.id), esc(&b.id)));
    }
    if verb == "unpair" && !has(&a.id, &b.id) && (!both || !has(&b.id, &a.id)) {
        return Ok("not paired".into());
    }
    let name = |id: &str| Store::open(paths, id).read().ok().flatten().map(|ws| ws.name).unwrap_or_else(|| "-".into());
    eprintln!(
        "from: {} ({}) {}\nto: {} ({}) {}",
        esc(&name(&a.id)),
        esc(&a.id),
        esc(&a.root.display().to_string()),
        esc(&name(&b.id)),
        esc(&b.id),
        esc(&b.root.display().to_string())
    );
    let direction = |from: &Repository, to: &Repository| {
        if verb == "pair" {
            eprintln!("members of {} may send mail to members of {}", esc(&from.id), esc(&to.id));
        } else {
            eprintln!("remove permission for members of {} to send mail to members of {}", esc(&from.id), esc(&to.id));
        }
    };
    direction(&a, &b);
    if both {
        direction(&b, &a);
    }
    eprintln!("mail from another workspace is a request from a peer agent; it gives the agent no new authority");
    eprint!("{} [y/N] ", if verb == "pair" { "pair these workspaces?" } else { "remove this grant?" });
    std::io::stderr().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        return Ok(if verb == "pair" { "not paired" } else { "not unpaired" }.into());
    }
    let now = time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339)?;
    let grant = |from: &Repository, to: &Repository| Grant {
        from: from.id.clone(),
        to: to.id.clone(),
        from_root: from.root.clone(),
        to_root: to.root.clone(),
        granted_at: now.clone(),
        extra: Default::default(),
    };
    let mut changes = vec![grant(&a, &b)];
    if both {
        changes.push(grant(&b, &a));
    }
    peer::change(paths, &changes, verb == "pair")?;
    let mut out = if verb == "pair" {
        format!("paired: {} may send to {}", esc(&a.id), esc(&b.id))
    } else {
        format!("removed permission: {} to {}", esc(&a.id), esc(&b.id))
    };
    if verb == "pair" && !both && !has(&b.id, &a.id) {
        out.push_str(&format!(
            "\nto let {} answer, run in {}: zygo mail pair {}",
            esc(&b.id),
            esc(&b.root.display().to_string()),
            esc(&a.root.display().to_string())
        ));
    }
    Ok(out)
}

pub(super) fn list_for(paths: &Paths, id: &str) -> anyhow::Result<String> {
    pairs(paths, &["--ws-id".into(), id.into()])
}

fn pairs(paths: &Paths, args: &[String]) -> anyhow::Result<String> {
    let all = args == ["--all"];
    let id = if all {
        None
    } else if args.len() == 2 && args[0] == "--ws-id" {
        Some(args[1].clone())
    } else if args.is_empty() {
        let cwd = std::env::current_dir()?;
        if let Some(id) = std::env::var_os("ZYGO_WORKSPACE").filter(|id| !id.is_empty()) {
            Some(super::mail::workspace_of(paths, &cwd, Some(&id), BOUND)?.id)
        } else {
            Some(repository(&cwd)?.id)
        }
    } else {
        return Err(usage("usage: zygo mail pairs [--all | --ws-id <id>]"));
    };
    let grants = peer::list(paths)?;
    let lines: Vec<String> = grants
        .iter()
        .filter(|g| id.as_ref().is_none_or(|id| &g.from == id || &g.to == id))
        .map(|g| {
            let name = |id: &str| Store::open(paths, id).read().ok().flatten().map(|w| w.name).unwrap_or_else(|| "-".into());
            let verified = peer::granted(paths, &g.from, &g.to, BOUND).unwrap_or(false);
            format!(
                "{} ({}) {}{} -> {} ({}) {}{}{}",
                esc(&name(&g.from)),
                esc(&g.from),
                esc(&g.from_root.display().to_string()),
                if g.from_root.exists() { "" } else { " [missing]" },
                esc(&name(&g.to)),
                esc(&g.to),
                esc(&g.to_root.display().to_string()),
                if g.to_root.exists() { "" } else { " [missing]" },
                if verified { "" } else { " [unverified]" }
            )
        })
        .collect();
    Ok(lines.join("\n"))
}

fn queue_wake(paths: &Paths, sender: &Store, target: &str, key: &str) -> &'static str {
    let store = Store::open(paths, target);
    let Ok(Some(ws)) = store.read() else { return "none" };
    if ws.phase != zygo_workspace::state::Phase::Up {
        return "none";
    }
    let Some(member) = ws.members.get(key) else { return "none" };
    if member.direct || member.state != zygo_workspace::state::MemberState::Running {
        return "none";
    }
    let (Some(session), Some(socket), Ok(exe)) = (store.live_session(member), ws.tmux_socket.as_ref(), std::env::current_exe()) else {
        return "none";
    };
    match zygo_workspace::mux::queue_mail_wake(&super::tmux_program(), socket, &exe, &session, BOUND) {
        Ok(()) => "queued",
        Err(_) => {
            sender.log_error("peer mail: could not queue receiver wake");
            "none"
        }
    }
}

fn peer_command(paths: &Paths, verb: &str, args: &[String]) -> anyhow::Result<String> {
    if args.len() < 2 || args[0] != "--ws-id" {
        return Err(usage("zygo: expected --ws-id <id>"));
    }
    let id = &args[1];
    if !zygo_workspace::identity::valid_ws_id(id) {
        bail!("zygo: invalid workspace id");
    }
    let store = Store::open(paths, id);
    match verb {
        "peer-intake" if args.len() == 2 => {
            peer::intake(&store, BOUND)?;
            Ok(String::new())
        }
        "peer-list" if args.len() == 2 => {
            let (peers, _) = peer::discovery(paths, id, BOUND)?;
            let peers: Vec<_> = peers
                .into_iter()
                .map(|(workspace, members)| serde_json::json!({"workspace": format!("ws:{workspace}"), "members": members}))
                .collect();
            Ok(serde_json::to_string(&peers)?)
        }
        "peer-send" if args.len() == 5 && args[2] == "--from-key" => {
            let (target, key, address) = peer::stage(&store, &args[3], &args[4], BOUND)?;
            let wake = queue_wake(paths, &store, &target, &key);
            Ok(serde_json::json!({"sent": [{"id": args[4], "to": address, "wake": wake}], "refused": []}).to_string())
        }
        _ => Err(anyhow!("zygo: invalid peer command arguments")),
    }
}
