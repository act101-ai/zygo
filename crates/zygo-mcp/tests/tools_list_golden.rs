//! The `tools/list` result of each client and each session kind against its stored file (host contract design HC§6.10).
//! `ZYGO_BLESS=1` writes the stored files again.

mod session_kinds;

use std::path::Path;

use session_kinds::{golden_names, golden_path, make, set_env, Session, KINDS};
use zygo_core::Agent;
use zygo_mcp::McpCtx;

/// The faults of the stored files under `root` against `got`, one line for each fault. `bless` writes each named
/// file again; it never deletes a file. A line names the file as `<client id>/<kind>.json`.
fn problems(root: &Path, got: &[(Agent, &'static str, String)], bless: bool) -> Vec<String> {
    let mut lines = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for (agent, kind, text) in got {
        let file = root.join(agent.as_str()).join(format!("{kind}.json"));
        let name = format!("{agent}/{kind}.json");
        if bless {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
        } else {
            match std::fs::read(&file) {
                Err(_) => lines.push(format!("{name}: missing")),
                Ok(bytes) if bytes != text.as_bytes() => lines.push(format!("{name}: differs from the tools/list result")),
                Ok(_) => {}
            }
        }
        names.insert(name);
    }
    let mut found = Vec::new();
    files_below(root, "", &mut found);
    found.sort();
    lines.extend(found.into_iter().filter(|f| !names.contains(f)).map(|f| format!("{f}: no client and kind names this file")));
    lines
}

/// Each file below `dir`, to each depth, as its path below the start with the parts joined by `/`. A directory that
/// does not exist has no entry.
fn files_below(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries {
        let e = e.unwrap();
        let name = format!("{prefix}{}", e.file_name().to_string_lossy());
        if e.file_type().unwrap().is_dir() {
            files_below(&e.path(), &format!("{name}/"), out);
        } else {
            out.push(name);
        }
    }
}

/// The full `tools/list` result of the session, pretty-printed, with one newline at the end.
fn rendered(agent: Agent, s: &Session) -> String {
    let mut warn = Vec::new();
    let ctx = McpCtx::resolve_with(agent, &s.paths, None, s.session_dir.clone(), &mut warn).unwrap();
    assert_eq!(String::from_utf8(warn).unwrap(), "");
    assert_eq!(ctx.features, s.features); // the config and the view hold the same values
                                          // PH-16: the plugin tools of the default set, built from `plugins/`, as a launch selects them.
    let on: Vec<&str> = zygo_core::module::toggle_keys().into_iter().map(|k| k.key).filter(|k| s.features.toggle(k) == Some(true)).collect();
    let plugins = zygo_plugins::testing::default_set_session(s.session_dir.as_ref(), &on).unwrap();
    let tools = zygo_mcp::tools::build_with_plugins(&ctx, zygo_mcp::tools::results::tools, zygo_mcp::tools::work::tools, Some(plugins)).unwrap();
    let mut out = Vec::new();
    zygo_mcp::server::serve(agent, &tools, &b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n"[..], &mut out).unwrap();
    let reply: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(reply["id"], 1);
    format!("{}\n", serde_json::to_string_pretty(&reply["result"]).unwrap())
}

fn sample() -> Vec<(Agent, &'static str, String)> {
    Agent::ALL.into_iter().flat_map(|a| KINDS.into_iter().map(move |k| (a, k, format!("{{\"k\": \"{a}/{k}\"}}\n")))).collect()
}
const NONE: Vec<String> = Vec::new();

#[test]
fn a_changed_byte_fails_the_compare() {
    let got = sample();
    let d = tempfile::tempdir().unwrap();
    let missing = problems(d.path(), &got, false);
    assert_eq!(missing.len(), got.len());
    assert_eq!(missing[0], "agy/no-session.json: missing");
    assert!(!d.path().join("agy").exists()); // no write without bless
    assert_eq!(problems(d.path(), &got, true), NONE);
    assert_eq!(problems(d.path(), &got, false), NONE);
    let f = d.path().join("opencode").join("direct.json");
    let good = std::fs::read(&f).unwrap();
    let mut bad = good.clone();
    bad[0] ^= 1;
    std::fs::write(&f, &bad).unwrap();
    assert_eq!(problems(d.path(), &got, false), ["opencode/direct.json: differs from the tools/list result"]);
    assert_eq!(std::fs::read(&f).unwrap(), bad);
    // a removed trailing newline, a truncated file, an empty file, an added trailing byte
    assert_eq!(good.last(), Some(&b'\n'));
    let mut longer = good.clone();
    longer.push(b'\n');
    for other in [&good[..good.len() - 1], &good[..good.len() / 2], &b""[..], &longer[..]] {
        std::fs::write(&f, other).unwrap();
        assert_eq!(problems(d.path(), &got, false), ["opencode/direct.json: differs from the tools/list result"], "{other:?}");
        assert_eq!(std::fs::read(&f).unwrap(), other);
    }
    std::fs::remove_file(&f).unwrap();
    assert_eq!(problems(d.path(), &got, false), ["opencode/direct.json: missing"]);
    std::fs::write(&f, &good).unwrap();
    std::fs::write(d.path().join("opencode").join("extra.json"), b"{}").unwrap();
    std::fs::create_dir(d.path().join("other")).unwrap();
    std::fs::write(d.path().join("other").join("plain.json"), b"{}").unwrap();
    assert_eq!(
        problems(d.path(), &got, false),
        ["opencode/extra.json: no client and kind names this file", "other/plain.json: no client and kind names this file"]
    );
}

#[test]
fn bless_writes_the_golden_again() {
    let got = sample();
    let d = tempfile::tempdir().unwrap();
    assert_eq!(problems(d.path(), &got, true), NONE);
    for (a, k, text) in &got {
        assert_eq!(std::fs::read(d.path().join(a.as_str()).join(format!("{k}.json"))).unwrap(), text.as_bytes(), "{a}/{k}");
    }
    let f = d.path().join("claude-code").join("member.json");
    std::fs::write(&f, b"x").unwrap();
    assert_eq!(problems(d.path(), &got, true), NONE);
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "{\"k\": \"claude-code/member\"}\n");
    let extra = d.path().join("claude-code").join("extra.json");
    std::fs::write(&extra, b"{}").unwrap();
    assert_eq!(problems(d.path(), &got, true), ["claude-code/extra.json: no client and kind names this file"]);
    assert!(extra.exists());
}

/// The tool names of each kind, from the gates of `crates/zygo-mcp/src/tools/`. `compact` is removed for a client
/// whose `lists_compact_tool` is false.
const NAMES: [(&str, &[&str]); 9] = [
    ("no-session", &["compact"]),
    ("plain", &["compact", "result_view", "result_search", "result_tree", "work_begin", "work_verdict", "plan_status"]),
    (
        "member",
        &[
            "compact",
            "result_view",
            "result_search",
            "result_tree",
            "work_begin",
            "work_verdict",
            "plan_status",
            "workspace_down",
            "mail_send",
            "mail_read",
            "mail_list",
        ],
    ),
    // a direct member gets the mail tools and not `workspace_down`
    (
        "direct",
        &[
            "compact",
            "result_view",
            "result_search",
            "result_tree",
            "work_begin",
            "work_verdict",
            "plan_status",
            "mail_send",
            "mail_read",
            "mail_list",
        ],
    ),
    ("member-no-results", &["compact", "work_begin", "work_verdict", "plan_status", "workspace_down", "mail_send", "mail_read", "mail_list"]),
    ("member-no-work_units", &["compact", "result_view", "result_search", "result_tree", "workspace_down", "mail_send", "mail_read", "mail_list"]),
    (
        "member-no-compact_tool",
        &[
            "result_view",
            "result_search",
            "result_tree",
            "work_begin",
            "work_verdict",
            "plan_status",
            "workspace_down",
            "mail_send",
            "mail_read",
            "mail_list",
        ],
    ),
    (
        "member-no-workspace_tool",
        &[
            "compact",
            "result_view",
            "result_search",
            "result_tree",
            "work_begin",
            "work_verdict",
            "plan_status",
            "mail_send",
            "mail_read",
            "mail_list",
        ],
    ),
    ("member-no-mail", &["compact", "result_view", "result_search", "result_tree", "work_begin", "work_verdict", "plan_status", "workspace_down"]),
];

#[test]
fn tools_list_matches_the_goldens() {
    // HC§6.12: the only test of this target that reads ZYGO_BLESS
    let bless = std::env::var("ZYGO_BLESS").as_deref() == Ok("1");
    assert_eq!(KINDS.into_iter().collect::<std::collections::BTreeSet<_>>().len(), 9); // 9 kinds, each a different name
                                                                                       // The one call of this target that sets the process environment. The variables are not restored, so the directory
                                                                                       // is leaked: `HOME` stays a directory that exists until the process ends.
    let d: &'static tempfile::TempDir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
    set_env(d.path());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/tools_list");
    let mut got = Vec::new();
    for agent in Agent::ALL {
        for kind in KINDS {
            let s = make(kind, agent, d.path());
            assert_eq!(s.paths.config_file, d.path().join("config.toml"));
            assert_eq!(golden_path(agent, kind), root.join(agent.as_str()).join(format!("{kind}.json")));
            got.push((agent, kind, rendered(agent, &s)));
        }
    }
    let p = problems(&root, &got, bless);
    assert!(p.is_empty(), "{}", p.join("\n"));
    // HC§6.10, acceptance item 1: one folder for each client of `Agent::ALL`, with 9 files
    let mut folders: Vec<String> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    folders.sort();
    let mut clients: Vec<String> = Agent::ALL.iter().map(|a| a.as_str().to_string()).collect();
    clients.sort();
    assert_eq!(folders, clients);
    for c in &clients {
        assert_eq!(std::fs::read_dir(root.join(c)).unwrap().count(), 9, "{c}");
    }
    for (agent, kind, text) in &got {
        let mut want: Vec<&str> =
            NAMES.iter().find(|(k, _)| k == kind).unwrap().1.iter().copied().filter(|n| *n != "compact" || agent.spec().lists_compact_tool).collect();
        if *agent == Agent::DEFAULT && *kind != "no-session" {
            want.insert(0, "handoff");
        }
        assert_eq!(golden_names(*agent, kind), want, "{agent}/{kind}");
        // no machine value (HC§10): the root of this run and the version
        assert!(!text.contains(&*d.path().to_string_lossy()), "{agent}/{kind} holds the temp path");
        assert!(!text.contains(env!("CARGO_PKG_VERSION")), "{agent}/{kind} holds the version");
        let wake = if *kind == "direct" { "Do not poll in a loop." } else { "Do not poll; zygo wakes you when mail arrives." };
        assert_eq!(text.matches(wake).count(), text.matches("\"name\": \"mail_").count(), "{agent}/{kind}");
    }
}
