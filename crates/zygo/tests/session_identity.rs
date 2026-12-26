#[cfg(unix)]
mod common;

use zygo_core::Agent;
use zygo_workspace::mail::names::resolve;
use zygo_workspace::state::{MemberRecord, Workspace};

fn member(name: &str, derived: bool) -> MemberRecord {
    let mut member = MemberRecord::new(Agent::DEFAULT);
    member.name = Some(name.to_string());
    member.name_derived = derived;
    member
}

#[test]
fn names_and_routes() {
    assert_eq!(zygo_core::agent_name::display("zygo", "zygo-nougat", true), "Nougat");
    assert_eq!(zygo_core::agent_name::display("zygo", "zygo-nougat", false), "zygo-nougat");
    assert!(!zygo_core::agent_name::matches("zygo", "zygo-nougat", false, "Nougat"));
    let mut ws = Workspace::new("workspace");
    ws.name = "zygo".into();
    ws.members.insert("%1".into(), member("zygo-nougat", true));
    assert_eq!(resolve(&ws, "zygo-nougat", None).unwrap()[0].key, "%1");
    assert_eq!(resolve(&ws, "nougat", None).unwrap()[0].key, "%1");
    assert_eq!(resolve(&ws, "Nougat", None).unwrap()[0].key, "%1");
    ws.members.insert("%2".into(), member("nougat", false));
    assert_eq!(resolve(&ws, "nougat", None).unwrap()[0].key, "%2");
    ws.members.insert("%3".into(), member("zygo-nougat", true));
    assert!(resolve(&ws, "Nougat", None).is_err());
    let mut other = Workspace::new("other");
    other.name = "elsewhere".into();
    other.members.insert("kaaaaaaaa".into(), member("zygo-nougat", false));
    assert!(resolve(&other, "Nougat", None).is_err());
    assert!(resolve(&other, "zygo-nougat", None).is_ok());
    assert!(resolve(&other, "../nougat", None).is_err());
    #[cfg(unix)]
    {
        let h = common::workspace::Harness::no_tmux();
        cli_delivery(&h);
        controlled_launch(&h);
    }
}

#[cfg(unix)]
fn controlled_launch(h: &common::workspace::Harness) {
    use std::ffi::{OsStr, OsString};
    use std::process::Command;
    let repo = h.repo();
    let init = Command::new("git").args(["init", "-q"]).current_dir(&repo).output().unwrap();
    assert!(init.status.success());
    for (case, args) in [("generated", vec!["claude", "--no-tmux"]), ("explicit", vec!["claude", "--no-tmux", "--name", "zygo-nougat"])] {
        let (out, mut env) = h.stub(Agent::DEFAULT, case);
        let ctl = h.root().join("control").join(case);
        std::fs::create_dir_all(&ctl).unwrap();
        std::fs::write(ctl.join("steps"), "exit 0\n").unwrap();
        env.push(("ZYGO_STUB_CONTROL", OsString::from(&ctl)));
        let extra: Vec<(&str, &OsStr)> = env.iter().map(|(key, value)| (*key, value.as_os_str())).collect();
        let mut cmd = h.zygo(&args, &extra);
        cmd.current_dir(&repo);
        let result = cmd.output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        let hooks = std::fs::read_to_string(out.join("hooks.jsonl")).unwrap();
        let records: Vec<serde_json::Value> = hooks.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        let first = records.iter().find(|r| r["event"] == "SessionStart").expect("first session event");
        let text = first["out"].as_str().expect("first session text");
        assert!(text.contains("You are agent ") && text.contains(" in workspace repo"), "{text}");
        if case == "explicit" {
            assert!(text.contains("You are agent zygo-nougat in workspace repo"), "{text}");
        }
    }
}

#[cfg(unix)]
fn cli_delivery(h: &common::workspace::Harness) {
    use common::workspace::WS_ID;
    use std::ffi::OsStr;
    use zygo_workspace::mail::{mail_dir, store};

    h.seed(WS_ID, &mut |w| {
        w.name = "zygo".into();
        w.tmux_session = "zygo-zygo".into();
        w.members.insert("kaaaaaaaa".into(), member("zygo-nougat", true));
    });
    use std::io::Write;
    use std::process::Stdio;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
    let sd = SessionDir::new(h.root().join("session"));
    sd.create().unwrap();
    SessionView {
        session: "session".into(),
        agent: Agent::DEFAULT,
        transport: zygo_core::Transport::LocalOnly,
        mail: true,
        workspace: Some(ViewWorkspace {
            member: Member { ws_id: WS_ID.into(), pane: "kaaaaaaaa".into(), name: Some("zygo-nougat".into()), direct: true, ..Default::default() },
            ..Default::default()
        }),
        ..Default::default()
    }
    .save(&sd)
    .unwrap();
    zygo_plugins::testing::default_set_active(&h.paths, &["mail"]).unwrap().save(&sd).unwrap();
    let mut hook = h.zygo(&["hook", "session-start"], &[("ZYGO_SESSION_DIR", sd.root.as_os_str())]);
    hook.stdin(Stdio::piped());
    let mut hook = hook.spawn().unwrap();
    hook.stdin
        .take()
        .unwrap()
        .write_all(br#"{"session_id":"00000000-0000-4000-8000-000000000001","hook_event_name":"SessionStart","source":"startup"}"#)
        .unwrap();
    let output = hook.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("You are agent Nougat in workspace zygo"));
    let mut view = SessionView::load(&sd).unwrap();
    view.mail = false;
    view.save(&sd).unwrap();
    for (input, expected) in [
        (br#"{"session_id":"00000000-0000-4000-8000-000000000001","hook_event_name":"SessionStart","source":"startup"}"#.as_slice(), true),
        (br#"{"session_id":"00000000-0000-4000-8000-000000000001","hook_event_name":"SubagentStart","agent_id":"child","agent_type":"worker"}"#.as_slice(), false),
    ] {
        let mut hook = h.zygo(&["hook", "session-start"], &[("ZYGO_SESSION_DIR", sd.root.as_os_str())]);
        hook.stdin(Stdio::piped());
        let mut hook = hook.spawn().unwrap();
        hook.stdin.take().unwrap().write_all(input).unwrap();
        let out = hook.wait_with_output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).contains("You are agent Nougat in workspace zygo"), expected);
    }
    view.mail = true;
    view.save(&sd).unwrap();
    let mut mcp = h.zygo(&["mcp", "--agent", "claude-code"], &[("ZYGO_SESSION_DIR", sd.root.as_os_str())]);
    mcp.stdin(Stdio::piped());
    let mut mcp = mcp.spawn().unwrap();
    mcp.stdin.take().unwrap().write_all(concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"mail_send\",\"arguments\":{\"to\":\"Nougat\",\"subject\":\"tool\",\"body\":\"tool\"}}}\n"
    ).as_bytes()).unwrap();
    let output = mcp.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("zygo-nougat"));
    let send = |to: &str| h.zygo(&["mail", "send", to, "--subject", "test"], &[("ZYGO_WORKSPACE", OsStr::new(WS_ID))]).output().unwrap();
    for spelling in ["zygo-nougat", "Nougat", "nougat"] {
        let out = send(spelling);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    let dir = mail_dir(&h.paths, WS_ID);
    let messages = store::read(&dir, "kaaaaaaaa", 10).unwrap();
    assert_eq!(messages.len(), 4);
    assert!(messages.iter().all(|m| m.to == "zygo-nougat"));
    h.store(WS_ID)
        .update_existing(std::time::Duration::from_secs(1), &mut |w| {
            w.members.insert("kbbbbbbbb".into(), member("zygo-nougat", true));
            Ok(())
        })
        .unwrap();
    let out = send("Nougat");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("ambiguous"));
    assert_eq!(store::unread(&dir, "kaaaaaaaa").unwrap(), 0);
    assert_eq!(store::unread(&dir, "kbbbbbbbb").unwrap(), 0);
}
