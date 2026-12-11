//! The execute run (L§6.12, SL-D10): the typed `execute-work` prompt starts it, `/clear` ends it, `compact` keeps it,
//! and the record holds the graph of the run.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tempfile::TempDir;
use zygo_core::hook::HookInput;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_work::run;

fn view() -> SessionView {
    SessionView {
        session: "sess-1".into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        effective_role: Some("lead".into()),
        ..Default::default()
    }
}

/// A session directory `<parent>/<name>` that holds `view`, in no execute run.
fn idle_session(parent: &Path, name: &str, view: &SessionView) -> SessionDir {
    let dir = SessionDir::new(parent.join(name));
    dir.create().unwrap();
    view.save(&dir).unwrap();
    dir
}

/// A temporary directory with the repository `w` and a session `s` in an execute run.
struct Fx {
    t: TempDir,
    w: PathBuf,
    dir: SessionDir,
}

fn fx() -> Fx {
    let t = TempDir::new().unwrap();
    let w = t.path().join("w");
    fs::create_dir(&w).unwrap();
    let out = Command::new("git").arg("-C").arg(&w).args(["init", "-q", "-b", "main"]).output().unwrap();
    assert!(out.status.success());
    let dir = idle_session(t.path(), "s", &view());
    run::start_run(&dir.root, "act101:execute-work", None).unwrap();
    Fx { t, w, dir }
}

fn input_of(v: &Value) -> HookInput {
    HookInput::parse("claude-code".parse::<Agent>().unwrap(), &serde_json::to_vec(v).unwrap()).unwrap()
}

fn in_run(dir: &SessionDir) -> bool {
    run::in_run(&dir.root)
}

fn text_of(p: &Path) -> String {
    p.to_str().unwrap().to_string()
}

/// A Claude Code `SessionStart` input of the main loop (`sub` false) or of a subagent.
fn start(cwd: &Path, source: &str, sub: bool) -> Value {
    let mut v = json!({
        "session_id": "00000000-0000-4000-8000-000000000001",
        "cwd": text_of(cwd),
        "hook_event_name": "SessionStart",
        "source": source
    });
    if sub {
        v["agent_id"] = json!("a590dc80aeb0c1e6b");
        v["agent_type"] = json!("claude");
    }
    v
}

fn start_out(dir: &SessionDir, v: &Value) -> String {
    zygo_hooks::session_start::run_in(&input_of(v), dir).unwrap().to_stdout()
}

#[test]
fn record_that_cannot_be_read_is_no_run() {
    let fx = fx();
    let idle = idle_session(fx.t.path(), "idle", &view());
    let file = idle.root.join(run::RUN_FILE);
    fs::write(&file, b"not json").unwrap();
    assert!(!in_run(&idle));
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(!in_run(&idle));
}

#[test]
fn typed_execute_work_prompt_starts_a_run() {
    let fx = fx();
    let paths = zygo_core::paths::Paths::from_env();
    let prompt = |dir: &SessionDir, text: &str, sub: bool| {
        let mut v = json!({
            "session_id": "00000000-0000-4000-8000-000000000001",
            "cwd": text_of(&fx.w),
            "hook_event_name": "UserPromptSubmit",
            "prompt": text
        });
        if sub {
            v["agent_id"] = json!("a590dc80aeb0c1e6b");
        }
        let root = dir.root.clone();
        let env = move |k: &str| (k == "ZYGO_SESSION_DIR").then(|| root.clone().into_os_string());
        zygo_hooks::prompt::run_in_env(&input_of(&v), None, Duration::from_secs(4), &paths, &env).unwrap().to_stdout()
    };
    for (i, text) in ["/execute-work", "/act101:execute-work docs/work/x/graph.md", "/act101:execute-work\nresume"].into_iter().enumerate() {
        let dir = idle_session(fx.t.path(), &format!("p{i}"), &view());
        assert_eq!(prompt(&dir, text, false), "", "{text}");
        assert!(in_run(&dir), "{text}");
    }
    let dir = idle_session(fx.t.path(), "none", &view());
    for text in ["/act101:plan-work", "please /execute-work", "/execute-work-2", "execute-work", "/zygo:lead-edit reset"] {
        let _ = prompt(&dir, text, false);
        assert!(!in_run(&dir), "{text}");
    }
    assert_eq!(prompt(&dir, "/execute-work", true), "");
    assert!(!in_run(&dir));
}

/// SL-D10 rule 3: the first word after the skill name is the graph of the run record: `docs/<dir>/<program>` with an
/// optional `/graph.md`, or a bare program name, each part a program name (the rule of the plan reader).
#[test]
fn typed_execute_work_prompt_records_the_graph() {
    let root = PathBuf::from("/work/repo");
    let graph = |text: &str| zygo_hooks::prompt::execute_work_graph(text, || vec![root.clone()]);
    for (text, want) in [
        ("/execute-work docs/sdlc/ranch-hub-mvp/graph.md", Some("docs/sdlc/ranch-hub-mvp/graph.md")),
        ("/act101:execute-work ./docs/sdlc/ranch-hub-mvp/ go", Some("docs/sdlc/ranch-hub-mvp")),
        ("/execute-work\nranch-hub-mvp", Some("ranch-hub-mvp")),
        ("/execute-work /work/repo/docs/work/x/graph.md", Some("docs/work/x/graph.md")),
        ("/execute-work /work/repo/docs/work/x", Some("docs/work/x")),
        ("/execute-work", None),
        ("/execute-work --resume", None),
        ("/execute-work ../x/graph.md", None),
        ("/execute-work /elsewhere/docs/x/graph.md", None),
        ("/execute-work docs/../x/graph.md", None),
        ("/execute-work a:b", None),
        ("/execute-work .hidden/graph.md", None),
        // The one path rule: `docs/<dir>/<program>[/graph.md]`, each part a program name.
        ("/execute-work x/graph.md", None),
        ("/execute-work docs/work/x/y/graph.md", None),
        ("/execute-work docs/work", None),
        ("/execute-work docs/.hid/x/graph.md", None),
        ("/execute-work docs/work/x/other.md", None),
        ("/execute-work graph.md", None),
    ] {
        assert_eq!(graph(text).as_deref(), want, "{text}");
    }
    assert_eq!(zygo_hooks::prompt::execute_work_graph("/execute-work /work/x", Vec::new), None);
    // `roots` is not called for a path that is not absolute.
    assert_eq!(zygo_hooks::prompt::execute_work_graph("/execute-work docs/work/x", || panic!("no roots needed")).as_deref(), Some("docs/work/x"));

    // The record of a typed prompt holds the graph.
    let fx = fx();
    let paths = zygo_core::paths::Paths::from_env();
    let dir = idle_session(fx.t.path(), "graph", &view());
    let v = json!({
        "session_id": "00000000-0000-4000-8000-000000000001",
        "cwd": text_of(&fx.w),
        "hook_event_name": "UserPromptSubmit",
        "prompt": "/act101:execute-work docs/sdlc/x/graph.md"
    });
    let root = dir.root.clone();
    let env = move |k: &str| (k == "ZYGO_SESSION_DIR").then(|| root.clone().into_os_string());
    zygo_hooks::prompt::run_in_env(&input_of(&v), None, Duration::from_secs(4), &paths, &env).unwrap();
    assert_eq!(zygo_work::run::run_graph(&dir.root).as_deref(), Some("docs/sdlc/x/graph.md"));
}

/// An absolute graph path is made relative to the repository root, not to the hook `cwd`, which can be a subfolder.
#[test]
fn typed_execute_work_absolute_path_is_relative_to_the_repository_root() {
    let fx = fx();
    let repo = fx.t.path().join("repo");
    let sub = repo.join("crates/x");
    std::fs::create_dir_all(&sub).unwrap();
    let git = |args: &[&str]| {
        let o = std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap();
        assert!(o.status.success(), "{args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "--allow-empty", "-m", "first"]);
    let repo = repo.canonicalize().unwrap();
    let paths = zygo_core::paths::Paths::from_env();
    let dir = idle_session(fx.t.path(), "root", &view());
    let root = dir.root.clone();
    let env = move |k: &str| (k == "ZYGO_SESSION_DIR").then(|| root.clone().into_os_string());
    for (word, want) in [
        (format!("{}/docs/work/x/graph.md", repo.display()), Some("docs/work/x/graph.md")),
        (format!("{}/crates/x/docs/work/x/graph.md", repo.display()), None),
    ] {
        let v = json!({
            "session_id": "00000000-0000-4000-8000-000000000001",
            "cwd": text_of(&repo.join("crates/x")),
            "hook_event_name": "UserPromptSubmit",
            "prompt": format!("/execute-work {word}")
        });
        zygo_hooks::prompt::run_in_env(&input_of(&v), None, Duration::from_secs(4), &paths, &env).unwrap();
        assert_eq!(zygo_work::run::run_graph(&dir.root).as_deref(), want, "{word}");
    }
}

/// H1 D4, L§6.12: only an execute-work prompt of the main loop asks for `ZYGO_SESSION_DIR`; any other prompt reads
/// no session view.
#[test]
fn other_prompt_does_not_read_the_session_dir() {
    let fx = fx();
    let paths = zygo_core::paths::Paths::from_env();
    let asked = |text: &str, sub: bool| {
        let mut v = json!({
            "session_id": "00000000-0000-4000-8000-000000000001",
            "cwd": text_of(&fx.w),
            "hook_event_name": "UserPromptSubmit",
            "prompt": text
        });
        if sub {
            v["agent_id"] = json!("a590dc80aeb0c1e6b");
        }
        let asked = std::sync::Mutex::new(Vec::new());
        let env = |k: &str| {
            asked.lock().unwrap().push(k.to_string());
            None
        };
        zygo_hooks::prompt::run_in_env(&input_of(&v), None, Duration::from_secs(4), &paths, &env).unwrap();
        asked.into_inner().unwrap()
    };
    for text in ["hello", "/act101:plan-work", "please /execute-work", "/zygo:status"] {
        assert!(!asked(text, false).contains(&"ZYGO_SESSION_DIR".to_string()), "{text}");
    }
    assert!(!asked("/execute-work", true).contains(&"ZYGO_SESSION_DIR".to_string()));
    assert!(asked("/execute-work", false).contains(&"ZYGO_SESSION_DIR".to_string()));
}

#[test]
fn clear_ends_the_run_and_compact_keeps_it() {
    let fx = fx();
    assert!(in_run(&fx.dir));
    let _ = start_out(&fx.dir, &start(&fx.w, "compact", false));
    assert!(in_run(&fx.dir));
    let _ = start_out(&fx.dir, &start(&fx.w, "clear", true));
    assert!(in_run(&fx.dir), "a subagent's start does not end the run");
    let _ = start_out(&fx.dir, &start(&fx.w, "startup", false));
    let _ = start_out(&fx.dir, &start(&fx.w, "resume", false));
    assert!(in_run(&fx.dir));
    let _ = start_out(&fx.dir, &start(&fx.w, "clear", false));
    assert!(!in_run(&fx.dir));
    // A clear with no run is no error.
    let _ = start_out(&fx.dir, &start(&fx.w, "clear", false));
}

/// A Claude Code `PreToolUse` `Skill` call of the main loop (no `agent_id` key).
fn skill(cwd: &Path, name: &str) -> Value {
    json!({
        "session_id": "00000000-0000-4000-8000-000000000001",
        "cwd": text_of(cwd),
        "hook_event_name": "PreToolUse",
        "tool_name": "Skill",
        "tool_input": {"skill": name, "args": "docs/work/x/graph.md"},
        "tool_use_id": "toolu_1"
    })
}

fn call_hook(dir: &SessionDir, v: &Value) -> String {
    zygo_hooks::execute_run::run_in(&input_of(v), Some(dir)).unwrap().to_stdout()
}

#[test]
fn skill_call_of_the_main_loop_starts_a_run() {
    let fx = fx();
    for name in ["execute-work", "act101:execute-work", "my-plugin:execute-work"] {
        let dir = idle_session(fx.t.path(), &format!("s-{}", name.replace(':', "-")), &view());
        assert!(!in_run(&dir), "{name}");
        assert_eq!(call_hook(&dir, &skill(&fx.w, name)), "", "{name}");
        assert!(in_run(&dir), "{name}");
    }
    // Another skill, a name that only contains the word, and a subagent's call start no run.
    let dir = idle_session(fx.t.path(), "other", &view());
    for name in ["act101:plan-work", "my-execute-work", "execute-work-2", "act101:execute-work:x"] {
        assert_eq!(call_hook(&dir, &skill(&fx.w, name)), "", "{name}");
    }
    let mut sub = skill(&fx.w, "act101:execute-work");
    sub["agent_id"] = json!("a590dc80aeb0c1e6b");
    assert_eq!(call_hook(&dir, &sub), "");
    let mut other_tool = skill(&fx.w, "act101:execute-work");
    other_tool["tool_name"] = json!("Write");
    assert_eq!(call_hook(&dir, &other_tool), "");
    assert!(!in_run(&dir));
}

#[test]
fn skill_call_with_no_session_directory_does_nothing() {
    let fx = fx();
    let out = zygo_hooks::execute_run::run_in(&input_of(&skill(&fx.w, "execute-work")), None).unwrap().to_stdout();
    assert_eq!(out, "");
}
