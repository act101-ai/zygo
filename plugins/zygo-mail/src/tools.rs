//! The MCP tools `mail_send`, `mail_read` and `mail_list` (M§8, M§8a item 2, M§9). A reply is the compact JSON
//! text of today's reply object (D49). An argument error is `Invalid params: <text>`: the core gives `<text>` as
//! invalid params, as today.

use std::path::Path;

use serde_json::{json, Map, Value};

use crate::store::{self, Paths};
use crate::sync::cli::{self, Route};
use crate::{mail, Host, Member};

/// The last sentence of each mail tool description (M§8a item 2).
pub const NO_POLL: &str = "Do not poll; zygo wakes you when mail arrives.";
/// The last sentence for a direct member (E§5.7), in place of [`NO_POLL`].
pub const NO_WAKE: &str = "Do not poll in a loop.";
/// The marker of an argument error.
pub const INVALID: &str = "Invalid params: ";
/// The `max` of `mail_read` when the call gives none.
const READ_DEFAULT: usize = 10;
/// The error of `mail_send` while the workspace stops (M§9, AU86).
const STOPPING: &str = "zygo: workspace is stopping";

/// One tool definition.
pub struct Def {
    pub name: &'static str,
    pub description: String,
    pub input_schema: &'static str,
}

const SEND_TEXT: &str = "Send mail to members of this workspace. to is a member name, a pane key, or all (every other member). To a member on another machine, use `<name>@<host>`. Returns the message ids. ";
const READ_TEXT: &str = "Read your new mail, oldest first: at most max messages (default 10). The messages returned are marked read. ";
const LIST_TEXT: &str =
    "Show the count and the subjects of your unread mail, and the current members of this workspace, without marking anything read. ";
const SEND_SCHEMA: &str = r#"{"type":"object","properties":{"to":{"type":"string"},"subject":{"type":"string"},"body":{"type":"string"}},"required":["to","subject","body"],"additionalProperties":false}"#;
const READ_SCHEMA: &str = r#"{"type":"object","properties":{"max":{"type":"integer","minimum":1}},"additionalProperties":false}"#;
const LIST_SCHEMA: &str = r#"{"type":"object","additionalProperties":false}"#;

/// The three definitions; `direct` changes only the end of each description.
pub fn defs(direct: bool) -> Vec<Def> {
    let end = if direct { NO_WAKE } else { NO_POLL };
    [("mail_send", SEND_TEXT, SEND_SCHEMA), ("mail_read", READ_TEXT, READ_SCHEMA), ("mail_list", LIST_TEXT, LIST_SCHEMA)]
        .into_iter()
        .map(|(name, text, input_schema)| Def { name, description: format!("{text}{end}"), input_schema })
        .collect()
}

/// The tools of the member of the session: none outside a workspace member with mail on (A1, AU58).
pub fn list(host: &dyn Host) -> Vec<Def> {
    match host.member() {
        Some(m) if m.mail => defs(m.direct),
        _ => Vec::new(),
    }
}

fn invalid(text: impl std::fmt::Display) -> String {
    format!("{INVALID}{text}")
}

/// The argument object; a key outside `keys` is an argument error naming it (A6).
fn object(args: &Value, keys: &[&str]) -> Result<Map<String, Value>, String> {
    let Some(obj) = args.as_object() else { return Err(invalid("arguments must be an object")) };
    if let Some(k) = obj.keys().find(|k| !keys.contains(&k.as_str())) {
        return Err(invalid(format!("unknown key `{k}`")));
    }
    Ok(obj.clone())
}

fn string<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    match obj.get(key) {
        Some(Value::String(s)) => Ok(s),
        Some(_) => Err(invalid(format!("{key} must be a string"))),
        None => Err(invalid(format!("{key} is required"))),
    }
}

/// `workspace.json` of the member's workspace (A3), with the error texts of the core.
fn workspace(p: &Paths<'_>) -> Result<store::Workspace, String> {
    match p.read_workspace() {
        Ok(Some(ws)) => Ok(ws),
        Ok(None) => Err(format!("zygo: workspace {} has no state", p.id)),
        Err(e) => Err(format!("zygo: workspace {}: {e}", p.id)),
    }
}

/// The call of the tool `name` with the JSON text `args`: the reply text, or the error text. `cache` is the root of
/// the workspace caches (mail sync).
pub fn call(host: &dyn Host, root: &Path, cache: &Path, name: &str, args: &str) -> Result<String, String> {
    let Some(m) = host.member().filter(|m| m.mail) else { return Err(format!("zygo-mail: {name}: not a workspace member with mail on")) };
    let args: Value = serde_json::from_str(args).map_err(|_| invalid("arguments must be an object"))?;
    let p = Paths { root, id: &m.workspace };
    let sp = crate::sync::core::Paths { workspaces: root.to_path_buf(), cache: cache.to_path_buf() };
    let v = match name {
        "mail_send" => send(host, &p, &sp, &m, &args)?,
        "mail_read" => read(host, &p, &m, &args)?,
        "mail_list" => list_tool(host, &p, &sp, &m, &args)?,
        _ => return Err(format!("zygo-mail has no tool {name}")),
    };
    Ok(v.to_string())
}

fn send(host: &dyn Host, p: &Paths<'_>, sp: &crate::sync::core::Paths, m: &Member, args: &Value) -> Result<Value, String> {
    let obj = object(args, &["to", "subject", "body"])?;
    let (to, subject, body) = (string(&obj, "to")?, string(&obj, "subject")?, string(&obj, "body")?);
    let ws = workspace(p)?;
    // AU86 with AU83: stopping blocks only while `down` holds `op.lock`.
    if ws.phase == "stopping" && !mail::op_lock_free(host, p) {
        return Err(STOPPING.to_string());
    }
    // S§7.2: a `to` with `@` resolves against the host in force; a remote address goes into the outbox, then the sync
    // child starts with no gap (S§8.1 row 1).
    let mut to = to.to_string();
    if to.split_once('@').is_some_and(|(_, host)| host.starts_with("ws:")) {
        return mail::peer_send(host, p, Some(&m.pane), &to, subject, body);
    }
    if to.contains('@') {
        {
            let (_lock, _) = mail::checked_mail(host, p, Some(&m.pane)).map_err(|e| e.to_string())?;
        }
        match cli::route(sp, &ws, Some(&m.pane), &to, subject, body, "mail_send")? {
            Route::Sent { id, to } => return Ok(json!({"sent": [{"id": id, "to": to}], "refused": []})),
            Route::Local(n) => to = n,
        }
    }
    let now = host.now_ms();
    let report = mail::send(host, p, Some(&m.pane), &to, subject, body, now).map_err(|e| e.to_string())?;
    let refused: Vec<String> = report.refused.iter().map(|(_, e)| e.to_string()).collect();
    if report.sent.is_empty() && !refused.is_empty() {
        return Err(refused.join("\n"));
    }
    // The labels and the wake use the state the send read under `mail/lock` (M§5 P1). E§5.7: a direct member has no
    // pane, so zygo cannot wake it: its entry says `"wake": "none"`.
    let direct = |key: &str| report.workspace.members.get(key).is_some_and(|r| r.direct);
    let sent: Vec<Value> = report
        .sent
        .iter()
        .map(|s| if direct(&s.key) { json!({"id": s.id, "to": s.label, "wake": "none"}) } else { json!({"id": s.id, "to": s.label}) })
        .collect();
    let keys: Vec<String> = report.sent.iter().map(|s| s.key.clone()).collect();
    if !keys.is_empty() {
        host.wake(p.id, &keys);
    }
    Ok(json!({"sent": sent, "refused": refused}))
}

fn read(host: &dyn Host, p: &Paths<'_>, m: &Member, args: &Value) -> Result<Value, String> {
    let obj = object(args, &["max"])?;
    let max = match obj.get("max") {
        None => READ_DEFAULT,
        Some(v) => match v.as_u64() {
            Some(n) if n >= 1 => usize::try_from(n).unwrap_or(usize::MAX),
            _ => return Err(invalid("max must be an integer of at least 1")),
        },
    };
    workspace(p)?;
    let _ = mail::peer_intake(host, p);
    let msgs = mail::read(host, p, &m.pane, max).map_err(|e| e.to_string())?;
    Ok(json!({"messages": msgs}))
}

fn list_tool(host: &dyn Host, p: &Paths<'_>, sp: &crate::sync::core::Paths, m: &Member, args: &Value) -> Result<Value, String> {
    object(args, &[])?;
    workspace(p)?;
    let _ = mail::peer_intake(host, p);
    let (_lock, ws) = mail::checked_mail(host, p, Some(&m.pane)).map_err(|e| e.to_string())?;
    let dir = p.mail_dir();
    let unread = store::unread(&dir, &m.pane).map_err(|e| e.to_string())?;
    let messages: Vec<Value> = store::list(&dir, &m.pane)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|s| json!({"id": s.id, "from": s.from, "subject": s.subject}))
        .collect();
    let members: Vec<Value> = mail::members(&ws).into_iter().map(|t| json!({"key": t.key, "name": t.name})).collect();
    drop(_lock);
    // S§10.4: the remote addresses of the member cache.
    let remote = cli::remote_addresses(sp, &ws);
    let peers = host
        .peer_command(&["mail".into(), "peer-list".into(), "--ws-id".into(), p.id.into()], 500)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(Value::is_array)
        .unwrap_or_else(|| json!([]));
    Ok(json!({"unread": unread, "messages": messages, "members": members, "remote": remote, "peers": peers}))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::time::Duration;

    use super::*;
    use crate::sync::sys::{Builder, Output, Secret};

    const ID: &str = "0123456789abcdef";
    const LEAD: &str = "klead2222";
    const ELENA: &str = "kelena222";

    struct Fake {
        member: Option<Member>,
        woke: RefCell<Vec<Vec<String>>>,
        max: u32,
    }

    impl Host for Fake {
        fn now_ms(&self) -> u64 {
            1_700_000_000_000
        }
        fn random80(&self) -> u128 {
            7
        }
        fn lock(&self, _: &str, _: bool, _: u32) -> Result<Option<crate::Held>, String> {
            Ok(Some(Box::new(())))
        }
        fn max_unread(&self) -> u32 {
            self.max
        }
        fn wake(&self, _: &str, keys: &[String]) {
            self.woke.borrow_mut().push(keys.to_vec());
        }
        fn wake_own(&self, _: &Paths<'_>, _: &store::Workspace, _: &str, _: crate::wake::Own, _: Option<u32>) -> crate::wake::Outcome {
            crate::wake::Outcome::NotLive
        }
        fn member(&self) -> Option<Member> {
            self.member.clone()
        }
    }

    /// The mail sync host calls of these tests: no `[mail]` section, so sync is off; nothing else is called.
    struct NoSync;

    impl crate::sync::sys::Sys for NoSync {
        fn git(&self, _: Builder, _: Option<&Path>, _: &[&str], _: &[(&str, &str)], _: Duration) -> Result<Output, String> {
            Err("no git in these tests".into())
        }
        fn now(&self) -> std::time::SystemTime {
            std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
        }
        fn lock(&self, _: &Path, _: bool, _: u32) -> Result<Option<crate::sync::sys::Held>, String> {
            Ok(Some(Box::new(())))
        }
        fn file_id(&self, _: &Path) -> Option<(u64, u64)> {
            None
        }
        fn secrets(&self, _: &str, _: &Path) -> Secret {
            Secret::Clear
        }
        fn spawn_sync(&self, _: &str) -> Result<(), String> {
            Err("no child in these tests".into())
        }
        fn wake(&self, _: &str, _: &[String]) {}
        fn mail_section(&self) -> Result<Option<String>, String> {
            Ok(None)
        }
        fn host_path(&self, p: &Path) -> std::path::PathBuf {
            p.to_path_buf()
        }
    }

    fn setup(direct: bool) -> (tempfile_dir::Dir, Fake) {
        crate::sync::sys::install(std::rc::Rc::new(NoSync));
        let d = tempfile_dir::Dir::new();
        std::fs::create_dir_all(d.0.join(ID)).unwrap();
        let ws = format!(
            r#"{{"version":1,"id":"{ID}","name":"app","tmux_session":"zygo-app","phase":"up","members":{{"{LEAD}":{{"name":"lead"}},"{ELENA}":{{"name":"elena","direct":{direct}}}}}}}"#
        );
        std::fs::write(d.0.join(ID).join("workspace.json"), ws).unwrap();
        let m = Member { workspace: ID.into(), pane: LEAD.into(), direct: false, mail: true };
        (d, Fake { member: Some(m), woke: RefCell::new(Vec::new()), max: 500 })
    }

    /// A temporary folder, removed on drop (no dev dependency).
    mod tempfile_dir {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new() -> Dir {
                use std::sync::atomic::{AtomicUsize, Ordering};
                static N: AtomicUsize = AtomicUsize::new(0);
                let p = std::env::temp_dir().join(format!("zygo-mail-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn list_follows_the_member_facts() {
        let (_d, mut h) = setup(false);
        let names: Vec<&str> = list(&h).iter().map(|d| d.name).collect();
        assert_eq!(names, ["mail_send", "mail_read", "mail_list"]);
        assert!(list(&h).iter().all(|d| d.description.ends_with(NO_POLL)));
        h.member.as_mut().unwrap().direct = true;
        assert!(list(&h).iter().all(|d| d.description.ends_with(NO_WAKE)));
        h.member.as_mut().unwrap().mail = false;
        assert!(list(&h).is_empty());
        h.member = None;
        assert!(list(&h).is_empty());
    }

    #[test]
    fn send_then_list_then_read() {
        let (d, h) = setup(true);
        let r = call(&h, &d.0, &d.0.join("cache"), "mail_send", r#"{"to":"elena","subject":"hi","body":"b1"}"#).unwrap();
        let v: Value = serde_json::from_str(&r).unwrap();
        let id = v["sent"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(r, format!(r#"{{"sent":[{{"id":"{id}","to":"elena","wake":"none"}}],"refused":[]}}"#));
        assert_eq!(*h.woke.borrow(), vec![vec![ELENA.to_string()]]);
        let f = d.0.join(ID).join("mail").join(ELENA).join("new").join(format!("{id}.json"));
        let text = std::fs::read_to_string(f).unwrap();
        assert!(text.starts_with(&format!(r#"{{"version":1,"id":"{id}","from":"lead","to":"elena","sent_at":"2023-11-14T22:13:20Z""#)), "{text}");
        let mut e = h;
        e.member.as_mut().unwrap().pane = ELENA.into();
        let l: Value = serde_json::from_str(&call(&e, &d.0, &d.0.join("cache"), "mail_list", "{}").unwrap()).unwrap();
        assert_eq!(l["unread"], 1);
        assert_eq!(l["members"], json!([{"key":ELENA,"name":"elena"},{"key":LEAD,"name":"lead"}]));
        assert_eq!(l["remote"], json!([]));
        let m: Value = serde_json::from_str(&call(&e, &d.0, &d.0.join("cache"), "mail_read", "{}").unwrap()).unwrap();
        assert_eq!(m["messages"][0]["subject"], "hi");
        assert_eq!(call(&e, &d.0, &d.0.join("cache"), "mail_read", "{}").unwrap(), r#"{"messages":[]}"#);
    }

    #[test]
    fn errors_keep_the_core_texts() {
        let (d, h) = setup(false);
        assert_eq!(
            call(&h, &d.0, &d.0.join("cache"), "mail_send", r#"{"to":"bob","subject":"s","body":"b"}"#),
            Err("zygo: unknown target; known names: elena, lead".into())
        );
        assert_eq!(call(&h, &d.0, &d.0.join("cache"), "mail_send", r#"{"subject":"s","body":"b"}"#), Err("Invalid params: to is required".into()));
        assert_eq!(
            call(&h, &d.0, &d.0.join("cache"), "mail_read", r#"{"max":0}"#),
            Err("Invalid params: max must be an integer of at least 1".into())
        );
        assert_eq!(call(&h, &d.0, &d.0.join("cache"), "mail_list", r#"{"x":1}"#), Err("Invalid params: unknown key `x`".into()));
        std::fs::remove_file(d.0.join(ID).join("workspace.json")).unwrap();
        assert_eq!(call(&h, &d.0, &d.0.join("cache"), "mail_list", "{}"), Err(format!("zygo: workspace {ID} has no state")));
    }

    #[test]
    fn full_maildir_is_refused() {
        let (d, mut h) = setup(false);
        h.max = 1;
        call(&h, &d.0, &d.0.join("cache"), "mail_send", r#"{"to":"elena","subject":"s","body":"b"}"#).unwrap();
        assert_eq!(
            call(&h, &d.0, &d.0.join("cache"), "mail_send", r#"{"to":"elena","subject":"s","body":"b"}"#),
            Err("zygo: elena has 1 unread messages".into())
        );
        assert_eq!(crate::max_unread_of(Some("keep = \"30d\"\nmax_unread = 7\n")), 7);
        assert_eq!(crate::max_unread_of(None), 500);
    }
}
