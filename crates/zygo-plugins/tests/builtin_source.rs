// The built-in source approval (design.md §4.6 of the program phase11, MP-2): `zygo:act-lite` from the folder
// `plugin` of `act101-ai/act-lite` is delivered at each digest with no question; no other plugin or source is.
// The store is staged with no git, except the upgrade tests (9, 10): their GitHub URLs map to `fx/gh/` with
// `url.insteadOf`, and each other http URL goes to a closed port. No network, no process-environment change.

mod common;

use common::*;
use zygo_config::{load_with_builtin, LoadContext, Merged};
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_plugins::select::{list, selection, PluginId, Selection, BUILTIN_SOURCE};
use zygo_plugins::snapshot::{approval_of, delivered_in, needs_approval, Approval};
use zygo_plugins::store::{self, Origin, PinEntry, StoredEntry};
use zygo_plugins::sync::{sync_with, SyncOpts};

const REPO: &str = "act101-ai/act-lite";
const URL: &str = "https://github.com/act101-ai/act-lite.git";
// The built-in layer: the marketplace `zygo` that gets the pin pre-approvals, with act-lite on by default.
const BUILTIN: &str = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";

fn id(s: &str) -> PluginId {
    s.parse().unwrap()
}

fn cfg_over(fx: &Fx, builtin: &str, user: &str, team: Option<&str>) -> Merged {
    let p = paths(fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, user).unwrap();
    load_with_builtin(&LoadContext { paths: p, repo: None, team: team.map(|t| t.parse().unwrap()) }, builtin.parse().unwrap()).unwrap()
}

fn cfg(fx: &Fx, user: &str, team: Option<&str>) -> Merged {
    cfg_over(fx, BUILTIN, user, team)
}

/// Stages `<mk>:<name>` with a code item (`output-styles/a.md` = `text`) and an `origin` of `repo`, `path`, in the
/// store manifest under the source `/x/<mk>`.
fn stage(p: &Paths, mk: &str, name: &str, text: &str, origin: Option<(&str, Option<&str>)>) -> StoredEntry {
    let t = tempfile::tempdir().unwrap();
    let files = [(".claude-plugin/plugin.json", format!(r#"{{"name":"{name}","version":"1.0.0"}}"#)), ("output-styles/a.md", text.to_string())];
    for (rel, body) in &files {
        let f = rel.split('/').fold(t.path().to_path_buf(), |f, s| f.join(s));
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, body).unwrap();
    }
    let copied: Vec<String> = files.iter().map(|(r, _)| r.to_string()).collect();
    let staged = store::stage(&p.plugin_store, mk, t.path(), &copied, &Default::default(), far()).unwrap();
    store::swap_in(&p.plugin_store, &staged).unwrap();
    let mut e = staged.entry;
    e.origin = origin.map(|(repo, path)| Origin { repo: repo.into(), path: path.map(Into::into), git_ref: None, sha: None, commit: "a".repeat(40) });
    let mut m = store::read_manifest(&p.plugin_store).unwrap().unwrap_or_default();
    m.marketplaces.insert(mk.into(), PinEntry { source: format!("/x/{mk}"), ..Default::default() });
    m.plugins.retain(|x| !(x.marketplace == e.marketplace && x.plugin == e.plugin));
    m.plugins.push(e.clone());
    store::write_manifest(&p.plugin_store, &m).unwrap();
    e
}

fn covered(p: &Paths, text: &str) -> StoredEntry {
    stage(p, "zygo", "act-lite", text, Some((REPO, Some("plugin"))))
}

fn needs(p: &Paths, sel: &Selection) -> Vec<PluginId> {
    needs_approval(p, sel, far())
}

fn delivered(p: &Paths, sel: &Selection) -> Vec<String> {
    delivered_in(p, sel, None, far()).unwrap().plugins.iter().map(|d| d.id.to_string()).collect()
}

fn no_approvals_file(p: &Paths) {
    assert!(!p.approvals_file.exists(), "an approvals row was written: {:?}", std::fs::read_to_string(&p.approvals_file));
}

#[test]
fn builtin_source_constant() {
    assert_eq!(BUILTIN_SOURCE, (("zygo", "act-lite"), (REPO, "plugin")));
}

// (1)
#[test]
fn covered_entry_is_source_approved_and_delivered() {
    let fx = Fx::new();
    let p = paths(&fx);
    let e = covered(&p, "one");
    let sel = selection(&cfg(&fx, "", None), None);
    assert_eq!(approval_of(&p, &sel, &e), Approval::Source(URL.into()));
    assert_eq!(needs(&p, &sel), vec![]);
    assert_eq!(delivered(&p, &sel), vec!["zygo:act-lite"]);
    let snap = snap(&p, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &sel, None).unwrap();
    assert!(snap.plugins.iter().any(|s| s.marketplace == "zygo" && s.name == "act-lite"), "{snap:?}");
    no_approvals_file(&p);
}

// (2)
#[test]
fn a_later_digest_is_still_delivered_with_no_row() {
    let fx = Fx::new();
    let p = paths(&fx);
    let sel = selection(&cfg(&fx, "", None), None);
    let a = covered(&p, "one");
    let b = covered(&p, "two");
    assert_ne!(a.digest, b.digest);
    assert_eq!(approval_of(&p, &sel, &b), Approval::Source(URL.into()));
    assert_eq!(delivered(&p, &sel), vec!["zygo:act-lite"]);
    no_approvals_file(&p);
}

// (3)
#[test]
fn another_origin_or_none_needs_approval() {
    let cases: [(&str, Option<(&str, Option<&str>)>); 4] = [
        ("other repo", Some(("act101-ai/other", Some("plugin")))),
        ("other owner", Some(("evil/act-lite", Some("plugin")))),
        ("other path", Some((REPO, Some("plugin2")))),
        ("no path", Some((REPO, None))),
    ];
    for (case, origin) in cases {
        let fx = Fx::new();
        let p = paths(&fx);
        let e = stage(&p, "zygo", "act-lite", "one", origin);
        let sel = selection(&cfg(&fx, "", None), None);
        assert_eq!(approval_of(&p, &sel, &e), Approval::Needed, "{case}");
        assert_eq!(needs(&p, &sel), vec![id("zygo:act-lite")], "{case}");
        assert_eq!(delivered(&p, &sel), Vec::<String>::new(), "{case}");
    }
}

// (4)
#[test]
fn act_lite_of_a_user_or_team_marketplace_needs_approval() {
    let fx = Fx::new();
    let p = paths(&fx);
    let user = "[[marketplace]]\nname = \"mine\"\nsource = \"/x/mine\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";
    let team = "[[marketplace]]\nname = \"crew\"\nsource = \"/x/crew\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";
    let sel = selection(&cfg(&fx, user, Some(team)), None);
    for mk in ["mine", "crew"] {
        let e = stage(&p, mk, "act-lite", "one", Some((REPO, Some("plugin"))));
        assert_eq!(approval_of(&p, &sel, &e), Approval::Needed, "{mk}");
    }
    assert_eq!(needs(&p, &sel), vec![id("crew:act-lite"), id("mine:act-lite")]);
    assert_eq!(delivered(&p, &sel), Vec::<String>::new());
}

// (5)
#[test]
fn another_plugin_of_zygo_needs_approval() {
    let fx = Fx::new();
    let p = paths(&fx);
    let e = stage(&p, "zygo", "other", "one", Some((REPO, Some("plugin"))));
    let sel = selection(&cfg(&fx, "[plugins]\nenable = [\"zygo:other\"]\n", None), None);
    assert_eq!(approval_of(&p, &sel, &e), Approval::Needed);
    assert_eq!(needs(&p, &sel), vec![id("zygo:other")]);
}

// (6)
#[test]
fn no_config_layer_and_no_source_row_gives_the_approval_away() {
    let fx = Fx::new();
    let p = paths(&fx);
    let e = stage(&p, "zygo", "other", "one", Some((REPO, Some("plugin"))));
    let act = stage(&p, "zygo", "act-lite", "one", Some(("act101-ai/other", Some("plugin"))));
    let row = |plugin: &str, repo: &str| {
        format!(
            "[[approval]]\nmarketplace = \"zygo\"\nplugin = \"{plugin}\"\ndigest = \"{}\"\nsource = \"https://github.com/{repo}.git\"\n",
            "0".repeat(64)
        )
    };
    std::fs::create_dir_all(p.approvals_file.parent().unwrap()).unwrap();
    let rows = format!("{}{}", row("other", REPO), row("act-lite", "act101-ai/other"));
    std::fs::write(&p.approvals_file, &rows).unwrap();
    // The user config and the team config name the plugin, the repository and the `source` field.
    let user = "[plugins]\nenable = [\"zygo:other\"]\n";
    let team = "[plugins]\nenable = [\"zygo:other\"]\n\n[[approval]]\nmarketplace = \"zygo\"\nplugin = \"other\"\nsource = \"https://github.com/act101-ai/act-lite.git\"\n";
    for (user, team) in [(user, None), ("", Some(team)), (user, Some(team))] {
        let sel = selection(&cfg(&fx, user, team), None);
        assert_eq!(approval_of(&p, &sel, &e), Approval::Needed);
        assert_eq!(approval_of(&p, &sel, &act), Approval::Needed);
    }
    assert_eq!(std::fs::read_to_string(&p.approvals_file).unwrap(), rows);
    // A built-in layer with no `zygo` entry (the user config holds it) is not the built-in entry.
    let user = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";
    let sel = selection(&cfg_over(&fx, "", user, None), None);
    let own = covered(&p, "one");
    assert_eq!(approval_of(&p, &sel, &own), Approval::Needed);
}

// (7)
#[test]
fn list_reports_the_covered_entry_as_approved() {
    let fx = Fx::new();
    let p = paths(&fx);
    covered(&p, "one");
    let rows = list(&cfg(&fx, "", None), None, &p, None);
    let row = rows.iter().find(|r| r.starts_with("zygo:act-lite ")).unwrap_or_else(|| panic!("{rows:?}"));
    assert!(row.contains("approved (source)"), "{row}");
    assert!(!rows.iter().any(|r| r.contains("needs approval")), "{rows:?}");
}

// (8)
#[test]
fn the_covered_entry_is_not_first_party() {
    let fx = Fx::new();
    let p = paths(&fx);
    let e = covered(&p, "one");
    assert!(!zygo_plugin_host::first_party::is_first_party("zygo", "act-lite", e.digest.as_deref().unwrap()));
}

// ---- the upgrade (9, 10): git, local repositories in the place of GitHub ----

const MJ: &str = ".claude-plugin/marketplace.json";
const RELATIVE: &str = r#"{"name":"act-lite","source":"./plugins/act-lite","description":"Nav","version":"1.0.0"}"#;
const SUBDIR: &str = r#"{"name":"act-lite","source":{"source":"git-subdir","url":"https://github.com/act101-ai/act-lite.git","path":"plugin"}}"#;

fn gh_opts(fx: &Fx) -> SyncOpts {
    let file = fx.write(
        "gh-gitconfig",
        format!("[url \"file://{}/\"]\n\tinsteadOf = https://github.com/\n[http]\n\tproxy = http://127.0.0.1:9\n", fx.path("gh").display()),
    );
    SyncOpts { per_marketplace: WIDE_TOTAL, git_config_global: Some(file), ..Default::default() }
}

fn market_json(entry: &str) -> String {
    format!(
        r#"{{"name":"zygo","owner":{{"name":"Owner"}},"plugins":[{{"name":"demo","source":"./plugins/demo","description":"Demo","version":"1.0.0"}},{entry}]}}"#
    )
}

/// The marketplace at tag `v1.0.0` (commit A: act-lite is a relative plugin with a code item).
fn market_a(fx: &Fx) -> Repo {
    let r = Repo::new(fx, "origin");
    plugin_files(&r, "plugins/demo", "demo", "1.0.0");
    plugin_files(&r, "plugins/act-lite", "act-lite", "1.0.0");
    r.write("plugins/act-lite/output-styles/a.md", "relative copy\n");
    r.write(MJ, market_json(RELATIVE));
    r.commit("first");
    r.tag("v1.0.0");
    r
}

/// Commit B at tag `v1.1.0`: act-lite is the `git-subdir` source.
fn market_b(m: &Repo) {
    m.write(MJ, market_json(SUBDIR));
    m.commit("second");
    m.tag("v1.1.0");
}

fn act_source(fx: &Fx) {
    let r = Repo::new(fx, "gh/act101-ai/act-lite.git");
    plugin_files(&r, "plugin", "act-lite", "2.0.0");
    r.write("plugin/output-styles/b.md", "from the source\n");
    r.write("README.md", "outside\n");
    r.commit("first");
}

fn zygo_cfg(fx: &Fx, m: &Repo, tag: &str) -> Merged {
    let b = mp("zygo", &m.src(), tag, None, &["act-lite", "demo"]);
    cfg_over(fx, &b, "", None)
}

fn stored_entry(p: &Paths, name: &str) -> Option<StoredEntry> {
    store::read_manifest(&p.plugin_store).ok().flatten()?.plugins.into_iter().find(|e| e.marketplace == "zygo" && e.plugin == name)
}

// (9)
#[test]
fn upgrade_from_a_relative_copy_delivers_the_source_folder_with_no_row() {
    let fx = Fx::new();
    let p = paths(&fx);
    let m = market_a(&fx);
    let a = zygo_cfg(&fx, &m, "v1.0.0");
    let r = sync_with(&a, &p, WIDE_TOTAL, &gh_opts(&fx));
    assert!(r.failures.is_empty(), "{r:?}");
    let rel = stored_entry(&p, "act-lite").unwrap();
    assert!(rel.origin.is_none());
    // A copy in the tree of the built-in marketplace is intrinsic (PS§6.11, note 2026-12-27).
    assert_eq!(approval_of(&p, &selection(&a, None), &rel), Approval::Version);

    act_source(&fx);
    market_b(&m);
    let b = zygo_cfg(&fx, &m, "v1.1.0");
    let r = sync_with(&b, &p, WIDE_TOTAL, &gh_opts(&fx));
    assert!(r.failures.is_empty(), "{r:?}");
    let sel = selection(&b, None);
    let d = delivered_in(&p, &sel, None, far()).unwrap();
    let act = d.plugins.iter().find(|x| x.id == id("zygo:act-lite")).unwrap_or_else(|| panic!("{:?} {:?}", d.lines, d.details));
    assert_eq!(act.entry.origin.as_ref().map(|o| (o.repo.as_str(), o.path.as_deref())), Some((REPO, Some("plugin"))));
    assert!(act.dir.join("output-styles/b.md").is_file());
    assert!(!act.dir.join("README.md").exists());
    assert!(d.plugins.iter().any(|x| x.id == id("zygo:demo")));
    drop(d);
    no_approvals_file(&p);
}

// (10)
#[test]
fn upgrade_with_an_unreadable_source_keeps_the_relative_copy() {
    let fx = Fx::new();
    let p = paths(&fx);
    let m = market_a(&fx);
    let a = zygo_cfg(&fx, &m, "v1.0.0");
    assert!(sync_with(&a, &p, WIDE_TOTAL, &gh_opts(&fx)).failures.is_empty());
    let before = stored_entry(&p, "act-lite").unwrap();
    market_b(&m);
    let b = zygo_cfg(&fx, &m, "v1.1.0");
    let r = sync_with(&b, &p, WIDE_TOTAL, &gh_opts(&fx));
    let f: Vec<_> = r.failures.iter().filter(|(s, _)| s == "zygo:act-lite").collect();
    assert_eq!(f.len(), 1, "{r:?}");
    assert_eq!(r.failures.len(), 1, "{r:?}");
    let after = stored_entry(&p, "act-lite").unwrap();
    assert_eq!(after.digest, before.digest);
    assert!(after.origin.is_none());
    let sel = selection(&b, None);
    assert_eq!(approval_of(&p, &sel, &after), Approval::Version);
    assert!(needs(&p, &sel).is_empty());
    assert_eq!(delivered(&p, &sel), vec!["zygo:act-lite", "zygo:demo"]);
}

// (11) PS§6.11, note 2026-12-27: an intrinsic plugin of the built-in marketplace needs no approval at any digest.
#[test]
fn an_intrinsic_plugin_needs_no_approval_at_any_digest() {
    let fx = Fx::new();
    let p = paths(&fx);
    let e = stage(&p, "zygo", "zygo-mail", "not in a pin", None);
    let sel = selection(&cfg(&fx, "[plugins]\nenable = [\"zygo:zygo-mail\"]\n", None), None);
    assert!(sel.pre_approved.iter().all(|a| Some(&a.digest) != e.digest.as_ref()), "{:?}", sel.pre_approved);
    assert_eq!(approval_of(&p, &sel, &e), Approval::Version);
    assert!(needs(&p, &sel).is_empty());
    let d = delivered_in(&p, &sel, None, far()).unwrap();
    assert!(d.plugins.iter().any(|x| x.id == id("zygo:zygo-mail")));
    assert!(!d.lines.iter().any(|l| l.contains("code needs approval")), "{:?}", d.lines);
    drop(d);
    no_approvals_file(&p);
}

// (12)
#[test]
fn a_plugin_of_a_user_marketplace_zygo_is_not_intrinsic() {
    let fx = Fx::new();
    let p = paths(&fx);
    let e = stage(&p, "zygo", "zygo-mail", "one", None);
    let user = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"zygo-mail\"]\n";
    // No `zygo` in the built-in layer: the user's entry is the whole entry, not the built-in one.
    let sel = selection(&cfg_over(&fx, "", user, None), None);
    assert_eq!(approval_of(&p, &sel, &e), Approval::Needed);
    assert_eq!(needs(&p, &sel), vec![id("zygo:zygo-mail")]);
}

// (13)
#[test]
fn an_external_entry_of_the_built_in_marketplace_is_not_intrinsic() {
    let fx = Fx::new();
    let p = paths(&fx);
    let e = stage(&p, "zygo", "structured-dialog", "one", Some(("act101-ai/structured-dialog", None)));
    let sel = selection(&cfg(&fx, "[plugins]\nenable = [\"zygo:structured-dialog\"]\n", None), None);
    assert_eq!(approval_of(&p, &sel, &e), Approval::Needed);
    assert_eq!(needs(&p, &sel), vec![id("zygo:structured-dialog")]);
}

// (14) to (16): the rule of 2026-12-27: an intrinsic plugin is delivered at the pinned commit of the build only.

/// Stages `<mk>:<name>` with no code, or with `code`, and records `commit` as the marketplace commit of the copy.
fn stage_at(p: &Paths, mk: &str, name: &str, code: bool, origin: Option<(&str, Option<&str>)>, commit: &str) -> StoredEntry {
    let mut e = if code {
        stage(p, mk, name, "one", origin)
    } else {
        let t = tempfile::tempdir().unwrap();
        let rel = ".claude-plugin/plugin.json";
        std::fs::create_dir_all(t.path().join(".claude-plugin")).unwrap();
        std::fs::write(t.path().join(".claude-plugin").join("plugin.json"), format!(r#"{{"name":"{name}","version":"1.0.0"}}"#)).unwrap();
        let staged = store::stage(&p.plugin_store, mk, t.path(), &[rel.to_string()], &Default::default(), far()).unwrap();
        store::swap_in(&p.plugin_store, &staged).unwrap();
        let mut m = store::read_manifest(&p.plugin_store).unwrap().unwrap_or_default();
        m.marketplaces.insert(mk.into(), PinEntry { source: format!("/x/{mk}"), ..Default::default() });
        m.plugins.push(staged.entry.clone());
        store::write_manifest(&p.plugin_store, &m).unwrap();
        staged.entry
    };
    e.commit = commit.into();
    let mut m = store::read_manifest(&p.plugin_store).unwrap().unwrap();
    m.plugins.iter_mut().filter(|x| x.marketplace == mk && x.plugin == name).for_each(|x| x.commit = e.commit.clone());
    store::write_manifest(&p.plugin_store, &m).unwrap();
    e
}

/// The selection of a build whose pin holds `commit`, with `zygo:<name>` enabled.
fn pinned_sel(fx: &Fx, name: &str, commit: Option<&str>) -> Selection {
    let mut sel = selection(&cfg(fx, &format!("[plugins]\nenable = [\"zygo:{name}\"]\n"), None), None);
    sel.builtin_commit = commit.map(Into::into);
    sel
}

fn other_line(plugin: &str) -> String {
    format!("plugin {plugin}: not delivered; the stored copy is from another zygo release; the next launch with network access restores it")
}

// (14)
#[test]
fn an_intrinsic_plugin_is_delivered_at_the_pinned_commit_only() {
    let pin = "b".repeat(40);
    for (name, code) in [("zygo-mail", true), ("zygo", false)] {
        for at in [pin.clone(), "c".repeat(40)] {
            let fx = Fx::new();
            let p = paths(&fx);
            let e = stage_at(&p, "zygo", name, code, None, &at);
            assert_eq!(e.digest.is_some(), code, "{name}");
            let full = format!("zygo:{name}");
            let sel = pinned_sel(&fx, name, Some(&pin));
            let d = delivered_in(&p, &sel, None, far()).unwrap();
            assert_eq!(d.plugins.iter().any(|x| x.id == id(&full)), at == pin, "{name} {at}");
            assert_eq!(d.lines.contains(&other_line(&full)), at != pin, "{name}: {:?}", d.lines);
        }
    }
}

// (15)
#[test]
fn an_external_entry_is_delivered_at_any_marketplace_commit() {
    let fx = Fx::new();
    let p = paths(&fx);
    stage_at(&p, "zygo", "act-lite", true, Some((REPO, Some("plugin"))), &"c".repeat(40));
    let d = delivered_in(&p, &pinned_sel(&fx, "act-lite", Some(&"b".repeat(40))), None, far()).unwrap();
    assert!(d.plugins.iter().any(|x| x.id == id("zygo:act-lite")), "{:?}", d.lines);
    assert!(!d.lines.contains(&other_line("zygo:act-lite")), "{:?}", d.lines);
}

// (16)
#[test]
fn a_build_with_no_pin_refuses_no_copy() {
    let fx = Fx::new();
    let p = paths(&fx);
    stage_at(&p, "zygo", "zygo-mail", true, None, &"c".repeat(40));
    let d = delivered_in(&p, &pinned_sel(&fx, "zygo-mail", None), None, far()).unwrap();
    assert!(d.plugins.iter().any(|x| x.id == id("zygo:zygo-mail")), "{:?}", d.lines);
    assert!(!d.lines.contains(&other_line("zygo:zygo-mail")), "{:?}", d.lines);
}
