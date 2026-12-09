//! Plugin snapshot, embedded plugin and list (spec §15.3, §15.5). No environment mutation, no network, no sleeps.

mod common;

use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::Instant;

use common::*;
use zygo_core::verbs::VERB_SPECS;
use zygo_core::Agent;
use zygo_plugins::approve::{approve_in, PreApproval};
use zygo_plugins::check::check_dir;
use zygo_plugins::embedded;
use zygo_plugins::select::selection;
use zygo_plugins::snapshot::{command_found, delivered_in};
use zygo_plugins::store::{lock_until, read_manifest, read_verified, write_manifest};

fn file(name: &str) -> String {
    let f = embedded::files();
    let (_, b) = f.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} missing"));
    String::from_utf8(b.clone()).unwrap()
}

#[test]
fn embedded_has_one_command_per_verb() {
    assert_eq!(VERB_SPECS.len(), 21);
    for v in VERB_SPECS {
        let t = file(&format!("commands/{}.md", v.name));
        assert!(t.contains("disable-model-invocation: true"), "{}", v.name);
        assert!(t.contains("description: \""), "{}", v.name);
        if v.name != "down" && v.name != "mail" {
            assert!(t.contains(&format!("zygo {} $ARGUMENTS", v.name)), "{}", v.name);
        }
    }
    assert_eq!(embedded::files().iter().filter(|(n, _)| n.starts_with("commands/")).count(), 21);
    assert!(file("commands/compact.md").contains("argument-hint: \"<tokens|on|off>\""));
    assert!(file("commands/plan.md").contains("[report <text>|clear]"));
    assert!(file("commands/statusline.md").contains("argument-hint: \"[line1|drop|icons|line2|color|program …]\""));
    assert!(file("commands/statusline.md").contains("description: \"Status line settings\""));
    assert!(!file("commands/status.md").contains("argument-hint"));
    let down = file("commands/down.md");
    // W§12, OP11: `/zygo:down` takes only `--now`; the CLI flags of `VerbSpec.args` are not slash arguments.
    assert!(down.contains("argument-hint: \"[--now]\"\n"), "{down}");
    assert!(!down.contains("--timeout"), "{down}");
    assert!(down.contains("disable-model-invocation: true"), "{down}");
    assert!(down.contains("If this text reaches you, /zygo:down did not run: tell the user that it failed. Do not run zygo down in a shell: it stops the workspace of the current folder, not the workspace of this session."), "{down}");
    assert!(!down.contains("$ARGUMENTS"), "{down}");
    let mail = file("commands/mail.md");
    // M§8: `/zygo:mail` lists only; the fallback runs only `zygo mail ls`, and send and read stay MCP tools.
    assert!(mail.contains("argument-hint: \"[ls [<name>]]\"\n"), "{mail}");
    assert!(mail.contains("zygo mail ls $ARGUMENTS"), "{mail}");
    assert!(!mail.contains("zygo mail $ARGUMENTS"), "{mail}");
    assert!(mail.contains("send and read are MCP tools"), "{mail}");
    assert!(!file("commands/ls.md").contains("argument-hint"));
    let workspace = file("commands/workspace.md");
    // WD-15 (R§7.1): `workspace` takes `approve [--yes] [--digest <hex>]`, so its command file carries the hint.
    assert!(workspace.contains("argument-hint: \"[approve [--yes] [--digest <hex>]]\"\n"), "{workspace}");
}

#[test]
fn embedded_plugin_passes_the_check_and_has_no_code() {
    let fx = Fx::new();
    for (n, b) in embedded::files() {
        fx.write(&n, b);
    }
    let r = check_dir(&fx.0);
    assert!(r.ok(), "{}", r.render());
    assert_eq!(r.plugins[0].name, "zygo");
    assert_eq!(r.plugins[0].digest, None);
    assert!(r.plugins[0].code.is_empty());
    assert!(r.plugins[0].copied.iter().any(|c| c == "skills/zygo-cli/SKILL.md"));
}

#[test]
fn embedded_skill_covers_the_cli() {
    let t = file("skills/zygo-cli/SKILL.md").to_lowercase();
    assert!(t.contains("never state or guess the context window"));
    for c in ["zygo compact", "zygo status", "zygo work", "zygo usage", "zygo marketplace", "zygo plugins", "zygo statusline", "zygo plan"] {
        assert!(t.contains(c), "{c}");
    }
    assert!(t.contains("name: zygo-cli"));
    // Lead quick-edit design L§6.11: one line; only the user types the reset, and the model does not run it.
    let reset: Vec<&str> = t.lines().filter(|l| l.contains("/zygo:lead-edit reset")).collect();
    assert_eq!(reset.len(), 1, "{reset:?}");
    assert!(reset[0].contains("only the user types it") && reset[0].contains("do not run `zygo lead-edit`"), "{}", reset[0]);
}

// ---- Task 2: delivery gate and Claude Code snapshot ----

const CMD: &str = "---\ndescription: Go\n---\nGo.\n";
const AGENT: &str = "---\nname: rev\ndescription: Reviews\n---\nReview.\n";

fn code(name: &'static str) -> PluginSpec {
    PluginSpec::new(name).file("scripts/run.sh", "echo one\n")
}
fn approve_line(p: &str) -> String {
    format!("plugin team:{p}: code needs approval; run zygo plugins approve team:{p}")
}
fn empty_dir(fx: &Fx, name: &str) -> PathBuf {
    let d = fx.path(name);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn user(fx: &Fx, plugins: &[&str]) -> String {
    mp("team", &origin_src(fx), "v1.0.0", None, plugins)
}
fn mcp(servers: serde_json::Value) -> String {
    serde_json::json!({ "mcpServers": servers }).to_string()
}
fn keys(path: &std::path::Path) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let m = v.get("mcpServers").unwrap_or(&v);
    m.as_object().unwrap().keys().cloned().collect()
}

#[test]
fn claude_snapshot_has_the_plugin_dirs_and_no_plugin_of_its_own() {
    let fx = Fx::new();
    let demo = PluginSpec::new("demo").file("commands/go.md", CMD).file("agents/rev.md", AGENT);
    let (paths, cfg) = stored(&fx, &[demo], "");
    let session = fx.path("session");
    let s = snap(&paths, &session, "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    let want: std::collections::BTreeSet<String> = [
        "plugins/demo/.claude-plugin/plugin.json",
        "plugins/demo/skills/hello/SKILL.md",
        "plugins/demo/commands/go.md",
        "plugins/demo/agents/rev.md",
    ]
    .map(String::from)
    .into();
    assert_eq!(tree(&session), want);
    assert_eq!(s.plugins.len(), 1);
    let d = &s.plugins[0];
    assert_eq!((d.marketplace.as_str(), d.name.as_str()), ("team", "demo"));
    assert_eq!(
        (d.skills.clone(), d.commands.clone(), d.agents.clone(), d.mcp.clone()),
        (vec!["hello".to_string()], vec!["go".to_string()], vec!["rev".to_string()], vec![])
    );
    assert_eq!(s.plugin_dirs(), vec![session.join("plugins/demo")]);
    assert!(s.lines.is_empty() && s.details.is_empty());
}

#[test]
fn code_plugin_waits_for_approval_and_a_changed_script_needs_a_new_one() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[code("demo")], "");
    let sel = selection(&cfg, None);
    let s = snap(&paths, &fx.path("s1"), "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert!(!fx.path("s1/plugins/demo").exists());
    assert_eq!(s.lines, vec![approve_line("demo")]);
    let d1 = digest(&paths, "team", "demo");
    approve_in(&paths.approvals_file, "team", "demo", &d1).unwrap();
    let s = snap(&paths, &fx.path("s2"), "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert!(fx.path("s2/plugins/demo/scripts/run.sh").is_file());
    assert!(s.lines.is_empty());

    let origin = Repo { dir: fx.path("origin") };
    origin.write("plugins/demo/scripts/run.sh", "echo onf\n");
    origin.commit("second");
    origin.tag("v1.0.1");
    let cfg = merged(&fx, &mp("team", &origin.src(), "v1.0.1", None, &["demo"]), None);
    let rep = zygo_plugins::sync::sync_with(&cfg, &paths, WIDE_TOTAL, &opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    let d2 = digest(&paths, "team", "demo");
    assert_ne!(d1, d2);
    let sel = selection(&cfg, None);
    let s = snap(&paths, &fx.path("s3"), "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert!(!fx.path("s3/plugins/demo").exists());
    assert_eq!(s.lines, vec![approve_line("demo")]);
    approve_in(&paths.approvals_file, "team", "demo", &d2).unwrap();
    snap(&paths, &fx.path("s4"), "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert!(fx.path("s4/plugins/demo/scripts/run.sh").is_file());
}

#[test]
fn team_approval_row_pre_approves_nothing() {
    let fx = Fx::new();
    let (paths, _) = stored(&fx, &[code("demo")], "");
    let d1 = digest(&paths, "team", "demo");
    let team = mp("team", &origin_src(&fx), "v1.0.0", None, &["demo"]) + &format!("approvals = [{{ plugin = \"demo\", digest = \"{d1}\" }}]\n");
    let cfg = merged(&fx, "", Some(&team));
    let sel = selection(&cfg, None);
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert!(!fx.path("session/plugins/demo").exists());
    assert_eq!(s.lines, vec![approve_line("demo")]);
    assert!(!paths.approvals_file.exists());
}

#[test]
fn builtin_style_pre_approval_delivers_only_on_an_exact_triple() {
    let fx = Fx::new();
    let r = build_market(&fx, "zygo-repo", &[code("act-lite")]);
    let builtin: toml::Table = mp("zygo", &r.src(), "v1.0.0", None, &["act-lite"]).parse().unwrap();
    let paths = paths(&fx);
    std::fs::create_dir_all(paths.config_file.parent().unwrap()).unwrap();
    std::fs::write(&paths.config_file, "").unwrap();
    let cfg = zygo_config::load_with_builtin(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }, builtin).unwrap();
    let rep = zygo_plugins::sync::sync_with(&cfg, &paths, WIDE_TOTAL, &opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    let d = digest(&paths, "zygo", "act-lite");
    let pre = |m: &str, p: &str, d: &str| PreApproval { marketplace: m.into(), plugin: p.into(), digest: d.into() };
    let line = "plugin zygo:act-lite: code needs approval; run zygo plugins approve zygo:act-lite".to_string();
    let base = selection(&cfg, None);
    let mut n = 0;
    for (item, delivered) in [
        (pre("zygo", "act-lite", &d), true),
        (pre("zygo", "act-lite", &"0".repeat(64)), false),
        (pre("zygo", "other", &d), false),
        (pre("team2", "act-lite", &d), false),
    ] {
        let mut sel = base.clone();
        sel.pre_approved.push(item);
        n += 1;
        let session = fx.path(&format!("s{n}"));
        let s = snap(&paths, &session, "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
        assert_eq!(session.join("plugins/act-lite").exists(), delivered, "case {n}");
        assert_eq!(s.lines, if delivered { vec![] } else { vec![line.clone()] }, "case {n}");
    }
    assert!(!paths.approvals_file.exists());
}

#[test]
fn tampered_store_copy_is_not_delivered() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[code("demo")], "");
    approve(&paths, "team", "demo");
    let sel = selection(&cfg, None);
    let f = paths.plugin_store.join("team/demo/1.0.0/scripts/run.sh");
    let mut b = std::fs::read(&f).unwrap();
    b.push(b'x');
    std::fs::write(&f, b).unwrap();
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert!(!fx.path("session/plugins/demo").exists());
    assert_eq!(s.lines, vec!["plugins: partial"]);
    assert_eq!(s.details, vec!["plugin team:demo: store copy differs from its manifest; run zygo plugins sync"]);

    // a changed execute bit (unix) is the same condition
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let fx = Fx::new();
        let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo")], "");
        let f = paths.plugin_store.join("team/demo/1.0.0/skills/hello/SKILL.md");
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
        assert!(!fx.path("session/plugins/demo").exists());
        assert_eq!(s.lines, vec!["plugins: partial"]);
        assert_eq!(s.details, vec!["plugin team:demo: store copy differs from its manifest; run zygo plugins sync"]);
    }
}

#[test]
fn entries_not_selected_or_from_another_source_are_not_delivered() {
    let fx = Fx::new();
    let (paths, _) = stored(&fx, &[PluginSpec::new("demo"), PluginSpec::new("other")], "");
    let cfg = merged(&fx, &(user(&fx, &["demo", "other"]) + "[plugins]\ndisable = [\"team:other\"]\n"), None);
    let sel = selection(&cfg, None);
    let s = snap(&paths, &fx.path("s1"), "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert_eq!(s.plugins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["demo"]);
    assert_eq!(delivered_in(&paths, &sel, None, far()).unwrap().plugins.iter().map(|p| p.id.to_string()).collect::<Vec<_>>(), ["team:demo"]);

    let elsewhere = fx.path("elsewhere").display().to_string();
    let cfg = merged(&fx, &mp("team", &elsewhere, "v1.0.0", None, &["demo"]), None);
    let sel = selection(&cfg, None);
    let s = snap(&paths, &fx.path("s2"), "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert!(!fx.path("s2/plugins/demo").exists());
    assert!(s.lines.is_empty() && s.details.is_empty());
}

#[test]
fn missing_mcp_command_is_left_out_with_one_line() {
    let fx = Fx::new();
    let pj = |name: &str, home: bool| {
        let h = if home { ",\"homepage\":\"https://example.test/nav\"" } else { "" };
        format!(r#"{{"name":"{name}","version":"1.0.0","description":"Demo plugin","license":"MIT"{h}}}"#)
    };
    let servers = serde_json::json!({
        "nav": {"command": "zygo-no-such-cmd", "args": ["serve"]},
        "nav2": {"command": "zygo-no-such-cmd"},
        "ok": {"command": exe()},
        "web": {"type": "http", "url": "https://example.test/mcp"},
    });
    let flat = serde_json::json!({"nav": {"command": "zygo-no-such-cmd"}, "ok": {"command": exe()}}).to_string();
    let demo = PluginSpec::new("demo").file(".claude-plugin/plugin.json", pj("demo", true)).file(".mcp.json", mcp(servers));
    let plain = PluginSpec::new("plain").file(".mcp.json", mcp(serde_json::json!({"nav": {"command": "zygo-no-such-cmd"}})));
    let flat_p = PluginSpec::new("flat").file(".mcp.json", &flat);
    let (paths, cfg) = stored(&fx, &[demo, flat_p, plain], "");
    for p in ["demo", "flat", "plain"] {
        approve(&paths, "team", p);
    }
    let sel = selection(&cfg, None);
    let empty = empty_dir(&fx, "empty");
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &sel, Some(empty.as_os_str())).unwrap();
    // the remaining servers keep the order of the file
    assert_eq!(keys(&fx.path("session/plugins/demo/.mcp.json")), ["ok", "web"]);
    let d = s.plugins.iter().find(|p| p.name == "demo").unwrap();
    assert_eq!(d.mcp, ["ok", "web"]);
    assert_eq!(
        s.lines,
        vec![
            "plugin team:demo: zygo-no-such-cmd not found (https://example.test/nav)".to_string(),
            "plugin team:flat: zygo-no-such-cmd not found".to_string(),
            "plugin team:plain: zygo-no-such-cmd not found".to_string(),
        ]
    );
    assert!(s.details.is_empty());
    let source = std::fs::read(fx.path("origin/plugins/demo/.mcp.json")).unwrap();
    assert_eq!(std::fs::read(paths.plugin_store.join("team/demo/1.0.0/.mcp.json")).unwrap(), source);
    // the top-level map is written back as a top-level map
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(fx.path("session/plugins/flat/.mcp.json")).unwrap()).unwrap();
    assert!(v.get("mcpServers").is_none());
    assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["ok"]);
}

#[test]
fn command_lookup_rules() {
    let fx = Fx::new();
    let root = fx.path("plugin");
    fx.write("plugin/bin/srv", "x");
    fx.write("plugin/bin/plain", "x");
    std::fs::create_dir_all(root.join("bin/adir")).unwrap();
    fx.write("outside", "x");
    let search = fx.path("search");
    std::fs::create_dir_all(search.join("dirbin")).unwrap();
    let fake = if cfg!(windows) { "fake-srv.exe" } else { "fake-srv" };
    fx.write(&format!("search/{fake}"), "x");
    std::fs::create_dir_all(fx.path("search2/fake-srv")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let m = |p: &std::path::Path, mode| std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
        m(&root.join("bin/srv"), 0o755);
        m(&root.join("bin/plain"), 0o644);
        m(&fx.path("outside"), 0o755);
        m(&search.join(fake), 0o755);
    }
    let empty = empty_dir(&fx, "empty");
    let found = |c: &str, p: Option<&OsStr>| command_found(c, &root, p);
    assert!(found("${CLAUDE_PLUGIN_ROOT}/bin/srv", None));
    #[cfg(unix)]
    assert!(!found("${CLAUDE_PLUGIN_ROOT}/bin/plain", None));
    assert!(!found("${CLAUDE_PLUGIN_ROOT}/bin/adir", None));
    assert!(!found("${CLAUDE_PLUGIN_ROOT}/../outside", None));
    assert!(found(&exe(), None));
    assert!(!found(&fx.path("search").display().to_string(), None));
    assert!(found("fake-srv", Some(search.as_os_str())));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(search.join(fake), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!found("fake-srv", Some(search.as_os_str())));
    }
    assert!(!found("fake-srv", Some(empty.as_os_str())));
    assert!(!found("fake-srv", Some(fx.path("search2").as_os_str())));
}

#[test]
fn same_plugin_name_from_two_marketplaces_is_delivered_once() {
    let fx = Fx::new();
    let (paths, cfg) = stored_multi(&fx, &[("m1", &[PluginSpec::new("demo")]), ("m2", &[PluginSpec::new("demo")])], "");
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    assert_eq!(s.details, vec!["plugin m2:demo: name already delivered from m1"]);
    assert_eq!(s.lines, vec!["plugins: partial"]);
    let demos: Vec<_> = s.plugins.iter().filter(|p| p.name == "demo").collect();
    assert_eq!(demos.len(), 1);
    assert_eq!(demos[0].marketplace, "m1");
}

/// A manifest entry `team:zygo` (a copy of `team:demo`), as N30 would refuse to store it.
fn plant_zygo(paths: &zygo_core::paths::Paths) {
    let mut m = read_manifest(&paths.plugin_store).unwrap().unwrap();
    let mut e = m.plugins.iter().find(|e| e.plugin == "demo" && e.marketplace == "team").unwrap().clone();
    e.plugin = "zygo".into();
    copy_tree(&paths.plugin_store.join("team/demo/1.0.0"), &paths.plugin_store.join("team/zygo/1.0.0"));
    m.plugins.push(e);
    write_manifest(&paths.plugin_store, &m).unwrap();
}

#[test]
fn reserved_zygo_name_in_the_manifest_is_never_delivered() {
    let fx = Fx::new();
    let (paths, _) = stored(&fx, &[PluginSpec::new("demo")], "");
    plant_zygo(&paths);
    let cfg = merged(&fx, &user(&fx, &["demo", "zygo"]), None);
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    assert_eq!(s.details, vec!["plugin team:zygo: name zygo is reserved"]);
    assert!(!fx.path("session/plugins/zygo").exists());
    assert!(s.plugins.iter().all(|p| p.marketplace != "team" || p.name != "zygo"));
}

#[test]
fn opencode_is_not_built_here() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo")], "");
    let session = fx.path("session");
    let e = snap(&paths, &session, "opencode".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap_err();
    assert!(e.to_string().contains("OpenCode adapter"), "{e}");
    assert!(!session.exists());
}

#[test]
fn delivered_in_holds_the_lock_while_the_caller_reads() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[code("ok"), code("held")], "");
    approve(&paths, "team", "ok");
    let sel = selection(&cfg, None);
    let delivered = delivered_in(&paths, &sel, None, far()).unwrap();
    assert_eq!(delivered.plugins.iter().map(|p| p.id.to_string()).collect::<Vec<_>>(), ["team:ok"]);
    assert_eq!(delivered.lines, vec![approve_line("held")]);
    let e = &delivered.plugins[0].entry;
    assert_eq!(read_verified(&paths.plugin_store, e, "scripts/run.sh").unwrap(), b"echo one\n");
    assert!(lock_until(&paths.plugin_store, true, Instant::now()).unwrap().is_none());
    drop(delivered);
    // A git child of a parallel test can hold a copy of the lock fd until it execs, so wait for the lock.
    assert!(lock_until(&paths.plugin_store, true, far()).unwrap().is_some());
}

#[cfg(unix)]
#[test]
fn snapshot_preserves_executable_bits() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    let demo = PluginSpec::new("demo").file("scripts/run.sh", "echo one\n").exec("scripts/run.sh").file("skills/hello/notes.txt", "n");
    let (paths, cfg) = stored(&fx, &[demo], "");
    approve(&paths, "team", "demo");
    snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    let mode = |r: &str| std::fs::metadata(fx.path(&format!("session/plugins/demo/{r}"))).unwrap().permissions().mode() & 0o777;
    assert_ne!(mode("scripts/run.sh") & 0o111, 0);
    assert_eq!(mode("skills/hello/notes.txt"), 0o644);
}

#[test]
fn busy_store_lock_leaves_the_snapshot_empty_and_partial() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo")], "");
    let sel = selection(&cfg, None);
    let held = lock_until(&paths.plugin_store, true, far()).unwrap().unwrap();
    let session = fx.path("session");
    let s = zygo_plugins::snapshot::snapshot_in(&paths, &session, "claude-code".parse::<Agent>().unwrap(), &sel, None, Instant::now()).unwrap();
    assert!(s.plugins.is_empty() && !session.join("plugins/zygo").exists());
    assert_eq!(s.lines, vec!["plugins: partial"]);
    assert_eq!(s.details, vec!["store lock busy"]);
    let e = delivered_in(&paths, &sel, None, Instant::now()).expect_err("busy").to_string();
    assert!(e.contains("store lock busy"), "{e}");
    drop(held);
    let s = snap(&paths, &fx.path("s2"), "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert_eq!(s.plugins.len(), 1);
    assert_eq!(delivered_in(&paths, &sel, None, far()).unwrap().plugins.len(), 1);
}

#[test]
fn launch_lines_are_only_the_spec_lines() {
    let fx = Fx::new();
    let mcpm = PluginSpec::new("mcpm").file(".mcp.json", mcp(serde_json::json!({"nav": {"command": "zygo-no-such-cmd"}})));
    let (paths, _) =
        stored_multi(&fx, &[("team", &[PluginSpec::new("demo"), mcpm, code("needs"), code("tamper")]), ("zz", &[PluginSpec::new("demo")])], "");
    plant_zygo(&paths);
    approve(&paths, "team", "tamper");
    approve(&paths, "team", "mcpm");
    let f = paths.plugin_store.join("team/tamper/1.0.0/scripts/run.sh");
    let mut b = std::fs::read(&f).unwrap();
    b.push(b'x');
    std::fs::write(&f, b).unwrap();
    let cfg = merged(
        &fx,
        &(mp("team", &origin_src(&fx), "v1.0.0", None, &["demo", "mcpm", "needs", "tamper", "zygo"])
            + &mp("zz", &fx.path("origin-zz").display().to_string(), "v1.0.0", None, &["demo"])),
        None,
    );
    let empty = empty_dir(&fx, "empty");
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), Some(empty.as_os_str())).unwrap();
    assert_eq!(s.lines, vec![approve_line("needs"), "plugin team:mcpm: zygo-no-such-cmd not found".to_string(), "plugins: partial".to_string(),]);
    assert_eq!(
        s.details,
        vec![
            "plugin team:tamper: store copy differs from its manifest; run zygo plugins sync".to_string(),
            "plugin team:zygo: name zygo is reserved".to_string(),
            "plugin zz:demo: name already delivered from team".to_string(),
        ]
    );
}

// ---- Task 3: list ----

use zygo_plugins::select::list;

#[test]
fn list_line_format() {
    let fx = Fx::new();
    let demo = PluginSpec::new("demo").file(".mcp.json", mcp(serde_json::json!({"a": {"command": exe()}, "b": {"command": exe()}})));
    let (paths, _) = stored(&fx, &[demo, PluginSpec::new("plain")], "");
    let empty = empty_dir(&fx, "empty");
    let p = Some(empty.as_os_str());
    let cfg = merged(&fx, &user(&fx, &["demo", "plain"]), None);
    // `.mcp.json` servers are code (§15.7), so demo needs approval; plain has none.
    let want = [
        "team:demo 1.0.0 (default) skills: hello · styles: - · mcp: a, b · code: needs approval · missing: -",
        "team:plain 1.0.0 (default) skills: hello · styles: - · mcp: - · code: none · missing: -",
    ];
    assert_eq!(list(&cfg, None, &paths, p), want);
    let cfg = merged(&fx, &(user(&fx, &["demo", "plain"]) + "[plugins]\nenable = [\"team:ghost\"]\n"), None);
    assert_eq!(list(&cfg, None, &paths, p), [want[0], "team:ghost (not synced)", want[1]]);
}

#[test]
fn list_shows_needs_approval_changed_missing_and_details() {
    let fx = Fx::new();
    let demo = PluginSpec::new("demo").file(".mcp.json", mcp(serde_json::json!({"nav": {"command": "zygo-no-such-cmd"}})));
    let (paths, cfg) = stored(&fx, &[demo, PluginSpec::new("other")], "");
    let empty = empty_dir(&fx, "empty");
    let p = Some(empty.as_os_str());
    let row = |code: &str| format!("team:demo 1.0.0 (default) skills: hello · styles: - · mcp: nav · code: {code} · missing: zygo-no-such-cmd");
    let other = "team:other 1.0.0 (optional) skills: hello · styles: - · mcp: - · code: none · missing: -";
    let cfg_demo = merged(&fx, &user(&fx, &["demo"]), None);
    assert_eq!(list(&cfg, None, &paths, p).first().unwrap(), &row("needs approval"));

    // a team approval row pre-approves nothing, whatever the triple (PH§6.11)
    let d = digest(&paths, "team", "demo");
    let team = |plugin: &str, digest: &str| {
        mp("team", &origin_src(&fx), "v1.0.0", None, &["demo"]) + &format!("approvals = [{{ plugin = \"{plugin}\", digest = \"{digest}\" }}]\n")
    };
    for (plugin, dg) in [("demo", d.as_str()), ("demo", &"0".repeat(64)), ("other", d.as_str())] {
        let c = merged(&fx, "", Some(&team(plugin, dg)));
        assert_eq!(list(&c, None, &paths, p)[0], row("needs approval"), "{plugin} {dg}");
    }
    assert!(!paths.approvals_file.exists());

    approve(&paths, "team", "demo");
    assert_eq!(list(&cfg_demo, None, &paths, p), [row("approved").as_str(), other]);

    // user-disabled default plugin
    let off = merged(&fx, &(user(&fx, &["demo"]) + "[plugins]\ndisable = [\"team:demo\"]\n"), None);
    assert_eq!(list(&off, None, &paths, p)[0], row("approved").replace("(default)", "(disabled)"));

    // an entry of another source is not listed
    let elsewhere = merged(&fx, &mp("team", &fx.path("elsewhere").display().to_string(), "v1.0.0", None, &["demo"]), None);
    assert_eq!(list(&elsewhere, None, &paths, p), ["team:demo (not synced)"]);

    // a reserved name adds its detail line
    plant_zygo(&paths);
    let with_zygo = merged(&fx, &user(&fx, &["demo", "zygo"]), None);
    let l = list(&with_zygo, None, &paths, p);
    assert_eq!(l.last().unwrap(), "  plugin team:zygo: name zygo is reserved");
    assert!(l.iter().any(|x| x.starts_with("team:zygo 1.0.0 (default)")), "{l:?}");

    // a changed store copy
    let f = paths.plugin_store.join("team/demo/1.0.0/.mcp.json");
    let mut b = std::fs::read(&f).unwrap();
    b.push(b' ');
    std::fs::write(&f, b).unwrap();
    let l = list(&cfg_demo, None, &paths, p);
    assert!(l[0].starts_with("team:demo 1.0.0 (default) skills: hello") && l[0].contains("code: changed"), "{l:?}");
    assert_eq!(l.last().unwrap(), "  plugin team:demo: store copy differs from its manifest; run zygo plugins sync");
}

const FORGED: &str = "\nplugin team:demo: forged\u{1b}[2K";
const FORGED_ESC: &str = "\\nplugin team:demo: forged\\u{1b}[2K";

fn forged_demo() -> PluginSpec {
    let pj = serde_json::json!({"name": "demo", "version": "1.0.0", "description": "Demo plugin", "license": "MIT",
        "homepage": format!("https://example.test/nav{FORGED}")})
    .to_string();
    let servers = serde_json::json!({ format!("nav{FORGED}"): {"command": format!("zygo-no-such-cmd{FORGED}")} });
    PluginSpec::new("demo").file(".claude-plugin/plugin.json", pj).file(".mcp.json", mcp(servers))
}

#[test]
fn list_escapes_server_names_and_missing_commands() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[forged_demo()], "");
    let empty = empty_dir(&fx, "empty");
    let l = list(&cfg, None, &paths, Some(empty.as_os_str()));
    assert!(
        l[0].ends_with(&format!("skills: hello · styles: - · mcp: nav{FORGED_ESC} · code: needs approval · missing: zygo-no-such-cmd{FORGED_ESC}")),
        "{l:?}"
    );
    assert!(!l.iter().any(|x| x.contains('\u{1b}') || x.contains('\n')), "{l:?}");
}

#[test]
fn missing_command_line_escapes_command_and_homepage() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[forged_demo()], "");
    approve(&paths, "team", "demo");
    let empty = empty_dir(&fx, "empty");
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), Some(empty.as_os_str())).unwrap();
    assert_eq!(s.lines, vec![format!("plugin team:demo: zygo-no-such-cmd{FORGED_ESC} not found (https://example.test/nav{FORGED_ESC})")]);
}

// ---- Task 4: contract signatures ----

#[test]
fn contract_signatures_exist() {
    use zygo_plugins::snapshot::{missing_commands, snapshot, Delivered, Snapshot};
    type Sel = zygo_plugins::select::Selection;
    let _: fn(&std::path::Path, Agent, &Sel) -> anyhow::Result<Snapshot> = snapshot;
    let _: fn(&zygo_core::paths::Paths, &Sel, Option<&OsStr>, Instant) -> anyhow::Result<Delivered> = delivered_in;
    type Pairs = Vec<(String, String)>;
    let _: fn(&std::path::Path, Option<&OsStr>) -> Pairs = missing_commands;
    type Files = Vec<(String, Vec<u8>)>;
    let _: fn() -> Files = embedded::files;
}

// ---- Round 2 ----

const MANIFEST_INVALID: &str = "store manifest is invalid; run zygo plugins sync";

/// A lock I/O error: no plugin, `plugins: partial`, one detail with the error kind and no path.
fn assert_lock_failed(fx: &Fx, paths: &zygo_core::paths::Paths, cfg: &zygo_config::Merged) {
    let sel = selection(cfg, None);
    let session = fx.path("session");
    let s = snap(paths, &session, "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert!(s.plugins.is_empty() && !session.join("plugins/zygo").exists());
    assert_eq!(s.lines, vec!["plugins: partial"]);
    assert_eq!(s.details.len(), 1, "{:?}", s.details);
    let d = &s.details[0];
    assert!(d.starts_with("store lock failed: ") && d.len() > "store lock failed: ".len(), "{d}");
    assert!(!d.contains("busy") && !d.contains(&fx.0.display().to_string()) && !d.contains('/'), "{d}");
    assert!(delivered_in(paths, &sel, None, far()).is_err());
    // list reports the same condition, apart from "store lock busy"
    assert_eq!(list(cfg, None, paths, None), [format!("  {d}")]);
}

#[test]
fn store_lock_error_leaves_the_snapshot_empty_and_partial() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo")], "");
    std::fs::remove_dir_all(&paths.plugin_store).unwrap();
    std::fs::write(&paths.plugin_store, "x").unwrap();
    assert_lock_failed(&fx, &paths, &cfg);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let fx = Fx::new();
        let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo")], "");
        std::fs::set_permissions(paths.plugin_store.join(".lock"), std::fs::Permissions::from_mode(0o444)).unwrap();
        assert_lock_failed(&fx, &paths, &cfg);
    }
}

#[test]
fn invalid_manifest_is_partial_in_the_snapshot_and_in_list() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo")], "");
    std::fs::write(paths.plugin_store.join("manifest.json"), "{garbage").unwrap();
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    assert!(s.plugins.is_empty());
    assert_eq!(s.lines, vec!["plugins: partial"]);
    assert_eq!(s.details, vec![MANIFEST_INVALID]);
    assert_eq!(list(&cfg, None, &paths, None), ["team:demo (not synced)".to_string(), format!("  {MANIFEST_INVALID}")]);
}

#[test]
fn list_and_snapshot_read_mcp_only_from_the_manifest() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo")], "");
    std::fs::write(paths.plugin_store.join("team/demo/1.0.0/.mcp.json"), mcp(serde_json::json!({"x": {"command": "zygo-no-such-cmd"}}))).unwrap();
    let empty = empty_dir(&fx, "empty");
    let p = Some(empty.as_os_str());
    assert_eq!(list(&cfg, None, &paths, p), ["team:demo 1.0.0 (default) skills: hello · styles: - · mcp: - · code: none · missing: -"]);
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), p).unwrap();
    assert!(s.lines.is_empty() && s.details.is_empty(), "{:?} {:?}", s.lines, s.details);
    assert!(!fx.path("session/plugins/demo/.mcp.json").exists());
}

#[test]
fn mcp_rewrite_keeps_key_order_and_number_text() {
    let fx = Fx::new();
    let big = "123456789012345678901234567890";
    let exe = serde_json::to_string(&exe()).unwrap();
    let text = format!(
        r#"{{"mcpServers":{{"zeta":{{"command":{exe},"timeout":{big}}},"gone":{{"command":"zygo-no-such-cmd"}},"alpha":{{"command":{exe},"args":["a"]}}}}}}"#
    );
    let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo").file(".mcp.json", &text)], "");
    approve(&paths, "team", "demo");
    let empty = empty_dir(&fx, "empty");
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), Some(empty.as_os_str())).unwrap();
    assert_eq!(s.plugins[0].mcp, ["zeta", "alpha"]);
    let out = std::fs::read_to_string(fx.path("session/plugins/demo/.mcp.json")).unwrap();
    let (z, a) = (out.find("\"zeta\"").unwrap(), out.find("\"alpha\"").unwrap());
    assert!(z < a && !out.contains("\"gone\""), "{out}");
    assert!(out.contains(&format!(": {big}")), "{out}");
}

/// A session path whose own files fit `PATH_MAX` while a long plugin file does not.
#[cfg(unix)]
#[test]
fn session_write_failure_is_not_blamed_on_the_store() {
    const PATH_MAX: usize = if cfg!(target_os = "macos") { 1024 } else { 4096 };
    let fx = Fx::new();
    let rel: &'static str = Box::leak(format!("skills/hello/{}.txt", "n".repeat(200)).into_boxed_str());
    let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo").file(rel, "n")], "");
    let target = PATH_MAX - 100;
    let mut session = fx.path("s");
    while session.as_os_str().len() < target {
        let n = (target - session.as_os_str().len() - 1).clamp(1, 100);
        session.push("d".repeat(n));
    }
    assert!(session.as_os_str().len() + "/plugins/demo/.claude-plugin/plugin.json".len() < PATH_MAX);
    assert!(session.as_os_str().len() + "/plugins/demo/".len() + rel.len() >= PATH_MAX);
    let s = snap(&paths, &session, "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    assert_eq!(s.details, vec!["plugin team:demo: cannot write the session snapshot"]);
    assert_eq!(s.lines, vec!["plugins: partial"]);
    assert!(s.plugins.is_empty());
    assert!(!session.join("plugins/demo").exists());
}

/// Two manifest keys that differ only in case: on a case-folding file system the second write meets the first
/// file and is refused (never truncated through); elsewhere the second key is not in the store.
#[test]
fn a_leaf_that_already_exists_is_not_written_through() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo")], "");
    let mut m = read_manifest(&paths.plugin_store).unwrap().unwrap();
    let e = m.plugins.iter_mut().find(|e| e.plugin == "demo").unwrap();
    let fe = e.files["skills/hello/SKILL.md"].clone();
    e.files.insert("skills/hello/skill.md".into(), fe);
    write_manifest(&paths.plugin_store, &m).unwrap();
    let folds = paths.plugin_store.join("team/demo/1.0.0/skills/hello/skill.md").exists();
    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    assert!(!fx.path("session/plugins/demo").exists());
    let want = if folds {
        "plugin team:demo: cannot write the session snapshot"
    } else {
        "plugin team:demo: store copy differs from its manifest; run zygo plugins sync"
    };
    assert_eq!(s.details, vec![want]);
}

#[test]
fn stale_session_plugins_are_removed() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[PluginSpec::new("demo")], "");
    for f in ["session/plugins/demo/stale.txt", "session/plugins/gone/skills/old/SKILL.md", "session/plugins/zygo/old.md"] {
        fx.write(f, "x");
    }
    let session = fx.path("session");
    snap(&paths, &session, "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    let want: std::collections::BTreeSet<String> =
        ["plugins/demo/.claude-plugin/plugin.json", "plugins/demo/skills/hello/SKILL.md"].map(String::from).into();
    assert_eq!(tree(&session), want);
    assert!(!fx.path("session/plugins/gone").exists());
}

#[test]
fn relative_path_entries_are_not_searched() {
    let fx = Fx::new();
    let root = fx.path("plugin");
    let fake = if cfg!(windows) { "fake-srv.exe" } else { "fake-srv" };
    fx.write(&format!("plugin/{fake}"), "x");
    fx.write(&format!("plugin/bin/{fake}"), "x");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for p in [root.join(fake), root.join("bin").join(fake)] {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let joined = std::env::join_paths([".", "", "bin"]).unwrap();
    for p in [OsStr::new("."), OsStr::new(""), OsStr::new("bin"), joined.as_os_str()] {
        assert!(!command_found("fake-srv", &root, Some(p)), "{p:?}");
    }
    let abs = std::env::join_paths([OsStr::new("."), root.join("bin").as_os_str()]).unwrap();
    assert!(command_found("fake-srv", &root, Some(abs.as_os_str())));
}

// ---- NP-2: the navigation plugin choice (navigation plugin choice design NP§6.1, NP§6.2; NP§13 items 7 to 16) ----

use zygo_plugins::snapshot::Delivered;

const LINE_A: &str = "plugin zygo:act-lite: left out; act101:act101 is the navigation plugin";
/// Line B′ (D33): act101 passes the delivery checks but has no MCP server.
const LINE_B_NO_SERVER: &str = "plugin act101:act101: left out, no MCP server; zygo:act-lite is the navigation plugin";

fn line_b(cmd: &str) -> String {
    format!("plugin act101:act101: left out, {cmd} not found; zygo:act-lite is the navigation plugin")
}

fn cc() -> Agent {
    "claude-code".parse::<Agent>().unwrap()
}

/// A navigation plugin: one MCP server `name` with the command `cmd`, and code.
fn nav_spec(name: &'static str, cmd: &str) -> PluginSpec {
    PluginSpec::new(name)
        .file(".mcp.json", mcp(serde_json::json!({ name: {"command": cmd, "args": ["mcp", "serve"]} })))
        .file("scripts/run.sh", "echo one\n")
}

/// The marketplace `act101` with `act101` and the marketplace `zygo` with `nav_spec("act-lite", "act-lite")`, both
/// `default_on`, synced; the code of each plugin in `approved` is approved.
fn nav_market(fx: &Fx, act101: PluginSpec, extra_user: &str, approved: &[&str]) -> (zygo_core::paths::Paths, zygo_config::Merged) {
    let (paths, cfg) = stored_multi(fx, &[("act101", &[act101]), ("zygo", &[nav_spec("act-lite", "act-lite")])], extra_user);
    for p in approved {
        approve(&paths, if *p == "act-lite" { "zygo" } else { "act101" }, p);
    }
    (paths, cfg)
}

/// [`nav_market`] with `nav_spec("act101", "act")`, both approved.
fn nav_store(fx: &Fx, extra_user: &str) -> (zygo_core::paths::Paths, zygo_config::Merged) {
    nav_market(fx, nav_spec("act101", "act"), extra_user, &["act101", "act-lite"])
}

/// The user config of [`nav_store`] with `extra` after the marketplace block.
fn nav_cfg(fx: &Fx, extra: &str) -> zygo_config::Merged {
    let a = Repo { dir: fx.path("origin-act101") }.src();
    let z = Repo { dir: fx.path("origin-zygo") }.src();
    merged(fx, &(mp("act101", &a, "v1.0.0", None, &["act101"]) + &mp("zygo", &z, "v1.0.0", None, &["act-lite"]) + extra), None)
}

/// A new `PATH` folder with one stub program for each name of `progs`: a symbolic link to the test binary (a copy only
/// where the platform has no link). Only `which` reads it.
fn nav_bin(fx: &Fx, progs: &[&str]) -> PathBuf {
    let dir = fx.path(&format!("bin-{}", progs.join("-")));
    std::fs::create_dir_all(&dir).unwrap();
    let me = std::env::current_exe().unwrap();
    for p in progs {
        let to = dir.join(format!("{p}{}", std::env::consts::EXE_SUFFIX));
        link_or_copy(&me, &to);
    }
    dir
}

#[cfg(unix)]
fn link_or_copy(from: &std::path::Path, to: &std::path::Path) {
    std::os::unix::fs::symlink(from, to).unwrap();
}

#[cfg(not(unix))]
fn link_or_copy(from: &std::path::Path, to: &std::path::Path) {
    std::fs::copy(from, to).unwrap();
}

#[cfg(unix)]
#[test]
fn nav_bin_makes_symbolic_links_not_copies() {
    let fx = Fx::new();
    let dir = nav_bin(&fx, &["act-lite"]);
    let meta = std::fs::symlink_metadata(dir.join("act-lite")).unwrap();
    assert!(meta.file_type().is_symlink());
}

fn ids(d: &Delivered) -> Vec<String> {
    d.plugins.iter().map(|p| p.id.to_string()).collect()
}

fn names(s: &zygo_plugins::snapshot::Snapshot) -> Vec<&str> {
    s.plugins.iter().map(|p| p.name.as_str()).collect()
}

fn mcp_of<'a>(s: &'a zygo_plugins::snapshot::Snapshot, name: &str) -> &'a [String] {
    &s.plugins.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("{name} not delivered")).mcp
}

/// Item 7 and item 8: act101 is delivered with its server, act-lite is left out, line A, no missing-command line.
fn assert_act101_and_line_a(fx: &Fx, progs: &[&str]) {
    let (paths, cfg) = nav_store(fx, "");
    let sel = selection(&cfg, None);
    let bin = nav_bin(fx, progs);
    let p = Some(bin.as_os_str());
    let session = fx.path("session");
    let s = snap(&paths, &session, cc(), &sel, p).unwrap();
    assert!(session.join("plugins/act101").is_dir());
    assert!(!session.join("plugins/act-lite").exists());
    assert_eq!(names(&s), ["act101"]);
    assert_eq!(mcp_of(&s, "act101"), ["act101"]);
    assert_eq!(s.lines, [LINE_A]);
    assert!(!s.lines.iter().any(|l| l == "plugin zygo:act-lite: act-lite not found"), "{:?}", s.lines);
    assert!(s.details.is_empty(), "{:?}", s.details);
    assert!(!s.lines.iter().any(|l| l == "plugins: partial"), "{:?}", s.lines);
    let d = delivered_in(&paths, &sel, p, far()).unwrap();
    assert_eq!(ids(&d), ["act101:act101"]);
    assert_eq!(d.lines, [LINE_A]);
    assert_eq!(d.choice.as_deref(), Some(LINE_A));
    assert!(d.details.is_empty(), "{:?}", d.details);
    drop(d);
    // The control: with no `PATH`, act101 is not available (item 10).
    let s = snap(&paths, &fx.path("s-none"), cc(), &sel, None).unwrap();
    assert_eq!(s.lines, [line_b("act"), "plugin zygo:act-lite: act-lite not found".to_string()]);
}

#[test] // NP§13 item 7
fn np_choice_both_available_gives_act101_and_line_a() {
    assert_act101_and_line_a(&Fx::new(), &["act", "act-lite"]);
}

#[test] // NP§13 item 8
fn np_choice_without_act_lite_program_gives_act101_and_no_missing_line() {
    assert_act101_and_line_a(&Fx::new(), &["act"]);
}

#[test] // NP§13 item 9
fn np_choice_without_act_gives_act_lite_and_line_b() {
    let fx = Fx::new();
    let (paths, cfg) = nav_store(&fx, "");
    let sel = selection(&cfg, None);
    let bin = nav_bin(&fx, &["act-lite"]);
    let p = Some(bin.as_os_str());
    let session = fx.path("session");
    let s = snap(&paths, &session, cc(), &sel, p).unwrap();
    assert!(session.join("plugins/act-lite").is_dir());
    assert!(!session.join("plugins/act101").exists());
    assert_eq!(names(&s), ["act-lite"]);
    assert_eq!(mcp_of(&s, "act-lite"), ["act-lite"]);
    assert_eq!(s.lines, [line_b("act")]);
    assert!(!s.lines.iter().any(|l| l == "plugin act101:act101: act not found"), "{:?}", s.lines);
    assert!(s.details.is_empty(), "{:?}", s.details);
    let d = delivered_in(&paths, &sel, p, far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert_eq!(d.lines, [line_b("act")]);
    assert_eq!(d.choice, Some(line_b("act")));
}

#[test] // NP§13 item 10
fn np_choice_without_either_program_gives_act_lite_with_no_server() {
    let fx = Fx::new();
    let (paths, cfg) = nav_store(&fx, "");
    let sel = selection(&cfg, None);
    let empty = nav_bin(&fx, &[]);
    let s = snap(&paths, &fx.path("session"), cc(), &sel, Some(empty.as_os_str())).unwrap();
    assert_eq!(names(&s), ["act-lite"]);
    assert!(mcp_of(&s, "act-lite").is_empty());
    assert_eq!(s.lines, [line_b("act"), "plugin zygo:act-lite: act-lite not found".to_string()]);
    assert!(s.details.is_empty(), "{:?}", s.details);
    let d = delivered_in(&paths, &sel, Some(empty.as_os_str()), far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert_eq!(d.choice, Some(line_b("act")));
}

#[test] // D33: act101 passes the delivery checks but has no MCP server: line B′
fn np_choice_act101_without_a_server_is_left_out() {
    let fx = Fx::new();
    let bare = PluginSpec::new("act101").file("scripts/run.sh", "echo one\n");
    let (paths, cfg) = nav_market(&fx, bare, "", &["act101", "act-lite"]);
    let sel = selection(&cfg, None);
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let p = Some(bin.as_os_str());
    let s = snap(&paths, &fx.path("session"), cc(), &sel, p).unwrap();
    assert_eq!(names(&s), ["act-lite"]);
    assert_eq!(s.lines, [LINE_B_NO_SERVER]);
    let d = delivered_in(&paths, &sel, p, far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert_eq!(d.choice.as_deref(), Some(LINE_B_NO_SERVER));
    drop(d);
    // A `.mcp.json` with no server is the same case.
    let fx = Fx::new();
    let empty_servers = PluginSpec::new("act101").file(".mcp.json", mcp(serde_json::json!({}))).file("scripts/run.sh", "echo one\n");
    let (paths, cfg) = nav_market(&fx, empty_servers, "", &["act101", "act-lite"]);
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let d = delivered_in(&paths, &selection(&cfg, None), Some(bin.as_os_str()), far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert_eq!(d.lines, [LINE_B_NO_SERVER]);
}

#[test] // NP§13 item 11 (NP§6.1 table row 5)
fn np_choice_act101_not_approved_gives_act_lite_and_no_choice_line() {
    let fx = Fx::new();
    let (paths, cfg) = nav_market(&fx, nav_spec("act101", "act"), "", &["act-lite"]);
    let sel = selection(&cfg, None);
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let p = Some(bin.as_os_str());
    let want = ["plugin act101:act101: code needs approval; run zygo plugins approve act101:act101"];
    let s = snap(&paths, &fx.path("session"), cc(), &sel, p).unwrap();
    assert_eq!(names(&s), ["act-lite"]);
    assert_eq!(s.lines, want);
    let d = delivered_in(&paths, &sel, p, far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert_eq!(d.lines, want);
    assert_eq!(d.choice, None);
}

#[test] // NP§6.1 table row 6
fn np_choice_act101_store_copy_changed_gives_act_lite_and_no_choice_line() {
    let fx = Fx::new();
    let (paths, cfg) = nav_store(&fx, "");
    let f = paths.plugin_store.join("act101/act101/1.0.0/scripts/run.sh");
    let mut b = std::fs::read(&f).unwrap();
    b.push(b'x');
    std::fs::write(&f, b).unwrap();
    let sel = selection(&cfg, None);
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let p = Some(bin.as_os_str());
    let s = snap(&paths, &fx.path("session"), cc(), &sel, p).unwrap();
    assert_eq!(names(&s), ["act-lite"]);
    assert_eq!(s.details, ["plugin act101:act101: store copy differs from its manifest; run zygo plugins sync"]);
    assert_eq!(s.lines, ["plugins: partial"]);
    let d = delivered_in(&paths, &sel, p, far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert_eq!(d.choice, None);
}

#[test] // NP§6.1 table row 7
fn np_choice_act_lite_not_a_candidate_gives_act101_and_no_choice_line() {
    let fx = Fx::new();
    let (paths, cfg) = nav_market(&fx, nav_spec("act101", "act"), "", &["act101"]);
    let sel = selection(&cfg, None);
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let p = Some(bin.as_os_str());
    let want = ["plugin zygo:act-lite: code needs approval; run zygo plugins approve zygo:act-lite"];
    let s = snap(&paths, &fx.path("session"), cc(), &sel, p).unwrap();
    assert_eq!(names(&s), ["act101"]);
    assert_eq!(s.lines, want);
    let d = delivered_in(&paths, &sel, p, far()).unwrap();
    assert_eq!(ids(&d), ["act101:act101"]);
    assert_eq!(d.lines, want);
    assert_eq!(d.choice, None);
}

#[test] // NP§13 item 12
fn np_choice_only_one_navigation_plugin_is_as_today() {
    let fx = Fx::new();
    let (paths, _) = nav_store(&fx, "");
    let only_act101 = selection(&nav_cfg(&fx, "[plugins]\ndisable = [\"zygo:act-lite\"]\n"), None);
    let empty = nav_bin(&fx, &[]);
    let s = snap(&paths, &fx.path("s1"), cc(), &only_act101, Some(empty.as_os_str())).unwrap();
    assert_eq!(names(&s), ["act101"]);
    let a = &s.plugins[0];
    assert_eq!(a.skills, ["hello"]);
    assert!(a.mcp.is_empty());
    assert_eq!(s.lines, ["plugin act101:act101: act not found"]);
    assert_eq!(delivered_in(&paths, &only_act101, Some(empty.as_os_str()), far()).unwrap().choice, None);

    let only_lite = selection(&nav_cfg(&fx, "[plugins]\ndisable = [\"act101:act101\"]\n"), None);
    let bin = nav_bin(&fx, &["act-lite"]);
    let s = snap(&paths, &fx.path("s2"), cc(), &only_lite, Some(bin.as_os_str())).unwrap();
    assert_eq!(names(&s), ["act-lite"]);
    assert!(s.lines.is_empty(), "{:?}", s.lines);
    let d = delivered_in(&paths, &only_lite, Some(bin.as_os_str()), far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert_eq!(d.choice, None);
}

#[test] // NP§13 item 13 (NP§6.4)
fn np_choice_profile_chooses() {
    let fx = Fx::new();
    let (paths, _) = nav_store(&fx, "");
    // NP§13 item 13: a user config that enables act101 (act-lite is the marketplace default), under the profile.
    let a = Repo { dir: fx.path("origin-act101") }.src();
    let z = Repo { dir: fx.path("origin-zygo") }.src();
    let cfg = merged(
        &fx,
        &(mp("act101", &a, "v1.0.0", None, &[]) + &mp("zygo", &z, "v1.0.0", None, &["act-lite"]) + "[plugins]\nenable = [\"act101:act101\"]\n"),
        None,
    );
    let base = selection(&cfg, None);
    assert!(base.default_on.contains(&"zygo:act-lite".parse::<zygo_plugins::select::PluginId>().unwrap()), "{:?}", base.default_on);
    assert!(!base.default_on.contains(&"act101:act101".parse::<zygo_plugins::select::PluginId>().unwrap()), "{:?}", base.default_on);
    assert!(base.selected.contains(&"act101:act101".parse::<zygo_plugins::select::PluginId>().unwrap()), "{:?}", base.selected);
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let p = Some(bin.as_os_str());
    let profile =
        |m: &[(&str, bool)]| zygo_config::profile::Profile { plugins: m.iter().map(|(k, v)| (k.to_string(), *v)).collect(), ..Default::default() };
    let lite = profile(&[("zygo:act-lite", true), ("act101:act101", false)]);
    let s = snap(&paths, &fx.path("s1"), cc(), &selection(&cfg, Some(&lite)), p).unwrap();
    assert_eq!(names(&s), ["act-lite"]);
    assert!(s.lines.is_empty(), "{:?}", s.lines);
    let both = profile(&[("zygo:act-lite", true)]);
    let s = snap(&paths, &fx.path("s2"), cc(), &selection(&cfg, Some(&both)), p).unwrap();
    assert_eq!(names(&s), ["act101"]);
    assert_eq!(s.lines, [LINE_A]);
}

#[test] // NP§13 item 14 (NP§6.6 hostile input 1)
fn np_choice_line_b_escapes_the_command() {
    let fx = Fx::new();
    let (paths, cfg) = nav_market(&fx, nav_spec("act101", &format!("act{FORGED}")), "", &["act101", "act-lite"]);
    let bin = nav_bin(&fx, &["act-lite"]);
    let s = snap(&paths, &fx.path("session"), cc(), &selection(&cfg, None), Some(bin.as_os_str())).unwrap();
    assert_eq!(s.lines, [line_b(&format!("act{FORGED_ESC}"))]);
    assert!(!s.lines.iter().any(|l| l.contains('\u{1b}') || l.contains('\n')), "{:?}", s.lines);
}

#[test] // NP§13 item 16 (NP-D10): a required navigation plugin can be left out
fn np_choice_required_act_lite_is_left_out() {
    let fx = Fx::new();
    let (paths, _) = nav_store(&fx, "");
    let a = Repo { dir: fx.path("origin-act101") }.src();
    let z = Repo { dir: fx.path("origin-zygo") }.src();
    let cfg = merged(
        &fx,
        "",
        Some(&(mp("act101", &a, "v1.0.0", None, &["act101"]) + &mp("zygo", &z, "v1.0.0", None, &[]) + "required = [\"act-lite\"]\n")),
    );
    let sel = selection(&cfg, None);
    assert!(sel.required.contains(&"zygo:act-lite".parse::<zygo_plugins::select::PluginId>().unwrap()), "{:?}", sel.required);
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let s = snap(&paths, &fx.path("session"), cc(), &sel, Some(bin.as_os_str())).unwrap();
    assert_eq!(names(&s), ["act101"]);
    assert_eq!(s.lines, [LINE_A]);
}

#[test] // NP§13 item 15 (NP§6.2, NP-D6)
fn np_choice_plugins_list_prints_line_a_once() {
    let fx = Fx::new();
    let (paths, _) = nav_store(&fx, "");
    // A manifest entry `act101:zygo`, selected, gives one delivery detail.
    let mut m = read_manifest(&paths.plugin_store).unwrap().unwrap();
    let mut e = m.plugins.iter().find(|e| e.plugin == "act-lite" && e.marketplace == "zygo").unwrap().clone();
    e.plugin = "zygo".into();
    e.marketplace = "act101".into();
    copy_tree(&paths.plugin_store.join("zygo/act-lite/1.0.0"), &paths.plugin_store.join("act101/zygo/1.0.0"));
    m.plugins.push(e);
    write_manifest(&paths.plugin_store, &m).unwrap();
    let detail = "  plugin act101:zygo: name zygo is reserved";
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let p = Some(bin.as_os_str());
    let l = list(&nav_cfg(&fx, "[plugins]\nenable = [\"act101:zygo\"]\n"), None, &paths, p);
    let line = format!("  {LINE_A}");
    assert_eq!(l.iter().filter(|x| **x == line).count(), 1, "{l:?}");
    // After the three rows, before the detail.
    assert_eq!(l.len(), 5, "{l:?}");
    assert!(l[1].starts_with("act101:zygo 1.0.0"), "{l:?}");
    assert_eq!(l[3], line, "{l:?}");
    assert_eq!(l[4], detail, "{l:?}");
    // The rows do not change, apart from the status word of the disabled plugin.
    let off = list(&nav_cfg(&fx, "[plugins]\nenable = [\"act101:zygo\"]\ndisable = [\"zygo:act-lite\"]\n"), None, &paths, p);
    assert!(!off.iter().any(|x| x.contains("left out")), "{off:?}");
    assert_eq!(off.last().map(String::as_str), Some(detail), "{off:?}");
    assert_eq!(l[2], off[2].replace("(disabled)", "(default)"));
    assert!(l[2].starts_with("zygo:act-lite 1.0.0 (default)"), "{l:?}");
    assert_eq!(l[0], off[0]);
    assert_eq!(l[1], off[1]);
}

// ---- MK-4: the act101 startup rule (marketplace design MK§6.6) ----
//
// The rows: `user` (case 1: a user marketplace delivers a plugin named act101), `user_unusable` (case 1, its command is
// not found: choice line B), `own` (case 2: the client's own installed-plugins file holds act101), `own_and_unusable`
// (both: case 2 decides), `none` (no act101: act-lite is delivered), `act_program` (the program `act` alone does not
// count), `own_file` (the reader of the installed-plugins file). The client rows run for Claude Code (`_cc`) and, where
// the row applies, for OpenCode (`_oc`; it has case 1 only).

const MK_LINE_USER: &str = "plugin zygo:act-lite: left out; vendor:act101 is the navigation plugin";
const MK_LINE_OWN: &str = "plugin zygo:act-lite: left out; act101 is installed in Claude Code";

fn oc() -> Agent {
    "opencode".parse::<Agent>().unwrap()
}

/// The marketplace `zygo` with act-lite (approved), and, when `act101` is `Some`, the marketplace `vendor` with it
/// (approved). The marketplace name `vendor` is not `act101`: the match is by plugin name.
fn mk_store(fx: &Fx, act101: Option<PluginSpec>) -> (zygo_core::paths::Paths, zygo_config::Merged) {
    let lite = [nav_spec("act-lite", "act-lite")];
    let mut markets: Vec<(&str, &[PluginSpec])> = vec![("zygo", &lite)];
    let own = act101.map(|a| [a]);
    if let Some(o) = &own {
        markets.push(("vendor", o));
    }
    let (paths, cfg) = stored_multi(fx, &markets, "");
    approve(&paths, "zygo", "act-lite");
    if own.is_some() {
        approve(&paths, "vendor", "act101");
    }
    (paths, cfg)
}

/// A client config folder whose installed-plugins file holds `keys`.
fn mk_client_dir(fx: &Fx, keys: &[&str]) -> PathBuf {
    let dir = fx.path("client");
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    let plugins: serde_json::Map<String, serde_json::Value> = keys.iter().map(|k| (k.to_string(), serde_json::json!([]))).collect();
    std::fs::write(dir.join("plugins/installed_plugins.json"), serde_json::json!({"version": 2, "plugins": plugins}).to_string()).unwrap();
    dir
}

fn mk_own(fx: &Fx, agent: Agent, keys: &[&str]) -> Option<String> {
    zygo_plugins::select::client_own_act101(agent.spec(), &mk_client_dir(fx, keys))
}

#[test] // row `user`, Claude Code
fn mk_nav_user_act101_leaves_act_lite_out_cc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, Some(nav_spec("act101", "act")));
    let sel = selection(&cfg, None);
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let session = fx.path("session");
    let s = snap(&paths, &session, cc(), &sel, Some(bin.as_os_str())).unwrap();
    assert_eq!(names(&s), ["act101"]);
    assert!(!session.join("plugins/act-lite").exists());
    assert_eq!(s.lines, [MK_LINE_USER]);
}

#[test] // row `user`, OpenCode
fn mk_nav_user_act101_leaves_act_lite_out_oc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, Some(nav_spec("act101", "act")));
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let d = delivered_in(&paths, &selection(&cfg, None), Some(bin.as_os_str()), far()).unwrap();
    assert_eq!(ids(&d), ["vendor:act101"]);
    assert_eq!(d.lines, [MK_LINE_USER]);
    assert_eq!(oc().spec().installed_plugins, None);
}

#[test] // row `user_unusable`, Claude Code: choice line B, act-lite stays
fn mk_nav_user_unusable_keeps_act_lite_cc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, Some(nav_spec("act101", "act")));
    let sel = selection(&cfg, None);
    let bin = nav_bin(&fx, &["act-lite"]);
    let s = snap(&paths, &fx.path("session"), cc(), &sel, Some(bin.as_os_str())).unwrap();
    assert_eq!(names(&s), ["act-lite"]);
    assert_eq!(s.lines, ["plugin vendor:act101: left out, act not found; zygo:act-lite is the navigation plugin"]);
}

#[test] // row `user_unusable`, OpenCode
fn mk_nav_user_unusable_keeps_act_lite_oc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, Some(nav_spec("act101", "act")));
    let bin = nav_bin(&fx, &["act-lite"]);
    let d = delivered_in(&paths, &selection(&cfg, None), Some(bin.as_os_str()), far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert_eq!(d.lines, ["plugin vendor:act101: left out, act not found; zygo:act-lite is the navigation plugin"]);
}

#[test] // row `own`, Claude Code: a client-own act101 leaves act-lite out, with the case 2 line
fn mk_nav_own_act101_leaves_act_lite_out_cc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, None);
    let mut sel = selection(&cfg, None);
    sel.client_act101 = mk_own(&fx, cc(), &["act101@act101-marketplace"]);
    assert_eq!(sel.client_act101.as_deref(), Some("Claude Code"));
    let bin = nav_bin(&fx, &["act-lite"]);
    let session = fx.path("session");
    let s = snap(&paths, &session, cc(), &sel, Some(bin.as_os_str())).unwrap();
    assert_eq!(names(&s), Vec::<&str>::new());
    assert!(!session.join("plugins/act-lite").exists());
    assert_eq!(s.lines, [MK_LINE_OWN]);
    assert!(s.details.is_empty(), "{:?}", s.details);
}

#[test] // row `own`, OpenCode: no installed-plugins file, so no case 2
fn mk_nav_own_act101_does_not_apply_to_opencode_oc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, None);
    assert_eq!(mk_own(&fx, oc(), &["act101@x"]), None);
    let bin = nav_bin(&fx, &["act-lite"]);
    let d = delivered_in(&paths, &selection(&cfg, None), Some(bin.as_os_str()), far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert!(d.lines.is_empty(), "{:?}", d.lines);
}

#[test] // row `own_and_unusable`: a user act101 with no command and a client-own one: case 2 decides
fn mk_nav_own_and_unusable_user_act101_leaves_act_lite_out_cc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, Some(nav_spec("act101", "act")));
    let mut sel = selection(&cfg, None);
    sel.client_act101 = mk_own(&fx, cc(), &["act101@x"]);
    let bin = nav_bin(&fx, &["act-lite"]);
    let s = snap(&paths, &fx.path("session"), cc(), &sel, Some(bin.as_os_str())).unwrap();
    assert!(!names(&s).contains(&"act-lite"), "{:?}", names(&s));
    assert_eq!(s.lines.iter().filter(|l| *l == MK_LINE_OWN).count(), 1, "{:?}", s.lines);
    assert!(!s.lines.iter().any(|l| l.contains("is the navigation plugin")), "{:?}", s.lines);
}

#[test] // row `none`, Claude Code: no act101, act-lite is delivered as each default plugin is
fn mk_nav_none_delivers_act_lite_cc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, None);
    let bin = nav_bin(&fx, &["act-lite"]);
    let s = snap(&paths, &fx.path("session"), cc(), &selection(&cfg, None), Some(bin.as_os_str())).unwrap();
    assert_eq!(names(&s), ["act-lite"]);
    assert_eq!(mcp_of(&s, "act-lite"), ["act-lite"]);
    assert!(s.lines.is_empty(), "{:?}", s.lines);
}

#[test] // row `none`, OpenCode
fn mk_nav_none_delivers_act_lite_oc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, None);
    let bin = nav_bin(&fx, &["act-lite"]);
    let d = delivered_in(&paths, &selection(&cfg, None), Some(bin.as_os_str()), far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert!(d.lines.is_empty() && d.choice.is_none(), "{:?}", d.lines);
}

#[test] // row `act_program`: the program `act` alone does not count (Claude Code)
fn mk_nav_act_program_alone_does_not_count_cc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, None);
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let s = snap(&paths, &fx.path("session"), cc(), &selection(&cfg, None), Some(bin.as_os_str())).unwrap();
    assert_eq!(names(&s), ["act-lite"]);
    assert!(s.lines.is_empty(), "{:?}", s.lines);
}

#[test] // row `act_program` (OpenCode)
fn mk_nav_act_program_alone_does_not_count_oc() {
    let fx = Fx::new();
    let (paths, cfg) = mk_store(&fx, None);
    let bin = nav_bin(&fx, &["act", "act-lite"]);
    let d = delivered_in(&paths, &selection(&cfg, None), Some(bin.as_os_str()), far()).unwrap();
    assert_eq!(ids(&d), ["zygo:act-lite"]);
    assert!(d.lines.is_empty(), "{:?}", d.lines);
}

#[test] // row `own_file`: the plugin name decides; a bad or missing file is no case 2
fn mk_nav_own_file_reads_the_plugin_name_only_cc() {
    let fx = Fx::new();
    assert_eq!(mk_own(&fx, cc(), &["act101@a", "other@b"]).as_deref(), Some("Claude Code"));
    assert_eq!(mk_own(&fx, cc(), &["other@act101", "act101-extra@m", "my-act101@m"]), None);
    assert_eq!(mk_own(&fx, cc(), &[]), None);
    let dir = mk_client_dir(&fx, &["act101@a"]);
    let f = dir.join("plugins/installed_plugins.json");
    for bad in ["", "not json", "[]", "{\"plugins\": 3}", "{\"plugins\": [\"act101@a\"]}"] {
        std::fs::write(&f, bad).unwrap();
        assert_eq!(zygo_plugins::select::client_own_act101(cc().spec(), &dir), None, "{bad:?}");
    }
    assert_eq!(zygo_plugins::select::client_own_act101(cc().spec(), &fx.path("no-such-dir")), None);
}

// ---- MK-8: the client plugin `zygo` comes from the marketplace `zygo` (MK§6.7) ----

/// The plugin `zygo` as a marketplace spec: the files of `embedded::files`, the way `scripts/build-marketplace.sh`
/// writes them, with the version of the test marketplace in its manifest.
fn client_spec() -> PluginSpec {
    let version = format!("\"version\": \"{}\"", env!("CARGO_PKG_VERSION"));
    embedded::files().into_iter().fold(PluginSpec::new("zygo"), |s, (rel, bytes)| {
        let bytes = if rel == ".claude-plugin/plugin.json" {
            String::from_utf8(bytes).unwrap().replace(&version, "\"version\": \"1.0.0\"").into_bytes()
        } else {
            bytes
        };
        s.file(Box::leak(rel.into_boxed_str()), bytes)
    })
}

#[test]
fn mk_client_plugin_reserved_names() {
    assert!(!embedded::is_reserved("zygo", "zygo"));
    assert!(embedded::is_reserved("team", "zygo"));
    assert!(embedded::is_reserved("act101", "zygo"));
    assert!(!embedded::is_reserved("team", "demo"));
    assert!(!embedded::is_reserved("zygo", "act-lite"));
}

#[test]
fn mk_client_plugin_is_delivered_from_the_marketplace_zygo_with_no_approval() {
    let fx = Fx::new();
    let (paths, cfg) = stored_multi(&fx, &[("zygo", &[client_spec()])], "");
    let sel = selection(&cfg, None);
    assert!(sel.default_on.iter().any(|id| id.to_string() == "zygo:zygo"));
    // no approval of any kind was given: the plugin has no code and no digest
    assert_eq!(entry_of(&paths, "zygo", "zygo").digest, None);
    let d = delivered_in(&paths, &sel, None, far()).unwrap();
    assert_eq!(ids(&d), ["zygo:zygo"]);
    assert!(d.lines.is_empty() && d.details.is_empty(), "{:?} {:?}", d.lines, d.details);
    let session = fx.path("session");
    let s = snap(&paths, &session, cc(), &sel, None).unwrap();
    assert!(s.lines.is_empty() && s.details.is_empty(), "{:?} {:?}", s.lines, s.details);
    assert_eq!(s.plugins.len(), 1);
    let p = &s.plugins[0];
    assert_eq!((p.marketplace.as_str(), p.name.as_str()), ("zygo", "zygo"));
    assert_eq!(p.dir, Some(session.join("plugins/zygo")));
    // the client names stay: /zygo:<verb> (one command file for each verb) and the skill zygo:zygo-cli
    assert_eq!(p.commands.len(), VERB_SPECS.len());
    for v in VERB_SPECS {
        assert!(session.join(format!("plugins/zygo/commands/{}.md", v.name)).is_file(), "{}", v.name);
        assert!(p.commands.iter().any(|c| c == v.name), "{}", v.name);
    }
    assert!(p.skills.iter().any(|k| k == "zygo-cli"), "{:?}", p.skills);
    assert_eq!(std::fs::read(session.join("plugins/zygo/skills/zygo-cli/SKILL.md")).unwrap(), file("skills/zygo-cli/SKILL.md").into_bytes());
}

#[test]
fn mk_client_plugin_of_another_marketplace_is_refused_at_sync_and_at_delivery() {
    let fx = Fx::new();
    let r = build_market(&fx, "origin", &[client_spec(), PluginSpec::new("demo")]);
    let cfg = merged(&fx, &mp("team", &r.src(), "v1.0.0", None, &["demo", "zygo"]), None);
    let paths = paths(&fx);
    let rep = zygo_plugins::sync::sync_with(&cfg, &paths, WIDE_TOTAL, &opts(&fx));
    assert_eq!(rep.failures, [("team:zygo".to_string(), "plugin name zygo is reserved".to_string())]);
    // a planted store entry is not delivered either
    plant_zygo(&paths);
    let s = snap(&paths, &fx.path("session"), cc(), &selection(&cfg, None), None).unwrap();
    assert_eq!(s.details, vec!["plugin team:zygo: name zygo is reserved"]);
    assert_eq!(names(&s), ["demo"]);
    assert!(!fx.path("session/plugins/zygo").exists());
}

#[test]
fn mk_client_plugin_missing_from_the_store_is_not_in_the_snapshot() {
    let fx = Fx::new();
    let (paths, cfg) = stored_multi(&fx, &[("zygo", &[client_spec()])], "");
    std::fs::remove_dir_all(paths.plugin_store.join("zygo/zygo")).unwrap();
    let s = snap(&paths, &fx.path("session"), cc(), &selection(&cfg, None), None).unwrap();
    assert!(s.plugins.is_empty() && !fx.path("session/plugins/zygo").exists());
}
