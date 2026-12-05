//! CC-6 review round 1 F2: the hook output bytes at the real entry points of `zygo-hooks`, for both clients where the
//! entry point serves both. Each expected literal is the output of the code at 523402a0 (the CC-6 Parent): the comment
//! at each literal names the `json!` at that commit that rendered it, and this file uses only functions that exist at
//! 523402a0, so it runs unchanged there (`serde_json` `preserve_order` is on in this crate's build, so key order is part
//! of the bytes).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_core::hook::{HookInput, HookOutput};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_core::Agent;
use zygo_hooks::trim::{self, TrimOpts};
use zygo_hooks::{pre_compact, prompt, role_guard, session_start, session_text, workspace};
use zygo_workspace::mail::mail_dir;
use zygo_workspace::state::{MemberRecord, Phase, Store};

const CLIENTS: [&str; 2] = ["claude-code", "opencode"];
const ID: &str = "0123456789abcdef";
const KEY: &str = "kaaaaaaaa";
const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";
const S5: Duration = Duration::from_secs(5);
/// The re-inject flag id of the `*-sub.json` fixtures.
const SUB: &str = "a590dc80aeb0c1e6b";

fn agent(id: &str) -> Agent {
    id.parse().unwrap()
}

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/claude-code/hooks/{name}.json"));
    serde_json::from_slice(&fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// `v` parsed for client `id`. The payloads here are in the common (Claude Code) form, which the OpenCode
/// `hook_input` returns unchanged (no `input.tool`).
fn input(id: &str, v: &Value) -> HookInput {
    HookInput::parse(agent(id), &serde_json::to_vec(v).unwrap()).unwrap()
}

fn json_bytes(out: HookOutput) -> String {
    match out {
        HookOutput::Json(_) => out.to_stdout(),
        HookOutput::Text(t) => panic!("text output: {t}"),
        HookOutput::None => panic!("no output"),
    }
}

/// A JSON string literal of `s`, as `serde_json` writes it.
fn q(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

// --- role_guard, prompt, session_start: entry points that take the client from `HookInput::agent`. ---

/// PH-24: the guards `scope` and `trailers` and the hooks `work` and `role-guard` are of the plugin `zygo-work` of the default set:
/// the session's `plugins.json` names its build (`scripts/build-plugins.sh`, in `$ZYGO_PLUGINS_DIR` or
/// `target/plugins`), as a launch writes it; the digest is a hash of the component bytes.
fn work_plugin(sd: &SessionDir) {
    use std::hash::{Hash, Hasher};
    let built = std::env::var_os("ZYGO_PLUGINS_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"));
    let dir = built.join("zygo-work");
    let wasm = std::fs::read(dir.join("zygo/plugin.wasm")).expect("the build of zygo-work: run scripts/build-plugins.sh");
    let mut h = std::collections::hash_map::DefaultHasher::new();
    wasm.hash(&mut h);
    let plugin = zygo_core::plugin_set::ActivePlugin {
        name: "zygo-work".into(),
        marketplace: "zygo-default-set".into(),
        version: "1.0.0".into(),
        digest: format!("{:016x}", h.finish()),
        interface: 1,
        toggle: Some("work_units".into()),
        store_dir: dir,
        config: String::new(),
    };
    zygo_core::plugin_set::ActiveSet { set_id: "default-set".into(), plugins: vec![plugin], toggles: vec!["work_units".into()] }.save(sd).unwrap();
    // The first call of the process loads the set one time, so the precompiled file is in the user's cache before a
    // test calls the plugin, as after a launch (PH§6.2).
    static WARM: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    WARM.get_or_init(|| {
        let git: zygo_plugin_host::GitBuilder = std::sync::Arc::new(|_: &Path| std::process::Command::new(""));
        drop(zygo_plugin_host::session::Session::open(sd, &zygo_core::paths::Paths::from_env(), git));
    });
}

#[test]
fn role_guard_deny_bytes() {
    // 523402a0 `role_guard.rs:28-32`: json!({"hookSpecificOutput": {"hookEventName": "PreToolUse",
    // "permissionDecision": "deny", "permissionDecisionReason": DENY_REASON}}); DENY_REASON at `role_guard.rs:10`.
    let want = r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"zygo: the lead does not edit files. Delegate this change to the zygo-code subagent with the files, the change and how to check it."}}"#;
    // Lead quick-edit design L§6.12: a lead session with a limit of 0, in an execute run (its record file).
    for id in CLIENTS {
        let t = TempDir::new().unwrap();
        let dir = SessionDir::new(t.path().join("s"));
        dir.create().unwrap();
        let view =
            SessionView { agent: agent(id), main_role: "lead".into(), effective_role: Some("lead".into()), lead_edit_lines: 0, ..Default::default() };
        view.save(&dir).unwrap();
        work_plugin(&dir);
        fs::write(dir.root.join("execute-run.json"), r#"{"skill":"execute-work"}"#).unwrap();
        let i = input(id, &json!({"hook_event_name": "PreToolUse", "tool_name": "Edit", "tool_input": {"file_path": "a"}}));
        assert_eq!(json_bytes(role_guard::guard_in(&i, Some(&dir)).unwrap()), want, "{id}");
    }
}

fn reply(_: &str, _: &str) -> anyhow::Result<String> {
    Ok("R".into())
}

#[test]
fn prompt_verb_block_bytes() {
    // 523402a0 `prompt.rs:140-144`: json!({"decision": "block", "reason": format!("zygo: {text}"),
    // "hookSpecificOutput": { "hookEventName": "UserPromptSubmit", "suppressOriginalPrompt": true }}).
    let want = r#"{"decision":"block","reason":"zygo: R","hookSpecificOutput":{"hookEventName":"UserPromptSubmit","suppressOriginalPrompt":true}}"#;
    for id in CLIENTS {
        let mut v = fixture("UserPromptSubmit-main");
        v["prompt"] = json!("/zygo:status");
        // The deadline only bounds the wait for the verb; `reply` returns at once.
        let out = prompt::run_with(&input(id, &v), Some(reply), Duration::from_secs(3600)).unwrap();
        assert_eq!(json_bytes(out), want, "{id}");
    }
}

fn session(id: &str) -> (TempDir, SessionDir, SessionView) {
    let t = TempDir::new().unwrap();
    let d = SessionDir::new(t.path().join("s"));
    d.create().unwrap();
    let v = SessionView { session: "S1".into(), agent: agent(id), main_role: "lead".into(), ..Default::default() };
    v.save(&d).unwrap();
    (t, d, v)
}

#[test]
fn subagent_start_context_bytes() {
    // 523402a0 `session_start.rs:46-47`: json!({"hookSpecificOutput": {"hookEventName": "SubagentStart",
    // "additionalContext": mechanics_with_overrides(dir, &v)}}).
    for id in CLIENTS {
        let (_t, d, v) = session(id);
        let i = input(id, &json!({"hook_event_name": "SubagentStart", "agent_id": "a1", "agent_type": "claude"}));
        let m = session_start::mechanics_with_overrides(&d, &v);
        let want = format!(r#"{{"hookSpecificOutput":{{"hookEventName":"SubagentStart","additionalContext":{}}}}}"#, q(&m));
        assert_eq!(json_bytes(session_start::run_in(&i, &d).unwrap()), want, "{id}");
    }
}

#[test]
fn session_start_context_bytes_and_plain_text() {
    // 523402a0 `session_start.rs:77-84`: Claude Code gets json!({"hookSpecificOutput": {"hookEventName":
    // "SessionStart", "additionalContext": text}}); any other client gets `HookOutput::Text(text)`.
    let (_t, d, v) = session("claude-code");
    let text = session_text::build(&v);
    let want = format!(r#"{{"hookSpecificOutput":{{"hookEventName":"SessionStart","additionalContext":{}}}}}"#, q(&text));
    let i = input("claude-code", &json!({"hook_event_name": "SessionStart", "source": "startup"}));
    assert_eq!(json_bytes(session_start::run_in(&i, &d).unwrap()), want);
    let (_t, d, v) = session("opencode");
    let i = input("opencode", &json!({"input": {"model": {"providerID": "zygo", "id": "lead"}}, "output": {"system": []}}));
    match session_start::run_in(&i, &d).unwrap() {
        HookOutput::Text(t) => assert_eq!(t, session_text::build(&v)),
        _ => panic!("OpenCode gets plain text"),
    }
}

// --- trim: `PostToolUse` context and tool output. ---

/// A session with results on, shape off, threshold 16384, and its usage db opened once.
fn trim_env() -> (TempDir, SessionDir, PathBuf) {
    let t = TempDir::new().unwrap();
    let d = SessionDir::new(t.path().join("s"));
    d.create().unwrap();
    SessionView {
        session: "S1".into(),
        results: true,
        shape: false,
        trim_threshold_bytes: 16384,
        head_lines: 60,
        tail_lines: 20,
        ..Default::default()
    }
    .save(&d)
    .unwrap();
    let db = t.path().join("usage.db");
    drop(zygo_usage::Store::open(&db).unwrap());
    (t, d, db)
}

fn set_flag(d: &SessionDir) {
    let i = HookInput::parse(Agent::DEFAULT, &serde_json::to_vec(&fixture("PreCompact-sub")).unwrap()).unwrap();
    pre_compact::run_with(&i, Some(d)).unwrap();
    assert!(d.reinject().join(SUB).is_file());
}

fn big_bash() -> Value {
    let mut v = fixture("PostToolUse-Bash-sub");
    v["tool_response"]["stdout"] = json!((0..3000).map(|i| format!("line {i}\n")).collect::<String>());
    v
}

fn trim_out(id: &str, d: &SessionDir, db: &Path, v: &Value) -> String {
    json_bytes(trim::trim_in_with(&input(id, v), d, db, &TrimOpts::default()).unwrap())
}

/// The `updatedToolOutput` of `out`, as `serde_json` writes it: the trim view itself is not this node's concern, so the
/// envelope around it is what the literals below pin.
fn updated(out: &str) -> String {
    serde_json::from_str::<Value>(out).unwrap()["hookSpecificOutput"]["updatedToolOutput"].to_string()
}

#[test]
fn trim_context_bytes() {
    // 523402a0 `trim.rs:272`: json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": m}}).
    for id in CLIENTS {
        let (_t, d, db) = trim_env();
        set_flag(&d);
        let m = session_start::mechanics_with_overrides(&d, &SessionView::load(&d).unwrap());
        let want = format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PostToolUse","additionalContext":{}}}}}"#, q(&m));
        assert_eq!(trim_out(id, &d, &db, &fixture("PostToolUse-Read-image-sub")), want, "{id}");
    }
}

#[test]
fn trim_error_with_flag_context_bytes() {
    // Review round 3 F2. 523402a0 `trim.rs:228-238`: `trim_out` fails (a file where the results folder goes, so
    // `Store::put` fails) while the re-inject flag is set: one stderr line, then `with_context(HookOutput::None, m)` =
    // `trim.rs:272`: json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": m}}).
    for id in CLIENTS {
        let (_t, d, db) = trim_env();
        set_flag(&d);
        fs::write(d.results(), b"in the way").unwrap();
        let m = session_start::mechanics_with_overrides(&d, &SessionView::load(&d).unwrap());
        let want = format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PostToolUse","additionalContext":{}}}}}"#, q(&m));
        assert_eq!(trim_out(id, &d, &db, &big_bash()), want, "{id}");
        assert!(!d.reinject().join(SUB).exists(), "{id}");
    }
}

#[test]
fn trim_tool_output_bytes() {
    // 523402a0 `trim.rs:327-330`: json!({"hookSpecificOutput": {"hookEventName": "PostToolUse",
    // "updatedToolOutput": updated}}).
    for id in CLIENTS {
        let (_t, d, db) = trim_env();
        let out = trim_out(id, &d, &db, &big_bash());
        let want = format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PostToolUse","updatedToolOutput":{}}}}}"#, updated(&out));
        assert_eq!(out, want, "{id}");
    }
}

#[test]
fn trim_tool_output_with_context_bytes() {
    // 523402a0 `trim.rs:327-330` then `trim.rs:268-270`: `additionalContext` = m added after `updatedToolOutput`.
    for id in CLIENTS {
        let (_t, d, db) = trim_env();
        set_flag(&d);
        let m = session_start::mechanics_with_overrides(&d, &SessionView::load(&d).unwrap());
        let out = trim_out(id, &d, &db, &big_bash());
        let want = format!(
            r#"{{"hookSpecificOutput":{{"hookEventName":"PostToolUse","updatedToolOutput":{},"additionalContext":{}}}}}"#,
            updated(&out),
            q(&m)
        );
        assert_eq!(out, want, "{id}");
    }
}

// --- workspace: entry points that take the client from the session view. ---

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

/// A workspace member session of client `id` (the session view marker), with mail on.
struct Ws {
    t: TempDir,
    paths: Paths,
    dir: SessionDir,
}

fn member(id: &str) -> Ws {
    let t = TempDir::new().unwrap();
    let paths = paths(t.path());
    let dir = SessionDir::new(paths.sessions_dir.join(SID));
    dir.create().unwrap();
    let ws = ViewWorkspace { member: Member { ws_id: ID.into(), pane: KEY.into(), ..Default::default() }, ..Default::default() };
    SessionView { session: SID.into(), agent: agent(id), main_role: "lead".into(), workspace: Some(ws), mail: true, ..Default::default() }
        .save(&dir)
        .unwrap();
    Ws { t, paths, dir }
}

fn ws(w: &Ws, event: &str, payload: &Value) -> Option<String> {
    let sd = Some(w.dir.root.clone().into_os_string());
    let zygo = w.t.path().join("no-zygo");
    workspace::run(event, &serde_json::to_vec(payload).unwrap(), &w.paths, &|k| if k == "ZYGO_SESSION_DIR" { sd.clone() } else { None }, &zygo)
        .unwrap()
}

fn state(w: &Ws, id: &str, phase: Phase) -> Store {
    let store = Store::open(&w.paths, ID);
    let root = w.t.path().to_path_buf();
    let rec = MemberRecord::new(agent(id));
    store
        .update(S5, &mut |s| {
            s.name = "app".into();
            s.tmux_session = "zygo-app".into();
            s.common_dir = root.join("app/.git");
            s.main_root = root.join("app");
            s.loadout = "solo".into();
            s.phase = phase;
            s.members = [(KEY.to_string(), rec.clone())].into();
            Ok(())
        })
        .unwrap();
    store
}

fn put_new(w: &Ws, n: usize) {
    let new = mail_dir(&w.paths, ID).join(KEY).join("new");
    fs::create_dir_all(&new).unwrap();
    for i in 0..n {
        fs::write(new.join(format!("01J{i:023}.json")), "{}").unwrap();
    }
}

#[test]
fn workspace_deny_bytes() {
    // 523402a0 `workspace.rs:459-462` `deny_json`: json!({"hookSpecificOutput": {"hookEventName": "PreToolUse",
    // "permissionDecision": "deny", "permissionDecisionReason": reason}}); DRAINING at `workspace.rs:45`.
    let want = r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"zygo: workspace is draining for down; finish your turn"}}"#;
    for id in CLIENTS {
        let w = member(id);
        let store = state(&w, id, Phase::Draining);
        let _op = store.op_lock().unwrap();
        assert_eq!(ws(&w, "pre-tool", &fixture("PreToolUse-Agent-main")).as_deref(), Some(want), "{id}");
    }
}

#[test]
fn workspace_stopping_block_bytes() {
    // 523402a0 `workspace.rs:329`: json!({"decision": "block", "reason": STOPPING}); STOPPING at `workspace.rs:47`.
    // OpenCode: no block (AU86), as at `workspace.rs:325`.
    let w = member("claude-code");
    let store = state(&w, "claude-code", Phase::Stopping);
    let _op = store.op_lock().unwrap();
    let mut p = fixture("UserPromptSubmit-main");
    p["prompt"] = json!("hello");
    assert_eq!(ws(&w, "prompt", &p).as_deref(), Some(r#"{"decision":"block","reason":"zygo: workspace is stopping"}"#));
    let o = member("opencode");
    let st = state(&o, "opencode", Phase::Stopping);
    let _op2 = st.op_lock().unwrap();
    assert_eq!(ws(&o, "prompt", &json!({"sessionID": "ses_A", "cwd": "/repo"})), None);
}

#[test]
fn workspace_prompt_delivery_line_bytes() {
    // 523402a0 `workspace.rs:337-342`: json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit",
    // "additionalContext": line}}) with line = `mail::delivery_line(2)`. OpenCode: no output (ML-10 D3).
    let w = member("claude-code");
    put_new(&w, 2);
    let mut p = fixture("UserPromptSubmit-main");
    p["prompt"] = json!("hello");
    assert_eq!(
        ws(&w, "prompt", &p).as_deref(),
        Some(r#"{"hookSpecificOutput":{"hookEventName":"UserPromptSubmit","additionalContext":"zygo: 2 new messages; read them with mail_read"}}"#)
    );
    let o = member("opencode");
    put_new(&o, 2);
    assert_eq!(ws(&o, "prompt", &json!({"sessionID": "ses_A", "cwd": "/repo"})), None);
}

#[test]
fn workspace_mail_stop_block_bytes() {
    // 523402a0 `workspace.rs:356` calls `mail::stop_block(n)` = `mail.rs:120`: json!({"decision": "block",
    // "reason": delivery_line(n)}).
    let w = member("claude-code");
    put_new(&w, 2);
    assert_eq!(
        ws(&w, "stop", &fixture("Stop-main")).as_deref(),
        Some(r#"{"decision":"block","reason":"zygo: 2 new messages; read them with mail_read"}"#)
    );
}

#[test]
fn member_session_start_bytes_and_plain_text() {
    // Review round 2 F1. Claude Code (523402a0 `workspace.rs:767-773`; now the `SessionText::StartHook` arm at the end of
    // `workspace::session_start_with_sync`): the bytes of `HookOutput::Json(json!({"hookSpecificOutput":
    // {"hookEventName": "SessionStart", "additionalContext": output}})).to_stdout()` are written to `out`, and
    // `session_start::run_member` returns `HookOutput::None`; `output` is the session text, then the M§7.2 delivery
    // line (two messages in `new/`, no workspace state). OpenCode (523402a0 `:787`; now the `SessionText::PerRequest`
    // arm): `Ok(Some(output))`, which `run_member` returns as `HookOutput::Text(output)` (its last `match`). Since phase
    // 3 FX-33 the OpenCode `output` holds no delivery line (the `line` of `session_start_with_sync` is `None` for
    // `PerRequest`): the plugin's `message` event gives it, so the plain text is the session text alone.
    let w = member("claude-code");
    put_new(&w, 2);
    let text = format!("{}\n\nzygo: 2 new messages; read them with mail_read", session_text::build(&SessionView::load(&w.dir).unwrap()));
    let want = format!(r#"{{"hookSpecificOutput":{{"hookEventName":"SessionStart","additionalContext":{}}}}}"#, q(&text));
    let mut out = Vec::new();
    let i = input("claude-code", &fixture("SessionStart-main"));
    let zygo = w.t.path().join("no-zygo");
    assert!(matches!(session_start::run_member(&i, &w.dir, &w.paths, &zygo, &mut out).unwrap(), HookOutput::None));
    assert_eq!(String::from_utf8(out).unwrap(), want);
    let o = member("opencode");
    put_new(&o, 2);
    let text = session_text::build(&SessionView::load(&o.dir).unwrap());
    let i = input("opencode", &json!({"input": {"model": {"providerID": "zygo", "id": "lead"}}, "output": {"system": []}}));
    let mut out = Vec::new();
    match session_start::run_member(&i, &o.dir, &o.paths, &o.t.path().join("no-zygo"), &mut out).unwrap() {
        HookOutput::Text(t) => assert_eq!(t, text),
        _ => panic!("OpenCode gets plain text"),
    }
    assert!(out.is_empty());
}

// --- zygo-work guards and work hook (`guards::print`, `hooks::deny`), in this crate's build (`preserve_order`). ---

mod work {
    use std::path::{Path, PathBuf};

    use serde_json::{json, Value};
    use tempfile::TempDir;
    use zygo_config::{LoadContext, Merged};
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::SessionView;
    use zygo_work::hooks::{self, HookCtx};
    use zygo_work::log::{self, Begin, Kind, LogLine};
    use zygo_work::{guards, WorkItem};

    use super::{fixture, input, json_bytes, paths, q, work_plugin, CLIENTS, SUB};

    /// The `SubagentStop-zygo-code-sub.json` agent id.
    const ZSUB: &str = "a9dd8e7caa16a9e70";
    const OUTPUT: &str = "zygo: do not shorten output with `| head`/`| tail`; zygo stores large results and gives you `result_search`.";
    const CLAIMS_NOTIFY: &str = "zygo: this subagent did not run its acceptance check after its last edit (`beads:bd-a1b2`).";
    const CLAIMS_ENFORCE: &str = "zygo: run the acceptance check `cargo test -p demo` alone, in the repository you changed, after your last edit, and quote its output in your report; say so if it fails.";

    struct Env {
        t: TempDir,
        sd: SessionDir,
        repo: PathBuf,
    }

    fn env() -> Env {
        let t = TempDir::new().unwrap();
        let sd = SessionDir::new(t.path().join("sessions").join("S1"));
        sd.create().unwrap();
        SessionView { session: "S1".into(), main_role: "lead".into(), work_units: true, results: true, ..Default::default() }.save(&sd).unwrap();
        work_plugin(&sd);
        let repo = t.path().join("repo");
        for d in [".git", "src"] {
            std::fs::create_dir_all(repo.join(d)).unwrap();
        }
        Env { t, sd, repo }
    }

    fn merged(dir: &Path, user: &str) -> Merged {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("config.toml"), user).unwrap();
        zygo_config::load(&LoadContext { paths: paths(dir), repo: None, team: None }).unwrap()
    }

    fn no_item(_: &Path, _: &Merged) -> Option<WorkItem> {
        None
    }

    fn quiet(_: &str) {}

    /// The guard hook (`guard`) or the work hook of client `id` on `v`, with the user config `user`.
    fn run(e: &Env, id: &str, user: &str, v: &Value, guard: bool, cli_event: Option<&str>) -> String {
        let cfg_dir = e.t.path().join("cfg");
        let user = user.to_string();
        let config = move |_: &Path| Some(merged(&cfg_dir, &user));
        let ctx = HookCtx {
            session_dir: &e.sd,
            session: "S1".into(),
            usage_db: e.t.path().join("usage.db"),
            now: 1000,
            config: &config,
            item: &no_item,
            warn: &quiet,
            temp_roots: vec![],
        };
        let mut i = input(id, v);
        i.cli_event = cli_event.map(String::from);
        json_bytes(if guard { guards::run_with(&i, &ctx) } else { hooks::run_with(&i, &ctx) }.unwrap())
    }

    fn tail_bash(e: &Env) -> Value {
        let mut v = fixture("PreToolUse-Bash-sub");
        v["agent_id"] = json!(SUB);
        v["agent_type"] = json!("zygo-code");
        v["tool_name"] = json!("Bash");
        v["tool_input"] = json!({"command": "cargo test 2>&1 | tail -n 20"});
        v["cwd"] = json!(e.repo);
        v
    }

    #[test]
    fn guard_deny_and_context_bytes() {
        // 523402a0 `guards.rs:154`: json!({"hookSpecificOutput": {"hookEventName": hook_event, "permissionDecision":
        // "deny", "permissionDecisionReason": t}}); `guards.rs:155`: json!({"hookSpecificOutput": {"hookEventName":
        // hook_event, "additionalContext": t}}); hook_event = "PreToolUse" (`guards.rs:119`).
        let deny = format!(
            r#"{{"hookSpecificOutput":{{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":{}}}}}"#,
            q(OUTPUT)
        );
        let context = format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PreToolUse","additionalContext":{}}}}}"#, q(OUTPUT));
        for id in CLIENTS {
            for (level, want) in [("enforce", &deny), ("notify", &context)] {
                let e = env();
                let out = run(&e, id, &format!("[guards]\noutput = \"{level}\"\n"), &tail_bash(&e), true, None);
                assert_eq!(&out, want, "{id} {level}");
            }
        }
    }

    /// An open unit of `ZSUB` with the check `cargo test -p demo` and no check run; the `SubagentStop` input of `ZSUB`.
    fn claims_stop(e: &Env) -> Value {
        let wd = e.sd.work();
        log::append(&wd, ZSUB, &LogLine { n: 0, ts: 1000, kind: Kind::Begin { unit: "beads:bd-a1b2".into(), round: 1 } }).unwrap();
        let b = Begin {
            unit: "beads:bd-a1b2".into(),
            round: 1,
            check: "cargo test -p demo".into(),
            files: vec![],
            began_at: 1000,
            offset: 0,
            session: "S1".into(),
            agent_type: Some("zygo-code".into()),
            stopped_at: None,
            edit_root: None,
        };
        std::fs::write(log::begin_path(&wd, ZSUB), serde_json::to_vec(&b).unwrap()).unwrap();
        let mut stop = fixture("SubagentStop-zygo-code-sub");
        stop["cwd"] = json!(e.repo);
        stop
    }

    #[test]
    fn claims_block_bytes() {
        // 523402a0 `guards.rs:153`: json!({"decision": "block", "reason": t}) on "SubagentStop" (`guards.rs:1204`).
        let want = format!(r#"{{"decision":"block","reason":{}}}"#, q(CLAIMS_ENFORCE));
        for id in CLIENTS {
            let e = env();
            let stop = claims_stop(&e);
            assert_eq!(run(&e, id, "[guards]\nclaims = \"enforce\"\n", &stop, false, None), want, "{id}");
        }
    }

    #[test]
    fn claims_notify_context_bytes() {
        // Review round 3 F1. 523402a0 `guards.rs:1197` (`Level::Notify` text) then `guards.rs:1204` `print(..,
        // "SubagentStop")` = `guards.rs:155`: json!({"hookSpecificOutput": {"hookEventName": hook_event,
        // "additionalContext": t}}) with hook_event = "SubagentStop".
        let want = format!(r#"{{"hookSpecificOutput":{{"hookEventName":"SubagentStop","additionalContext":{}}}}}"#, q(CLAIMS_NOTIFY));
        for id in CLIENTS {
            let e = env();
            let stop = claims_stop(&e);
            assert_eq!(run(&e, id, "[guards]\nclaims = \"notify\"\n", &stop, false, None), want, "{id}");
        }
    }

    #[test]
    fn verdict_deny_bytes() {
        // 523402a0 `hooks.rs:170-172` `deny`: json!({"hookSpecificOutput": {"hookEventName": "PreToolUse",
        // "permissionDecision": "deny", "permissionDecisionReason": reason}}); VERDICT_LEAD_ONLY at `hooks.rs:164`.
        let want = r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"zygo: work_verdict is for the lead only. Report your result to the lead; the lead records the verdict."}}"#;
        for id in CLIENTS {
            let e = env();
            let mut v = fixture("PreToolUse-Bash-sub");
            v["tool_name"] = json!("mcp__zygo__work_verdict");
            v["tool_input"] = json!({"unit": "beads:bd-a1b2", "round": 1, "verdict": "keep"});
            assert_eq!(run(&e, id, "", &v, false, Some("verdict")), want, "{id}");
        }
    }
}
