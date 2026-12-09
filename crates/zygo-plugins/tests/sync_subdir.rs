// A plugin in a subfolder of an external source (design.md §4.3 to §4.5 of the program phase11, MP-1).
// Each source is a local repository: `url.insteadOf` maps `https://github.com/` to `fx/gh/`, and
// `http.proxy = http://127.0.0.1:9` (a closed loopback port) stops each URL that is not mapped. No network.

mod common;

use common::*;
use serde_json::json;
use zygo_config::{load_with_builtin, LoadContext, Merged};
use zygo_core::paths::Paths;
use zygo_plugins::check::{check_dir, CodeKind};
use zygo_plugins::marketplace::{update_in, Env, UpdateReport};
use zygo_plugins::select::{list, PluginId};
use zygo_plugins::store::{self, Origin, StoredEntry};
use zygo_plugins::sync::{sync_with, SyncOpts, SyncReport};

const MJ: &str = ".claude-plugin/marketplace.json";
const SUB_URL: &str = "https://github.com/o/sub.git";

// `SyncOpts` whose global git config maps GitHub to `fx/gh/` and sends each other http URL to a closed port.
fn gh_opts(fx: &Fx) -> SyncOpts {
    let file = fx.write(
        "gh-gitconfig",
        format!("[url \"file://{}/\"]\n\tinsteadOf = https://github.com/\n[http]\n\tproxy = http://127.0.0.1:9\n", fx.path("gh").display()),
    );
    SyncOpts { per_marketplace: WIDE_TOTAL, git_config_global: Some(file), ..Default::default() }
}

// The source `fx/gh/o/sub.git`: the plugin `ext` in `plugin/` (and `plugin2/`), and files outside both folders. The
// source serves partial clones.
fn sub_repo(fx: &Fx) -> Repo {
    let r = Repo::new(fx, "gh/o/sub.git");
    r.config("uploadpack.allowFilter", "true");
    plugin_files(&r, "plugin", "ext", "1.0.0");
    plugin_files(&r, "plugin2", "ext", "1.0.0");
    r.write("plugin2/skills/hello/SKILL.md", "---\nname: hello\ndescription: Says hello\n---\nSay hello from plugin2.\n");
    r.write("README.md", "readme\n");
    r.write("LICENSE", "MIT\n");
    r.write("src/big.rs", "fn main() { println!(\"outside the folder\"); }\n");
    r.write("other/note.txt", "note\n");
    r.commit("first");
    r
}

// The root plugin `gh` in the source `fx/gh/o/root.git`.
fn root_repo(fx: &Fx) -> Repo {
    let r = Repo::new(fx, "gh/o/root.git");
    plugin_files(&r, "", "gh", "1.0.0");
    r.commit("first");
    r
}

// One more commit of `r` with another skill text in `dir`; its id.
fn bump(r: &Repo, dir: &str, text: &str) -> String {
    let p = if dir.is_empty() { String::new() } else { format!("{dir}/") };
    r.write(&format!("{p}skills/hello/SKILL.md"), format!("---\nname: hello\ndescription: Says hello\n---\n{text}\n"));
    r.commit(text)
}

fn subdir_entry(name: &str, url: &str, path: &str, extra: &str) -> String {
    format!(r#"{{"name":"{name}","source":{{"source":"git-subdir","url":"{url}","path":"{path}"{extra}}}}}"#)
}

fn ext_entry_json() -> String {
    subdir_entry("ext", SUB_URL, "plugin", "")
}

fn gh_entry_json() -> String {
    r#"{"name":"gh","source":{"source":"github","repo":"o/root"}}"#.to_string()
}

fn market_json_of(entries: &[String]) -> String {
    let mut list = vec![r#"{"name":"demo","source":"./plugins/demo","description":"Demo","version":"1.0.0"}"#.to_string()];
    list.extend(entries.iter().cloned());
    format!(r#"{{"name":"team","owner":{{"name":"Owner"}},"plugins":[{}]}}"#, list.join(","))
}

// Marketplace `team` at `fx/origin`, tag `v1.0.0`: the relative plugin `demo`, then `entries`.
fn market_with(fx: &Fx, entries: &[String]) -> Repo {
    let r = Repo::new(fx, "origin");
    plugin_files(&r, "plugins/demo", "demo", "1.0.0");
    r.write(MJ, market_json_of(entries));
    r.commit("first");
    r.tag("v1.0.0");
    r
}

// The marketplace `team` again at tag `v1.1.0` with `entries`; its commit.
fn republish(m: &Repo, entries: &[String]) -> String {
    m.write(MJ, market_json_of(entries));
    let c = m.commit("second");
    m.tag("v1.1.0");
    c
}

fn cfg_at(fx: &Fx, m: &Repo, tag: &str, on: &[&str]) -> Merged {
    merged(fx, &mp("team", &m.src(), tag, None, on), None)
}

fn sync(fx: &Fx, cfg: &Merged) -> SyncReport {
    sync_with(cfg, &paths(fx), WIDE_TOTAL, &gh_opts(fx))
}

fn id(s: &str) -> PluginId {
    s.parse().unwrap()
}

fn entry(p: &Paths, plugin: &str) -> Option<StoredEntry> {
    store::read_manifest(&p.plugin_store).ok().flatten()?.plugins.into_iter().find(|e| e.marketplace == "team" && e.plugin == plugin)
}

fn origin_commit(p: &Paths, plugin: &str) -> String {
    entry(p, plugin).and_then(|e| e.origin).map(|o| o.commit).unwrap_or_default()
}

fn failures_of<'a>(r: &'a SyncReport, scope: &str) -> Vec<&'a str> {
    r.failures.iter().filter(|(s, _)| s == scope).map(|(_, w)| w.as_str()).collect()
}

fn head(r: &Repo) -> String {
    git(&r.dir, &["rev-parse", "HEAD"])
}

fn load_of(fx: &Fx) -> impl Fn() -> anyhow::Result<Merged> + '_ {
    move || Ok(load_with_builtin(&LoadContext { paths: paths(fx), repo: None, team: None }, toml::Table::new())?)
}

fn update(fx: &Fx) -> UpdateReport {
    let p = paths(fx);
    let load = load_of(fx);
    update_in(&Env { paths: &p, load: &load, git: &gh_opts(fx) }, Some("team"), false, true).unwrap()
}

// A git that logs `<cwd> <args>` (one line for each call) and runs the real git.
#[cfg(unix)]
fn pwd_tracer(fx: &Fx) -> (std::path::PathBuf, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let log = fx.path("pwd-trace.log");
    let real = which::which("git").expect("git on PATH");
    let script = fx.write("bin/pwd-git", format!("#!/bin/sh\necho \"$PWD $*\" >> '{}'\nexec '{}' \"$@\"\n", log.display(), real.display()));
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    (script, log)
}

// ---- (1) the store entry ----

#[test]
fn subdir_entry_stores_the_folder_only_with_its_origin_and_a_digest_over_each_file() {
    let fx = Fx::new();
    let src = sub_repo(&fx);
    let m = market_with(&fx, &[ext_entry_json()]);
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["demo", "ext"]));
    assert!(r.failures.is_empty() && r.lines.is_empty(), "{r:?}");
    assert_eq!(r.synced, [id("team:demo"), id("team:ext")]);
    let p = paths(&fx);
    let e = entry(&p, "ext").unwrap();
    assert_eq!(e.origin, Some(Origin { repo: "o/sub".into(), path: Some("plugin".into()), git_ref: None, sha: None, commit: head(&src) }));
    assert_eq!(e.commit, git(&m.dir, &["rev-parse", "v1.0.0^{commit}"]));
    let files: Vec<&str> = e.files.keys().map(String::as_str).collect();
    assert_eq!(files, [".claude-plugin/plugin.json", "skills/hello/SKILL.md"]);
    assert!(e.digest.is_some());
    // The digest covers each copied file: the check of the stored copy has a code item for each, and its digest is the record.
    let rep = store::inspect(&p.plugin_store, &e).unwrap();
    let code = &rep.plugins[0].code;
    for f in e.files.keys() {
        assert!(code.iter().any(|c| c.path == *f && matches!(c.kind, CodeKind::File | CodeKind::ExternalFile)), "{f}: {code:?}");
    }
    assert_eq!(rep.plugins[0].digest, e.digest);
    // A changed byte of a copied file gives another digest.
    bump(&src, "plugin", "changed");
    let m2 = republish(&m, &[ext_entry_json()]);
    assert!(sync(&fx, &cfg_at(&fx, &m, "v1.1.0", &["demo", "ext"])).failures.is_empty());
    let e2 = entry(&p, "ext").unwrap();
    assert_eq!(e2.commit, m2);
    assert_ne!(e2.digest, e.digest);
}

// ---- (2) the url and path forms ----

#[test]
fn each_accepted_url_form_gives_the_same_repo() {
    for url in ["https://github.com/o/sub.git", "https://github.com/o/sub", "o/sub"] {
        let fx = Fx::new();
        sub_repo(&fx);
        let m = market_with(&fx, &[subdir_entry("ext", url, "plugin", "")]);
        let r = sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["demo", "ext"]));
        assert!(r.failures.is_empty(), "{url}: {r:?}");
        let o = entry(&paths(&fx), "ext").unwrap().origin.unwrap();
        assert_eq!((o.repo.as_str(), o.path.as_deref()), ("o/sub", Some("plugin")), "{url}");
    }
}

fn refused_entries() -> Vec<(String, String, &'static str)> {
    let mut out = vec![];
    let urls = [
        "http://github.com/o/sub.git",
        "https://github.com/o/sub/",
        "https://github.com/o/sub.git/",
        "https://gitlab.com/o/sub.git",
        "https://github.com.evil.example/o/sub.git",
        "https://user@github.com/o/sub.git",
        "git@github.com:o/sub.git",
        "ssh://git@github.com/o/sub.git",
        "https://github.com/o",
        "https://github.com/o/sub/extra",
        "https://github.com/o/.git",
        "https://github.com/-o/sub",
        "o",
        "o/sub/x",
        "-o/sub",
        "o/-sub",
        "o/su b",
        "",
        "github:o/sub",
        "o/sub\u{1}",
    ];
    for u in urls {
        out.push((format!("u-{}", out.len()), json!({"source":"git-subdir","url":u,"path":"plugin"}).to_string(), "url"));
    }
    let long = "a/".repeat(128);
    let paths = [
        "",
        "/plugin",
        "plugin/",
        "a//b",
        ".",
        "..",
        "./plugin",
        "a/../b",
        "../plugin",
        ".git",
        "a/.git/b",
        "a/.GIT",
        "a\\b",
        "a\u{1}b",
        "a\nb",
        "con",
        "a/nul.txt",
        "a/aux",
        "C:x",
        "a:b",
        &long,
    ];
    for p in paths {
        out.push((format!("p-{}", out.len()), json!({"source":"git-subdir","url":SUB_URL,"path":p}).to_string(), "path"));
    }
    out.push(("n-url".into(), json!({"source":"git-subdir","path":"plugin"}).to_string(), "url"));
    out.push(("n-path".into(), json!({"source":"git-subdir","url":SUB_URL}).to_string(), "path"));
    out.push(("t-url".into(), json!({"source":"git-subdir","url":7,"path":"plugin"}).to_string(), "url"));
    out.push(("t-path".into(), json!({"source":"git-subdir","url":SUB_URL,"path":["plugin"]}).to_string(), "path"));
    out.push(("r-sha".into(), json!({"source":"git-subdir","url":SUB_URL,"path":"plugin","sha":"abc"}).to_string(), "sha"));
    out.push(("r-ref".into(), json!({"source":"git-subdir","url":SUB_URL,"path":"plugin","ref":"-x"}).to_string(), "ref"));
    out
}

#[test]
fn each_refused_url_and_path_stores_nothing_fails_only_its_plugin_and_keeps_a_relative_plugin() {
    let fx = Fx::new();
    sub_repo(&fx);
    let cases = refused_entries();
    assert!(cases.iter().all(|(n, ..)| zygo_plugins::check::valid_name(n)));
    let entries: Vec<String> = cases.iter().map(|(n, src, _)| format!(r#"{{"name":"{n}","source":{src}}}"#)).collect();
    let m = market_with(&fx, &entries);
    // The check names the refused field of each entry and accepts none.
    let rep = check_dir(&m.dir);
    assert!(rep.external.is_empty(), "{:?}", rep.external);
    for (n, _, field) in &cases {
        let want = format!("source is not a valid git-subdir source ({field})");
        assert!(rep.skipped.iter().any(|s| s.plugin == *n && s.reason == want), "{n}: {:?}", rep.skipped);
    }
    // A sync of all of them stores only the relative plugin.
    let names: Vec<&str> = std::iter::once("demo").chain(cases.iter().map(|(n, ..)| n.as_str())).collect();
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &names));
    assert_eq!(r.synced, [id("team:demo")], "{r:?}");
    assert!(r.failures.is_empty(), "{r:?}");
    for (n, _, field) in &cases {
        let want = format!("plugin team:{n}: skipped, source is not a valid git-subdir source ({field})");
        assert!(r.lines.contains(&want), "{want}\n{:?}", r.lines);
    }
    let p = paths(&fx);
    let manifest = store::read_manifest(&p.plugin_store).unwrap().unwrap();
    assert_eq!(manifest.plugins.iter().map(|e| e.plugin.as_str()).collect::<Vec<_>>(), ["demo"]);
    assert_eq!(std::fs::read_dir(p.plugin_store.join("team")).unwrap().count(), 1);
    assert!(!p.marketplaces_dir.join("team.src").exists());
}

#[test]
fn a_refused_entry_does_not_stop_an_accepted_subdir_plugin() {
    let fx = Fx::new();
    sub_repo(&fx);
    let bad = json!({"name":"bad","source":{"source":"git-subdir","url":"https://gitlab.com/o/sub.git","path":"plugin"}}).to_string();
    let m = market_with(&fx, &[bad, ext_entry_json()]);
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["demo", "bad", "ext"]));
    assert!(r.failures.is_empty(), "{r:?}");
    assert_eq!(r.synced, [id("team:demo"), id("team:ext")]);
    assert!(r.lines.iter().any(|l| l == "plugin team:bad: skipped, source is not a valid git-subdir source (url)"), "{:?}", r.lines);
}

// ---- (3) the source cache ----

#[cfg(unix)]
#[test]
fn the_source_cache_holds_no_file_outside_the_path_and_no_file_content_was_cloned() {
    let fx = Fx::new();
    let src = sub_repo(&fx);
    let big = git(&src.dir, &["rev-parse", "HEAD:src/big.rs"]);
    let m = market_with(&fx, &[ext_entry_json()]);
    let (tracer, log) = pwd_tracer(&fx);
    let opts = SyncOpts { git_program: Some(tracer), ..gh_opts(&fx) };
    let r = sync_with(&cfg_at(&fx, &m, "v1.0.0", &["ext"]), &paths(&fx), WIDE_TOTAL, &opts);
    assert!(r.failures.is_empty(), "{r:?}");
    let cache = paths(&fx).marketplaces_dir.join("team.src/ext");
    let files: Vec<String> = walkdir::WalkDir::new(&cache)
        .into_iter()
        .flatten()
        .filter(|e| !e.path().starts_with(cache.join(".git")) && !e.file_type().is_dir())
        .map(|e| e.path().strip_prefix(&cache).unwrap().to_string_lossy().into_owned())
        .collect();
    assert!(!files.is_empty() && files.iter().all(|f| f.starts_with("plugin/")), "{files:?}");
    // The clone was made with no file content, and the blob of a file outside the folder was never fetched.
    let trace = std::fs::read_to_string(&log).unwrap();
    assert!(trace.lines().any(|l| l.contains(" clone ") && l.contains("--filter=blob:none") && l.contains("team.src")), "{trace}");
    let missing = git(&cache, &["rev-list", "--objects", "--all", "--missing=print"]);
    assert!(missing.lines().any(|l| l == format!("?{big}")), "{missing}");
}

#[test]
fn a_changed_path_leaves_no_file_of_the_old_path_in_the_cache() {
    let fx = Fx::new();
    sub_repo(&fx);
    let m = market_with(&fx, &[ext_entry_json()]);
    assert!(sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["ext"])).failures.is_empty());
    republish(&m, &[subdir_entry("ext", SUB_URL, "plugin2", "")]);
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.1.0", &["ext"]));
    assert!(r.failures.is_empty(), "{r:?}");
    let cache = paths(&fx).marketplaces_dir.join("team.src/ext");
    assert!(cache.join("plugin2/.claude-plugin/plugin.json").is_file());
    assert!(!cache.join("plugin").exists() && !cache.join("README.md").exists());
}

// ---- (4) the failures of a path ----

#[cfg(unix)]
#[test]
fn a_missing_path_a_link_in_the_path_and_another_name_each_give_one_failure_and_no_store_entry() {
    let fx = Fx::new();
    let src = sub_repo(&fx);
    std::os::unix::fs::symlink("plugin", src.dir.join("link")).unwrap();
    src.commit("a link");
    let entries = [
        subdir_entry("missing", SUB_URL, "nowhere", ""),
        subdir_entry("lnk", SUB_URL, "link", ""),
        subdir_entry("inner", SUB_URL, "link/skills", ""),
        subdir_entry("named", SUB_URL, "plugin", ""),
        subdir_entry("file", SUB_URL, "README.md", ""),
    ];
    let m = market_with(&fx, &entries);
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["demo", "missing", "lnk", "inner", "named", "file"]));
    for (scope, want) in [
        ("team:missing", "check failed: malformed nowhere ("),
        ("team:lnk", "check failed: symlink link ("),
        ("team:inner", "check failed: symlink link ("),
        ("team:named", "check failed: bad-name "),
        ("team:file", "check failed: malformed README.md ("),
    ] {
        let f = failures_of(&r, scope);
        assert_eq!(f.len(), 1, "{scope}: {r:?}");
        assert!(f[0].starts_with(want), "{scope}: {}", f[0]);
    }
    assert_eq!(r.synced, [id("team:demo")]);
    assert_eq!(r.failures.len(), 5, "{r:?}");
    assert!(r.lines.iter().any(|l| l == "plugins: partial"), "{r:?}");
    let p = paths(&fx);
    assert_eq!(store::read_manifest(&p.plugin_store).unwrap().unwrap().plugins.len(), 1);
    for n in ["missing", "lnk", "inner", "named", "file"] {
        assert!(!p.plugin_store.join("team").join(n).exists(), "{n}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_that_stands_in_the_folder_of_the_path_is_a_symlink_failure() {
    let fx = Fx::new();
    let src = sub_repo(&fx);
    std::os::unix::fs::symlink("../README.md", src.dir.join("plugin/skills/hello/escape")).unwrap();
    src.commit("a link in the folder");
    let m = market_with(&fx, &[ext_entry_json()]);
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["demo", "ext"]));
    let f = failures_of(&r, "team:ext");
    assert_eq!(f.len(), 1, "{r:?}");
    assert!(f[0].starts_with("check failed: symlink skills/hello/escape ("), "{}", f[0]);
    assert!(entry(&paths(&fx), "ext").is_none());
}

#[test]
fn another_name_in_plugin_json_gives_one_failure() {
    let fx = Fx::new();
    sub_repo(&fx);
    let m = market_with(&fx, &[subdir_entry("other", SUB_URL, "plugin", "")]);
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["demo", "other"]));
    let f = failures_of(&r, "team:other");
    assert_eq!(f.len(), 1, "{r:?}");
    assert!(f[0].starts_with("check failed: bad-name "), "{}", f[0]);
    assert!(f[0].contains("is not plugin.json name"), "{}", f[0]);
    assert!(entry(&paths(&fx), "other").is_none());
}

// ---- (5) no git call for an unmoved marketplace pin ----

#[cfg(unix)]
#[test]
fn a_second_sync_at_the_same_marketplace_commit_makes_no_source_git_call_and_keeps_the_pin() {
    let fx = Fx::new();
    let src = sub_repo(&fx);
    let first = head(&src);
    let m = market_with(&fx, &[ext_entry_json()]);
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["ext"]));
    assert!(r.failures.is_empty(), "{r:?}");
    let p = paths(&fx);
    let before = entry(&p, "ext").unwrap();
    bump(&src, "plugin", "newer");
    // `demo` is selected now, so the skip of an unchanged marketplace does not apply: the keep rule is under test.
    let (tracer, log) = pwd_tracer(&fx);
    let opts = SyncOpts { git_program: Some(tracer), ..gh_opts(&fx) };
    let cfg = cfg_at(&fx, &m, "v1.0.0", &["demo", "ext"]);
    let r = sync_with(&cfg, &p, WIDE_TOTAL, &opts);
    assert!(r.failures.is_empty(), "{r:?}");
    let trace = std::fs::read_to_string(&log).unwrap();
    assert!(!trace.lines().any(|l| l.contains("team.src") || l.contains("github.com")), "{trace}");
    assert_eq!(entry(&p, "ext").unwrap(), before);
    assert_eq!(origin_commit(&p, "ext"), first);
}

// ---- (6) a moved marketplace pin resolves each external plugin again ----

#[test]
fn a_moved_marketplace_pin_stores_the_new_source_head_of_a_subdir_entry_and_a_github_entry() {
    let fx = Fx::new();
    let sub = sub_repo(&fx);
    let root = root_repo(&fx);
    let entries = [ext_entry_json(), gh_entry_json()];
    let m = market_with(&fx, &entries);
    let on = ["demo", "ext", "gh"];
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &on));
    assert!(r.failures.is_empty(), "{r:?}");
    let p = paths(&fx);
    assert_eq!((origin_commit(&p, "ext"), origin_commit(&p, "gh")), (head(&sub), head(&root)));
    let (a, b) = (bump(&sub, "plugin", "newer sub"), bump(&root, "", "newer root"));
    let mc = republish(&m, &entries);
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.1.0", &on));
    assert!(r.failures.is_empty(), "{r:?}");
    assert_eq!((origin_commit(&p, "ext"), origin_commit(&p, "gh")), (a, b));
    assert_eq!((entry(&p, "ext").unwrap().commit, entry(&p, "gh").unwrap().commit), (mc.clone(), mc));
}

#[test]
fn a_moved_marketplace_pin_with_an_unmoved_source_keeps_the_copy_and_takes_the_new_marketplace_commit() {
    let fx = Fx::new();
    let sub = sub_repo(&fx);
    let entries = [ext_entry_json()];
    let m = market_with(&fx, &entries);
    assert!(sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["ext"])).failures.is_empty());
    let p = paths(&fx);
    let before = entry(&p, "ext").unwrap();
    let mc = republish(&m, &entries);
    assert!(sync(&fx, &cfg_at(&fx, &m, "v1.1.0", &["ext"])).failures.is_empty());
    let after = entry(&p, "ext").unwrap();
    assert_eq!((after.commit.as_str(), after.origin.as_ref().map(|o| o.commit.clone())), (mc.as_str(), Some(head(&sub))));
    assert_eq!((after.digest, after.files), (before.digest, before.files));
}

// ---- (7) a source that is not readable ----

#[test]
fn an_unreadable_source_keeps_the_earlier_copy_reports_one_failure_and_the_next_sync_stores_the_new_head() {
    let fx = Fx::new();
    let sub = sub_repo(&fx);
    let root = root_repo(&fx);
    let entries = [ext_entry_json(), gh_entry_json()];
    let m = market_with(&fx, &entries);
    let on = ["demo", "ext", "gh"];
    assert!(sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &on)).failures.is_empty());
    let p = paths(&fx);
    let (old_ext, old_gh) = (entry(&p, "ext").unwrap(), entry(&p, "gh").unwrap());
    let (a, b) = (bump(&sub, "plugin", "newer sub"), bump(&root, "", "newer root"));
    let mc = republish(&m, &entries);
    for n in ["sub", "root"] {
        std::fs::rename(fx.path(&format!("gh/o/{n}.git")), fx.path(&format!("gh/o/{n}.off"))).unwrap();
    }
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.1.0", &on));
    assert_eq!(failures_of(&r, "team:ext").len(), 1, "{r:?}");
    assert_eq!(failures_of(&r, "team:gh").len(), 1, "{r:?}");
    assert_eq!(r.failures.len(), 2, "{r:?}");
    assert!(r.lines.iter().any(|l| l == "plugins: partial"), "{r:?}");
    assert_eq!((entry(&p, "ext").unwrap(), entry(&p, "gh").unwrap()), (old_ext, old_gh));
    for n in ["sub", "root"] {
        std::fs::rename(fx.path(&format!("gh/o/{n}.off")), fx.path(&format!("gh/o/{n}.git"))).unwrap();
    }
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.1.0", &on));
    assert!(r.failures.is_empty(), "{r:?}");
    assert_eq!((origin_commit(&p, "ext"), origin_commit(&p, "gh")), (a, b));
    assert_eq!(entry(&p, "ext").unwrap().commit, mc);
}

// ---- (8) a sha ----

#[test]
fn an_entry_with_a_sha_keeps_that_commit_after_the_marketplace_pin_moves() {
    let fx = Fx::new();
    let sub = sub_repo(&fx);
    let first = head(&sub);
    let entries = [subdir_entry("ext", SUB_URL, "plugin", &format!(r#","sha":"{first}""#))];
    let m = market_with(&fx, &entries);
    assert!(sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["ext"])).failures.is_empty());
    bump(&sub, "plugin", "newer");
    let mc = republish(&m, &entries);
    let r = sync(&fx, &cfg_at(&fx, &m, "v1.1.0", &["ext"]));
    assert!(r.failures.is_empty(), "{r:?}");
    let e = entry(&paths(&fx), "ext").unwrap();
    assert_eq!((e.origin.unwrap().commit, e.commit), (first, mc));
}

// ---- (9) a changed path ----

#[test]
fn update_reports_a_changed_path_at_the_same_commit_and_the_sync_stores_the_new_folder() {
    let fx = Fx::new();
    let sub = sub_repo(&fx);
    let first = head(&sub);
    let m = market_with(&fx, &[ext_entry_json()]);
    assert!(sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["ext"])).failures.is_empty());
    let old = entry(&paths(&fx), "ext").unwrap();
    republish(&m, &[subdir_entry("ext", SUB_URL, "plugin2", "")]);
    let rep = update(&fx);
    assert!(rep.failures.is_empty(), "{rep:?}");
    assert_eq!(rep.changes.len(), 1, "{rep:?}");
    let c = &rep.changes[0];
    assert_eq!(c.id, id("team:ext"));
    assert_eq!(c.old_source.as_deref(), Some("github:o/sub:plugin"));
    assert_eq!(c.new_source.as_deref(), Some("github:o/sub:plugin2"));
    assert!(c.old_digest == old.digest && c.new_digest.is_some() && c.new_digest != c.old_digest, "{c:?}");
    let e = entry(&paths(&fx), "ext").unwrap();
    let o = e.origin.unwrap();
    assert_eq!((o.path.as_deref(), o.commit.as_str()), (Some("plugin2"), first.as_str()));
    let text = std::fs::read_to_string(store::entry_dir(&paths(&fx).plugin_store, &entry(&paths(&fx), "ext").unwrap()).join("skills/hello/SKILL.md"))
        .unwrap();
    assert!(text.contains("from plugin2"), "{text}");
}

#[test]
fn update_reports_a_subdir_that_moves_to_the_root_of_the_same_repository() {
    let fx = Fx::new();
    sub_repo(&fx);
    let m = market_with(&fx, &[ext_entry_json()]);
    assert!(sync(&fx, &cfg_at(&fx, &m, "v1.0.0", &["ext"])).failures.is_empty());
    republish(&m, &[r#"{"name":"ext","source":{"source":"github","repo":"o/sub"}}"#.to_string()]);
    let rep = update(&fx);
    assert_eq!(rep.changes.len(), 0, "{rep:?}");
    assert_eq!(rep.failures.len(), 1, "{rep:?}");
    assert_eq!(rep.failures[0].0, "team:ext");
}

// ---- (10) the record and the list row ----

#[test]
fn a_manifest_origin_with_no_path_loads_and_the_list_row_of_a_subfolder_plugin_names_the_path() {
    let fx = Fx::new();
    let sub = sub_repo(&fx);
    root_repo(&fx);
    let entries = [ext_entry_json(), gh_entry_json()];
    let m = market_with(&fx, &entries);
    let cfg = cfg_at(&fx, &m, "v1.0.0", &["demo", "ext", "gh"]);
    assert!(sync(&fx, &cfg).failures.is_empty());
    let p = paths(&fx);
    // A root plugin writes no `path`; an older manifest of that form loads with `path` None.
    let text = std::fs::read_to_string(p.plugin_store.join("manifest.json")).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    let origin_of = |n: &str| doc["plugins"].as_array().unwrap().iter().find(|e| e["plugin"] == n).unwrap()["origin"].clone();
    assert_eq!(origin_of("ext")["path"], "plugin");
    assert!(origin_of("gh").get("path").is_none(), "{text}");
    let old = fx.path("older-store");
    std::fs::create_dir_all(&old).unwrap();
    let gh_only = text.replace("\"path\": \"plugin\",", "");
    std::fs::write(old.join("manifest.json"), &gh_only).unwrap();
    let loaded = store::read_manifest(&old).unwrap().unwrap();
    let origins: Vec<_> = loaded.plugins.iter().filter_map(|e| e.origin.as_ref()).collect();
    assert!(origins.len() == 2 && origins.iter().all(|o| o.path.is_none()));
    // The list row names the path of the subfolder plugin only.
    let rows = list(&cfg, None, &p, None);
    let pin = &head(&sub)[..7];
    let ext = rows.iter().find(|r| r.starts_with("team:ext ")).unwrap();
    assert!(ext.ends_with(&format!(" · source: github:o/sub:plugin@{pin}")), "{ext}");
    let gh = rows.iter().find(|r| r.starts_with("team:gh ")).unwrap();
    assert!(gh.contains(" · source: github:o/root@") && !gh.contains("github:o/root:"), "{gh}");
}

#[test]
fn the_check_and_the_add_text_name_the_path() {
    let fx = Fx::new();
    let m = market_with(&fx, &[subdir_entry("ext", SUB_URL, "a/b", r#","ref":"v1""#), gh_entry_json()]);
    let out = check_dir(&m.dir).render();
    assert!(out.lines().any(|l| l == "external ext: github:o/sub:a/b ref v1"), "{out}");
    assert!(out.lines().any(|l| l == "external gh: github:o/root"), "{out}");
}

// MP-P2 (network): the first fetch of `act101-ai/act-lite` at the path `plugin` ends inside the 5 s bound of one
// source (PS§6.3 item 3) and the folder passes the check. The paths and the global git config are of the test,
// never of the user. Run it only by name. The measured time goes to stderr.
#[test]
#[ignore = "network: clones github.com/act101-ai/act-lite"]
fn live_act_lite_subfolder_is_stored_inside_the_bound() {
    let fx = Fx::new();
    let entry_json = subdir_entry("act-lite", "https://github.com/act101-ai/act-lite.git", "plugin", "");
    let m = market_with(&fx, &[entry_json]);
    let cfg = cfg_at(&fx, &m, "v1.0.0", &["act-lite"]);
    let o = SyncOpts { per_marketplace: std::time::Duration::from_secs(5), ..opts(&fx) };
    let t = std::time::Instant::now();
    let r = sync_with(&cfg, &paths(&fx), std::time::Duration::from_secs(20), &o);
    eprintln!("MP-P2 elapsed {:?}", t.elapsed());
    let e = entry(&paths(&fx), "act-lite").unwrap_or_else(|| panic!("{r:?}"));
    assert!(r.failures.is_empty(), "{r:?}");
    assert_eq!(e.origin.as_ref().and_then(|o| o.path.as_deref()), Some("plugin"));
    eprintln!("MP-P2 commit {} files {}", e.origin.unwrap().commit, e.files.len());
}
