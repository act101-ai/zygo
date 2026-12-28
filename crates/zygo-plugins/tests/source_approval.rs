// PS§6.11: the source approval of the default style plugin and the one test of "approved" (PS§13 items 36 to 40, 45).
// The store is staged with no git (`store::stage`, `store::swap_in`, then the manifest entry), except the git test of
// item 37, whose GitHub URLs map to `fx/gh/` with `url.insteadOf` and whose other http URLs go to a closed port. No
// network, no process-environment change.

mod common;

use common::*;
use zygo_config::{load_with_builtin, LoadContext, Merged};
use zygo_core::paths::Paths;
use zygo_plugins::approve::{approve_source_in, is_approved_in, source_approved_in, source_url, PreApproval};
use zygo_plugins::select::{list, selection, PluginId, Selection};
use zygo_plugins::snapshot::{approval_of, delivered_in, needs_approval, source_approvable, Approval};
use zygo_plugins::store::{self, Origin, PinEntry, StoredEntry};

const URL: &str = "https://github.com/act101-ai/structured-dialog.git";
const SD_REPO: &str = "act101-ai/structured-dialog";
const ACT: &str = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";
const SD_APPROVAL: &str = "plugin zygo:structured-dialog: code needs approval; run zygo plugins approve zygo:structured-dialog";

fn id(s: &str) -> PluginId {
    s.parse().unwrap()
}

/// The user config `user` and the team layer `team` over a built-in layer with the marketplace blocks `builtin_mk`.
fn cfg(fx: &Fx, user: &str, team: Option<&str>, builtin_mk: &str) -> Merged {
    let p = paths(fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, user).unwrap();
    load_with_builtin(&LoadContext { paths: p, repo: None, team: team.map(|t| t.parse().unwrap()) }, builtin_mk.parse().unwrap()).unwrap()
}

/// The default fixture (no git): the built-in `zygo` and `zygo:structured-dialog` in the store with `origin`.
fn default_fixture(fx: &Fx, style: &str) -> (Paths, Merged, String) {
    let p = paths(fx);
    let d = stage(&p, "zygo", "structured-dialog", style, Some(SD_REPO));
    (p.clone(), cfg(fx, "", None, ACT), d)
}

fn entry(p: &Paths, mk: &str, name: &str) -> StoredEntry {
    entry_of(p, mk, name)
}

fn sd_row(rows: &[String]) -> String {
    rows.iter().find(|r| r.starts_with("zygo:structured-dialog ")).unwrap_or_else(|| panic!("{rows:?}")).clone()
}

/// A hand-written source row (any plugin, any URL).
fn source_row(p: &Paths, mk: &str, name: &str, digest: &str, url: &str) {
    let mut text = std::fs::read_to_string(&p.approvals_file).unwrap_or_default();
    text.push_str(&format!("[[approval]]\nmarketplace = \"{mk}\"\nplugin = \"{name}\"\ndigest = \"{digest}\"\nsource = \"{url}\"\n"));
    std::fs::create_dir_all(p.approvals_file.parent().unwrap()).unwrap();
    std::fs::write(&p.approvals_file, text).unwrap();
}

/// Stages `<mk>:<name>` with `.claude-plugin/plugin.json` and `output-styles/a.md` = `style` (a code item), records it
/// in the store manifest with the source `/x/<mk>` and `origin` = `repo`; gives its digest.
fn stage(p: &Paths, mk: &str, name: &str, style: &str, repo: Option<&str>) -> String {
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
    let mut e = staged.entry;
    e.origin = repo.map(|r| Origin { repo: r.into(), path: None, git_ref: None, sha: None, commit: "a".repeat(40) });
    let mut m = store::read_manifest(&p.plugin_store).unwrap().unwrap_or_default();
    m.marketplaces.insert(mk.into(), PinEntry { source: format!("/x/{mk}"), ..Default::default() });
    m.plugins.retain(|x| !(x.marketplace == e.marketplace && x.plugin == e.plugin));
    m.plugins.push(e.clone());
    store::write_manifest(&p.plugin_store, &m).unwrap();
    e.digest.unwrap()
}

fn read(p: &std::path::Path) -> Vec<u8> {
    std::fs::read(p).unwrap()
}

// ---- the record (items 36, 45) ----

#[test]
fn source_approval_source_url_follows_clone_url() {
    assert_eq!(source_url(SD_REPO).as_deref(), Some(URL));
    for bad in ["a", "a/b/c", "-a/b", "a/b\u{7}"] {
        assert_eq!(source_url(bad), None, "{bad:?}");
    }
}

#[test]
fn source_approval_row_has_the_field_and_keeps_each_byte() {
    let fx = Fx::new();
    let d1 = "ab".repeat(32);
    let before = format!("# my approvals\n[[approval]]\nmarketplace = \"mk\"\nplugin = \"p\"\ndigest = \"{}\"", "cd".repeat(32));
    let file = fx.write("approvals.toml", &before);
    approve_source_in(&file, "zygo", "structured-dialog", &d1, URL).unwrap();
    let after = std::fs::read_to_string(&file).unwrap();
    assert!(after.starts_with(&before), "{after}");
    let t: toml::Table = after.parse().unwrap();
    let rows = t["approval"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let last = rows[1].as_table().unwrap();
    assert_eq!(last.len(), 4, "{last:?}");
    assert_eq!(last["marketplace"].as_str(), Some("zygo"));
    assert_eq!(last["plugin"].as_str(), Some("structured-dialog"));
    assert_eq!(last["digest"].as_str(), Some(d1.as_str()));
    assert_eq!(last["source"].as_str(), Some(URL));
    assert!(source_approved_in(&file, "zygo", "structured-dialog", URL));
    assert!(is_approved_in(&file, "zygo", "structured-dialog", &d1));
    // The same four values again: no write.
    approve_source_in(&file, "zygo", "structured-dialog", &d1, URL).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
    // A value that is not the source URL of a GitHub repository: an error, and each byte stays.
    for bad in ["http://x", "https://github.com/a/b/c.git", "https://github.com/a/b\u{7}.git", "https://github.com/a/b"] {
        let e = approve_source_in(&file, "zygo", "structured-dialog", &d1, bad).unwrap_err();
        assert_eq!(e.to_string(), "source is not a GitHub repository URL", "{bad:?}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), after, "{bad:?}");
    }
}

#[derive(serde::Deserialize)]
struct Old {
    approval: Vec<Row3>,
}
#[derive(serde::Deserialize)]
#[allow(dead_code)]
struct Row3 {
    marketplace: String,
    plugin: String,
    digest: String,
}

#[test]
fn source_approval_older_reader_reads_three_fields() {
    let fx = Fx::new();
    let p = paths(&fx);
    let d1 = "ab".repeat(32);
    let d2 = "cd".repeat(32);
    approve_source_in(&p.approvals_file, "zygo", "structured-dialog", &d1, URL).unwrap();
    let text = std::fs::read_to_string(&p.approvals_file).unwrap();
    // The reader of today (three fields, unknown fields allowed) reads a source row.
    let old: Old = toml::from_str(&text).unwrap();
    assert_eq!(old.approval.len(), 1);
    assert!(is_approved_in(&p.approvals_file, "zygo", "structured-dialog", &d1));
    assert!(!is_approved_in(&p.approvals_file, "zygo", "structured-dialog", &d2));
    // A row with no `source` is never a source approval.
    let fy = Fx::new();
    let q = paths(&fy);
    zygo_plugins::approve::approve_in(&q.approvals_file, "zygo", "structured-dialog", &d1).unwrap();
    assert!(!source_approved_in(&q.approvals_file, "zygo", "structured-dialog", URL));
    // An unreadable or invalid file gives `false`.
    assert!(!source_approved_in(&fy.path("absent.toml"), "zygo", "structured-dialog", URL));
    let bad = fy.write("bad.toml", "[[approval]\n");
    assert!(!source_approved_in(&bad, "zygo", "structured-dialog", URL));
    // The default fixture with a version row for D1 and the entry at D2: no source approval.
    let fz = Fx::new();
    let (p, c, d1) = default_fixture(&fz, "A.\n");
    zygo_plugins::approve::approve_in(&p.approvals_file, "zygo", "structured-dialog", &d1).unwrap();
    stage(&p, "zygo", "structured-dialog", "B.\n", Some(SD_REPO));
    assert!(!source_approved_in(&p.approvals_file, "zygo", "structured-dialog", URL));
    assert_eq!(approval_of(&p, &selection(&c, None), &entry(&p, "zygo", "structured-dialog")), Approval::Needed);
}

// ---- the gate (items 37, 38, 39, 40) ----

#[test]
fn source_approval_later_digest_is_approved_by_the_gate() {
    let fx = Fx::new();
    let (p, c, d1) = default_fixture(&fx, "A.\n");
    approve_source_in(&p.approvals_file, "zygo", "structured-dialog", &d1, URL).unwrap();
    let d2 = stage(&p, "zygo", "structured-dialog", "B.\n", Some(SD_REPO));
    assert_ne!(d1, d2);
    let before = read(&p.approvals_file);
    let sel = selection(&c, None);
    assert_eq!(approval_of(&p, &sel, &entry(&p, "zygo", "structured-dialog")), Approval::Source(URL.into()));
    assert!(needs_approval(&p, &sel, far()).is_empty());
    let d = delivered_in(&p, &sel, None, far()).unwrap();
    assert!(d.plugins.iter().any(|x| x.id == id("zygo:structured-dialog")));
    assert!(d.lines.is_empty(), "{:?}", d.lines);
    drop(d);
    let row = sd_row(&list(&c, None, &p, None));
    assert!(row.contains(" · code: approved (source) · "), "{row}");
    assert_eq!(read(&p.approvals_file), before);
}

#[test]
fn source_approval_another_repository_needs_a_new_row() {
    let fx = Fx::new();
    let (p, c, d1) = default_fixture(&fx, "A.\n");
    approve_source_in(&p.approvals_file, "zygo", "structured-dialog", &d1, URL).unwrap();
    let first = read(&p.approvals_file);
    let sel = selection(&c, None);
    // One byte of the repository differs.
    stage(&p, "zygo", "structured-dialog", "B.\n", Some("act101-ai/structured-dialoG"));
    assert_eq!(approval_of(&p, &sel, &entry(&p, "zygo", "structured-dialog")), Approval::Needed);
    let d = delivered_in(&p, &sel, None, far()).unwrap();
    assert_eq!(d.lines, [SD_APPROVAL]);
    drop(d);
    let row = sd_row(&list(&c, None, &p, None));
    assert!(row.contains(" · code: needs approval · "), "{row}");
    // Another repository.
    let d3 = stage(&p, "zygo", "structured-dialog", "C.\n", Some("other/structured-dialog"));
    assert_eq!(approval_of(&p, &sel, &entry(&p, "zygo", "structured-dialog")), Approval::Needed);
    let other = "https://github.com/other/structured-dialog.git";
    approve_source_in(&p.approvals_file, "zygo", "structured-dialog", &d3, other).unwrap();
    let after = read(&p.approvals_file);
    assert!(after.starts_with(&first));
    let t: toml::Table = String::from_utf8(after).unwrap().parse().unwrap();
    assert_eq!(t["approval"].as_array().unwrap().len(), 2);
    assert_eq!(approval_of(&p, &sel, &entry(&p, "zygo", "structured-dialog")), Approval::Source(other.into()));
}

#[test]
fn source_approval_other_plugins_get_a_version_approval_only() {
    let team_ext = "[[marketplace]]\nname = \"team\"\nsource = \"/x/team\"\nref = \"v1\"\ndefault_on = [\"ext\"]\n";
    let user_act = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"structured-dialog\"]\n";
    // (case, user, team, built-in, marketplace, plugin, origin)
    let cases: [(&str, &str, Option<&str>, &str, &str, &str, Option<&str>); 4] = [
        ("i: external, user layer", team_ext, None, "", "team", "ext", Some("o/ext")),
        ("ii: team default_on", "", Some(team_ext), "", "team", "ext", Some("o/ext")),
        ("iii: user-layer zygo", user_act, None, "", "zygo", "structured-dialog", Some(SD_REPO)),
        ("iv: built-in zygo, no origin", "", None, ACT, "zygo", "structured-dialog", None),
    ];
    for (case, user, team, builtin_mk, mk, name, repo) in cases {
        let fx = Fx::new();
        let p = paths(&fx);
        let d1 = stage(&p, mk, name, "A.\n", repo);
        let c = cfg(&fx, user, team, builtin_mk);
        let sel = selection(&c, None);
        assert!(sel.selected.contains(&id(&format!("{mk}:{name}"))), "{case}");
        let url = source_url(repo.unwrap_or(SD_REPO)).unwrap();
        source_row(&p, mk, name, &d1, &url);
        assert_eq!(source_approvable(&sel, &entry(&p, mk, name)), None, "{case}");
        assert_eq!(approval_of(&p, &sel, &entry(&p, mk, name)), Approval::Version, "{case}");
        stage(&p, mk, name, "B.\n", repo);
        assert_eq!(source_approvable(&sel, &entry(&p, mk, name)), None, "{case}");
        // Case iv is intrinsic: each digest is approved (PS§6.11, note 2026-12-27).
        let later = if builtin_mk == ACT && repo.is_none() { Approval::Version } else { Approval::Needed };
        assert_eq!(approval_of(&p, &sel, &entry(&p, mk, name)), later, "{case}");
    }
}

#[test]
fn source_approval_team_and_release_pre_approvals_approve_one_digest() {
    // A team approval row for D1 pre-approves nothing (PH§6.11).
    let fx = Fx::new();
    let p = paths(&fx);
    let d1 = stage(&p, "zygo", "structured-dialog", "A.\n", Some(SD_REPO));
    let team = format!(
        "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"structured-dialog\"]\napprovals = [{{ plugin = \"structured-dialog\", digest = \"{d1}\" }}]\n"
    );
    let c = cfg(&fx, "", Some(&team), "");
    let sel = selection(&c, None);
    assert_eq!(approval_of(&p, &sel, &entry(&p, "zygo", "structured-dialog")), Approval::Needed);
    stage(&p, "zygo", "structured-dialog", "B.\n", Some(SD_REPO));
    assert_eq!(approval_of(&p, &sel, &entry(&p, "zygo", "structured-dialog")), Approval::Needed);
    assert!(!p.approvals_file.exists());
    // A release pre-approval for D1 in the selection of the default fixture.
    let fy = Fx::new();
    let (q, c, d1) = default_fixture(&fy, "A.\n");
    let sel = Selection {
        pre_approved: vec![PreApproval { marketplace: "zygo".into(), plugin: "structured-dialog".into(), digest: d1 }],
        ..selection(&c, None)
    };
    assert_eq!(approval_of(&q, &sel, &entry(&q, "zygo", "structured-dialog")), Approval::Version);
    stage(&q, "zygo", "structured-dialog", "B.\n", Some(SD_REPO));
    assert_eq!(approval_of(&q, &sel, &entry(&q, "zygo", "structured-dialog")), Approval::Needed);
    assert!(!q.approvals_file.exists());
}

// ---- the git flow (items 37, 40): a full sync writes no row; a later commit needs no answer ----

#[test]
fn source_approval_sync_writes_nothing_and_a_later_commit_needs_no_answer() {
    use zygo_plugins::marketplace::{update_in, Env};
    use zygo_plugins::sync::{sync_with, SyncOpts};
    let fx = Fx::new();
    // The source repository `fx/gh/o/sd.git`, and the built-in `zygo` with the entry `structured-dialog`.
    let src = Repo::new(&fx, "gh/o/sd.git");
    plugin_files(&src, "", "structured-dialog", "1.0.0");
    src.write("output-styles/a.md", "A.\n");
    src.commit("first");
    let m = Repo::new(&fx, "zygo");
    m.write(
        ".claude-plugin/marketplace.json",
        r#"{"name":"zygo","owner":{"name":"Owner"},"plugins":[{"name":"structured-dialog","source":{"source":"github","repo":"o/sd"}}]}"#,
    );
    m.commit("first");
    m.tag("v1.0.0");
    let builtin = mp("zygo", &m.src(), "v1.0.0", None, &[]);
    let gh = fx.write(
        "gh-gitconfig",
        format!("[url \"file://{}/\"]\n\tinsteadOf = https://github.com/\n[http]\n\tproxy = http://127.0.0.1:9\n", fx.path("gh").display()),
    );
    let opts = SyncOpts { per_marketplace: WIDE_TOTAL, git_config_global: Some(gh), ..Default::default() };
    let c = cfg(&fx, "", None, &builtin);
    let p = paths(&fx);
    let rep = sync_with(&c, &p, WIDE_TOTAL, &opts);
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    assert!(!p.approvals_file.exists());
    let sel = selection(&c, None);
    assert_eq!(needs_approval(&p, &sel, far()), [id("zygo:structured-dialog")]);
    let d1 = digest(&p, "zygo", "structured-dialog");
    let url = "https://github.com/o/sd.git";
    approve_source_in(&p.approvals_file, "zygo", "structured-dialog", &d1, url).unwrap();
    let approved = read(&p.approvals_file);
    // A new commit with other bytes, and `zygo marketplace update zygo`.
    src.write("output-styles/a.md", "B.\n");
    src.commit("second");
    let load = || Ok(cfg(&fx, "", None, &builtin));
    let rep = update_in(&Env { paths: &p, load: &load, git: &opts }, Some("zygo"), false, true).unwrap();
    assert!(rep.failures.is_empty(), "{rep:?}");
    let d2 = digest(&p, "zygo", "structured-dialog");
    assert_ne!(d1, d2);
    assert_eq!(approval_of(&p, &sel, &entry(&p, "zygo", "structured-dialog")), Approval::Source(url.into()));
    assert!(needs_approval(&p, &sel, far()).is_empty());
    let d = delivered_in(&p, &sel, None, far()).unwrap();
    assert!(d.plugins.iter().any(|x| x.id == id("zygo:structured-dialog")));
    assert!(d.lines.is_empty(), "{:?}", d.lines);
    drop(d);
    assert_eq!(read(&p.approvals_file), approved);
}

#[test]
fn source_approval_needs_approval_is_empty_when_the_lock_is_busy() {
    let fx = Fx::new();
    let (p, c, _) = default_fixture(&fx, "A.\n");
    let sel = selection(&c, None);
    assert_eq!(needs_approval(&p, &sel, far()), [id("zygo:structured-dialog")]);
    let held = store::lock_until(&p.plugin_store, true, far()).unwrap().unwrap();
    assert!(needs_approval(&p, &sel, std::time::Instant::now()).is_empty());
    drop(held);
}
