#![cfg(unix)]
//! ML-11: the MCP tools mail_send, mail_read, mail_list (M§8, M§8a item 2, M§9, M§10; AU58, AU86).
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_config::{Features, MailConfig};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_core::Agent;
use zygo_mcp::tools::{build, build_with_plugins, plugin};
use zygo_mcp::{McpCtx, Tool, ToolDef, ToolError};
use zygo_workspace::mail::{mail_dir, Delivery, Message, MAIL_LOCK_WAIT};
use zygo_workspace::state::{MemberRecord, Phase, Store, Workspace};

mod mail_seam;
use mail_seam::{call, live_sessions, tools_with, Waker};

/// The last sentence of each mail tool description (M§8a item 2).
const NO_POLL: &str = "Do not poll; zygo wakes you when mail arrives.";
/// The last sentence for a direct member (E§5.7), in place of `NO_POLL`.
const NO_WAKE: &str = "Do not poll in a loop.";

const ID: &str = "0123456789abcdef";
const LEAD: &str = "klead2222";
const ELENA: &str = "kelena222";
const ANON: &str = "kanon2222";
/// 2023-11-14T22:13:20Z.
const T0: u64 = 1_700_000_000;

fn at(s: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(s)
}
fn paths(p: &Path) -> Paths {
    Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    }
}
/// Identity fields as zygo-workspace tests/mail_names.rs, phase Up; members LEAD "lead", ELENA "elena", ANON no name.
fn ws() -> Workspace {
    let mut ws = Workspace::new(ID);
    ws.name = "app".into();
    ws.common_dir = "/srv/app/.git".into();
    ws.main_root = "/srv/app".into();
    ws.tmux_session = "zygo-app".into();
    ws.loadout = "solo".into();
    ws.phase = Phase::Up;
    for (k, n) in [(LEAD, Some("lead")), (ELENA, Some("elena")), (ANON, None)] {
        let mut m = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
        m.name = n.map(String::from);
        m.zygo_session = Some(session_of(k));
        m.state = zygo_workspace::state::MemberState::Running;
        ws.members.insert(k.into(), m);
    }
    ws
}
/// The zygo session of the member `key`: a live session folder in `setup`, so the plugin's wake finds it.
fn session_of(key: &str) -> String {
    format!("s{key}")
}
fn state(p: &Paths, f: impl Fn(&mut Workspace)) {
    Store::open(p, ID)
        .update(Duration::from_secs(1), &mut |w| {
            *w = ws();
            f(w);
            Ok(())
        })
        .unwrap();
}
fn member_view(mail: bool, pane: &str) -> SessionView {
    SessionView {
        mail,
        workspace: Some(ViewWorkspace { member: Member { ws_id: ID.into(), pane: pane.into(), ..Default::default() }, ..Default::default() }),
        ..Default::default()
    }
}
fn ctx(sd: Option<&SessionDir>, mail: bool) -> McpCtx {
    McpCtx { agent: "claude-code".parse::<Agent>().unwrap(), features: Features { mail, ..Default::default() }, session_dir: sd.cloned() }
}
struct X {
    _d: TempDir,
    p: Paths,
    sd: SessionDir,
    woke: Waker,
    _live: Vec<zygo_core::file_lock::FileLock>,
}
fn setup() -> X {
    let d = tempfile::tempdir().unwrap();
    let p = paths(d.path());
    let sd = SessionDir::new(p.sessions_dir.join(session_of(LEAD)));
    sd.create().unwrap();
    // PH-21: the mail tools are of the plugin `zygo-mail` of the default set, as a launch installs it.
    zygo_plugins::testing::install_default_set(&p).unwrap();
    zygo_plugins::testing::default_set_active(&p, &["mail"]).unwrap().save(&sd).unwrap();
    state(&p, |_| {});
    member_view(true, LEAD).save(&sd).unwrap();
    let live = live_sessions(&p, &[LEAD, ELENA, ANON].map(session_of));
    X { _d: d, p, sd, woke: Waker::new(ID), _live: live }
}
fn tools(x: &X, cfg: MailConfig) -> Vec<Box<dyn Tool>> {
    tools_with(&ctx(Some(&x.sd), true), x.p.clone(), cfg, Arc::new(|| at(T0)), x.woke.clone())
}
fn tool<'a>(t: &'a [Box<dyn Tool>], name: &str) -> &'a dyn Tool {
    t.iter().find(|t| t.def().name == name).map(|b| b.as_ref()).unwrap_or_else(|| panic!("no tool {name}"))
}
fn names(t: &[Box<dyn Tool>]) -> Vec<String> {
    t.iter().map(|t| t.def().name).collect()
}
fn ids_in(p: &Paths, key: &str, sub: &str) -> Vec<String> {
    let dir = mail_dir(p, ID).join(key).join(sub);
    let Ok(rd) = fs::read_dir(&dir) else { return Vec::new() };
    let mut v: Vec<String> = rd.map(|e| e.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}
fn new_ids(p: &Paths, key: &str) -> Vec<String> {
    ids_in(p, key, "new")
}
fn cur_ids(p: &Paths, key: &str) -> Vec<String> {
    ids_in(p, key, "cur")
}
fn seed(p: &Paths, n: u64) {
    for i in 0..n {
        let d = Delivery::begin(&Store::open(p, ID), MAIL_LOCK_WAIT).unwrap();
        let msg = Message::new("lead", "elena", &format!("s{i}"), "b", at(T0 + i)).unwrap();
        d.deliver(ELENA, "elena", &msg, MailConfig::default().max_unread).unwrap();
    }
}
/// The keys that got the wake text of the plugin (tmux `send-keys`), in order.
fn woke(x: &X) -> Vec<String> {
    x.woke.keys()
}
fn send_args(to: &str) -> Value {
    json!({"to": to, "subject": "hi", "body": "b1"})
}

#[test]
fn listed_only_for_a_member_view_with_mail_on() {
    let x = setup();
    let list = |c: &McpCtx| names(&tools_with(c, x.p.clone(), MailConfig::default(), Arc::new(|| at(T0)), Waker::new(ID)));
    assert_eq!(list(&ctx(Some(&x.sd), true)), ["mail_send", "mail_read", "mail_list"]);
    assert!(list(&ctx(Some(&x.sd), false)).is_empty());
    member_view(false, LEAD).save(&x.sd).unwrap();
    assert!(list(&ctx(Some(&x.sd), true)).is_empty());
    SessionView::default().save(&x.sd).unwrap();
    assert!(list(&ctx(Some(&x.sd), true)).is_empty());
    member_view(true, LEAD).save(&x.sd).unwrap();
    assert!(list(&ctx(None, true)).is_empty());
    fs::write(x.sd.view_json(), b"{").unwrap();
    assert!(list(&ctx(Some(&x.sd), true)).is_empty());
    fs::remove_file(x.sd.view_json()).unwrap();
    assert!(list(&ctx(Some(&x.sd), true)).is_empty());
}

#[test]
fn descriptions_end_with_no_poll() {
    assert_eq!(NO_POLL, "Do not poll; zygo wakes you when mail arrives.");
    let x = setup();
    let t = tools(&x, MailConfig::default());
    let texts = [
        ("mail_send", "Send mail to members of this workspace. to is a member name, a pane key, or all (every other member). To a member on another machine, use `<name>@<host>`. Returns the message ids. "),
        ("mail_read", "Read your new mail, oldest first: at most max messages (default 10). The messages returned are marked read. "),
        ("mail_list", "Show the count and the subjects of your unread mail, and the current members of this workspace, without marking anything read. "),
    ];
    for (name, text) in texts {
        let d: ToolDef = tool(&t, name).def();
        assert!(d.description.ends_with(NO_POLL), "{name}");
        assert_eq!(d.description, format!("{text}{}", NO_POLL));
        let l = d.description.to_lowercase();
        for w in ["window", "token", "context"] {
            assert!(!l.contains(w), "{name} names {w}");
        }
    }
    assert_eq!(
        tool(&t, "mail_send").def().input_schema,
        json!({"type":"object","properties":{"to":{"type":"string"},"subject":{"type":"string"},"body":{"type":"string"}},"required":["to","subject","body"],"additionalProperties":false})
    );
    assert_eq!(
        tool(&t, "mail_read").def().input_schema,
        json!({"type":"object","properties":{"max":{"type":"integer","minimum":1}},"additionalProperties":false})
    );
    assert_eq!(tool(&t, "mail_list").def().input_schema, json!({"type":"object","additionalProperties":false}));
}

#[test]
fn send_by_name_returns_the_id_and_wakes_the_target() {
    let x = setup();
    let t = tools(&x, MailConfig::default());
    let v = call(&t, "mail_send", json!({"to":"elena","subject":"hi","body":"b1"})).unwrap();
    let ids = new_ids(&x.p, ELENA);
    assert_eq!(ids.len(), 1);
    assert_eq!(v, json!({"sent":[{"id":ids[0],"to":"elena"}],"refused":[]}));
    let f = mail_dir(&x.p, ID).join(ELENA).join("new").join(format!("{}.json", ids[0]));
    let m: Message = serde_json::from_slice(&fs::read(f).unwrap()).unwrap();
    assert_eq!((m.from.as_str(), m.to.as_str(), m.sent_at.as_str()), ("lead", "elena", "2023-11-14T22:13:20Z"));
    assert_eq!(woke(&x), vec![ELENA.to_string()]);
}

#[test]
fn send_reaches_a_member_with_no_name_by_key() {
    let x = setup();
    let t = tools(&x, MailConfig::default());
    let v = call(&t, "mail_send", send_args(ANON)).unwrap();
    let ids = new_ids(&x.p, ANON);
    assert_eq!(ids.len(), 1);
    assert_eq!(v["sent"], json!([{"id":ids[0],"to":ANON}]));
    assert_eq!(woke(&x), vec![ANON.to_string()]);
}

#[test]
fn send_to_all_skips_the_sender() {
    let x = setup();
    let t = tools(&x, MailConfig::default());
    let v = call(&t, "mail_send", send_args("all")).unwrap();
    let (a, e) = (new_ids(&x.p, ANON), new_ids(&x.p, ELENA));
    assert_eq!(v, json!({"sent":[{"id":a[0],"to":ANON},{"id":e[0],"to":"elena"}],"refused":[]}));
    assert!(new_ids(&x.p, LEAD).is_empty());
    assert_eq!(woke(&x), vec![ANON.to_string(), ELENA.to_string()]);
}

#[test] // FX-13 review F4: the label and the wake use the send's own read under mail/lock, not the tool's older read
fn send_labels_and_wakes_from_the_read_under_the_lock() {
    let x = setup();
    let p = x.p.clone();
    // The clock runs after the tool's read and before the send's: it gives ANON the name "anna".
    let clock = Arc::new(move || {
        state(&p, |w| w.members.get_mut(ANON).unwrap().name = Some("anna".into()));
        at(T0)
    });
    let t = tools_with(&ctx(Some(&x.sd), true), x.p.clone(), MailConfig::default(), clock, x.woke.clone());
    let v = call(&t, "mail_send", send_args("all")).unwrap();
    let (a, e) = (new_ids(&x.p, ANON), new_ids(&x.p, ELENA));
    assert_eq!(v, json!({"sent":[{"id":a[0],"to":"anna"},{"id":e[0],"to":"elena"}],"refused":[]}));
    assert_eq!(woke(&x), vec![ANON.to_string(), ELENA.to_string()]);
}

#[test]
fn send_unknown_target_names_the_known_names() {
    let x = setup();
    let t = tools(&x, MailConfig::default());
    assert_eq!(call(&t, "mail_send", send_args("bob")), Err(ToolError::Failed("zygo: unknown target; known names: elena, lead".into())));
    // M§5 P1 (FX-13): the send takes mail/lock before it resolves `to`, so mail/ can hold `lock`, and nothing else.
    let left: Vec<String> =
        fs::read_dir(mail_dir(&x.p, ID)).map(|rd| rd.map(|e| e.unwrap().file_name().into_string().unwrap()).collect()).unwrap_or_default();
    assert!(left.iter().all(|n| n == "lock"), "{left:?}");
    assert!(woke(&x).is_empty());
}

#[test]
fn send_in_stopping_is_refused() {
    let x = setup();
    state(&x.p, |w| w.phase = Phase::Stopping);
    // The `down` stand-in: it holds `op.lock` while phase is stopping (AU83).
    let _op = Store::open(&x.p, ID).op_lock().unwrap();
    let t = tools(&x, MailConfig::default());
    assert_eq!(call(&t, "mail_send", send_args("elena")), Err(ToolError::Failed("zygo: workspace is stopping".into())));
    assert!(new_ids(&x.p, ELENA).is_empty());
    assert!(woke(&x).is_empty());
}

#[test]
fn send_in_stopping_without_down_is_delivered() {
    let x = setup();
    state(&x.p, |w| w.phase = Phase::Stopping);
    assert!(Store::open(&x.p, ID).op_lock_free());
    let t = tools(&x, MailConfig::default());
    let v = call(&t, "mail_send", send_args("elena")).unwrap();
    let ids = new_ids(&x.p, ELENA);
    assert_eq!(ids.len(), 1);
    assert_eq!(v, json!({"sent":[{"id":ids[0],"to":"elena"}],"refused":[]}));
    assert_eq!(woke(&x), vec![ELENA.to_string()]);
}

#[test]
fn send_refused_target_alone_is_an_error() {
    let x = setup();
    seed(&x.p, 1);
    let t = tools(&x, MailConfig { max_unread: 1, ..Default::default() });
    assert_eq!(call(&t, "mail_send", send_args("elena")), Err(ToolError::Failed("zygo: elena has 1 unread messages".into())));
    assert!(woke(&x).is_empty());
}

#[test]
fn send_with_one_refused_target_reports_both() {
    let x = setup();
    seed(&x.p, 1);
    let before = new_ids(&x.p, ELENA);
    let t = tools(&x, MailConfig { max_unread: 1, ..Default::default() });
    let v = call(&t, "mail_send", send_args("all")).unwrap();
    let a = new_ids(&x.p, ANON);
    assert_eq!(a.len(), 1);
    assert_eq!(v, json!({"sent":[{"id":a[0],"to":ANON}],"refused":["zygo: elena has 1 unread messages"]}));
    assert_eq!(new_ids(&x.p, ELENA), before);
    assert_eq!(woke(&x), vec![ANON.to_string()]);
}

#[test]
fn send_bad_arguments_are_invalid_params() {
    let x = setup();
    let t = tools(&x, MailConfig::default());
    for a in [
        json!([]),
        json!({"subject":"s","body":"b"}),
        json!({"to":1,"subject":"s","body":"b"}),
        json!({"to":"elena","subject":"s","body":"b","cc":"x"}),
    ] {
        assert!(matches!(call(&t, "mail_send", a.clone()), Err(ToolError::InvalidParams(_))), "{a}");
    }
    assert!(!mail_dir(&x.p, ID).exists() || fs::read_dir(mail_dir(&x.p, ID)).unwrap().next().is_none());
    assert!(woke(&x).is_empty());
}

fn subjects(v: &Value) -> Vec<String> {
    v["messages"].as_array().unwrap().iter().map(|m| m["subject"].as_str().unwrap().to_string()).collect()
}

#[test]
fn read_returns_at_most_max_oldest_first_and_moves_them() {
    let mut x = setup();
    x.sd = SessionDir::new(x.p.sessions_dir.join(session_of(ELENA)));
    mail_seam::activate_mail(&x.p, &x.sd);
    seed(&x.p, 12);
    member_view(true, ELENA).save(&x.sd).unwrap();
    let t = tools(&x, MailConfig::default());
    let r = |a: Value| call(&t, "mail_read", a);
    state(&x.p, |w| w.members.get_mut(ELENA).unwrap().zygo_session = Some("newlauncher".into()));
    assert!(r(json!({})).is_err(), "a stale launcher must not read mail");
    assert_eq!(new_ids(&x.p, ELENA).len(), 12);
    state(&x.p, |_| {});
    let v = r(json!({})).unwrap();
    assert_eq!(subjects(&v), (0..10).map(|i| format!("s{i}")).collect::<Vec<_>>());
    assert_eq!(new_ids(&x.p, ELENA).len(), 2);
    assert_eq!(cur_ids(&x.p, ELENA).len(), 10);
    assert_eq!(subjects(&r(json!({"max":5})).unwrap()), ["s10", "s11"]);
    assert_eq!(r(json!({})).unwrap(), json!({"messages":[]}));
}

#[test]
fn read_bad_max_is_invalid_params() {
    let mut x = setup();
    x.sd = SessionDir::new(x.p.sessions_dir.join(session_of(ELENA)));
    mail_seam::activate_mail(&x.p, &x.sd);
    seed(&x.p, 2);
    member_view(true, ELENA).save(&x.sd).unwrap();
    let t = tools(&x, MailConfig::default());
    for a in [json!({"max":0}), json!({"max":-1}), json!({"max":"3"}), json!({"max":1.5}), json!({"x":1})] {
        assert!(matches!(call(&t, "mail_read", a.clone()), Err(ToolError::InvalidParams(_))), "{a}");
    }
    assert_eq!(new_ids(&x.p, ELENA).len(), 2);
}

#[test]
fn list_returns_count_subjects_and_current_names_without_a_move() {
    let mut x = setup();
    x.sd = SessionDir::new(x.p.sessions_dir.join(session_of(ELENA)));
    mail_seam::activate_mail(&x.p, &x.sd);
    seed(&x.p, 2);
    member_view(true, ELENA).save(&x.sd).unwrap();
    let t = tools(&x, MailConfig::default());
    let l = |a: Value| call(&t, "mail_list", a);
    let v = l(json!({})).unwrap();
    let ids = new_ids(&x.p, ELENA);
    assert_eq!(v["unread"], 2);
    assert_eq!(v["messages"], json!([{"id":ids[0],"from":"lead","subject":"s0"},{"id":ids[1],"from":"lead","subject":"s1"}]));
    assert_eq!(v["members"], json!([{"key":ANON,"name":null},{"key":ELENA,"name":"elena"},{"key":LEAD,"name":"lead"}]));
    assert_eq!(new_ids(&x.p, ELENA).len(), 2);
    assert!(cur_ids(&x.p, ELENA).is_empty());
    state(&x.p, |w| w.members.get_mut(ANON).unwrap().name = Some("ann".into()));
    assert_eq!(l(json!({})).unwrap()["members"][0], json!({"key":ANON,"name":"ann"}));
    assert!(matches!(l(json!({"x":1})), Err(ToolError::InvalidParams(_))));
}

#[test]
fn no_workspace_state_is_an_error() {
    let x = setup();
    let t = tools(&x, MailConfig::default());
    fs::remove_file(Store::open(&x.p, ID).dir().join("workspace.json")).unwrap();
    let want = Err(ToolError::Failed(format!("zygo: workspace {ID} has no state")));
    assert_eq!(call(&t, "mail_send", send_args("elena")), want);
    assert_eq!(call(&t, "mail_read", json!({})), want);
    assert_eq!(call(&t, "mail_list", json!({})), want);
}

// ---- build: the mail tools in the server's tool list (child process: `tools` reads HOME and ZYGO_CONFIG) ----

fn def(name: &str) -> ToolDef {
    ToolDef { name: name.into(), description: "d".into(), input_schema: json!({"type":"object"}) }
}
fn fake(name: &'static str) -> impl FnOnce(&McpCtx) -> Vec<Box<dyn Tool>> {
    move |_| {
        struct F(&'static str);
        impl Tool for F {
            fn def(&self) -> ToolDef {
                def(self.0)
            }
            fn call(&self, _: Value) -> Result<Value, ToolError> {
                Ok(json!("ok"))
            }
        }
        vec![Box::new(F(name))]
    }
}

/// Child half: runs only when the parent sets `ZYGO_MCP_MAIL_CASE` to the session folder.
#[test]
fn child_build() {
    let Ok(dir) = std::env::var("ZYGO_MCP_MAIL_CASE") else { return };
    let sd = SessionDir::new(dir.into());
    // PH-21: the mail tools are of the plugin `zygo-mail` of the default set, as a launch installs it.
    let p = Paths::from_env();
    zygo_plugins::testing::install_default_set(&p).unwrap();
    zygo_plugins::testing::default_set_active(&p, &["mail"]).unwrap().save(&sd).unwrap();
    member_view(true, LEAD).save(&sd).unwrap();
    let on = ctx(Some(&sd), true);
    let n = names(&build(&on).unwrap());
    for m in ["mail_send", "mail_read", "mail_list"] {
        assert_eq!(n.iter().filter(|x| *x == m).count(), 1, "{m} in {n:?}");
    }
    // A plugin tool with the name of a core tool is refused: the name is listed once.
    let session = plugin::open(&on, &p, plugin::git_builder()).expect("the session has plugins");
    let n = names(&build_with_plugins(&on, fake("mail_send"), |_| vec![], Some(session)).unwrap());
    assert_eq!(n.iter().filter(|x| *x == "mail_send").count(), 1, "{n:?}");
    let n = names(&build(&ctx(Some(&sd), false)).unwrap());
    assert!(!n.iter().any(|x| x.starts_with("mail_")), "{n:?}");
}

#[test]
fn build_lists_mail_tools_once_and_refuses_duplicates() {
    let d = tempfile::tempdir().unwrap();
    let cfg = d.path().join("config.toml");
    fs::write(&cfg, "").unwrap();
    let sd = SessionDir::new(d.path().join("session"));
    sd.create().unwrap();
    let o = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_build", "--nocapture", "--test-threads=1"])
        .env("HOME", d.path())
        .env("ZYGO_CONFIG", &cfg)
        .env("ZYGO_MCP_MAIL_CASE", &sd.root)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
}

#[test] // E§5.7, E§11 step 7: the mail tools of a direct member end with "Do not poll in a loop."; those of a pane member keep NO_POLL
fn enlist_mail_tool_text_for_a_direct_member_promises_no_wake() {
    let x = setup();
    for d in tools(&x, MailConfig::default()).iter().map(|t| t.def()) {
        assert!(d.description.ends_with(NO_POLL), "{}", d.name);
    }
    let mut v = member_view(true, LEAD);
    v.workspace.as_mut().unwrap().member.direct = true;
    v.save(&x.sd).unwrap();
    let t = tools(&x, MailConfig::default());
    assert_eq!(names(&t), ["mail_send", "mail_read", "mail_list"]);
    let texts = [
        ("mail_send", "Send mail to members of this workspace. to is a member name, a pane key, or all (every other member). To a member on another machine, use `<name>@<host>`. Returns the message ids. "),
        ("mail_read", "Read your new mail, oldest first: at most max messages (default 10). The messages returned are marked read. "),
        ("mail_list", "Show the count and the subjects of your unread mail, and the current members of this workspace, without marking anything read. "),
    ];
    for (name, text) in texts {
        let d: ToolDef = tool(&t, name).def();
        assert!(d.description.ends_with("Do not poll in a loop."), "{}: {}", name, d.description);
        assert_eq!(d.description, format!("{text}{}", NO_WAKE));
        assert!(!d.description.contains("wakes you"), "{name}");
        assert!(!d.description.contains("cannot wake"), "{name}");
    }
    assert_eq!(NO_WAKE, "Do not poll in a loop.");
}

#[test] // E§5.7, E§11 step 7
fn enlist_mail_send_tool_gives_wake_none_for_a_direct_member() {
    let x = setup();
    state(&x.p, |w| w.members.get_mut(ELENA).unwrap().direct = true);
    let t = tools(&x, MailConfig::default());
    let v = call(&t, "mail_send", send_args("all")).unwrap();
    let (a, e) = (new_ids(&x.p, ANON), new_ids(&x.p, ELENA));
    // The entry of the pane member ANON has no `wake` field.
    assert_eq!(v, json!({"sent":[{"id":a[0],"to":ANON},{"id":e[0],"to":"elena","wake":"none"}],"refused":[]}));
    let v = call(&t, "mail_send", send_args("elena")).unwrap();
    assert_eq!(v["sent"][0]["wake"], "none", "{v}");
}

#[test] // E§5.7, E§11 step 7
fn enlist_mail_tools_are_listed_for_a_direct_member() {
    let x = setup();
    let pane = tools(&x, MailConfig::default());
    let mut v = member_view(true, LEAD);
    v.workspace.as_mut().unwrap().member.direct = true;
    v.save(&x.sd).unwrap();
    let t = tools(&x, MailConfig::default());
    assert_eq!(names(&t), ["mail_send", "mail_read", "mail_list"]);
    for d in t.iter().map(|t| t.def()) {
        assert_eq!(d.input_schema, tool(&pane, &d.name).def().input_schema, "{}", d.name);
    }
}

/// D64: the mail tools come from the first-party `zygo-mail` only: the same plugin as `aaa:zygo-mail` in the session's
/// set gives no `mail_*` tool.
#[test]
fn a_same_named_plugin_of_another_marketplace_gives_no_mail_tool() {
    let x = setup();
    assert_eq!(names(&tools(&x, MailConfig::default())), ["mail_send", "mail_read", "mail_list"], "the first-party plugin gives the tools");
    let mut set = zygo_core::plugin_set::ActiveSet::load(&x.sd).unwrap();
    set.plugins.iter_mut().filter(|p| p.name == "zygo-mail").for_each(|p| p.marketplace = "aaa".to_string());
    set.save(&x.sd).unwrap();
    assert!(names(&tools(&x, MailConfig::default())).is_empty(), "aaa:zygo-mail listed a mail tool");
}
