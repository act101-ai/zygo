// External plugin sources (plugin sources design PS§6.1 to PS§6.4, PS§6.8, PS§13 items 2 to 9).
// Each source is a local repository: `url.insteadOf` maps `https://github.com/` to `fx/gh/`, and
// `http.proxy = http://127.0.0.1:9` (a closed loopback port) stops each URL that is not mapped. No network.

mod common;

use common::*;
use zygo_config::{load_with_builtin, LoadContext, Merged};
use zygo_core::paths::Paths;
use zygo_plugins::check::{check_dir, check_external, CodeKind};
use zygo_plugins::marketplace::{update_in, Env, UpdateReport};
use zygo_plugins::select::{list, selection, PluginId};
use zygo_plugins::snapshot::delivered_in;
use zygo_plugins::store::{self, Origin, StoredEntry};
use zygo_plugins::sync::{sync_one_with, sync_with, SyncOpts, SyncReport};

const MJ: &str = ".claude-plugin/marketplace.json";

// `SyncOpts` whose global git config maps GitHub to `fx/gh/` and sends each other http URL to a closed port.
fn gh_opts(fx: &Fx) -> SyncOpts {
    let file = fx.write(
        "gh-gitconfig",
        format!("[url \"file://{}/\"]\n\tinsteadOf = https://github.com/\n[http]\n\tproxy = http://127.0.0.1:9\n", fx.path("gh").display()),
    );
    SyncOpts { per_marketplace: WIDE_TOTAL, git_config_global: Some(file), ..Default::default() }
}

// The source repository `fx/gh/o/<repo>.git`: plugin `name` at `version` at its root, plus files that are not layout parts.
fn source_repo(fx: &Fx, repo: &str, name: &str, version: &str) -> Repo {
    let r = Repo::new(fx, &format!("gh/o/{repo}.git"));
    plugin_files(&r, "", name, version);
    r.write("README.md", "readme\n");
    r.write("LICENSE", "MIT\n");
    r.write(".github/x.yml", "on: push\n");
    r.commit("first");
    r
}

// One more commit on the source with another skill text; its id.
fn bump(r: &Repo, text: &str) -> String {
    r.write("skills/hello/SKILL.md", format!("---\nname: hello\ndescription: Says hello\n---\n{text}\n"));
    r.commit(text)
}

// The entry `ext` with the GitHub object source `o/ext` and the extra source fields `extra` (`,"ref":"x"`).
fn ext(extra: &str) -> String {
    format!(r#"{{"name":"ext","source":{{"source":"github","repo":"o/ext"{extra}}}}}"#)
}

// Marketplace `team` at `fx/origin`, tag `v1.0.0`: the relative plugins `demo` and `more`, then `entries`.
fn market_with(fx: &Fx, entries: &[String]) -> Repo {
    let r = Repo::new(fx, "origin");
    plugin_files(&r, "plugins/demo", "demo", "1.0.0");
    plugin_files(&r, "plugins/more", "more", "1.0.0");
    let mut list = vec![
        r#"{"name":"demo","source":"./plugins/demo","description":"Demo","version":"1.0.0"}"#.to_string(),
        r#"{"name":"more","source":"./plugins/more","description":"More","version":"1.0.0"}"#.to_string(),
    ];
    list.extend(entries.iter().cloned());
    r.write(MJ, format!(r#"{{"name":"team","owner":{{"name":"Owner"}},"plugins":[{}]}}"#, list.join(",")));
    r.commit("first");
    r.tag("v1.0.0");
    r
}

// The user config with `team` at `v1.0.0` and `on` selected.
fn cfg_on(fx: &Fx, m: &Repo, on: &[&str]) -> Merged {
    merged(fx, &mp("team", &m.src(), "v1.0.0", None, on), None)
}

fn sync(fx: &Fx, cfg: &Merged) -> SyncReport {
    sync_with(cfg, &paths(fx), WIDE_TOTAL, &gh_opts(fx))
}

fn id(s: &str) -> PluginId {
    s.parse().unwrap()
}

fn ext_entry(p: &Paths) -> Option<StoredEntry> {
    store::read_manifest(&p.plugin_store).ok().flatten()?.plugins.into_iter().find(|e| e.marketplace == "team" && e.plugin == "ext")
}

fn origin_commit(p: &Paths) -> String {
    ext_entry(p).and_then(|e| e.origin).map(|o| o.commit).unwrap_or_default()
}

fn failure<'a>(r: &'a SyncReport, scope: &str) -> &'a str {
    r.failures.iter().find(|(s, _)| s == scope).map(|(_, w)| w.as_str()).unwrap_or_else(|| panic!("no failure for {scope}: {r:?}"))
}

// A hostile tree of `ext` fails with a reason that starts with `want`; nothing of it is stored; `demo` is synced.
fn assert_refused(fx: &Fx, m: &Repo, want: &str) {
    let r = sync(fx, &cfg_on(fx, m, &["demo", "ext"]));
    assert!(failure(&r, "team:ext").starts_with(want), "{r:?}");
    assert!(r.lines.iter().any(|l| l == "plugins: partial"), "{r:?}");
    assert_eq!(r.synced, [id("team:demo")]);
    assert!(ext_entry(&paths(fx)).is_none());
    assert!(!paths(fx).plugin_store.join("team/ext").exists());
}

fn load_of(fx: &Fx) -> impl Fn() -> anyhow::Result<Merged> + '_ {
    move || Ok(load_with_builtin(&LoadContext { paths: paths(fx), repo: None, team: None }, toml::Table::new())?)
}

fn update(fx: &Fx, opts: &SyncOpts) -> UpdateReport {
    let p = paths(fx);
    let load = load_of(fx);
    update_in(&Env { paths: &p, load: &load, git: opts }, Some("team"), false, true).unwrap()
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

// ---- the store, the record and the source cache (item 2) ----

#[test]
fn external_sync_stores_layout_parts_records_origin_and_uses_the_source_cache() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let head = git(&src.dir, &["rev-parse", "HEAD"]);
    let m = market_with(&fx, &[ext("")]);
    let r = sync(&fx, &cfg_on(&fx, &m, &["demo", "ext"]));
    assert!(r.failures.is_empty() && r.lines.is_empty(), "{r:?}");
    assert_eq!(r.synced, [id("team:demo"), id("team:ext")]);
    let p = paths(&fx);
    let e = ext_entry(&p).unwrap();
    assert_eq!(e.origin, Some(Origin { repo: "o/ext".into(), path: None, git_ref: None, sha: None, commit: head }));
    assert_eq!(e.commit, git(&m.dir, &["rev-parse", "v1.0.0^{commit}"]));
    let files: Vec<&str> = e.files.keys().map(String::as_str).collect();
    assert_eq!(files, [".claude-plugin/plugin.json", "skills/hello/SKILL.md"]);
    assert!(e.digest.is_some());
    assert!(p.marketplaces_dir.join("team.src/ext/.git").is_dir());
    assert!(!p.marketplaces_dir.join("team.src/ext/.claude-plugin/marketplace.json").exists());
}

// PS§6.8, PS§13 item 2: the `plugins list` row of an external plugin ends with its source and the first 7 characters
// of its pin; the row of a relative plugin has no such field.
#[test]
fn external_list_row_ends_with_the_source_and_the_pin() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let head = git(&src.dir, &["rev-parse", "HEAD"]);
    let m = market_with(&fx, &[ext("")]);
    let cfg = cfg_on(&fx, &m, &["demo", "ext"]);
    let r = sync(&fx, &cfg);
    assert!(r.failures.is_empty(), "{r:?}");
    let want = [
        "team:demo 1.0.0 (default) skills: hello · styles: - · mcp: - · code: none · missing: -".to_string(),
        format!(
            "team:ext 1.0.0 (default) skills: hello · styles: - · mcp: - · code: needs approval · missing: - · source: github:o/ext@{}",
            &head[..7]
        ),
    ];
    assert_eq!(list(&cfg, None, &paths(&fx), None), want);
}

// ---- the pin (item 3) ----

#[test]
fn external_pin_sha_wins_over_a_newer_branch_head() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let first = git(&src.dir, &["rev-parse", "HEAD"]);
    bump(&src, "newer");
    let m = market_with(&fx, &[ext(&format!(r#","sha":"{first}""#))]);
    let r = sync(&fx, &cfg_on(&fx, &m, &["ext"]));
    assert!(r.failures.is_empty(), "{r:?}");
    let o = ext_entry(&paths(&fx)).unwrap().origin.unwrap();
    assert_eq!((o.commit.as_str(), o.sha.as_deref()), (first.as_str(), Some(first.as_str())));
}

#[test]
fn external_pin_ref_tag_gives_the_tag_commit() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let tagged = git(&src.dir, &["rev-parse", "HEAD"]);
    src.tag("v1.0.0");
    bump(&src, "newer");
    let m = market_with(&fx, &[ext(r#","ref":"v1.0.0""#)]);
    let r = sync(&fx, &cfg_on(&fx, &m, &["ext"]));
    assert!(r.failures.is_empty(), "{r:?}");
    let o = ext_entry(&paths(&fx)).unwrap().origin.unwrap();
    assert_eq!((o.commit.as_str(), o.git_ref.as_deref()), (tagged.as_str(), Some("v1.0.0")));
}

#[test]
fn external_pin_ref_branch_gives_the_branch_head() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    git(&src.dir, &["checkout", "-q", "-b", "dev"]);
    let dev = bump(&src, "on dev");
    git(&src.dir, &["checkout", "-q", "main"]);
    let m = market_with(&fx, &[ext(r#","ref":"dev""#)]);
    let r = sync(&fx, &cfg_on(&fx, &m, &["ext"]));
    assert!(r.failures.is_empty(), "{r:?}");
    assert_eq!(origin_commit(&paths(&fx)), dev);
}

#[test]
fn external_pin_unknown_sha_fails_and_stores_nothing() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext(r#","sha":"0123456789abcdef0123456789abcdef01234567""#)]);
    let r = sync(&fx, &cfg_on(&fx, &m, &["demo", "ext"]));
    assert_eq!(failure(&r, "team:ext"), "pinned commit not found");
    assert!(r.lines.iter().any(|l| l == "plugins: partial"), "{r:?}");
    assert!(ext_entry(&paths(&fx)).is_none());
    assert_eq!(r.synced, [id("team:demo")]);
}

#[test]
fn external_pin_unknown_ref_fails() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext(r#","ref":"nope""#)]);
    let r = sync(&fx, &cfg_on(&fx, &m, &["ext"]));
    assert_eq!(failure(&r, "team:ext"), "ref is not a tag or a branch");
    assert!(ext_entry(&paths(&fx)).is_none());
}

// ---- the kept pin (item 4) ----

#[cfg(unix)]
#[test]
fn external_pin_stays_after_a_new_commit_with_no_source_git_call() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let first = git(&src.dir, &["rev-parse", "HEAD"]);
    let m = market_with(&fx, &[ext("")]);
    let r = sync(&fx, &cfg_on(&fx, &m, &["demo", "ext"]));
    assert!(r.failures.is_empty(), "{r:?}");
    let p = paths(&fx);
    let before = ext_entry(&p).unwrap();
    bump(&src, "newer");
    // `more` is selected now, so the skip of an unchanged marketplace does not apply: the keep rule is under test.
    let (tracer, log) = pwd_tracer(&fx);
    let opts = SyncOpts { git_program: Some(tracer), ..gh_opts(&fx) };
    let r = sync_with(&cfg_on(&fx, &m, &["demo", "ext", "more"]), &p, WIDE_TOTAL, &opts);
    assert!(r.failures.is_empty(), "{r:?}");
    assert!(r.synced.contains(&id("team:ext")) && r.synced.contains(&id("team:more")), "{r:?}");
    let trace = std::fs::read_to_string(&log).unwrap();
    assert!(!trace.is_empty());
    assert!(!trace.lines().any(|l| l.contains("team.src") || l.contains("github.com")), "{trace}");
    assert_eq!(ext_entry(&p).unwrap(), before);
    assert_eq!(origin_commit(&p), first);
}

// ---- `zygo marketplace update` (item 5) ----

#[test]
fn external_update_moves_the_pin_and_needs_approval() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    let cfg = cfg_on(&fx, &m, &["ext"]);
    assert!(sync(&fx, &cfg).failures.is_empty());
    let p = paths(&fx);
    approve(&p, "team", "ext");
    let old = ext_entry(&p).unwrap();
    let next = bump(&src, "newer");
    let rep = update(&fx, &gh_opts(&fx));
    assert!(rep.failures.is_empty(), "{rep:?}");
    assert_eq!(rep.current, ["team"]);
    assert_eq!(rep.changes.len(), 1, "{rep:?}");
    let c = &rep.changes[0];
    assert_eq!(c.id, id("team:ext"));
    assert!(c.old_digest == old.digest && c.new_digest.is_some() && c.new_digest != c.old_digest, "{c:?}");
    assert!(c.block.contains("  code external-file skills/hello/SKILL.md: "), "{}", c.block);
    let new = ext_entry(&p).unwrap();
    assert_eq!(new.origin.as_ref().map(|o| o.commit.as_str()), Some(next.as_str()));
    assert_eq!(new.digest, c.new_digest);
    let d = delivered_in(&p, &selection(&cfg, None), None, far()).unwrap();
    assert!(d.lines.iter().any(|l| l == "plugin team:ext: code needs approval; run zygo plugins approve team:ext"), "{:?}", d.lines);
    assert!(d.plugins.iter().all(|x| x.id != id("team:ext")));
}

#[test]
fn external_update_with_no_new_commit_is_current() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    assert!(sync(&fx, &cfg_on(&fx, &m, &["ext"])).failures.is_empty());
    let p = paths(&fx);
    let before = ext_entry(&p).unwrap();
    let rep = update(&fx, &gh_opts(&fx));
    assert!(rep.failures.is_empty() && rep.changes.is_empty() && rep.sync.is_none(), "{rep:?}");
    assert_eq!(rep.current, ["team"]);
    assert_eq!(ext_entry(&p).unwrap(), before);
}

// The marketplace `team` again at tag `v1.1.0` with `entries` after the two relative plugins (D9: the entry moved).
fn republish(m: &Repo, entries: &[String]) {
    let mut list = vec![
        r#"{"name":"demo","source":"./plugins/demo","description":"Demo","version":"1.0.0"}"#.to_string(),
        r#"{"name":"more","source":"./plugins/more","description":"More","version":"1.0.0"}"#.to_string(),
    ];
    list.extend(entries.iter().cloned());
    m.write(MJ, format!(r#"{{"name":"team","owner":{{"name":"Owner"}},"plugins":[{}]}}"#, list.join(",")));
    m.commit("second");
    m.tag("v1.1.0");
}

fn change_of(rep: &UpdateReport) -> &zygo_plugins::marketplace::Change {
    assert!(rep.failures.is_empty(), "{rep:?}");
    assert_eq!(rep.changes.len(), 1, "{rep:?}");
    &rep.changes[0]
}

#[test]
fn external_update_repo_move_at_the_same_commit_is_a_change_with_both_sources() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let head = git(&src.dir, &["rev-parse", "HEAD"]);
    let copy = fx.path("gh/o/ext2.git");
    let out = std::process::Command::new("git").arg("clone").arg("-q").arg("--bare").arg(&src.dir).arg(&copy).output().unwrap();
    assert!(out.status.success());
    let m = market_with(&fx, &[ext("")]);
    assert!(sync(&fx, &cfg_on(&fx, &m, &["ext"])).failures.is_empty());
    let moved = r#"{"name":"ext","source":{"source":"github","repo":"o/ext2"}}"#.to_string();
    republish(&m, &[moved]);
    let rep = update(&fx, &gh_opts(&fx));
    let c = change_of(&rep);
    assert_eq!(c.id, id("team:ext"));
    assert_eq!(c.old_source.as_deref(), Some("github:o/ext"));
    assert_eq!(c.new_source.as_deref(), Some("github:o/ext2"));
    let o = ext_entry(&paths(&fx)).unwrap().origin.unwrap();
    assert_eq!((o.repo.as_str(), o.commit.as_str()), ("o/ext2", head.as_str()));
}

#[test]
fn external_update_added_sha_is_a_change_and_gets_no_update_pin() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let first = git(&src.dir, &["rev-parse", "HEAD"]);
    let m = market_with(&fx, &[ext("")]);
    assert!(sync(&fx, &cfg_on(&fx, &m, &["ext"])).failures.is_empty());
    let second = bump(&src, "second");
    bump(&src, "third");
    republish(&m, &[ext(&format!(r#","sha":"{second}""#))]);
    let rep = update(&fx, &gh_opts(&fx));
    let c = change_of(&rep);
    assert_eq!(c.old_source.as_deref(), Some("github:o/ext"));
    let want = format!("github:o/ext#{second}");
    assert_eq!(c.new_source.as_deref(), Some(want.as_str()));
    assert_ne!(first, second);
    // The pin is the sha, not the moved head.
    assert_eq!(origin_commit(&paths(&fx)), second);
}

#[test]
fn external_update_changed_sha_is_a_change() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let first = git(&src.dir, &["rev-parse", "HEAD"]);
    let m = market_with(&fx, &[ext(&format!(r#","sha":"{first}""#))]);
    assert!(sync(&fx, &cfg_on(&fx, &m, &["ext"])).failures.is_empty());
    let second = bump(&src, "second");
    republish(&m, &[ext(&format!(r#","sha":"{second}""#))]);
    let rep = update(&fx, &gh_opts(&fx));
    let c = change_of(&rep);
    assert_eq!(c.old_source, Some(format!("github:o/ext#{first}")));
    assert_eq!(c.new_source, Some(format!("github:o/ext#{second}")));
    assert_eq!(origin_commit(&paths(&fx)), second);
}

#[test]
fn external_update_unmoved_sha_entry_at_the_same_commit_stays_current() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let first = git(&src.dir, &["rev-parse", "HEAD"]);
    let m = market_with(&fx, &[ext(&format!(r#","sha":"{first}""#))]);
    assert!(sync(&fx, &cfg_on(&fx, &m, &["ext"])).failures.is_empty());
    bump(&src, "newer");
    let rep = update(&fx, &gh_opts(&fx));
    assert!(rep.failures.is_empty() && rep.changes.is_empty() && rep.sync.is_none(), "{rep:?}");
    assert_eq!(origin_commit(&paths(&fx)), first);
}

// ---- trust (item 6) ----

#[test]
fn external_trust_skill_only_needs_approval_for_snapshot_and_delivered_in() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    let cfg = cfg_on(&fx, &m, &["demo", "ext"]);
    assert!(sync(&fx, &cfg).failures.is_empty());
    let p = paths(&fx);
    let e = ext_entry(&p).unwrap();
    assert!(e.digest.is_some());
    let shown = store::inspect(&p.plugin_store, &e).unwrap().render();
    assert!(shown.contains("  code external-file skills/hello/SKILL.md: "), "{shown}");
    assert!(shown.contains("  code external-file .claude-plugin/plugin.json: "), "{shown}");
    let sel = selection(&cfg, None);
    let agent = "claude-code".parse::<zygo_core::Agent>().unwrap();
    let has = |s: &zygo_plugins::snapshot::Snapshot| s.plugins.iter().any(|x| x.marketplace == "team" && x.name == "ext");
    let need = "plugin team:ext: code needs approval; run zygo plugins approve team:ext";
    let s = snap(&p, &fx.path("s1"), agent, &sel, None).unwrap();
    assert!(!has(&s) && s.lines.iter().any(|l| l == need), "{s:?}");
    let d = delivered_in(&p, &sel, None, far()).unwrap();
    assert!(d.lines.iter().any(|l| l == need) && d.plugins.iter().all(|x| x.id != id("team:ext")), "{:?}", d.lines);
    drop(d);
    approve(&p, "team", "ext");
    let s = snap(&p, &fx.path("s2"), agent, &sel, None).unwrap();
    assert!(has(&s) && !s.lines.iter().any(|l| l == need), "{s:?}");
    let d = delivered_in(&p, &sel, None, far()).unwrap();
    assert!(d.plugins.iter().any(|x| x.id == id("team:ext")) && d.lines.is_empty(), "{:?}", d.lines);
}

#[test]
fn external_trust_same_tree_as_relative_source_has_no_code() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let rel = check_dir(&src.dir);
    assert!(rel.ok() && rel.plugins[0].digest.is_none(), "{}", rel.render());
    let x = check_external(&src.dir, far(), None);
    assert!(x.ok(), "{:?}", x.violations);
    assert!(x.digest.is_some());
    let kinds: Vec<(CodeKind, &str)> = x.code.iter().map(|c| (c.kind, c.path.as_str())).collect();
    assert_eq!(kinds, [(CodeKind::ExternalFile, ".claude-plugin/plugin.json"), (CodeKind::ExternalFile, "skills/hello/SKILL.md")]);
}

// ---- hostile trees (item 7) ----

#[test]
fn external_hostile_symlink_in_the_git_index() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    src.write("skills/evil", "../../../etc");
    let blob = git(&src.dir, &["hash-object", "-w", "skills/evil"]);
    git(&src.dir, &["update-index", "--add", "--cacheinfo", &format!("120000,{blob},skills/evil")]);
    git(&src.dir, &["commit", "-q", "-m", "link"]);
    let m = market_with(&fx, &[ext("")]);
    assert_refused(&fx, &m, "check failed: symlink skills/evil");
}

#[test]
fn external_hostile_file_over_1_mib() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    src.write("skills/hello/big.md", vec![b'a'; 1_048_577]);
    src.commit("big");
    let m = market_with(&fx, &[ext("")]);
    assert_refused(&fx, &m, "check failed: file-too-large skills/hello/big.md");
}

#[test]
fn external_hostile_parts_over_4_mib() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    for i in 0..5 {
        src.write(&format!("skills/hello/part{i}.md"), vec![b'a'; 900_000]);
    }
    src.commit("parts");
    let m = market_with(&fx, &[ext("")]);
    assert_refused(&fx, &m, "check failed: plugin-too-large");
}

#[test]
fn external_hostile_skills_path_outside() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    src.write(".claude-plugin/plugin.json", r#"{"name":"ext","version":"1.0.0","description":"Demo plugin","skills":"../x"}"#);
    src.commit("outside");
    let m = market_with(&fx, &[ext("")]);
    assert_refused(&fx, &m, "check failed: path-outside");
}

#[test]
fn external_hostile_name_is_not_the_entry_name() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "other", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    assert_refused(&fx, &m, r#"check failed: bad-name .claude-plugin/marketplace.json (plugin entry name "ext" is not plugin.json name "other")"#);
}

#[test]
fn external_hostile_version_is_not_the_entry_version() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[r#"{"name":"ext","source":{"source":"github","repo":"o/ext"},"version":"2.0.0"}"#.to_string()]);
    assert_refused(&fx, &m, "check failed: version-mismatch");
}

#[test]
fn external_hostile_name_zygo() {
    let fx = Fx::new();
    source_repo(&fx, "zygo", "zygo", "1.0.0");
    let m = market_with(&fx, &[r#"{"name":"zygo","source":{"source":"github","repo":"o/zygo"}}"#.to_string()]);
    let r = sync(&fx, &cfg_on(&fx, &m, &["demo", "zygo"]));
    assert_eq!(failure(&r, "team:zygo"), "plugin name zygo is reserved");
    assert!(r.lines.iter().any(|l| l == "plugins: partial"), "{r:?}");
    assert_eq!(r.synced, [id("team:demo")]);
    // Refused before the fetch: no source cache.
    assert!(!paths(&fx).marketplaces_dir.join("team.src/zygo").exists());
}

#[test]
fn external_source_marketplace_json_is_not_read() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    src.write(MJ, "{ not json");
    src.commit("a marketplace file");
    let x = check_external(&src.dir, far(), None);
    assert!(x.ok() && !x.copied.iter().any(|c| c == MJ), "{:?}", x.violations);
    let m = market_with(&fx, &[ext("")]);
    let r = sync(&fx, &cfg_on(&fx, &m, &["ext"]));
    assert!(r.failures.is_empty(), "{r:?}");
    assert!(!ext_entry(&paths(&fx)).unwrap().files.contains_key(MJ));
}

// ---- fetch failures (item 8) ----

#[test]
fn external_fetch_fails_at_first_sync_partial_and_not_in_store() {
    let fx = Fx::new();
    let m = market_with(&fx, &[r#"{"name":"ext","source":{"source":"github","repo":"o/missing"}}"#.to_string()]);
    let cfg = cfg_on(&fx, &m, &["demo", "ext"]);
    let r = sync(&fx, &cfg);
    assert!(failure(&r, "team:ext").starts_with("git failed: "), "{r:?}");
    assert!(r.lines.iter().any(|l| l == "plugins: partial"), "{r:?}");
    let p = paths(&fx);
    assert!(ext_entry(&p).is_none());
    let d = delivered_in(&p, &selection(&cfg, None), None, far()).unwrap();
    assert!(d.plugins.iter().any(|x| x.id == id("team:demo")) && d.plugins.iter().all(|x| x.id != id("team:ext")));
}

#[cfg(unix)]
#[test]
#[ignore = "timing: races a hanging git clone of the source against a 2 s bound"]
fn external_fetch_timeout_then_a_normal_sync_stores() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    let cfg = cfg_on(&fx, &m, &["demo", "ext"]);
    let real = which::which("git").expect("git on PATH");
    let stub = fx.write(
        "bin/hang-git",
        format!("#!/bin/sh\ncase \" $* \" in *\" clone \"*github.com*) exec sleep 30;; esac\nexec '{}' \"$@\"\n", real.display()),
    );
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    let opts = SyncOpts { git_program: Some(stub), per_marketplace: std::time::Duration::from_secs(2), ..gh_opts(&fx) };
    let p = paths(&fx);
    let r = sync_with(&cfg, &p, WIDE_TOTAL, &opts);
    assert_eq!(failure(&r, "team:ext"), "git timed out");
    assert!(ext_entry(&p).is_none());
    let r = sync(&fx, &cfg);
    assert!(r.failures.is_empty(), "{r:?}");
    assert!(ext_entry(&p).is_some());
}

#[test]
fn external_fetch_fails_after_a_good_sync_keeps_and_delivers_the_store() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    let cfg = cfg_on(&fx, &m, &["demo", "ext"]);
    assert!(sync(&fx, &cfg).failures.is_empty());
    let p = paths(&fx);
    approve(&p, "team", "ext");
    let before = ext_entry(&p).unwrap();
    // The source is gone, and the entry now names a branch: the record does not apply, so the sync fetches.
    std::fs::rename(&src.dir, fx.path("gone.git")).unwrap();
    let list = [
        r#"{"name":"demo","source":"./plugins/demo","description":"Demo","version":"1.0.0"}"#.to_string(),
        r#"{"name":"more","source":"./plugins/more","description":"More","version":"1.0.0"}"#.to_string(),
        ext(r#","ref":"main""#),
    ];
    m.write(MJ, format!(r#"{{"name":"team","owner":{{"name":"Owner"}},"plugins":[{}]}}"#, list.join(",")));
    m.commit("ref");
    m.tag("v1.1.0");
    let cfg = merged(&fx, &mp("team", &m.src(), "v1.1.0", None, &["demo", "ext"]), None);
    let r = sync(&fx, &cfg);
    assert!(failure(&r, "team:ext").starts_with("git failed: "), "{r:?}");
    assert!(r.lines.iter().any(|l| l == "plugins: partial"), "{r:?}");
    assert_eq!(ext_entry(&p).unwrap().origin, before.origin);
    let d = delivered_in(&p, &selection(&cfg, None), None, far()).unwrap();
    assert!(d.plugins.iter().any(|x| x.id == id("team:ext")), "{:?}", d.lines);
}

// ---- the selection and the source cache (item 9) ----

#[cfg(unix)]
#[test]
fn external_not_selected_gets_no_git_call() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    let (tracer, log) = pwd_tracer(&fx);
    let opts = SyncOpts { git_program: Some(tracer), ..gh_opts(&fx) };
    let p = paths(&fx);
    let r = sync_with(&cfg_on(&fx, &m, &["demo"]), &p, WIDE_TOTAL, &opts);
    assert!(r.failures.is_empty() && r.lines.is_empty(), "{r:?}");
    let trace = std::fs::read_to_string(&log).unwrap();
    assert!(!trace.is_empty());
    assert!(!trace.lines().any(|l| l.contains("team.src") || l.contains("github.com")), "{trace}");
    assert!(!p.marketplaces_dir.join("team.src").exists());
}

#[test]
fn external_source_cache_goes_when_the_marketplace_leaves_the_config() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    assert!(sync(&fx, &cfg_on(&fx, &m, &["ext"])).failures.is_empty());
    let p = paths(&fx);
    assert!(p.marketplaces_dir.join("team.src/ext").is_dir());
    sync(&fx, &merged(&fx, "", None));
    assert!(!p.marketplaces_dir.join("team.src").exists());
    assert!(!p.marketplaces_dir.join("team").exists());
    assert!(ext_entry(&p).is_none());
}

// ---- the manifest (PS-C5) ----

#[test]
fn external_origin_is_optional_in_the_manifest() {
    #[derive(serde::Deserialize, Debug)]
    #[allow(dead_code)]
    struct Today {
        marketplace: String,
        plugin: String,
        version: String,
        commit: String,
        digest: Option<String>,
        files: std::collections::BTreeMap<String, serde_json::Value>,
    }
    let plain = StoredEntry { marketplace: "team".into(), plugin: "demo".into(), version: "1.0.0".into(), ..Default::default() };
    let v = serde_json::to_value(&plain).unwrap();
    assert!(v.get("origin").is_none(), "{v}");
    let back: StoredEntry = serde_json::from_value(v).unwrap();
    assert_eq!(back, plain);
    let o = Origin { repo: "o/ext".into(), path: None, git_ref: None, sha: None, commit: "c".repeat(40) };
    let ext = StoredEntry { origin: Some(o), ..plain.clone() };
    let text = serde_json::to_string(&ext).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut keys: Vec<&str> = v["origin"].as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(keys, ["commit", "repo"]);
    let today: Today = serde_json::from_str(&text).unwrap();
    assert_eq!((today.plugin.as_str(), today.version.as_str()), ("demo", "1.0.0"));
    assert_eq!(serde_json::from_str::<StoredEntry>(&text).unwrap(), ext);
    let full = Origin { repo: "o/ext".into(), path: None, git_ref: Some("main".into()), sha: Some("a".repeat(40)), commit: "a".repeat(40) };
    let v = serde_json::to_value(&full).unwrap();
    assert_eq!(v["ref"], "main");
    assert_eq!(serde_json::from_value::<Origin>(v).unwrap(), full);
}

// ---- review round 1 ----

// M1: a moved head that fails the check gives no change and no pin; it is a failure, and nothing prints a raw ESC.
#[test]
fn external_update_with_a_head_that_fails_the_check_is_a_failure() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    assert!(sync(&fx, &cfg_on(&fx, &m, &["ext"])).failures.is_empty());
    let p = paths(&fx);
    let before = ext_entry(&p).unwrap();
    src.write(".claude-plugin/plugin.json", r#"{"name":"ext","version":"1.0.1\u001b[2K","description":"Demo plugin"}"#);
    src.commit("bad version");
    let rep = update(&fx, &gh_opts(&fx));
    assert!(rep.changes.is_empty() && rep.sync.is_none(), "{rep:?}");
    assert_eq!(rep.failures.len(), 1, "{rep:?}");
    assert_eq!(rep.failures[0].0, "team:ext");
    assert!(rep.failures[0].1.starts_with("check failed: bad-version .claude-plugin/plugin.json"), "{rep:?}");
    let text = format!("{:?}{:?}", rep.failures.iter().map(|f| &f.1).collect::<Vec<_>>(), rep.lines);
    assert!(!rep.failures[0].1.contains('\u{1b}') && !rep.lines.iter().any(|l| l.contains('\u{1b}')), "{text}");
    assert_eq!(ext_entry(&p).unwrap(), before);
}

// M2: a ref check that git does not finish with exit 0 or 1 is not a refusal: a failure, and the copy stays.
#[cfg(unix)]
#[test]
fn external_ref_that_cannot_be_checked_keeps_the_store_copy_and_record() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext(r#","ref":"main""#)]);
    assert!(sync(&fx, &cfg_on(&fx, &m, &["demo", "ext"])).failures.is_empty());
    let p = paths(&fx);
    let before = ext_entry(&p).unwrap();
    let real = which::which("git").expect("git on PATH");
    let stub = fx.write(
        "bin/ref-git",
        format!("#!/bin/sh\ncase \" $* \" in *\" check-ref-format refs/tags/main \"*) exit 3;; esac\nexec '{}' \"$@\"\n", real.display()),
    );
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    let opts = SyncOpts { git_program: Some(stub), ..gh_opts(&fx) };
    // `more` is selected now, so the skip of an unchanged marketplace does not apply.
    let r = sync_with(&cfg_on(&fx, &m, &["demo", "ext", "more"]), &p, WIDE_TOTAL, &opts);
    assert_eq!(failure(&r, "team:ext"), "the ref could not be checked (git failed: exit status: 3)");
    assert!(r.lines.iter().any(|l| l == "plugins: partial"), "{r:?}");
    assert!(!r.lines.iter().any(|l| l.contains("skipped")), "{r:?}");
    assert!(r.synced.contains(&id("team:more")), "{r:?}");
    assert_eq!(ext_entry(&p).unwrap(), before);
}

// L1: an entry fault of a selected external plugin keeps its earlier copy and record.
#[test]
fn external_entry_fault_keeps_the_store_copy_and_record() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    assert!(sync(&fx, &cfg_on(&fx, &m, &["demo", "ext"])).failures.is_empty());
    let p = paths(&fx);
    let before = ext_entry(&p).unwrap();
    let list = [
        r#"{"name":"demo","source":"./plugins/demo","description":"Demo","version":"1.0.0"}"#,
        r#"{"name":"more","source":"./plugins/more","description":"More","version":"1.0.0"}"#,
        r#"{"name":"ext","source":{"source":"github","repo":"o/ext"},"description":""}"#,
    ];
    m.write(MJ, format!(r#"{{"name":"team","owner":{{"name":"Owner"}},"plugins":[{}]}}"#, list.join(",")));
    m.commit("bad description");
    m.tag("v1.1.0");
    let r = sync(&fx, &merged(&fx, &mp("team", &m.src(), "v1.1.0", None, &["demo", "ext"]), None));
    assert!(failure(&r, "team:ext").starts_with("check failed: bad-description"), "{r:?}");
    assert!(r.lines.iter().any(|l| l == "plugins: partial"), "{r:?}");
    assert_eq!(ext_entry(&p).unwrap(), before);
}

// L2: a relative plugin that fails to stage does not discard a staged external plugin.
#[test]
fn external_stages_when_a_relative_plugin_fails_to_stage() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    let p = paths(&fx);
    // A plain file where the store folder of `team/demo` must go.
    std::fs::create_dir_all(p.plugin_store.join("team")).unwrap();
    std::fs::write(p.plugin_store.join("team/demo"), "x").unwrap();
    let r = sync(&fx, &cfg_on(&fx, &m, &["demo", "ext"]));
    assert!(failure(&r, "team:demo").starts_with("check failed: malformed"), "{r:?}");
    assert!(!r.failures.iter().any(|(s, _)| s == "team"), "{r:?}");
    assert_eq!(r.synced, [id("team:ext")]);
    assert!(ext_entry(&p).is_some());
}

// ---- `zygo plugins enable` (PS-G1) ----

#[test]
fn external_enable_syncs_one_plugin_and_lists_its_external_files() {
    let fx = Fx::new();
    source_repo(&fx, "ext", "ext", "1.0.0");
    let m = market_with(&fx, &[ext("")]);
    let p = paths(&fx);
    let r = sync_one_with(&cfg_on(&fx, &m, &[]), &p, WIDE_TOTAL, &gh_opts(&fx), &id("team:ext"));
    assert!(r.failures.is_empty(), "{r:?}");
    assert_eq!(r.synced, [id("team:ext")]);
    let shown = store::inspect(&p.plugin_store, &ext_entry(&p).unwrap()).unwrap().render();
    assert!(shown.contains("  code external-file skills/hello/SKILL.md: "), "{shown}");
}

// PS§13 item 24: the built-in marketplace and the source of `act101:structured-dialog` from GitHub (network). The
// paths and the global git config are of the test, never of the user. Run it only by name.
#[test]
#[ignore = "network: clones github.com/act101-ai/act101 and github.com/act101-ai/structured-dialog"]
fn live_structured_dialog_is_stored() {
    let fx = Fx::new();
    let p = paths(&fx);
    fx.write("home/config.toml", "[plugins]\nenable = [\"act101:structured-dialog\"]\n");
    let cfg = zygo_config::load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap();
    let o = SyncOpts { per_marketplace: std::time::Duration::from_secs(60), ..opts(&fx) };
    let r = sync_with(&cfg, &p, std::time::Duration::from_secs(120), &o);
    let e = store::read_manifest(&p.plugin_store)
        .unwrap()
        .and_then(|m| m.plugins.into_iter().find(|e| e.marketplace == "act101" && e.plugin == "structured-dialog"))
        .unwrap_or_else(|| panic!("{r:?}"));
    assert!(e.files.contains_key("output-styles/structured-dialog.md"), "{:?}", e.files.keys());
    assert_eq!(e.origin.map(|o| o.repo).as_deref(), Some("act101-ai/structured-dialog"));
}

#[test]
fn clone_url_refuses_dot_segments_in_a_github_source() {
    for s in ["github:o/..", "github:../r", "github:./r", "github:o/.", "github:./.", "github:../.."] {
        assert!(zygo_plugins::sync::clone_url(s).is_err(), "{s:?}");
    }
    assert_eq!(zygo_plugins::sync::clone_url("github:o/r.x").unwrap(), "https://github.com/o/r.x.git");
}

#[test]
fn compatible_external_sync_updates_without_marketplace_commit_change() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    src.tag("v1.0.0");
    let m = market_with(&fx, &[r#"{"name":"ext","version":"1.0.0","source":{"source":"github","repo":"o/ext","ref":"v1.0.0"}}"#.to_string()]);
    let m_commit = git(&m.dir, &["rev-parse", "v1.0.0^{commit}"]);
    let cfg = cfg_on(&fx, &m, &["demo", "ext"]);
    let p = paths(&fx);
    let r = sync(&fx, &cfg);
    assert!(r.failures.is_empty(), "{r:?}");
    assert_eq!(ext_entry(&p).unwrap().version, "1.0.0");

    // Publish compatible v1.1.0 and incompatible v2.0.0 in the external repo WITHOUT touching the marketplace.
    plugin_files(&src, "", "ext", "1.1.0");
    src.write("skills/hello/SKILL.md", "---\nname: hello\ndescription: Says hello\n---\nExternal 1.1.0.\n");
    let c110 = src.commit("v1.1.0");
    src.tag("v1.1.0");
    plugin_files(&src, "", "ext", "2.0.0");
    src.commit("v2.0.0");
    src.tag("v2.0.0");

    let r2 = sync(&fx, &cfg);
    assert!(r2.failures.is_empty(), "{r2:?}");
    let e = ext_entry(&p).unwrap();
    assert_eq!(e.version, "1.1.0");
    assert_eq!(e.commit, m_commit);
    assert_eq!(e.origin.unwrap().commit, c110);
}

#[test]
fn compatible_external_sync_blocks_major_bump_and_keeps_prior_copy() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let c100 = git(&src.dir, &["rev-parse", "HEAD"]);
    src.tag("v1.0.0");
    let m = market_with(&fx, &[r#"{"name":"ext","version":"1.0.0","source":{"source":"github","repo":"o/ext","ref":"v1.0.0"}}"#.to_string()]);
    let p = paths(&fx);
    assert!(sync(&fx, &cfg_on(&fx, &m, &["demo", "ext"])).failures.is_empty());
    assert_eq!(ext_entry(&p).unwrap().version, "1.0.0");

    // Marketplace updates to ask for major 2 (v2.0.0) without explicit policy change.
    plugin_files(&src, "", "ext", "2.0.0");
    src.commit("v2.0.0");
    src.tag("v2.0.0");
    m.write(
        MJ,
        r#"{"name":"team","owner":{"name":"Owner"},"plugins":[{"name":"demo","source":"./plugins/demo","description":"Demo","version":"1.0.0"},{"name":"ext","version":"2.0.0","source":{"source":"github","repo":"o/ext","ref":"v2.0.0"}}]}"#,
    );
    m.commit("bump ext major");
    m.tag("v1.1.0");

    let cfg2 = merged(&fx, &mp("team", &m.src(), "v1.1.0", None, &["demo", "ext"]), None);
    let r2 = sync(&fx, &cfg2);
    assert!(r2.failures.iter().any(|(s, w)| s == "team:ext" && w.contains("major")), "{r2:?}");
    let e = ext_entry(&p).unwrap();
    assert_eq!(e.version, "1.0.0");
    assert_eq!(e.origin.unwrap().commit, c100);
}

#[test]
fn compatible_external_fetch_failure_retains_eligible_verified_copy() {
    let fx = Fx::new();
    let src = source_repo(&fx, "ext", "ext", "1.0.0");
    let c100 = git(&src.dir, &["rev-parse", "HEAD"]);
    src.tag("v1.0.0");
    let m = market_with(&fx, &[r#"{"name":"ext","version":"1.0.0","source":{"source":"github","repo":"o/ext","ref":"v1.0.0"}}"#.to_string()]);
    let cfg = cfg_on(&fx, &m, &["demo", "ext"]);
    let p = paths(&fx);
    assert!(sync(&fx, &cfg).failures.is_empty());
    std::fs::remove_dir_all(&src.dir).unwrap();

    let r2 = sync(&fx, &cfg);
    assert!(r2.failures.is_empty(), "{r2:?}");
    let e = ext_entry(&p).unwrap();
    assert_eq!(e.version, "1.0.0");
    assert_eq!(e.origin.as_ref().unwrap().commit, c100);
    assert!(store::verify(&p.plugin_store, &e));
}
