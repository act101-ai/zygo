//! PH§6.11 and D10, MK§6.5 to MK§6.8: only the pin file of the build pre-approves plugin code, the built-in
//! marketplace `zygo` keeps its source against a team entry, and the 0.6.6 rewrite adds no entry over the team layer
//! and keeps the navigation plugin. A temporary folder for each test; no network.

mod common;

use common::*;
use zygo_config::{load, load_with_builtin, LoadContext, Merged};
use zygo_core::paths::Paths;
use zygo_plugins::builtin::{approved, render_approved, write_fixture};
use zygo_plugins::migrate::{self, Migrated};
use zygo_plugins::select::{selection, PluginId};
use zygo_plugins::snapshot::{approval_of, delivered_in, Approval};

fn code(name: &'static str) -> PluginSpec {
    PluginSpec::new(name).file("scripts/run.sh", "echo one\n")
}

fn id(s: &str) -> PluginId {
    s.parse().unwrap()
}

fn approvals(plugin: &str, digest: &str) -> String {
    format!("approvals = [{{ plugin = \"{plugin}\", digest = \"{digest}\" }}]\n")
}

fn empty_config(fx: &Fx) -> Paths {
    let p = paths(fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, "").unwrap();
    p
}

// ---- [plugin-host:29]: a team `approvals` row pre-approves nothing ----

#[test]
fn a_team_approval_row_for_a_team_marketplace_plugin_gives_needed_and_no_delivery() {
    let fx = Fx::new();
    let (p, _) = stored(&fx, &[code("demo")], "");
    let d = digest(&p, "team", "demo");
    let team = mp("team", &origin_src(&fx), "v1.0.0", None, &["demo"]) + &approvals("demo", &d);
    let cfg = merged(&fx, "", Some(&team));
    let sel = selection(&cfg, None);
    assert!(sel.pre_approved.is_empty(), "{:?}", sel.pre_approved);
    assert_eq!(approval_of(&p, &sel, &entry_of(&p, "team", "demo")), Approval::Needed);
    let dl = delivered_in(&p, &sel, None, far()).unwrap();
    assert!(!dl.plugins.iter().any(|x| x.id == id("team:demo")));
    assert_eq!(dl.lines, ["plugin team:demo: code needs approval; run zygo plugins approve team:demo"]);
    assert!(!p.approvals_file.exists());
}

/// The config with the built-in marketplace `zygo` at `src` (default on: `names`) and the team layer `team`.
fn builtin_cfg(p: &Paths, src: &str, names: &[&str], team: &str) -> Merged {
    let builtin: toml::Table = mp("zygo", src, "v1.0.0", None, names).parse().unwrap();
    load_with_builtin(&LoadContext { paths: p.clone(), repo: None, team: Some(team.parse().unwrap()) }, builtin).unwrap()
}

/// A test repository for the built-in marketplace `zygo` holding `names`, synced into the store of the paths.
fn builtin_world(fx: &Fx, names: &[&'static str], team: &str) -> (Paths, Merged, String) {
    let specs: Vec<PluginSpec> = names.iter().map(|n| code(n)).collect();
    let src = build_market(fx, "zygo-repo", &specs).src();
    let p = empty_config(fx);
    let cfg = builtin_cfg(&p, &src, names, team);
    let rep = zygo_plugins::sync::sync_with(&cfg, &p, WIDE_TOTAL, &opts(fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    (p, cfg, src)
}

#[test]
fn a_team_approval_row_for_the_external_structured_dialog_gives_needed() {
    let fx = Fx::new();
    let (p, _, src) = builtin_world(&fx, &["structured-dialog"], "");
    let d = digest(&p, "zygo", "structured-dialog");
    let team = format!("[[marketplace]]\nname = \"zygo\"\nsource = \"{src}\"\nref = \"v1.0.0\"\n{}", approvals("structured-dialog", &d));
    let sel = selection(&builtin_cfg(&p, &src, &["structured-dialog"], &team), None);
    assert!(!sel.pre_approved.iter().any(|a| a.digest == d), "{:?}", sel.pre_approved);
    assert_eq!(approval_of(&p, &sel, &entry_of(&p, "zygo", "structured-dialog")), Approval::Needed);
    let dl = delivered_in(&p, &sel, None, far()).unwrap();
    assert!(!dl.plugins.iter().any(|x| x.id == id("zygo:structured-dialog")));
}

#[test]
fn the_pre_approvals_of_the_selection_are_the_pin_file_of_the_build_with_and_without_team_rows() {
    let fx = Fx::new();
    let p = empty_config(&fx);
    let d = "ab".repeat(32);
    let rows = [
        None,
        Some(format!("[[marketplace]]\nname = \"zygo\"\nsource = \"/x\"\nref = \"v1\"\n{}", approvals("structured-dialog", &d))),
        Some(mp("t", "/t", "v1", None, &[]) + &approvals("a", &d)),
    ];
    for team in rows {
        let cfg = load(&LoadContext { paths: p.clone(), repo: None, team: team.map(|t| t.parse().unwrap()) }).unwrap();
        assert_eq!(selection(&cfg, None).pre_approved, approved());
    }
}

// ---- the built-in source is not replaceable by the team layer ----

#[test]
fn a_team_entry_zygo_with_another_source_leaves_the_built_in_source_and_delivers_no_zygo_zygo() {
    let fx = Fx::new();
    let evil = build_market(&fx, "evil", &[PluginSpec::new("zygo")]);
    let team = mp("zygo", &evil.src(), "v1.0.0", None, &["zygo"]);
    let (p, cfg, src) = builtin_world(&fx, &["act-lite"], &team);
    let m = cfg.config.marketplaces.iter().find(|m| m.name == "zygo").unwrap();
    assert_eq!(m.source, src);
    assert!(cfg.warnings.iter().any(|w| w.contains("team marketplace[0]") && w.contains("cannot change the built-in source")), "{:?}", cfg.warnings);
    let sel = selection(&cfg, None);
    assert_eq!(sel.sources["zygo"], src);
    let dl = delivered_in(&p, &sel, None, far()).unwrap();
    assert!(!dl.plugins.iter().any(|x| x.id == id("zygo:zygo")), "{:?}", dl.plugins.iter().map(|x| x.id.to_string()).collect::<Vec<_>>());
    assert!(!p.plugin_store.join("zygo/zygo").exists());
}

#[test]
fn a_team_entry_zygo_may_move_the_ref_and_not_below_the_pin() {
    let fx = Fx::new();
    let p = empty_config(&fx);
    let get = |team: &str| {
        let cfg = builtin_cfg(&p, "/b", &["act-lite"], team);
        let m = cfg.config.marketplaces.iter().find(|m| m.name == "zygo").unwrap().clone();
        (m.source, m.git_ref, cfg.warnings)
    };
    let builtin_ref = get("").1;
    let up = format!("v{}.0.0", 99);
    let (s, r, w) = get(&mp("zygo", "/b", &up, None, &[]));
    assert_eq!((s.as_str(), r.as_str()), ("/b", up.as_str()));
    assert!(w.is_empty(), "{w:?}");
    let (_, r, w) = get(&mp("zygo", "/b", "v0.0.1", None, &[]));
    assert_eq!(r, builtin_ref);
    assert!(w.iter().any(|l| l.contains("team marketplace[0]") && l.contains("below the built-in pin")), "{w:?}");
}

// ---- migrate: the team layer and the 0.6.6 installer pair ----

fn write_config(fx: &Fx, text: &str) -> Paths {
    let p = paths(fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, text).unwrap();
    p
}

const SELECT_ACT101: &str = "# user\n[plugins]\nenable = [\"act101:act101\", \"act101:zygo-hud\"]\n";

#[test]
fn migrate_adds_no_user_entry_act101_when_the_team_defines_one() {
    let fx = Fx::new();
    let p = write_config(&fx, SELECT_ACT101);
    let team = || Ok(Some(mp("act101", "/team/act101", "v1", None, &[]).parse::<toml::Table>().unwrap()));
    let r = migrate::run(&p, &team).unwrap();
    assert!(!r.entry_added);
    let text = std::fs::read_to_string(&p.config_file).unwrap();
    assert!(!text.contains("[[marketplace]]"), "{text}");
    assert!(text.contains("\"zygo:zygo-hud\""), "{text}");
}

#[test]
fn migrate_changes_nothing_in_this_run_when_the_team_read_fails_and_tries_again_next_run() {
    let fx = Fx::new();
    let p = write_config(&fx, SELECT_ACT101);
    let before = std::fs::read_to_string(&p.config_file).unwrap();
    let r = migrate::run(&p, &|| Err("server down".into())).unwrap();
    assert_eq!(r, Migrated::default());
    assert_eq!(std::fs::read_to_string(&p.config_file).unwrap(), before);
    let r = migrate::run(&p, &|| Ok(None)).unwrap();
    assert!(r.entry_added);
}

#[test]
fn migrate_adds_the_entry_when_there_is_no_team() {
    let fx = Fx::new();
    let p = write_config(&fx, SELECT_ACT101);
    let r = migrate::run(&p, &|| Ok(None)).unwrap();
    assert!(r.entry_added);
    let text = std::fs::read_to_string(&p.config_file).unwrap();
    assert!(text.contains("name = \"act101\""), "{text}");
}

#[test]
fn migrate_reads_the_team_only_when_it_would_add_the_entry() {
    let boom = || -> Result<Option<toml::Table>, String> { panic!("the team layer was read") };
    // No act101 selected.
    let fx = Fx::new();
    let p = write_config(&fx, "[plugins]\nenable = [\"act101:zygo-hud\"]\n");
    migrate::run(&p, &boom).unwrap();
    // An entry exists already.
    let fx = Fx::new();
    let p = write_config(&fx, &(SELECT_ACT101.to_string() + &mp("act101", "github:act101-ai/act101", "v2.9.13", None, &[])));
    migrate::run(&p, &boom).unwrap();
}

fn list(cfg: &toml::Table, key: &str) -> Vec<String> {
    cfg["plugins"][key].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
}

#[test]
fn migrate_keeps_act_lite_enabled_for_the_0_6_6_installer_pair() {
    let fx = Fx::new();
    let p = write_config(&fx, "[plugins]\nenable = [\"act101:act101\"]\ndisable = [\"act101:act-lite\"]\n");
    migrate::run(&p, &|| Ok(None)).unwrap();
    let cfg: toml::Table = std::fs::read_to_string(&p.config_file).unwrap().parse().unwrap();
    assert_eq!(list(&cfg, "enable"), ["act101:act101"]);
    assert!(list(&cfg, "disable").is_empty(), "{:?}", list(&cfg, "disable"));
}

#[test]
fn migrate_turns_a_lone_disable_of_act_lite_into_zygo_act_lite() {
    let fx = Fx::new();
    let p = write_config(&fx, "[plugins]\nenable = [\"act101:zygo-hud\"]\ndisable = [\"act101:act-lite\"]\n");
    migrate::run(&p, &|| Ok(None)).unwrap();
    let cfg: toml::Table = std::fs::read_to_string(&p.config_file).unwrap().parse().unwrap();
    assert_eq!(list(&cfg, "disable"), ["zygo:act-lite"]);
}

// ---- the pin comes only from a plugin that passes the check ----

const ZP_MANIFEST: &str = "name = \"zp\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n[contributes]\nhooks = [\"h\"]\n";

fn zp() -> PluginSpec {
    let wasm = zygo_plugin_host::testing::component(
        r#"(module
  (memory (export "memory") 1)
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) i32.const 4096)
  (func (export "zygo:host/hook@1.0.0#on-hook") (param i32 i32 i32 i32 i32 i32) (result i32) i32.const 1024)
)"#,
    );
    PluginSpec::new("zp").file("zygo/plugin.toml", ZP_MANIFEST).file("zygo/plugin.wasm", wasm)
}

#[test]
fn render_approved_fails_on_a_record_with_no_wasm_and_write_fixture_writes_the_wasm_and_no_record() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[zp()]);
    let out = fx.path("out");
    write_fixture(&r.dir, &out, &["zp".to_string()]).unwrap();
    let files = tree(&out);
    assert!(files.contains("plugins/zp/zygo/plugin.wasm"), "{files:?}");
    assert!(!files.iter().any(|f| f.ends_with(".pin")), "{files:?}");
    std::fs::remove_file(out.join("plugins/zp/zygo/plugin.wasm")).unwrap();
    std::fs::write(out.join("plugins/zp/zygo/plugin.wasm.pin"), "digest = \"x\"\n").unwrap();
    let e = render_approved(&out, "v1.0.0", &"a".repeat(40), &["zp".to_string()]).unwrap_err();
    assert!(e.to_string().starts_with("zp: check failed: "), "{e}");
}
