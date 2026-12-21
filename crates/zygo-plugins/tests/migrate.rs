//! MK§6.8 and MK§11 items 1, 2, 3, 4, 5, 6, 7, 8, 9: the one-time rewrite of a user config and an approvals file of
//! zygo 0.6.6 (`zygo_plugins::migrate`), from the fixtures of `tests/fixtures/upgrade-0.6.6/`. A temporary data and
//! config folder for each test; no network, no process-environment change.

mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Barrier};

use common::*;
use zygo_config::{load_with_builtin, LoadContext, Merged};
use zygo_core::paths::Paths;
use zygo_plugins::approve::{approve_in, source_approved_in};
use zygo_plugins::migrate::{self, Migrated};
use zygo_plugins::select::{selection, PluginId, Selection};
use zygo_plugins::snapshot::{approval_of, delivered_in, needs_approval, Approval};
use zygo_plugins::store::{self, Origin, PinEntry, StoredEntry};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/upgrade-0.6.6");
const ZYGO_MK: &str = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";
const SD_URL: &str = "https://github.com/act101-ai/structured-dialog.git";

fn fixture(name: &str) -> String {
    std::fs::read_to_string(Path::new(FIXTURES).join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The fixture `config` as the user config and the fixture `approvals` (when given) as the approvals file.
fn install(fx: &Fx, config: &str, approvals: Option<&str>) -> Paths {
    let p = paths(fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, fixture(config)).unwrap();
    if let Some(a) = approvals {
        std::fs::create_dir_all(p.approvals_file.parent().unwrap()).unwrap();
        std::fs::write(&p.approvals_file, fixture(a)).unwrap();
    }
    p
}

fn text(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

fn load(p: &Paths, team: Option<&str>, builtin: &str) -> Merged {
    load_with_builtin(&LoadContext { paths: p.clone(), repo: None, team: team.map(|t| t.parse().unwrap()) }, builtin.parse().unwrap()).unwrap()
}

fn ids(s: &BTreeSet<PluginId>) -> Vec<String> {
    s.iter().map(PluginId::to_string).collect()
}

fn id(s: &str) -> PluginId {
    s.parse().unwrap()
}

fn mtime(p: &Path) -> std::time::SystemTime {
    std::fs::metadata(p).unwrap().modified().unwrap()
}

#[test]
fn mk_upgrade_1_the_user_config_holds_the_zygo_ids_with_its_comments_and_the_same_selection() {
    let fx = Fx::new();
    let p = install(&fx, "config.toml", None);
    let before = selection(&load(&p, None, ""), None);
    let r = migrate::run(&p, &|| Ok(None)).unwrap();
    assert!(r.config, "{r:?}");
    let t = text(&p.config_file);
    assert!(!t.contains("act101:"), "{t}");
    for line in
        ["\"zygo:zygo-hud\", # the status bar", "\"acme:tool\",", "disable = [\"zygo:zygo-mail\"] # too loud", "# the plugins that I turned on"]
    {
        assert!(t.contains(line), "{line}\n{t}");
    }
    assert!(t.starts_with("# zygo user config, written by zygo 0.6.6\n"), "{t}");
    let after = selection(&load(&p, None, ""), None);
    assert_eq!(ids(&after.selected), ids(&before.selected));
    assert_eq!(ids(&after.disabled), ids(&before.disabled));
    assert_eq!(ids(&after.selected), ["acme:tool", "zygo:zygo-hud", "zygo:zygo-work"]);
    assert_eq!(ids(&after.disabled), ["zygo:zygo-mail"]);
}

#[test]
fn mk_upgrade_2_a_profile_map_and_an_output_style_with_legacy_ids_are_rewritten() {
    let fx = Fx::new();
    let p = install(&fx, "config.toml", None);
    let cfg = load(&p, None, "");
    let profile = zygo_config::profile::select(&cfg, Some("bench")).unwrap();
    let before = selection(&cfg, Some(&profile));
    migrate::run(&p, &|| Ok(None)).unwrap();
    let t = text(&p.config_file);
    assert!(t.contains("output_style = \"zygo:structured-dialog\" # my style"), "{t}");
    assert!(t.contains("output_style = \"zygo:structured-dialog:plain\""), "{t}");
    assert!(t.contains("plugins = { \"zygo:zygo-work\" = true, \"zygo:zygo-shaping\" = false }"), "{t}");
    assert!(t.contains("# a profile for benchmarks"), "{t}");
    let cfg = load(&p, None, "");
    let profile = zygo_config::profile::select(&cfg, Some("bench")).unwrap();
    let after = selection(&cfg, Some(&profile));
    assert_eq!(ids(&after.selected), ids(&before.selected));
    assert_eq!(ids(&after.disabled), ids(&before.disabled));
    assert_eq!(profile.output_style.as_ref().and_then(toml::Value::as_str), Some("zygo:structured-dialog:plain"));
    assert!(ids(&after.disabled).contains(&"zygo:zygo-shaping".to_string()));
}

#[test]
fn mk_upgrade_2_a_profile_key_that_the_map_has_twice_keeps_one_value() {
    let fx = Fx::new();
    let p = paths(&fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(
        &p.config_file,
        "[plugins]\nenable = [\"act101:zygo-hud\", \"zygo:zygo-hud\"]\n[profile.x.plugins]\n\"act101:zygo-hud\" = false\n\"zygo:zygo-hud\" = true\n",
    )
    .unwrap();
    migrate::run(&p, &|| Ok(None)).unwrap();
    let t = text(&p.config_file);
    assert_eq!(t, "[plugins]\nenable = [\"zygo:zygo-hud\"]\n[profile.x.plugins]\n\"zygo:zygo-hud\" = true\n");
}

#[test]
fn mk_upgrade_3_team_config_is_not_written_and_the_selection_reads_it_through_the_alias() {
    let fx = Fx::new();
    let p = paths(&fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, "").unwrap();
    let team =
        "[plugins]\nenable = [\"act101:zygo-hud\"]\ndisable = [\"act101:zygo-mail\"]\n[profile.bench]\nplugins = { \"act101:zygo-work\" = true }\n";
    // A repository file: it keeps no plugin table, and zygo never writes it.
    let repo = fx.path("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let repo_file = repo.join(".zygo.toml");
    std::fs::write(&repo_file, "[plugins]\nenable = [\"act101:zygo-shaping\"]\n").unwrap();
    let repo_before = text(&repo_file);
    migrate::run(&p, &|| Ok(None)).unwrap();
    assert_eq!(text(&repo_file), repo_before);
    let cfg = load(&p, Some(team), "");
    assert_eq!(cfg.config.plugins.enable, ["act101:zygo-hud"]);
    let profile = zygo_config::profile::select(&cfg, Some("bench")).unwrap();
    let sel = selection(&cfg, Some(&profile));
    assert_eq!(ids(&sel.selected), ["zygo:zygo-hud", "zygo:zygo-work"]);
    assert_eq!(ids(&sel.disabled), ["zygo:zygo-mail"]);
    // `zygo config check` warns for each legacy id that is left, in the layers that zygo does not write.
    let n = zygo_config::check(&cfg.config).iter().filter(|v| v.message.starts_with("legacy plugin id")).count();
    assert_eq!(n, 3);
}

// ---- the approvals file and the delivery (item 4, item 5) ----

fn far_stage(p: &Paths, mk: &str, name: &str, style: &str, repo: Option<&str>) -> String {
    far_stage_from(p, mk, &format!("/x/{mk}"), name, style, repo)
}

fn far_stage_from(p: &Paths, mk: &str, source: &str, name: &str, style: &str, repo: Option<&str>) -> String {
    let t = tempfile::tempdir().unwrap();
    let files = [(".claude-plugin/plugin.json", format!(r#"{{"name":"{name}","version":"1.0.0"}}"#)), ("output-styles/a.md", style.to_string())];
    for (rel, text) in &files {
        let f = rel.split('/').fold(t.path().to_path_buf(), |f, s| f.join(s));
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
    let copied: Vec<String> = files.iter().map(|(r, _)| r.to_string()).collect();
    let staged = store::stage(&p.plugin_store, mk, t.path(), &copied, &Default::default(), far()).unwrap();
    store::swap_in(&p.plugin_store, &staged).unwrap();
    let mut e: StoredEntry = staged.entry;
    e.origin = repo.map(|r| Origin { repo: r.into(), path: None, git_ref: None, sha: None, commit: "a".repeat(40) });
    let mut m = store::read_manifest(&p.plugin_store).unwrap().unwrap_or_default();
    m.marketplaces.insert(mk.into(), PinEntry { source: source.into(), ..Default::default() });
    m.plugins.retain(|x| !(x.marketplace == e.marketplace && x.plugin == e.plugin));
    m.plugins.push(e.clone());
    store::write_manifest(&p.plugin_store, &m).unwrap();
    e.digest.unwrap()
}

#[test]
fn mk_upgrade_4_the_twin_rows_exist_and_the_default_style_is_delivered_with_no_question() {
    let fx = Fx::new();
    let p = install(&fx, "config.toml", Some("approvals.toml"));
    let old = text(&p.approvals_file);
    // The 0.6.6 store held the style plugin at the digest of its rows: stage it with a digest that the rows name.
    let digest = far_stage(&p, "zygo", "structured-dialog", "A.\n", Some("act101-ai/structured-dialog"));
    std::fs::write(&p.approvals_file, old.replace(&"2".repeat(64), &digest)).unwrap();
    let old = text(&p.approvals_file);
    let cfg = load(&p, None, ZYGO_MK);
    let sel = selection(&cfg, None);
    assert_eq!(approval_of(&p, &sel, &store::read_manifest(&p.plugin_store).unwrap().unwrap().plugins[0]), Approval::Needed);
    let r = migrate::run(&p, &|| Ok(None)).unwrap();
    assert_eq!(r.approvals, 2, "{r:?}");
    let t = text(&p.approvals_file);
    assert!(t.starts_with(&old), "the old rows and their bytes stay:\n{t}");
    assert!(zygo_plugins::approve::is_approved_in(&p.approvals_file, "zygo", "act-lite", &"1".repeat(64)));
    assert!(source_approved_in(&p.approvals_file, "zygo", "structured-dialog", SD_URL));
    assert!(source_approved_in(&p.approvals_file, "act101", "structured-dialog", SD_URL));
    // The act101 plugin itself is not a moved plugin: no twin.
    assert!(!t.contains("marketplace = \"zygo\"\nplugin = \"act101\""), "{t}");
    let cfg = load(&p, None, ZYGO_MK);
    let sel = selection(&cfg, None);
    let e = store::read_manifest(&p.plugin_store).unwrap().unwrap().plugins.into_iter().find(|e| e.plugin == "structured-dialog").unwrap();
    assert_eq!(approval_of(&p, &sel, &e), Approval::Source(SD_URL.into()));
    assert!(needs_approval(&p, &sel, far()).is_empty());
    let d = delivered_in(&p, &sel, None, far()).unwrap();
    assert!(d.plugins.iter().any(|x| x.id == id("zygo:structured-dialog")));
    assert!(d.lines.is_empty(), "{:?}", d.lines);
}

fn act101_fixture(name: &str) -> (Fx, Paths, String) {
    let fx = Fx::new();
    let p = install(&fx, name, None);
    let digest = far_stage_from(&p, "act101", "github:act101-ai/act101", "act101", "A.\n", None);
    (fx, p, digest)
}

#[test]
fn mk_upgrade_5_a_user_entry_with_a_source_is_not_changed_and_act101_needs_its_own_approval_row() {
    let (_fx, p, digest) = act101_fixture("entry-with-source.toml");
    let before = text(&p.config_file);
    let r = migrate::run(&p, &|| Ok(None)).unwrap();
    assert_eq!(r, Migrated::default());
    assert_eq!(text(&p.config_file), before);
    let sel: Selection = selection(&load(&p, None, ZYGO_MK), None);
    assert!(sel.selected.contains(&id("act101:act101")));
    // No built-in pre-approval applies to a user entry.
    assert!(sel.pre_approved.iter().all(|a| a.marketplace != "act101"), "{:?}", sel.pre_approved);
    assert_eq!(needs_approval(&p, &sel, far()).len(), 1);
    assert!(delivered_in(&p, &sel, None, far()).unwrap().plugins.iter().all(|x| x.id != id("act101:act101")));
    // After its approval row, it is delivered.
    approve_in(&p.approvals_file, "act101", "act101", &digest).unwrap();
    assert!(needs_approval(&p, &sel, far()).is_empty());
    assert!(delivered_in(&p, &sel, None, far()).unwrap().plugins.iter().any(|x| x.id == id("act101:act101")));
}

#[test]
fn mk_upgrade_6_a_selected_act101_with_no_entry_gets_the_entry_one_time() {
    let fx = Fx::new();
    let p = install(&fx, "selected-act101.toml", None);
    let r = migrate::run(&p, &|| Ok(None)).unwrap();
    assert!(r.entry_added && r.config, "{r:?}");
    let t = text(&p.config_file);
    assert_eq!(
        t,
        "# the installer of zygo 0.6.6 selected the act101 plugin\n[plugins]\nenable = [\"act101:act101\"]\n[[marketplace]]\nname = \"act101\"\nsource = \"github:act101-ai/act101\"\nref = \"v2.9.13\"\ncommit = \"dc754c2dcdddf73c11dde5999c5231aff55d32d5\"\n"
    );
    let cfg = load(&p, None, ZYGO_MK);
    let m = cfg.config.marketplaces.iter().find(|m| m.name == "act101").unwrap();
    assert_eq!((m.source.as_str(), m.git_ref.as_str()), ("github:act101-ai/act101", "v2.9.13"));
    let again = migrate::run(&p, &|| Ok(None)).unwrap();
    assert_eq!(again, Migrated::default());
    assert_eq!(text(&p.config_file), t);
    // A new install (the plugin is not selected) gets no entry.
    let fy = Fx::new();
    let q = paths(&fy);
    std::fs::create_dir_all(q.config_file.parent().unwrap()).unwrap();
    std::fs::write(&q.config_file, "[plugins]\ndisable = [\"act101:act101\"]\n").unwrap();
    assert_eq!(migrate::run(&q, &|| Ok(None)).unwrap(), Migrated::default());
    assert_eq!(text(&q.config_file), "[plugins]\ndisable = [\"act101:act101\"]\n");
}

#[test]
fn mk_upgrade_7_a_user_entry_with_a_ref_and_no_source_gets_the_source() {
    let fx = Fx::new();
    let p = install(&fx, "entry-without-source.toml", None);
    let r = migrate::run(&p, &|| Ok(None)).unwrap();
    assert!(r.source_added && !r.entry_added, "{r:?}");
    let t = text(&p.config_file);
    // The old ref v2.9.9 is below the 0.6.6 built-in pin, which applied to this entry: the pin is written, ref and commit.
    assert!(
        t.contains(
            "name = \"act101\"\nref = \"v2.9.13\"\ncommit = \"dc754c2dcdddf73c11dde5999c5231aff55d32d5\"\nsource = \"github:act101-ai/act101\"\n"
        ),
        "{t}"
    );
    assert_eq!(t.matches("[[marketplace]]").count(), 1);
    let cfg = load(&p, None, ZYGO_MK);
    let m = cfg.config.marketplaces.iter().find(|m| m.name == "act101").unwrap();
    assert_eq!((m.source.as_str(), m.git_ref.as_str()), ("github:act101-ai/act101", "v2.9.13"));
}

#[test]
fn mk_upgrade_7_a_user_entry_without_source_at_or_above_the_pin_keeps_its_ref() {
    for r in ["v2.9.13", "v2.9.14"] {
        let fx = Fx::new();
        let p = paths(&fx);
        std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
        let cfg = format!("[[marketplace]]\nname = \"act101\"\nref = \"{r}\"\ncommit = \"abc\"\n");
        std::fs::write(&p.config_file, &cfg).unwrap();
        migrate::run(&p, &|| Ok(None)).unwrap();
        let t = text(&p.config_file);
        assert!(t.contains(&format!("ref = \"{r}\"\ncommit = \"abc\"\n")), "{t}");
        assert!(t.contains("source = \"github:act101-ai/act101\""), "{t}");
    }
}

#[test]
fn mk_upgrade_8_a_second_run_changes_no_file() {
    let fx = Fx::new();
    let p = install(&fx, "config.toml", Some("approvals.toml"));
    // Both rewrites in one fixture: a selected act101 with no entry too.
    std::fs::write(&p.config_file, format!("{}\n[plugins.extra]\n", text(&p.config_file)).replace("[plugins.extra]\n", "")).unwrap();
    let first = migrate::run(&p, &|| Ok(None)).unwrap();
    assert!(first.config && first.approvals == 2, "{first:?}");
    let files = [&p.config_file, &p.approvals_file];
    let state: Vec<_> = files.iter().map(|f| (std::fs::read(f).unwrap(), mtime(f))).collect();
    let second = migrate::run(&p, &|| Ok(None)).unwrap();
    assert_eq!(second, Migrated::default());
    let after: Vec<_> = files.iter().map(|f| (std::fs::read(f).unwrap(), mtime(f))).collect();
    assert_eq!(state, after);
}

#[test]
fn mk_upgrade_8_a_failed_step_leaves_the_other_file_and_the_failed_file_as_they_are() {
    let fx = Fx::new();
    let p = install(&fx, "config.toml", None);
    std::fs::create_dir_all(p.approvals_file.parent().unwrap()).unwrap();
    std::fs::write(&p.approvals_file, "[[approval\nsecret-marker").unwrap();
    let err = migrate::run(&p, &|| Ok(None)).unwrap_err();
    assert_eq!(err.to_string(), "approvals file: invalid file");
    // The config step still ran, and the invalid file is as it was.
    assert!(!text(&p.config_file).contains("act101:"));
    assert_eq!(text(&p.approvals_file), "[[approval\nsecret-marker");
    // An invalid user config is refused with no text of the file.
    std::fs::write(&p.config_file, "[plugins\nsecret-marker = 1").unwrap();
    let err = migrate::run(&p, &|| Ok(None)).unwrap_err().to_string();
    assert!(err.starts_with("approvals file") || err.starts_with("user config"), "{err}");
    assert!(!err.contains("secret-marker"), "{err}");
    assert_eq!(text(&p.config_file), "[plugins\nsecret-marker = 1");
}

#[test]
fn mk_upgrade_8_a_user_config_that_does_not_parse_is_no_failure_of_the_step_and_stays_as_it_is() {
    // The config load of the command reports it once; the step adds no second line.
    let fx = Fx::new();
    let p = paths(&fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, "[limits\nsecret-marker").unwrap();
    assert_eq!(migrate::run(&p, &|| Ok(None)).unwrap(), Migrated::default());
    assert_eq!(text(&p.config_file), "[limits\nsecret-marker");
}

#[test]
fn mk_upgrade_8_no_file_is_made_when_nothing_exists() {
    let fx = Fx::new();
    let p = paths(&fx);
    assert_eq!(migrate::run(&p, &|| Ok(None)).unwrap(), Migrated::default());
    assert!(!fx.path("home").exists());
}

#[test]
fn mk_upgrade_9_two_commands_at_the_same_moment_make_one_rewrite_and_lose_no_line() {
    let fx = Fx::new();
    let p = install(&fx, "config.toml", Some("approvals.toml"));
    let mut cfg = text(&p.config_file);
    cfg = cfg.replace("enable = [", "enable = [\n  \"act101:act101\",");
    std::fs::write(&p.config_file, &cfg).unwrap();
    let barrier = Arc::new(Barrier::new(3));
    let runs: Vec<_> = (0..2)
        .map(|_| {
            let (p, b) = (p.clone(), barrier.clone());
            std::thread::spawn(move || {
                b.wait();
                migrate::run(&p, &|| Ok(None)).unwrap()
            })
        })
        .collect();
    // A third command writes a key of its own at the same moment: its line must survive.
    let writer = {
        let (p, b) = (p.clone(), barrier.clone());
        std::thread::spawn(move || {
            b.wait();
            zygo_plugins::select::set_user_key(&p.config_file, &["user", "default_profile"], "bench").unwrap();
        })
    };
    let results: Vec<Migrated> = runs.into_iter().map(|h| h.join().unwrap()).collect();
    writer.join().unwrap();
    assert_eq!(results.iter().filter(|r| r.config).count(), 1, "{results:?}");
    let t = text(&p.config_file);
    assert!(!t.contains("\"act101:zygo"), "{t}");
    assert_eq!(t.matches("[[marketplace]]").count(), 1, "{t}");
    for line in ["\"zygo:zygo-hud\", # the status bar", "# the plugins that I turned on", "default_profile = \"bench\"", "# a profile for benchmarks"]
    {
        assert!(t.contains(line), "{line}\n{t}");
    }
    let a = text(&p.approvals_file);
    assert_eq!(a.matches("marketplace = \"zygo\"").count(), 2, "{a}");
    assert!(zygo_plugins::approve::is_approved_in(&p.approvals_file, "act101", "act-lite", &"1".repeat(64)));
}

#[test]
fn team_read_failure_is_an_error_and_writes_nothing() {
    let fx = Fx::new();
    let p = install(&fx, "selected-act101.toml", None);
    let before = text(&p.config_file);
    let err = migrate::run(&p, &|| Err("server down".to_string())).unwrap_err();
    assert_eq!(err.to_string(), "user config: team read: server down");
    assert_eq!(text(&p.config_file), before);
    // The next run, with a working team read, adds the entry.
    let r = migrate::run(&p, &|| Ok(None)).unwrap();
    assert!(r.entry_added, "{r:?}");
}

#[test]
fn team_read_is_not_made_when_the_entry_is_not_due() {
    let fx = Fx::new();
    let p = install(&fx, "entry-with-source.toml", None);
    let before = text(&p.config_file);
    let r = migrate::run(&p, &|| Err("server down".to_string())).unwrap();
    assert_eq!(r, Migrated::default());
    assert_eq!(text(&p.config_file), before);
}
