//! SL-12: the MCP tool `plan_status` (status line design SL§6.7, SL-D11, SL-D13; acceptance items 24, 25, 27).
//! No test reads the clock: the `now` closure is given. The secret pass runs on one string and cannot time out.
mod session_kinds;

use std::path::Path;

use serde_json::{json, Value};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::Agent;
use zygo_mcp::server::serve;
use zygo_mcp::tools::plan::{defs, session_secret, PlanStatus};
use zygo_mcp::tools::plan::{NowFn, SecretFn};
use zygo_mcp::Tool;
use zygo_work::plan_report::{Secret, FILE, SECRET_FOUND, SECRET_NOT_RUN};

use session_kinds::{golden_names, KINDS};

/// PH-24: the tool is of the plugin `zygo-work` of the default set: the session's `plugins.json` names the default set
/// installed in the test home `root` (`zygo_plugins::testing`), as a launch writes it, with `work_units` on.
fn session(root: &Path) -> SessionDir {
    let sd = SessionDir::new(root.join("s"));
    sd.create().unwrap();
    let home = home(root);
    zygo_plugins::testing::install_default_set(&home).unwrap();
    zygo_plugins::testing::default_set_active(&home, &["work_units"]).unwrap().save(&sd).unwrap();
    sd
}

/// The test home `root` of the session `sd` (the parent of its folder).
fn home_of(sd: &SessionDir) -> Paths {
    home(sd.root.parent().unwrap())
}

/// The tool of the plugin over the test home of `sd`, with the secret pass `secret` and the clock `now`.
fn plan_status(sd: &SessionDir, secret: Box<SecretFn>, now: Box<NowFn>) -> PlanStatus {
    PlanStatus::open(sd, &home_of(sd), secret, now).expect("the plugin zygo-work gives plan_status")
}

/// The paths of a test under `root`, with `config` as the user config file.
fn paths(root: &Path, config: &str) -> Paths {
    let p = home(root);
    std::fs::write(&p.config_file, config).unwrap();
    p
}

/// The paths of a test home under `root`.
fn home(root: &Path) -> Paths {
    Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    }
}

/// A tool whose secret check always gives `secret` and whose clock gives `now`.
fn tool(sd: &SessionDir, secret: Secret, now: u64) -> PlanStatus {
    plan_status(sd, Box::new(move |_| secret), Box::new(move || now))
}

/// One `tools/call` of `plan_status` through the dispatch; the JSON-RPC reply.
fn call(t: PlanStatus, args: Value) -> Value {
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(t)];
    let line = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"plan_status","arguments":args}});
    let mut out = Vec::new();
    serve("claude-code".parse::<Agent>().unwrap(), &tools, format!("{line}\n").as_bytes(), &mut out).unwrap();
    serde_json::from_slice::<Value>(out.split(|b| *b == b'\n').next().unwrap()).unwrap()
}

/// The reply text and the `isError` value (absent is false). A JSON-RPC error fails the test.
fn reply(r: &Value) -> (String, bool) {
    assert!(r.get("error").is_none(), "a JSON-RPC error: {r}");
    let text = r["result"]["content"][0]["text"].as_str().expect("a text reply").to_string();
    (text, r["result"]["isError"].as_bool().unwrap_or(false))
}

fn report(sd: &SessionDir) -> Option<String> {
    std::fs::read_to_string(sd.root.join(FILE)).ok()
}

fn aws() -> String {
    ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat()
}

#[test] // item 24
fn planstatus_noted_writes_the_report_and_a_second_call_replaces_it() {
    let d = tempfile::tempdir().unwrap();
    let sd = session(d.path());
    let r = call(tool(&sd, Secret::Clear, 1_000), json!({"text": "  SL-12 in work; wait for review  ", "program": "phase5", "round": 3}));
    assert_eq!(reply(&r), ("noted".to_string(), false));
    assert_eq!(report(&sd).unwrap(), r#"{"v":1,"at":1000,"text":"SL-12 in work; wait for review","program":"phase5","round":3}"#);
    let r = call(tool(&sd, Secret::Clear, 2_000), json!({"text": "review round 1"}));
    assert_eq!(reply(&r), ("noted".to_string(), false));
    assert_eq!(report(&sd).unwrap(), r#"{"v":1,"at":2000,"text":"review round 1"}"#);
}

#[test] // item 25: each refusal is a tool error; no file is written or changed
fn planstatus_each_refusal_is_a_tool_error_and_writes_nothing() {
    let long = "a".repeat(201);
    let cases: Vec<(Value, Secret, Option<&str>)> = vec![
        (json!({"text": ""}), Secret::Clear, None),
        (json!({"text": "   "}), Secret::Clear, None),
        (json!({"text": long}), Secret::Clear, None),
        (json!({"text": "a\nb"}), Secret::Clear, None),
        (json!({"text": "x", "program": ".."}), Secret::Clear, None),
        (json!({"text": "x", "program": "a/b"}), Secret::Clear, None),
        (json!({"text": "x", "round": 0}), Secret::Clear, None),
        (json!({"text": "x", "round": 100}), Secret::Clear, None),
        (json!({"text": "x"}), Secret::Finding, Some(SECRET_FOUND)),
        (json!({"text": "x"}), Secret::CouldNotRun, Some(SECRET_NOT_RUN)),
    ];
    for (args, secret, want) in cases {
        for stored in [false, true] {
            let d = tempfile::tempdir().unwrap();
            let sd = session(d.path());
            if stored {
                assert_eq!(reply(&call(tool(&sd, Secret::Clear, 5), json!({"text": "before"}))).0, "noted");
            }
            let before = report(&sd);
            let (text, is_error) = reply(&call(tool(&sd, secret, 9), args.clone()));
            assert!(is_error, "{args}: {text}");
            assert!(text.starts_with("plan_status: "), "{args}: {text}");
            if let Some(w) = want {
                assert_eq!(text, w, "{args}");
            }
            assert_eq!(report(&sd), before, "{args} stored={stored}");
        }
    }
}

#[test] // item 25: the built-in patterns of the session config find a secret
fn planstatus_secret_of_the_builtin_patterns_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let sd = session(d.path());
    let p = paths(d.path(), "");
    assert_eq!(session_secret(&p, &sd)(&format!("key {}", aws())), Secret::Finding);
    let t = plan_status(&sd, session_secret(&p, &sd), Box::new(|| 7));
    let (text, is_error) = reply(&call(t, json!({"text": format!("key {}", aws())})));
    assert_eq!((text.as_str(), is_error), (SECRET_FOUND, true));
    assert_eq!(report(&sd), None);
    let t = plan_status(&sd, session_secret(&p, &sd), Box::new(|| 7));
    assert_eq!(reply(&call(t, json!({"text": "a clean status"}))), ("noted".to_string(), false));
}

#[test] // item 25: a config that does not load: the secret check cannot run
fn planstatus_secret_check_that_cannot_run_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let sd = session(d.path());
    let p = paths(d.path(), "[features\n");
    assert_eq!(session_secret(&p, &sd)("x"), Secret::CouldNotRun);
    let t = plan_status(&sd, session_secret(&p, &sd), Box::new(|| 7));
    let (text, is_error) = reply(&call(t, json!({"text": "x"})));
    assert_eq!((text.as_str(), is_error), (SECRET_NOT_RUN, true));
    assert_eq!(report(&sd), None);
}

#[test] // SL§6.7 "Secret pass": only when the secret redaction is on
fn planstatus_secret_redaction_off_gives_clear() {
    let d = tempfile::tempdir().unwrap();
    let sd = session(d.path());
    let p = paths(d.path(), "[features.redaction]\nsecrets = false\n");
    assert_eq!(session_secret(&p, &sd)(&format!("key {}", aws())), Secret::Clear);
}

#[test] // review round 1, M1: a pattern that does not compile: the secret check cannot run
fn planstatus_secret_pattern_that_does_not_compile_cannot_run() {
    let d = tempfile::tempdir().unwrap();
    let sd = session(d.path());
    let p = paths(d.path(), "[[redaction.pattern]]\nid = \"bad\"\npattern = \"(\"\ndescription = \"d\"\n");
    assert_eq!(session_secret(&p, &sd)("x"), Secret::CouldNotRun);
}

#[test] // review round 1, M1: a match of a pattern with the block action is a finding
fn planstatus_secret_block_pattern_is_a_finding() {
    let d = tempfile::tempdir().unwrap();
    let sd = session(d.path());
    let p = paths(d.path(), "[[redaction.pattern]]\nid = \"t\"\npattern = \"x{3}\"\naction = \"block\"\ndescription = \"d\"\n");
    assert_eq!(session_secret(&p, &sd)("a xxx b"), Secret::Finding);
    assert_eq!(session_secret(&p, &sd)("a b"), Secret::Clear);
}

#[test] // review round 1, M1: one closure loads the session config at each call, not at `make`
fn planstatus_secret_loads_the_config_at_each_call() {
    let d = tempfile::tempdir().unwrap();
    let sd = session(d.path());
    let p = paths(d.path(), "[features.redaction]\nsecrets = false\n");
    let check = session_secret(&p, &sd);
    assert_eq!(check(&format!("key {}", aws())), Secret::Clear);
    std::fs::write(&p.config_file, "[features.redaction]\nsecrets = true\n").unwrap();
    assert_eq!(check(&format!("key {}", aws())), Secret::Finding);
}

#[test] // review round 1, L1: arguments that are not an object, given to the tool directly, are a tool error
fn planstatus_call_with_a_non_object_is_a_tool_error() {
    let d = tempfile::tempdir().unwrap();
    let sd = session(d.path());
    assert_eq!(tool(&sd, Secret::Clear, 1).call(json!([])), Err(zygo_mcp::ToolError::Failed("plan_status: the arguments are not an object".into())));
    assert_eq!(report(&sd), None);
}

#[test] // SL§6.7: the inputs and the description
fn planstatus_schema_and_description_follow_sl_6_7() {
    assert_eq!(defs(false), defs(true));
    let d = defs(false);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].name, "plan_status");
    assert_eq!(
        d[0].input_schema,
        json!({"type": "object", "properties": {
            "text": {"type": "string"},
            "program": {"type": "string"},
            "round": {"type": "integer"}
        }, "required": ["text"], "additionalProperties": false})
    );
    assert_eq!(
        d[0].description,
        "Lead only. When you run a work graph, report one short sentence for the user's status line after each change of state: what is in work and what you wait for. zygo reads the row counts from the graph itself. Give `program` as the program name, or as the path `docs/<dir>/<program>` (or its `graph.md`) when the graph is not in `docs/work`."
    );
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(tool(&session(tmp.path()), Secret::Clear, 1).def(), d[0]);
}

#[test] // D64 (c): a shape error is a tool error too, not a JSON-RPC error (`arguments` that is not an object is refused
        // by the server before the tool, `crates/zygo-mcp/src/server.rs:138`)
fn planstatus_shape_errors_are_tool_errors() {
    for args in [
        json!({}),
        json!({"text": 1}),
        json!({"text": "x", "program": 2}),
        json!({"text": "x", "round": 1.5}),
        json!({"text": "x", "round": "1"}),
        json!({"text": "x", "round": null}),
        json!({"text": "x", "other": 1}),
    ] {
        let d = tempfile::tempdir().unwrap();
        let sd = session(d.path());
        let (text, is_error) = reply(&call(tool(&sd, Secret::Clear, 1), args.clone()));
        assert!(is_error, "{args}: {text}");
        assert!(text.starts_with("plan_status: "), "{args}: {text}");
        assert_eq!(report(&sd), None, "{args}");
    }
}

#[test] // item 27: directly after `work_verdict` in each kind with a session and `work_units` on, for each client
fn planstatus_follows_work_verdict_in_each_kind_with_work_units_and_a_session() {
    for agent in Agent::ALL {
        for kind in KINDS {
            let names = golden_names(agent, kind);
            let listed = kind != "no-session" && kind != "member-no-work_units";
            let at = names.iter().position(|n| n == "plan_status");
            assert_eq!(at.is_some(), listed, "{agent}/{kind}: {names:?}");
            if let Some(i) = at {
                assert_eq!(names[i - 1], "work_verdict", "{agent}/{kind}: {names:?}");
            }
        }
    }
}
