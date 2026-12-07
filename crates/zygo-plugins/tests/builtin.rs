//! The built-in act101 marketplace pin and its compiled-in digests (spec §15.7, §15.9). No environment mutation, no network, no sleeps.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use common::*;
use serde_json::{json, Value};
use zygo_config::LoadContext;
#[cfg(unix)]
use zygo_config::{load_with_builtin, Merged};
#[cfg(unix)]
use zygo_core::paths::Paths;
#[cfg(unix)]
use zygo_core::Agent;
use zygo_plugins::approve::PreApproval;
use zygo_plugins::builtin::{approved, approved_from, approved_from_pin, render_approved, write_fixture};
use zygo_plugins::check::check_dir;
use zygo_plugins::select::{selection, PluginId};
#[cfg(unix)]
use zygo_plugins::sync::sync_with;

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn code(name: &'static str) -> PluginSpec {
    PluginSpec::new(name).file("scripts/run.sh", "echo one\n")
}

fn head(r: &str, c: &str) -> String {
    format!("# Written by pin_digests. Do not edit.\nref = \"{r}\"\ncommit = \"{c}\"\n")
}

fn block(p: &str, d: &str) -> String {
    format!("\n[[approval]]\nmarketplace = \"act101\"\nplugin = \"{p}\"\ndigest = \"{d}\"\n")
}

fn digest_of(root: &Path, name: &str) -> String {
    check_dir(root).plugins.into_iter().find(|p| p.name == name).unwrap().digest.clone().unwrap()
}

fn json_of(p: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// `git add -A`, then a commit by `name <email>` (committer `committer` when `Some`), with no developer git config.
fn commit_as(dir: &Path, name: &str, email: &str, committer: Option<(&str, &str)>) {
    git(dir, &["add", "-A"]);
    let mut c = std::process::Command::new("git");
    c.current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", NULL)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .arg("-c")
        .arg(format!("user.name={name}"))
        .arg("-c")
        .arg(format!("user.email={email}"))
        .args(["-c", "commit.gpgsign=false", "commit", "-q", "-m", "id"]);
    if let Some((n, e)) = committer {
        c.env("GIT_COMMITTER_NAME", n).env("GIT_COMMITTER_EMAIL", e);
    }
    let out = c.output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

// ---- Task 1: approved_from, render_approved, write_fixture ----

#[test]
fn render_approved_writes_one_block_per_plugin_with_code() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[code("act-lite"), code("other")]);
    let c = "a".repeat(40);
    assert_eq!(
        render_approved(&r.dir, "v1.0.0", &c, &names(&["other", "act-lite"])).unwrap(),
        head("v1.0.0", &c) + &block("other", &digest_of(&r.dir, "other")) + &block("act-lite", &digest_of(&r.dir, "act-lite"))
    );
}

#[test]
fn render_approved_skips_a_plugin_without_code() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[PluginSpec::new("act-lite")]);
    let c = "b".repeat(40);
    assert_eq!(render_approved(&r.dir, "v1.0.0", &c, &names(&["act-lite"])).unwrap(), head("v1.0.0", &c));
}

#[test]
fn render_approved_refuses_a_missing_plugin() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[code("other")]);
    let e = render_approved(&r.dir, "v1.0.0", &"a".repeat(40), &names(&["act-lite"])).unwrap_err();
    assert_eq!(e.to_string(), "act-lite is not in the marketplace");
}

#[test]
fn render_approved_refuses_a_plugin_that_fails_the_check() {
    let fx = Fx::new();
    let r = Repo::new(&fx, "m");
    market_json(&r, &[("act-lite", "1.0.0")]);
    plugin_files(&r, "plugins/act-lite", "act-lite", "1.0.0");
    r.write("plugins/act-lite/scripts/run.sh", "echo one\n");
    r.write("plugins/act-lite/skills/hello/big.txt", vec![b'a'; 1_048_577]);
    r.commit("first");
    let e = render_approved(&r.dir, "v1.0.0", &"a".repeat(40), &names(&["act-lite"])).unwrap_err();
    assert_eq!(e.to_string(), "act-lite: check failed: file-too-large skills/hello/big.txt (1048577 bytes, limit 1048576)");
}

#[cfg(unix)]
#[test]
fn fixture_disk_modes_give_the_digest_sync_stores() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    // `skills/hello/tool` (no extension, not under `scripts/` or `bin/`) is code only through its exec bit (check.rs D4).
    let r = build_market(&fx, "m", &[code("act-lite").file("skills/hello/tool", "echo two\n").exec("skills/hello/tool")]);
    let sha = git(&r.dir, &["rev-parse", "v1.0.0^{commit}"]);
    let out = fx.path("out");
    write_fixture(&r.dir, &out, &names(&["act-lite"])).unwrap();
    let run = out.join("plugins/act-lite/skills/hello/tool");
    assert!(std::fs::metadata(&run).unwrap().permissions().mode() & 0o111 != 0);
    let p = paths(&fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, "").unwrap();
    let cfg = load_with_builtin(
        &LoadContext { paths: p.clone(), repo: None, team: None },
        mp("act101", &r.src(), "v1.0.0", None, &["act-lite"]).parse().unwrap(),
    )
    .unwrap();
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    let d = |root: &Path| approved_from(&render_approved(root, "v1.0.0", &sha, &names(&["act-lite"])).unwrap()).unwrap()[0].digest.clone();
    assert_eq!(d(&out), digest(&p, "act101", "act-lite"));
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_ne!(d(&out), digest(&p, "act101", "act-lite"));
}

#[test]
fn approved_from_reads_the_rendered_text() {
    let text = head("v1", &"c".repeat(40)) + &block("x", &"1".repeat(64)) + &block("y", &"2".repeat(64));
    assert_eq!(
        approved_from(&text).unwrap(),
        vec![
            PreApproval { marketplace: "act101".into(), plugin: "x".into(), digest: "1".repeat(64) },
            PreApproval { marketplace: "act101".into(), plugin: "y".into(), digest: "2".repeat(64) },
        ]
    );
}

#[test]
fn approved_from_a_file_without_approvals_is_empty() {
    assert!(approved_from(&head("", "")).unwrap().is_empty());
    assert!(approved_from("").unwrap().is_empty());
}

#[test]
fn write_fixture_keeps_only_the_named_plugins() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[code("act-lite"), code("other")]);
    r.write("README.md", "r\n");
    r.write("install.sh", "echo i\n");
    r.commit("more");
    let out = fx.path("out");
    write_fixture(&r.dir, &out, &names(&["act-lite"])).unwrap();
    assert_eq!(
        tree(&out),
        BTreeSet::from(
            [
                ".claude-plugin/marketplace.json",
                "plugins/act-lite/.claude-plugin/plugin.json",
                "plugins/act-lite/scripts/run.sh",
                "plugins/act-lite/skills/hello/SKILL.md"
            ]
            .map(String::from)
        )
    );
    let m = json_of(&out.join(".claude-plugin/marketplace.json"));
    let listed: Vec<&str> = m["plugins"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(listed, ["act-lite"]);
    assert_eq!(digest_of(&out, "act-lite"), digest_of(&r.dir, "act-lite"));
}

#[test]
fn write_fixture_neutralizes_every_person_field() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[code("act-lite").file(".claude-plugin/plugin.json",
        r#"{"name":"act-lite","version":"1.0.0","description":"Demo plugin","license":"MIT","author":{"name":"Author Two","email":"two@example.invalid"},"authors":[{"name":"Author Two"},"Maint Three"],"maintainers":["Maint Three"],"contributors":[{"name":"Helper Four","url":"https://example.invalid/h"}]}"#)]);
    r.write(".claude-plugin/marketplace.json",
        r#"{"name":"team","owner":{"name":"Owner","url":"https://example.invalid/o"},"plugins":[{"name":"act-lite","source":"./plugins/act-lite","description":"Demo","version":"1.0.0","author":{"name":"Author Two","url":"https://example.invalid/a"}}]}"#);
    r.commit("names");
    let out = fx.path("out");
    write_fixture(&r.dir, &out, &names(&["act-lite"])).unwrap();
    let m = json_of(&out.join(".claude-plugin/marketplace.json"));
    assert_eq!(m["owner"], json!({"name": "act101", "url": "act101"}));
    assert_eq!(m["plugins"][0]["author"], json!({"name": "act101", "url": "act101"}));
    assert_eq!(m["plugins"][0]["description"], "Demo");
    let p = json_of(&out.join("plugins/act-lite/.claude-plugin/plugin.json"));
    assert_eq!(p["author"], json!({"name": "act101", "email": "act101"}));
    assert_eq!(p["authors"], json!([{"name": "act101"}, "act101"]));
    assert_eq!(p["maintainers"], json!(["act101"]));
    assert_eq!(p["contributors"], json!([{"name": "act101", "url": "act101"}]));
    assert_eq!(p["license"], "MIT");
    assert_eq!(digest_of(&out, "act-lite"), digest_of(&r.dir, "act-lite"));
}

#[test]
fn write_fixture_stops_when_a_rewrite_changes_a_digest() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[code("act-lite").file("scripts/meta.json", "{\"author\": {\"name\": \"x\"}}\n")]);
    let e = write_fixture(&r.dir, &fx.path("out"), &names(&["act-lite"])).unwrap_err();
    assert_eq!(e.to_string(), "act-lite: digest changed by the fixture rewrite");
}

#[test]
fn write_fixture_refuses_a_history_name_in_a_kept_file() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[code("act-lite")]);
    r.write("plugins/act-lite/skills/hello/SKILL.md", "---\nname: hello\ndescription: Says hello\n---\nWritten by probe author.\n");
    commit_as(&r.dir, "Probe Author", "probe@example.invalid", None);
    let e = write_fixture(&r.dir, &fx.path("out"), &names(&["act-lite"])).unwrap_err().to_string();
    assert_eq!(e, "plugins/act-lite/skills/hello/SKILL.md: holds a name or e-mail of the source checkout");
    assert!(!e.to_lowercase().contains("probe"));
}

#[test]
fn write_fixture_skips_the_github_web_committer() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[code("act-lite")]);
    r.write("plugins/act-lite/skills/hello/SKILL.md", "---\nname: hello\ndescription: Says hello\n---\nSee https://github.com/example.\n");
    commit_as(&r.dir, "Probe Author", "probe@example.invalid", Some(("GitHub", "noreply@github.com")));
    write_fixture(&r.dir, &fx.path("out"), &names(&["act-lite"])).unwrap();
}

const SKILL: &str = "plugins/act-lite/skills/hello/SKILL.md";

/// `write_fixture` of a market with `act-lite` and `files`, committed by `name <email>`.
fn fixture_by(fx: &Fx, name: &str, email: &str, files: &[(&str, &str)]) -> anyhow::Result<()> {
    let r = build_market(fx, "m", &[code("act-lite")]);
    for (p, t) in files {
        r.write(p, t);
    }
    commit_as(&r.dir, name, email, None);
    write_fixture(&r.dir, &fx.path("out"), &names(&["act-lite"]))
}

/// `res` is the name-scan refusal for `path`, and its text holds no `part` of the name.
fn refused(res: anyhow::Result<()>, path: &str, part: &str) {
    let e = res.unwrap_err().to_string();
    assert_eq!(e, format!("{path}: holds a name or e-mail of the source checkout"));
    assert!(!e.to_lowercase().contains(part), "{e}");
}

#[test]
fn write_fixture_refuses_a_first_name_alone() {
    let fx = Fx::new();
    refused(
        fixture_by(&fx, "Probe Author", "probe@example.invalid", &[(SKILL, "---\nname: hello\ndescription: Says hello\n---\nThanks, Probe!\n")]),
        SKILL,
        "probe",
    );
}

#[test]
fn write_fixture_refuses_a_name_with_other_whitespace() {
    let fx = Fx::new();
    refused(
        fixture_by(&fx, "Jo Li", "jo@example.invalid", &[(SKILL, "---\nname: hello\ndescription: Says hello\n---\nThanks to JO  \n LI.\n")]),
        SKILL,
        "jo",
    );
    let fx = Fx::new();
    refused(
        fixture_by(&fx, "Jo  Li", "jo@example.invalid", &[(SKILL, "---\nname: hello\ndescription: Says hello\n---\nThanks to jo li.\n")]),
        SKILL,
        "jo",
    );
}

#[test]
fn write_fixture_refuses_a_name_as_a_json_key() {
    let fx = Fx::new();
    refused(
        fixture_by(&fx, "Probe Author", "probe@example.invalid", &[("plugins/act-lite/notes.json", "{\"thanks\": {\"Probe Author\": true}}\n")]),
        "plugins/act-lite/notes.json",
        "probe",
    );
}

#[test]
fn write_fixture_refuses_a_name_in_markdown_front_matter() {
    let fx = Fx::new();
    refused(
        fixture_by(
            &fx,
            "Probe Author",
            "probe@example.invalid",
            &[(SKILL, "---\nname: hello\ndescription: Says hello\ncredit: PROBE\n---\nSay hello.\n")],
        ),
        SKILL,
        "probe",
    );
}

#[test]
fn write_fixture_matches_name_words_at_word_boundaries_only() {
    let fx = Fx::new();
    fixture_by(
        &fx,
        "Probe Author",
        "probe@example.invalid",
        &[(SKILL, "---\nname: hello\ndescription: Says hello\n---\nReprobe the authored probes.\n")],
    )
    .unwrap();
}

/// `res` is the name-scan refusal for a file or directory name under `at`, and its text holds no `part`.
fn refused_at(res: anyhow::Result<()>, at: &str, part: &str) {
    let e = res.unwrap_err().to_string();
    assert_eq!(e, format!("{at}: a file or directory name holds a name or e-mail of the source checkout"));
    assert!(!e.to_lowercase().contains(part), "{e}");
}

#[test]
fn write_fixture_refuses_a_name_word_in_a_path() {
    let fx = Fx::new();
    refused_at(
        fixture_by(&fx, "Probe Author", "probe@example.invalid", &[("plugins/act-lite/docs/probe.md", "Notes.\n")]),
        "plugins/act-lite/docs",
        "probe",
    );
    let fx = Fx::new();
    refused_at(
        fixture_by(&fx, "Probe Author", "probe@example.invalid", &[("plugins/act-lite/probe/notes.md", "Notes.\n")]),
        "plugins/act-lite",
        "probe",
    );
}

#[test]
fn write_fixture_refuses_a_camel_case_name() {
    for text in ["probeAuthor", "ProbeAuthor", "byProbeTeam"] {
        let fx = Fx::new();
        refused(
            fixture_by(
                &fx,
                "Probe Author",
                "probe@example.invalid",
                &[(SKILL, &format!("---\nname: hello\ndescription: Says hello\n---\nSee {text}.\n"))],
            ),
            SKILL,
            "probe",
        );
    }
}

#[test]
fn write_fixture_refuses_a_github_handle() {
    let fx = Fx::new();
    refused(
        fixture_by(
            &fx,
            "Probe Author",
            "12345+phandle@users.noreply.github.com",
            &[(SKILL, "---\nname: hello\ndescription: Says hello\n---\nThanks @phandle.\n")],
        ),
        SKILL,
        "phandle",
    );
}

#[test]
fn write_fixture_refuses_a_part_of_a_hyphenated_name() {
    let fx = Fx::new();
    refused(
        fixture_by(&fx, "Anne-Probe", "anne@example.invalid", &[(SKILL, "---\nname: hello\ndescription: Says hello\n---\nThanks, Anne.\n")]),
        SKILL,
        "anne",
    );
}

#[test]
fn write_fixture_skips_service_accounts() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[code("act-lite")]);
    r.write(SKILL, "---\nname: hello\ndescription: Says hello\n---\nCut a release: act-release-bot and helper[bot] help.\n");
    commit_as(&r.dir, "act-release-bot", "release@example.invalid", Some(("helper[bot]", "helper@example.invalid")));
    write_fixture(&r.dir, &fx.path("out"), &names(&["act-lite"])).unwrap();
}

#[test] // PH§6.10 step 2: the release's marketplace commit is by the release account; it is no person
fn write_fixture_skips_the_release_account() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[code("act-lite")]);
    r.write(SKILL, "---\nname: hello\ndescription: Says hello\n---\nCut a release of zygo.\n");
    commit_as(&r.dir, "zygo-release", "zygo-release@users.noreply.github.com", None);
    write_fixture(&r.dir, &fx.path("out"), &names(&["act-lite"])).unwrap();
}

#[test] // the release account of the scan is the one scripts/publish-marketplace.sh commits the marketplace with
fn the_release_account_is_the_identity_of_the_release_commit() {
    let sh = std::fs::read_to_string(repo_root().join("scripts/publish-marketplace.sh")).unwrap();
    assert!(
        sh.contains("-c user.name=zygo-release -c user.email=zygo-release@users.noreply.github.com"),
        "publish-marketplace.sh commits with another identity"
    );
}

#[test] // PH§6.10, D23: a first-party plugin names its project as author; the project name is in its folder name too
fn write_fixture_keeps_an_author_that_is_a_part_of_a_kept_plugin_name() {
    let fx = Fx::new();
    let r = build_market(
        &fx,
        "m",
        &[code("zygo-hud").file(
            ".claude-plugin/plugin.json",
            r#"{"name":"zygo-hud","version":"1.0.0","description":"The zygo status line.","author":{"name":"zygo"},"license":"MIT"}"#,
        )],
    );
    r.write(".claude-plugin/marketplace.json",
        r#"{"name":"team","owner":{"name":"act101"},"plugins":[{"name":"zygo-hud","source":"./plugins/zygo-hud","description":"The zygo status line.","version":"1.0.0"}]}"#);
    r.commit("zygo");
    let out = fx.path("out");
    write_fixture(&r.dir, &out, &names(&["zygo-hud"])).unwrap();
    assert_eq!(json_of(&out.join("plugins/zygo-hud/.claude-plugin/plugin.json"))["author"], json!({"name": "act101"}));
    assert_eq!(digest_of(&out, "zygo-hud"), digest_of(&r.dir, "zygo-hud"));
}

#[test] // the project-name rule leaves the other parts of a person name scanned
fn write_fixture_refuses_a_person_name_beside_a_plugin_name_part() {
    let fx = Fx::new();
    refused(
        fixture_by(&fx, "Lite Probe", "probe@example.invalid", &[(SKILL, "---\nname: hello\ndescription: Says hello\n---\nThanks, probe.\n")]),
        SKILL,
        "probe",
    );
}

#[test]
fn write_fixture_matches_unicode_case_and_non_utf8_text() {
    let fx = Fx::new();
    refused(
        fixture_by(&fx, "Zoë Probe", "zoe@example.invalid", &[(SKILL, "---\nname: hello\ndescription: Says hello\n---\nZOË wrote this.\n")]),
        SKILL,
        "zoë",
    );
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[code("act-lite")]);
    r.write("plugins/act-lite/notes.txt", b"\xff\xfe thanks probe \xff\n");
    commit_as(&r.dir, "Probe Author", "probe@example.invalid", None);
    refused(write_fixture(&r.dir, &fx.path("out"), &names(&["act-lite"])), "plugins/act-lite/notes.txt", "probe");
}

// ---- Task 2: the pin and the act-lite copy (MK§6.5) ----

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The act-lite copy of the zygo marketplace source (MK-1).
fn act_lite_src() -> PathBuf {
    repo_root().join("marketplace/plugins/act-lite")
}

fn pinned() -> zygo_config::Marketplace {
    zygo_config::builtin::defaults().marketplaces.remove(0)
}

#[test]
fn data_file_names_the_zygo_marketplace_and_holds_no_commit() {
    assert_eq!(zygo_config::builtin::defaults().marketplaces.len(), 1);
    let m = pinned();
    assert_eq!((m.name.as_str(), m.source.as_str()), ("zygo", "github:act101-ai/zygo-marketplace"));
    assert_eq!(m.default_on, ["zygo", "act-lite", "zygo-compact", "zygo-hud", "zygo-shaping", "zygo-mail", "zygo-workspace", "zygo-work"]);
    assert_eq!(m.git_ref, format!("v{}", env!("CARGO_PKG_VERSION")));
    let data = std::fs::read_to_string(repo_root().join("crates/zygo-config/data/marketplace.toml")).unwrap();
    let t: toml::Table = data.parse().unwrap();
    let e = t["marketplace"][0].as_table().unwrap();
    assert!(!e.contains_key("ref") && !e.contains_key("commit"), "{e:?}");
}

#[test]
fn the_old_pin_data_is_gone() {
    for p in ["crates/zygo-plugins/data/act101-approved.toml", "fixtures/act101-marketplace", "scripts/pin-builtin-marketplace.sh"] {
        assert!(!repo_root().join(p).exists(), "{p}");
    }
}

fn pin_of(plugins: &[(&str, &str)]) -> zygo_config::marketplace_pin::Pin {
    zygo_config::marketplace_pin::Pin {
        git_ref: "v1.0.0".into(),
        commit: "ab".repeat(20),
        approvals: plugins.iter().map(|(p, d)| (p.to_string(), d.to_string())).collect(),
    }
}

#[test]
fn approved_is_the_compiled_in_pin_as_zygo_rows() {
    // The test build has the pin file of `ZYGO_MARKETPLACE_PIN`, or none.
    let want: Vec<PreApproval> = zygo_config::marketplace_pin::builtin()
        .map(|p| p.approvals.iter().map(|(n, d)| PreApproval { marketplace: "zygo".into(), plugin: n.clone(), digest: d.clone() }).collect())
        .unwrap_or_default();
    assert_eq!(approved(), want);
    assert!(approved().iter().all(|a| a.marketplace == "zygo"));
}

#[test]
fn approved_from_pin_maps_each_block_to_a_zygo_row() {
    let p = pin_of(&[("act-lite", &"11".repeat(32)), ("zygo-hud", &"22".repeat(32))]);
    assert_eq!(
        approved_from_pin(&p),
        [
            PreApproval { marketplace: "zygo".into(), plugin: "act-lite".into(), digest: "11".repeat(32) },
            PreApproval { marketplace: "zygo".into(), plugin: "zygo-hud".into(), digest: "22".repeat(32) },
        ]
    );
}

#[test]
fn act_lite_copy_passes_the_check_with_code() {
    let fx = Fx::new();
    let repo = act_lite_repo(&fx, "tree");
    let r = check_dir(&repo.dir);
    assert!(r.violations.is_empty(), "{:?}", r.violations);
    let p = r.plugins.iter().find(|p| p.name == "act-lite").unwrap();
    assert!(p.ok(), "{:?}", p.violations);
    assert!(p.digest.is_some());
}

#[test]
fn act_lite_language_list_is_for_the_vendored_version() {
    let langs = json_of(&repo_root().join("fixtures/act-lite/languages.json"));
    let compiled = langs["act_lite"].as_str().unwrap().trim_start_matches('v').to_string();
    let plugin = json_of(&act_lite_src().join(".claude-plugin/plugin.json"));
    assert_eq!(compiled, plugin["version"].as_str().unwrap());
    let pin = std::fs::read_to_string(repo_root().join("marketplace/act-lite.pin")).unwrap();
    assert!(pin.contains(&format!("tag = \"v{compiled}\"")), "{pin}");
}

/// A marketplace repository `name` of the zygo form: the act-lite copy at `plugins/act-lite`, listed in the manifest.
/// Not committed yet.
fn act_lite_tree(repo: &Repo) {
    copy_tree(&act_lite_src(), &repo.dir.join("plugins/act-lite"));
    let version = json_of(&act_lite_src().join(".claude-plugin/plugin.json"))["version"].clone();
    let m = json!({
        "name": "zygo",
        "owner": {"name": "act101"},
        "plugins": [{"name": "act-lite", "source": "./plugins/act-lite", "description": "act-lite", "version": version}]
    });
    repo.write(".claude-plugin/marketplace.json", serde_json::to_string_pretty(&m).unwrap());
}

fn act_lite_repo(fx: &Fx, name: &str) -> Repo {
    let repo = Repo::new(fx, name);
    act_lite_tree(&repo);
    repo.commit("tree");
    repo
}

// ---- Task 4: selection carries the built-in digests ----

fn id(s: &str) -> PluginId {
    s.parse().unwrap()
}

/// A `PATH` directory that holds `act-lite`, the `.mcp.json` command of act-lite.
#[cfg(unix)]
fn bin(fx: &Fx) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let f = fx.write("bin/act-lite", "#!/bin/sh\nexit 0\n");
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    fx.path("bin")
}

/// A `PATH` directory that holds `act` and `act-lite`, the `.mcp.json` commands of act101 and act-lite.
#[cfg(unix)]
fn nav_bin(fx: &Fx) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    for p in ["act", "act-lite"] {
        let f = fx.write(&format!("nav-bin/{p}"), "#!/bin/sh\nexit 0\n");
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    fx.path("nav-bin")
}

/// Writes `user` to the user config and loads it with the built-in `zygo` at `git_ref` of `repo` (R6).
#[cfg(unix)]
fn load_pinned(p: &Paths, repo: &Repo, git_ref: &str, user: &str) -> Merged {
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, user).unwrap();
    load_with_builtin(
        &LoadContext { paths: p.clone(), repo: None, team: None },
        mp("zygo", &repo.src(), git_ref, None, &["act-lite"]).parse().unwrap(),
    )
    .unwrap()
}

/// The act-lite copy in a local repository tagged `v1.0.0`, as the built-in `zygo`.
#[cfg(unix)]
fn world(fx: &Fx, user: &str) -> (Repo, Paths, Merged) {
    let repo = act_lite_repo(fx, "pinned");
    repo.tag("v1.0.0");
    let p = paths(fx);
    let cfg = load_pinned(&p, &repo, "v1.0.0", user);
    (repo, p, cfg)
}

/// The pre-approval that a build with the pin of `repo` carries for `act-lite`.
#[cfg(unix)]
fn act_lite_pin(repo: &Repo) -> Vec<PreApproval> {
    approved_from_pin(&pin_of(&[("act-lite", &digest_of(&repo.dir, "act-lite"))]))
}

#[test]
fn real_load_selection_carries_the_built_in_digests() {
    let fx = Fx::new();
    let cfg = zygo_config::load(&LoadContext { paths: paths(&fx), repo: None, team: None }).unwrap();
    let sel = selection(&cfg, None);
    assert_eq!(sel.pre_approved, approved());
    assert_eq!(
        sel.selected,
        BTreeSet::from([
            id("zygo:zygo"),
            id("zygo:act-lite"),
            id("zygo:zygo-compact"),
            id("zygo:zygo-hud"),
            id("zygo:zygo-mail"),
            id("zygo:zygo-shaping"),
            id("zygo:zygo-work"),
            id("zygo:zygo-workspace"),
            id("zygo:structured-dialog")
        ])
    );
}

#[test]
fn no_built_in_entry_means_no_built_in_digests() {
    assert!(selection(&merged(&Fx::new(), "", None), None).pre_approved.is_empty());
    let b = mp("zygo", "/elsewhere", "v1", None, &["act-lite"]);
    assert!(selection(&merged(&Fx::new(), &b, None), None).pre_approved.is_empty());
    assert!(selection(&merged(&Fx::new(), "", Some(&b)), None).pre_approved.is_empty());
}

#[test]
fn built_in_digests_stay_with_team_approvals() {
    let fx = Fx::new();
    let team = mp("t", "/t", "v1", None, &[]) + &format!("approvals = [{{ plugin = \"a\", digest = \"{}\" }}]\n", "ab".repeat(32));
    let cfg = zygo_config::load(&LoadContext { paths: paths(&fx), repo: None, team: Some(team.parse().unwrap()) }).unwrap();
    assert_eq!(
        selection(&cfg, None).pre_approved,
        [approved(), vec![PreApproval { marketplace: "t".into(), plugin: "a".into(), digest: "ab".repeat(32) }]].concat()
    );
}

/// MK§6.5, item 13: a build with no pin file pre-approves nothing and still syncs by the ref; each default plugin
/// with code needs one approval.
#[cfg(unix)]
#[test]
fn a_build_with_no_pin_syncs_by_the_ref_and_asks_for_one_approval() {
    let fx = Fx::new();
    let (repo, p, cfg) = world(&fx, "");
    let mut sel = selection(&cfg, None);
    sel.pre_approved = Vec::new();
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    assert_eq!(digest(&p, "zygo", "act-lite"), digest_of(&repo.dir, "act-lite"));
    let s1 = fx.path("s1");
    let out = snap(&p, &s1, "claude-code".parse::<Agent>().unwrap(), &sel, Some(bin(&fx).as_os_str())).unwrap();
    assert!(!s1.join("plugins/act-lite").exists());
    assert!(out.lines.contains(&"plugin zygo:act-lite: code needs approval; run zygo plugins approve zygo:act-lite".to_string()), "{:?}", out.lines);
}

#[cfg(unix)]
#[test]
fn pinned_act_lite_is_delivered_with_no_prompt() {
    let fx = Fx::new();
    let (repo, p, cfg) = world(&fx, "");
    let mut sel = selection(&cfg, None);
    assert_eq!(sel.selected, BTreeSet::from([id("zygo:act-lite"), id("zygo:structured-dialog")]));
    sel.pre_approved = act_lite_pin(&repo);
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    assert!(rep.lines.is_empty(), "{:?}", rep.lines);
    assert_eq!(digest(&p, "zygo", "act-lite"), digest_of(&repo.dir, "act-lite"));
    let session = fx.path("s1");
    let s = snap(&p, &session, "claude-code".parse::<Agent>().unwrap(), &sel, Some(bin(&fx).as_os_str())).unwrap();
    assert!(s.lines.iter().all(|l| !l.contains("act-lite")), "{:?}", s.lines);
    assert!(session.join("plugins/act-lite/.claude-plugin/plugin.json").is_file());
    assert!(session.join("plugins/act-lite/.mcp.json").is_file());
    assert!(!p.approvals_file.exists());
}

#[cfg(unix)]
#[test]
fn np_choice_enabling_act101_needs_its_own_approval() {
    // Base-spec item 40a (changed 2026-12-01, navigation plugin choice design; NP§13 item 11). The plugin `act101` is
    // of a user marketplace `act101` (the legacy name, MK§6.8): the built-in marketplace is `zygo` and has none.
    let fx = Fx::new();
    let legacy = build_market(
        &fx,
        "legacy",
        &[PluginSpec::new("act101")
            .file("scripts/run.sh", "echo one\n")
            .file(".mcp.json", r#"{"mcpServers":{"act101":{"command":"act","args":["mcp","serve"]}}}"#)],
    );
    let user = format!("{}[plugins]\nenable = [\"act101:act101\"]\n", mp("act101", &legacy.src(), "v1.0.0", None, &["act101"]));
    let (repo, p, cfg) = world(&fx, &user);
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    let mut sel = selection(&cfg, None);
    sel.pre_approved = act_lite_pin(&repo);
    let path = nav_bin(&fx);
    // Not approved: act-lite and the approval line of act101, also with `act` on `PATH`; no choice line.
    let s1 = fx.path("s1");
    let out = snap(&p, &s1, "claude-code".parse::<Agent>().unwrap(), &sel, Some(path.as_os_str())).unwrap();
    assert!(s1.join("plugins/act-lite").exists());
    assert!(!s1.join("plugins/act101").exists());
    assert_eq!(out.lines, ["plugin act101:act101: code needs approval; run zygo plugins approve act101:act101"]);
    approve(&p, "act101", "act101");
    // Approved, `act` on `PATH`: act101 only, and choice line A.
    let s2 = fx.path("s2");
    let out = snap(&p, &s2, "claude-code".parse::<Agent>().unwrap(), &sel, Some(path.as_os_str())).unwrap();
    assert!(!s2.join("plugins/act-lite").exists());
    assert!(s2.join("plugins/act101").exists());
    assert_eq!(out.lines, ["plugin zygo:act-lite: left out; act101:act101 is the navigation plugin"]);
}

#[cfg(unix)]
#[test]
fn changed_code_at_another_ref_needs_approval() {
    let fx = Fx::new();
    let (repo, p, cfg0) = world(&fx, "");
    let pre = act_lite_pin(&repo);
    repo.write("plugins/act-lite/scripts/extra.sh", "echo hi\n");
    repo.commit("next");
    repo.tag("zz-next");
    let cfg = load_pinned(&p, &repo, "v1.0.0", &mp("zygo", &repo.src(), "zz-next", None, &["act-lite"]));
    assert!(cfg.warnings.is_empty(), "{:?}", cfg.warnings);
    drop(cfg0);
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    assert_ne!(digest(&p, "zygo", "act-lite"), pre[0].digest);
    let mut sel = selection(&cfg, None);
    sel.pre_approved = pre;
    let s1 = fx.path("s1");
    let out = snap(&p, &s1, "claude-code".parse::<Agent>().unwrap(), &sel, Some(bin(&fx).as_os_str())).unwrap();
    assert!(!s1.join("plugins/act-lite").exists());
    assert!(out.lines.contains(&"plugin zygo:act-lite: code needs approval; run zygo plugins approve zygo:act-lite".to_string()), "{:?}", out.lines);
    assert!(!p.approvals_file.exists());
}

#[cfg(unix)]
#[test]
fn user_ref_alone_moves_a_built_in_entry_with_a_commit() {
    let fx = Fx::new();
    let (repo, p, _) = world(&fx, "");
    let pin = git(&repo.dir, &["rev-parse", "v1.0.0^{commit}"]);
    let before = digest_of(&repo.dir, "act-lite");
    repo.write("plugins/act-lite/scripts/extra.sh", "echo hi\n");
    repo.commit("next");
    repo.tag("zz-next");
    std::fs::write(&p.config_file, "[[marketplace]]\nname = \"zygo\"\nref = \"zz-next\"\n").unwrap();
    let cfg = load_with_builtin(
        &LoadContext { paths: p.clone(), repo: None, team: None },
        mp("zygo", &repo.src(), "v1.0.0", Some(&pin), &["act-lite"]).parse().unwrap(),
    )
    .unwrap();
    assert!(cfg.warnings.is_empty(), "{:?}", cfg.warnings);
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    assert!(!rep.lines.iter().any(|l| l.contains("moved")), "{:?}", rep.lines);
    assert_ne!(digest(&p, "zygo", "act-lite"), before);
    assert_eq!(digest(&p, "zygo", "act-lite"), digest_of(&repo.dir, "act-lite"));
}

// ---- PS-3: the default style plugin (PS§6.6, PS§6.10, PS§13 default fixture; items 28, 29, 31, 33, 35) ----

#[cfg(unix)]
const SD: &str = "zygo:structured-dialog";
#[cfg(unix)]
const SD_APPROVAL: &str = "plugin zygo:structured-dialog: code needs approval; run zygo plugins approve zygo:structured-dialog";

/// `opts` with a global git config that maps GitHub to `fx/gh/` and sends each other http URL to a closed port.
#[cfg(unix)]
fn sd_opts(fx: &Fx) -> zygo_plugins::sync::SyncOpts {
    let file = fx.write(
        "gh-gitconfig",
        format!("[url \"file://{}/\"]\n\tinsteadOf = https://github.com/\n[http]\n\tproxy = http://127.0.0.1:9\n", fx.path("gh").display()),
    );
    zygo_plugins::sync::SyncOpts { git_config_global: Some(file), ..opts(fx) }
}

/// The default fixture of PS§13: the pinned tree with the entry `structured-dialog` (a GitHub object source) when
/// `entry`, tagged `v1.0.0`, as the built-in `zygo`; the source `fx/gh/act101-ai/structured-dialog.git` with
/// `style_files` when `source`.
#[cfg(unix)]
fn sd_world(fx: &Fx, user: &str, entry: bool, source: bool, style_files: &[(&str, &str)]) -> (Paths, Merged) {
    let repo = Repo::new(fx, "pinned");
    act_lite_tree(&repo);
    if entry {
        let mj = repo.dir.join(".claude-plugin/marketplace.json");
        let mut m = json_of(&mj);
        m["plugins"].as_array_mut().unwrap().push(json!({
            "name": "structured-dialog",
            "source": {"source": "github", "repo": "act101-ai/structured-dialog"},
            "description": "Structured dialog"
        }));
        std::fs::write(&mj, serde_json::to_string_pretty(&m).unwrap()).unwrap();
    }
    repo.commit("pin");
    repo.tag("v1.0.0");
    if source {
        let r = Repo::new(fx, "gh/act101-ai/structured-dialog.git");
        plugin_files(&r, "", "structured-dialog", "0.1.1");
        for (rel, body) in style_files {
            r.write(rel, body);
        }
        r.commit("first");
    }
    let p = paths(fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, user).unwrap();
    let cfg =
        load_with_builtin(&LoadContext { paths: p.clone(), repo: None, team: None }, mp("zygo", &repo.src(), "v1.0.0", None, &[]).parse().unwrap())
            .unwrap();
    (p, cfg)
}

#[cfg(unix)]
const SD_STYLE: (&str, &str) = ("output-styles/structured-dialog.md", "---\nname: structured-dialog\n---\nBe structured.\n");

#[cfg(unix)]
fn sd_row(rows: &[String]) -> String {
    rows.iter().find(|r| r.starts_with("zygo:structured-dialog ")).unwrap_or_else(|| panic!("{rows:?}")).clone()
}

#[cfg(unix)]
#[test]
fn default_style_is_on_by_default_only_from_the_builtin_layer() {
    let fx = Fx::new();
    let (_, cfg) = sd_world(&fx, "", true, false, &[]);
    assert!(selection(&cfg, None).default_on.contains(&id(SD)));
    assert_eq!(
        zygo_config::builtin::defaults().marketplaces[0].default_on,
        ["zygo", "act-lite", "zygo-compact", "zygo-hud", "zygo-shaping", "zygo-mail", "zygo-workspace", "zygo-work"]
    );
    let user = merged(&Fx::new(), &mp("zygo", "/x/zygo", "v1", None, &["act-lite"]), None);
    assert!(!selection(&user, None).default_on.contains(&id(SD)));
}

#[cfg(unix)]
#[test]
fn default_style_sync_stores_it_and_writes_no_approval() {
    let fx = Fx::new();
    let (p, cfg) = sd_world(&fx, "", true, true, &[SD_STYLE]);
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &sd_opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    let e = entry_of(&p, "zygo", "structured-dialog");
    assert_eq!(e.origin.as_ref().map(|o| o.repo.as_str()), Some("act101-ai/structured-dialog"));
    assert!(!p.approvals_file.exists());
    let sel = selection(&cfg, None);
    assert!(!sel.pre_approved.iter().any(|a| a.plugin == "structured-dialog"), "{:?}", sel.pre_approved);
    let s = snap(&p, &fx.path("s1"), "claude-code".parse::<Agent>().unwrap(), &sel, Some(bin(&fx).as_os_str())).unwrap();
    assert_eq!(s.lines, [SD_APPROVAL]);
    let rows = zygo_plugins::select::list(&cfg, None, &p, Some(bin(&fx).as_os_str()));
    let row = sd_row(&rows);
    assert!(row.contains("(default)") && row.contains("code: needs approval"), "{row}");
    assert!(!rows.iter().any(|r| r.starts_with("  output style")), "{rows:?}");
}

#[cfg(unix)]
#[test]
fn default_style_after_approval_is_selected_in_the_list() {
    let fx = Fx::new();
    let (p, cfg) = sd_world(&fx, "", true, true, &[SD_STYLE]);
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &sd_opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    approve(&p, "zygo", "structured-dialog");
    let session = fx.path("s1");
    let s = snap(&p, &session, "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), Some(bin(&fx).as_os_str())).unwrap();
    assert!(session.join("plugins/structured-dialog/output-styles/structured-dialog.md").is_file());
    assert!(s.lines.is_empty(), "{:?}", s.lines);
    let row = sd_row(&zygo_plugins::select::list(&cfg, None, &p, Some(bin(&fx).as_os_str())));
    assert!(row.contains("styles: structured-dialog (selected)") && row.contains("code: approved"), "{row}");
}

#[cfg(unix)]
#[test]
fn default_style_disabled_makes_no_source_git_call() {
    let fx = Fx::new();
    let (p, cfg) = sd_world(&fx, "[plugins]\ndisable = [\"zygo:structured-dialog\"]\n", true, true, &[SD_STYLE]);
    let (tracer, log) = git_tracer(&fx);
    let o = zygo_plugins::sync::SyncOpts { git_program: Some(tracer), ..sd_opts(&fx) };
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &o);
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(!text.lines().any(|l| l.contains("structured-dialog")), "{text}");
    let rows = zygo_plugins::select::list(&cfg, None, &p, Some(bin(&fx).as_os_str()));
    assert!(!rows.iter().any(|r| r.contains("structured-dialog")), "{rows:?}");
}

#[cfg(unix)]
#[test]
fn default_style_unreadable_source_is_partial_and_not_synced() {
    let fx = Fx::new();
    let (p, cfg) = sd_world(&fx, "", true, false, &[]);
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &sd_opts(&fx));
    assert!(rep.failures.iter().any(|(s, _)| s == SD), "{rep:?}");
    assert!(rep.lines.iter().any(|l| l == "plugins: partial"), "{rep:?}");
    let rows = zygo_plugins::select::list(&cfg, None, &p, Some(bin(&fx).as_os_str()));
    assert!(rows.iter().any(|r| r == "zygo:structured-dialog (not synced)"), "{rows:?}");
}

#[cfg(unix)]
#[test]
fn default_style_no_entry_gives_no_line_and_no_failure() {
    let fx = Fx::new();
    let (p, cfg) = sd_world(&fx, "", false, false, &[]);
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &sd_opts(&fx));
    assert!(rep.failures.is_empty(), "{rep:?}");
    assert!(rep.lines.is_empty(), "{rep:?}");
    let rows = zygo_plugins::select::list(&cfg, None, &p, Some(bin(&fx).as_os_str()));
    assert!(rows.iter().any(|r| r == "zygo:structured-dialog (not synced)"), "{rows:?}");
}

// ---- PH-17: a first-party plugin with a `zygo/` part (PH§6.10 steps 3 and 4, D8, D23, D29) ----

/// The manifest of the first-party test plugin `zp` 1.0.0: one hook, no right.
const ZP_MANIFEST: &str = "name = \"zp\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n[contributes]\nhooks = [\"h\"]\n";

/// A component that exports the hook point and imports nothing; `n` changes its bytes and nothing else.
fn zp_component(n: u32) -> Vec<u8> {
    zygo_plugin_host::testing::component(&format!(
        r#"(module
  (memory (export "memory") 1)
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) i32.const 4096)
  (func (export "zygo:host/hook@1.0.0#on-hook") (param i32 i32 i32 i32 i32 i32) (result i32) i32.const {n})
)"#,
        n = 1024 + n
    ))
}

/// Plugin `zp` with a valid `zygo/` part.
fn zp() -> PluginSpec {
    PluginSpec::new("zp").file("zygo/plugin.toml", ZP_MANIFEST).file("zygo/plugin.wasm", zp_component(0))
}

/// The record file that stands for `zygo/plugin.wasm` in the fixture tree (D29).
const ZP_RECORD: &str = "plugins/zp/zygo/plugin.wasm.pin";

#[test]
fn write_fixture_keeps_no_wasm_and_records_its_digest() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[zp(), code("act-lite")]);
    let out = fx.path("out");
    write_fixture(&r.dir, &out, &names(&["zp", "act-lite"])).unwrap();
    let files = tree(&out);
    assert!(files.contains("plugins/zp/zygo/plugin.toml"), "{files:?}");
    assert!(files.contains(ZP_RECORD), "{files:?}");
    assert!(!files.iter().any(|f| f.ends_with(".wasm")), "{files:?}");
    let wasm = zp_component(0);
    let record: toml::Table = std::fs::read_to_string(out.join(ZP_RECORD)).unwrap().parse().unwrap();
    assert_eq!(record["sha256"].as_str(), Some(sha_hex(&wasm).as_str()));
    assert_eq!(record["bytes"].as_integer(), Some(wasm.len() as i64));
    assert_eq!(record["digest"].as_str(), Some(digest_of(&r.dir, "zp").as_str()));
    let c = "a".repeat(40);
    assert_eq!(
        render_approved(&out, "v1.0.0", &c, &names(&["zp", "act-lite"])).unwrap(),
        render_approved(&r.dir, "v1.0.0", &c, &names(&["zp", "act-lite"])).unwrap()
    );
}

#[test]
fn render_approved_refuses_a_zygo_part_whose_record_does_not_match() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[zp()]);
    let out = fx.path("out");
    write_fixture(&r.dir, &out, &names(&["zp"])).unwrap();
    std::fs::write(out.join("plugins/zp/zygo/plugin.toml"), ZP_MANIFEST.replace("hooks = [\"h\"]", "hooks = [\"h\", \"g\"]")).unwrap();
    let e = render_approved(&out, "v1.0.0", &"a".repeat(40), &names(&["zp"])).unwrap_err();
    assert_eq!(e.to_string(), "zp: the code beside zygo/plugin.wasm differs from its record zygo/plugin.wasm.pin");
}

#[test]
fn render_approved_refuses_a_zygo_part_with_no_wasm_and_no_record() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[zp()]);
    let out = fx.path("out");
    write_fixture(&r.dir, &out, &names(&["zp"])).unwrap();
    std::fs::remove_file(out.join(ZP_RECORD)).unwrap();
    let e = render_approved(&out, "v1.0.0", &"a".repeat(40), &names(&["zp"])).unwrap_err();
    assert!(e.to_string().starts_with("zp: check failed: "), "{e}");
}

#[test]
fn render_approved_refuses_a_malformed_wasm_record() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[zp()]);
    let out = fx.path("out");
    write_fixture(&r.dir, &out, &names(&["zp"])).unwrap();
    for text in ["", "wasm = 1\n", "wasm = \"zygo/plugin.wasm\"\nsha256 = \"x\"\nbytes = 1\nrest = \"x\"\ndigest = \"x\"\n"] {
        std::fs::write(out.join(ZP_RECORD), text).unwrap();
        let e = render_approved(&out, "v1.0.0", &"a".repeat(40), &names(&["zp"])).unwrap_err();
        assert_eq!(e.to_string(), "zp: zygo/plugin.wasm.pin is not a valid record", "{text:?}");
    }
}

#[test]
fn write_fixture_refuses_a_checkout_that_holds_the_record_name() {
    let fx = Fx::new();
    let r = build_market(&fx, "m", &[zp().file("zygo/plugin.wasm.pin", "x\n")]);
    let out = fx.path("out");
    let e = write_fixture(&r.dir, &out, &names(&["zp"])).unwrap_err();
    assert_eq!(e.to_string(), "plugins/zp/zygo/plugin.wasm.pin: the name of the record of plugins/zp/zygo/plugin.wasm is taken");
    assert!(!out.exists());
}

/// A marketplace holding `act-lite` and `zp` (a zygo part), tagged `v1.0.0`, and the pre-approvals of a build whose pin
/// file carries their digests.
#[cfg(unix)]
fn zp_pinned(fx: &Fx) -> (Vec<PreApproval>, Repo) {
    let r = build_market(fx, "src", &[code("act-lite"), zp()]);
    let pin = pin_of(&[("act-lite", &digest_of(&r.dir, "act-lite")), ("zp", &digest_of(&r.dir, "zp"))]);
    (approved_from_pin(&pin), r)
}

#[cfg(unix)]
#[test]
fn pinned_zygo_plugin_is_approved_with_no_prompt() {
    let fx = Fx::new();
    let (pre, r) = zp_pinned(&fx);
    let p = paths(&fx);
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, "").unwrap();
    let cfg =
        load_with_builtin(&LoadContext { paths: p.clone(), repo: None, team: None }, mp("zygo", &r.src(), "v1.0.0", None, &["zp"]).parse().unwrap())
            .unwrap();
    let rep = sync_with(&cfg, &p, WIDE_TOTAL, &opts(&fx));
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    let mut sel = selection(&cfg, None);
    sel.pre_approved = pre;
    let entry = entry_of(&p, "zygo", "zp");
    assert_eq!(zygo_plugins::snapshot::approval_of(&p, &sel, &entry), zygo_plugins::snapshot::Approval::Version);
    let d = zygo_plugins::snapshot::delivered_in(&p, &sel, Some(bin(&fx).as_os_str()), far()).unwrap();
    assert!(d.lines.is_empty(), "{:?}", d.lines);
    assert!(d.plugins.iter().any(|x| x.id == id("zygo:zp")));
    let part = zygo_plugins::zygo_part::read(&p.plugin_store, &entry).unwrap().unwrap();
    assert_eq!(part.wasm, zp_component(0));
    assert_eq!(part.digest, digest_of(&r.dir, "zp"));
    assert!(!p.approvals_file.exists());
}

#[cfg(unix)]
#[test]
fn third_party_plugin_with_the_same_name_is_not_pre_approved() {
    let fx = Fx::new();
    let (pre, _) = zp_pinned(&fx);
    let (p, cfg) = stored_multi(&fx, &[("third", &[zp()])], "");
    let mut sel = selection(&cfg, None);
    sel.pre_approved = pre;
    let entry = entry_of(&p, "third", "zp");
    assert!(sel.pre_approved.iter().any(|a| a.plugin == "zp" && Some(&a.digest) == entry.digest.as_ref()));
    assert_eq!(zygo_plugins::snapshot::approval_of(&p, &sel, &entry), zygo_plugins::snapshot::Approval::Needed);
    let d = zygo_plugins::snapshot::delivered_in(&p, &sel, Some(bin(&fx).as_os_str()), far()).unwrap();
    assert!(!d.plugins.iter().any(|x| x.id == id("third:zp")));
    assert_eq!(d.lines, ["plugin third:zp: code needs approval; run zygo plugins approve third:zp"]);
}
