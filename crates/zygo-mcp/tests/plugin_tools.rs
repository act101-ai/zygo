//! The MCP tools of the session's plugins through `zygo mcp` (plugin host design PH§6.3 row "MCP tool", PH§6.2
//! "Instances", PH§6.5): `tools/list` and `tools/call` over a session directory whose `plugins.json` names test
//! components in a local store.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use zygo_config::Features;
use zygo_core::module::order;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_core::Agent;
use zygo_mcp::tools::{self, plugin};
use zygo_mcp::{McpCtx, Tool};
use zygo_plugin_host::testing::component;

/// The schema of the tool `echo`.
const ECHO_SCHEMA: &str = r#"{"type":"object","properties":{"x":{"type":"string"}}}"#;
const PLAIN_SCHEMA: &str = r#"{"type":"object"}"#;

/// Little-endian bytes of `n` as WAT data text.
fn le(n: u32) -> String {
    n.to_le_bytes().iter().map(|b| format!("\\{b:02x}")).collect()
}

/// WAT data text with the escapes a string needs.
fn text(s: &str) -> String {
    s.bytes().map(|b| format!("\\{b:02x}")).collect()
}

/// A plugin whose `list()` gives the tools `echo`, `trap`, `spin`, `result_tree`, `fail` and `late`, and whose
/// `call` picks its behavior by the first byte of the tool name: `e` gives back its input, `t` traps, `s` spins past
/// the deadline, `f` gives the error result `bad`, any other name gives `done`. Memory: the list return area at 1216,
/// the tool result at 1248, the tool definitions at 1600, text from 2048, the schemas from 2304, the heap of
/// `cabi_realloc` from 16384.
fn wat() -> String {
    let strings: [(u32, &str); 9] = [
        (2048, "echo"),
        (2056, "Echo."),
        (2112, "trap"),
        (2120, "spin"),
        (2128, "result_tree"),
        (2144, "fail"),
        (2152, "done"),
        (2160, "bad"),
        (2168, "late"),
    ];
    let mut data: String = strings.iter().map(|(at, s)| format!("  (data (i32.const {at}) \"{}\")\n", text(s))).collect();
    data.push_str(&format!("  (data (i32.const 2304) \"{}\")\n", text(ECHO_SCHEMA)));
    data.push_str(&format!("  (data (i32.const 2400) \"{}\")\n", text(PLAIN_SCHEMA)));
    let def = |name: u32, len: u32, schema: u32, slen: u32| format!("{}{}{}{}{}{}", le(name), le(len), le(2056), le(5), le(schema), le(slen));
    let plain = PLAIN_SCHEMA.len() as u32;
    let defs = [
        def(2048, 4, 2304, ECHO_SCHEMA.len() as u32),
        def(2112, 4, 2400, plain),
        def(2120, 4, 2400, plain),
        def(2128, 11, 2400, plain),
        def(2144, 4, 2400, plain),
        def(2168, 4, 2400, plain),
    ];
    data.push_str(&format!("  (data (i32.const 1600) \"{}\")\n", defs.concat()));
    data.push_str(&format!("  (data (i32.const 1216) \"{}{}\")\n", le(1600), le(defs.len() as u32)));
    format!(
        r#"(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
    (local $p i32)
    (local.set $p (i32.and (i32.sub (i32.add (global.get $heap) (local.get 2)) (i32.const 1)) (i32.sub (i32.const 0) (local.get 2))))
    (global.set $heap (i32.add (local.get $p) (local.get 3)))
    (local.get $p))
{data}
  (func $reply (param $p i32) (param $l i32) (param $e i32) (result i32)
    (i32.store (i32.const 1248) (local.get $p))
    (i32.store (i32.const 1252) (local.get $l))
    (i32.store8 (i32.const 1256) (local.get $e))
    (i32.const 1248))
  (func (export "zygo:host/tool@1.0.0#list") (result i32)
    (i32.const 1216))
  (func (export "zygo:host/tool@1.0.0#call") (param $np i32) (param $nl i32) (param $ap i32) (param $al i32) (result i32)
    (local $tag i32)
    (local.set $tag (i32.load8_u (local.get $np)))
    (if (i32.eq (local.get $tag) (i32.const 101))
      (then (return (call $reply (local.get $ap) (local.get $al) (i32.const 0)))))
    (if (i32.eq (local.get $tag) (i32.const 116))
      (then unreachable))
    (if (i32.eq (local.get $tag) (i32.const 115))
      (then (loop $spin (br $spin))))
    (if (i32.eq (local.get $tag) (i32.const 102))
      (then (return (call $reply (i32.const 2160) (i32.const 3) (i32.const 1)))))
    (call $reply (i32.const 2152) (i32.const 4) (i32.const 0)))
)
"#
    )
}

/// A plugin of the active set: its store copy and its entry.
struct Spec {
    name: &'static str,
    tools: &'static [&'static str],
    toggle: Option<&'static str>,
}

struct Rig {
    _tmp: tempfile::TempDir,
    paths: Paths,
    dir: SessionDir,
}

fn paths_at(root: &Path) -> Paths {
    let cache = root.join("cache");
    let data = root.join("data");
    Paths {
        config_file: root.join("config.toml"),
        cache_dir: cache.clone(),
        data_dir: data.clone(),
        sessions_dir: cache.join("sessions"),
        marketplaces_dir: cache.join("marketplaces"),
        plugin_store: data.join("plugins"),
        approvals_file: data.join("approvals.toml"),
        usage_db: data.join("usage.db"),
    }
}

/// A session directory; with `plugins`, its `plugins.json` names a store copy of each.
fn rig(plugins: Option<&[Spec]>) -> Rig {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let paths = paths_at(tmp.path());
    std::fs::create_dir_all(&paths.data_dir).unwrap();
    let dir = SessionDir::new(paths.sessions_dir.join("01TESTSESSION"));
    dir.create().unwrap();
    if let Some(plugins) = plugins {
        let wasm = component(&wat());
        let mut set = ActiveSet { set_id: "set".into(), plugins: Vec::new(), toggles: Vec::new() };
        for p in plugins {
            // A test-build copy outside the plugin store: a folder of the store is checked against the store
            // manifest, which this rig does not write (R10, ec7acc4c; `check_store`, feature test-support).
            let store_dir: PathBuf = tmp.path().join("copies").join("mk").join(p.name).join("1.0.0");
            let zygo = store_dir.join("zygo");
            std::fs::create_dir_all(&zygo).unwrap();
            let tools: Vec<String> = p.tools.iter().map(|t| format!("{t:?}")).collect();
            let toggle = p.toggle.map(|t| format!("toggle = {t:?}\n")).unwrap_or_default();
            let manifest = format!(
                "name = {:?}\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n{toggle}\n[contributes]\ntools = [{}]\n",
                p.name,
                tools.join(", ")
            );
            std::fs::write(zygo.join("plugin.toml"), manifest).unwrap();
            std::fs::write(zygo.join("plugin.wasm"), &wasm).unwrap();
            set.plugins.push(ActivePlugin {
                name: p.name.into(),
                marketplace: "mk".into(),
                version: "1.0.0".into(),
                digest: format!("digest-{}", p.name),
                interface: 1,
                toggle: p.toggle.map(String::from),
                store_dir,
                config: String::new(),
            });
        }
        set.save(&dir).unwrap();
    }
    Rig { _tmp: tmp, paths, dir }
}

fn ctx(rig: &Rig, f: impl FnOnce(&mut Features)) -> McpCtx {
    let mut features = Features::default();
    f(&mut features);
    McpCtx { agent: "claude-code".parse::<Agent>().unwrap(), features, session_dir: Some(rig.dir.clone()) }
}

fn build(rig: &Rig, ctx: &McpCtx) -> Vec<Box<dyn Tool>> {
    tools::build_with_plugins(ctx, tools::results::tools, tools::work::tools, plugin::open(ctx, &rig.paths, plugin::git_builder())).unwrap()
}

/// The replies of the MCP server to `requests`, one for each request.
fn serve(tools: &[Box<dyn Tool>], requests: &[Value]) -> Vec<Value> {
    let mut input = String::new();
    for r in requests {
        input.push_str(&r.to_string());
        input.push('\n');
    }
    let mut out = Vec::new();
    zygo_mcp::server::serve("claude-code".parse::<Agent>().unwrap(), tools, input.as_bytes(), &mut out).unwrap();
    String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn list(id: u64) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/list"})
}

fn call(id: u64, name: &str, args: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}})
}

fn listed(reply: &Value) -> Vec<String> {
    reply["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
}

fn names(tools: &[Box<dyn Tool>]) -> Vec<String> {
    tools.iter().map(|t| t.def().name).collect()
}

/// The text and `isError` of a `tools/call` reply.
fn result(reply: &Value) -> (String, bool) {
    let r = &reply["result"];
    (r["content"][0]["text"].as_str().unwrap().to_string(), r["isError"].as_bool().unwrap())
}

#[test] // PH§6.3: a plugin tool is listed with its schema, at its place in `order::TOOLS` or after the core tools
fn a_plugin_tool_is_listed_with_its_schema_in_its_place() {
    let off = |f: &mut Features| f.results = false;
    let core = {
        let r = rig(None);
        names(&build(&r, &ctx(&r, off)))
    };
    assert!(!core.iter().any(|n| n == "result_tree" || n == "echo"), "{core:?}");
    // PH-24: `work_begin` is a tool of the plugin `zygo-work`, which this rig does not hold; `work_verdict` stays a core
    // tool (D55).
    assert!(core.iter().any(|n| n == "work_verdict"), "the core lists a tool after result_tree: {core:?}");

    let r = rig(Some(&[Spec { name: "p", tools: &["echo", "result_tree"], toggle: None }]));
    let t = build(&r, &ctx(&r, off));
    let replies = serve(&t, &[list(1)]);
    let got = listed(&replies[0]);

    let mut want = core.clone();
    let after = |n: &String| order::TOOLS.iter().position(|o| o == n) > order::TOOLS.iter().position(|o| *o == "result_tree");
    want.insert(want.iter().position(after).unwrap(), "result_tree".into());
    want.push("echo".into());
    assert_eq!(got, want);

    let echo = replies[0]["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "echo").unwrap().clone();
    assert_eq!(echo, json!({"name": "echo", "description": "Echo.", "inputSchema": serde_json::from_str::<Value>(ECHO_SCHEMA).unwrap()}));
}

#[test] // PH§6.3: `tools/call` of a plugin tool gives the plugin's result
fn tools_call_returns_the_plugin_result() {
    let r = rig(Some(&[Spec { name: "p", tools: &["echo", "fail", "late"], toggle: None }]));
    let t = build(&r, &ctx(&r, |_| {}));
    let replies = serve(&t, &[call(1, "echo", json!({"x": "hi"})), call(2, "late", json!({})), call(3, "fail", json!({}))]);
    assert_eq!(result(&replies[0]), (r#"{"x":"hi"}"#.to_string(), false));
    assert_eq!(result(&replies[1]), ("done".to_string(), false));
    assert_eq!(result(&replies[2]), ("bad".to_string(), true));
}

#[test] // PH§6.5: a trap or a deadline is an error result that names the plugin; the server keeps serving
fn a_fault_is_an_error_result_that_names_the_plugin() {
    let r = rig(Some(&[Spec { name: "p", tools: &["echo", "trap", "spin"], toggle: None }]));
    let t = build(&r, &ctx(&r, |_| {}));
    let replies = serve(
        &t,
        &[call(1, "trap", json!({})), call(2, "echo", json!({"a": 1})), call(3, "spin", json!({})), call(4, "echo", json!({"b": 2})), list(5)],
    );
    assert_eq!(replies.len(), 5);
    assert_eq!(result(&replies[0]), ("plugin mk:p: tool trap: trap; no result".to_string(), true));
    assert_eq!(result(&replies[1]), (r#"{"a":1}"#.to_string(), false));
    assert_eq!(result(&replies[2]), ("plugin mk:p: tool spin: deadline; no result".to_string(), true));
    assert_eq!(result(&replies[3]), (r#"{"b":2}"#.to_string(), false));
    assert!(listed(&replies[4]).contains(&"echo".to_string()));
}

#[test] // D21: the toggle of a plugin gates its tools
fn the_toggle_of_the_plugin_hides_its_tools() {
    let specs = [Spec { name: "p", tools: &["echo"], toggle: Some("mail") }, Spec { name: "q", tools: &["late"], toggle: None }];
    let r = rig(Some(&specs));
    let off = names(&build(&r, &ctx(&r, |f| f.mail = false)));
    assert!(!off.contains(&"echo".to_string()), "{off:?}");
    assert!(off.contains(&"late".to_string()), "{off:?}");
    let on = names(&build(&r, &ctx(&r, |f| f.mail = true)));
    assert!(on.contains(&"echo".to_string()), "{on:?}");
}

#[test] // PH§6.3: with no `plugins.json`, `tools/list` is the list of today
fn no_plugins_json_lists_the_tools_of_today() {
    let r = rig(None);
    let c = ctx(&r, |_| {});
    assert!(plugin::open(&c, &r.paths, plugin::git_builder()).is_none());
    let today = names(&tools::build_with(&c, tools::results::tools, tools::work::tools).unwrap());
    let got = listed(&serve(&build(&r, &c), &[list(1)])[0]);
    assert_eq!(got, today);
}
