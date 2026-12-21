//! Optional work-size definition delivery (S3): the approved winning definition reaches every native client in
//! `<session>/work-size.json`, resume clears stale copies on `none`, unapproved/missing/not-opted-in definitions yield
//! no file, and no proxy access is required.

#[path = "stub_agent/harness.rs"]
mod harness;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;
use zygo_config::{load_with_builtin, LoadContext};
use zygo_core::session_dir::SessionDir;
use zygo_core::{Agent, Transport};
use zygo_launch::client::adapter_for;
use zygo_launch::launcher::AgentSession;
use zygo_launch::{LaunchOpts, PluginRequest};
use zygo_plugins::approve::approve_in;
use zygo_plugins::select::selection;
use zygo_plugins::snapshot::{Snapshot, SnapshotPlugin};
use zygo_plugins::store;
use zygo_plugins::sync::{sync_with, SyncOpts};

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

const UNITS_MD: &str = "+++\nname = \"Units\"\nsymbol = \"◆\"\nscale = [1, 2, 5]\n+++\nEstimate work in ◆ units.\n";
const POINTS_MD: &str = "+++\nname = \"Points\"\nsymbol = \"●\"\nscale = [1, 3, 8]\n+++\nEstimate work in ● points.\n";
const SECRET_MD: &str = "+++\nname = \"Secret\"\nsymbol = \"!\"\nscale = [1, 2]\n+++\nUnapproved body.\n";

fn write(p: &Path, bytes: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .env("GIT_CONFIG_GLOBAL", NULL)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git on PATH");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn commit_repo_config(dir: &Path, text: &str) {
    write(&dir.join(".zygo.toml"), text);
    git(dir, &["add", ".zygo.toml"]);
    git(dir, &["commit", "-q", "-m", "update repo config"]);
}

fn setup_marketplace(rig: &harness::Rig, approve_alt: bool) {
    let mk = rig.root.join("mk");
    write(
        &mk.join(".claude-plugin/marketplace.json"),
        r#"{"name":"mk","owner":{"name":"Owner"},"plugins":[
            {"name":"sizing","source":"./plugins/sizing","description":"Sizing","version":"1.0.0"},
            {"name":"alt","source":"./plugins/alt","description":"Alt","version":"1.0.0"},
            {"name":"unapproved","source":"./plugins/unapproved","description":"Unapproved","version":"1.0.0"}
        ]}"#,
    );
    write(&mk.join("plugins/sizing/.claude-plugin/plugin.json"), r#"{"name":"sizing","version":"1.0.0","description":"Sizing"}"#);
    write(&mk.join("plugins/sizing/skills/helper/SKILL.md"), "---\nname: helper\ndescription: Helper\n---\nHelper skill.\n");
    write(&mk.join("plugins/sizing/work-sizes/units.md"), UNITS_MD);

    write(&mk.join("plugins/alt/.claude-plugin/plugin.json"), r#"{"name":"alt","version":"1.0.0","description":"Alt"}"#);
    write(&mk.join("plugins/alt/skills/alt-helper/SKILL.md"), "---\nname: alt-helper\ndescription: Alt helper\n---\nAlt skill.\n");
    write(&mk.join("plugins/alt/work-sizes/points.md"), POINTS_MD);

    write(&mk.join("plugins/unapproved/.claude-plugin/plugin.json"), r#"{"name":"unapproved","version":"1.0.0","description":"Unapproved"}"#);
    write(&mk.join("plugins/unapproved/output-styles/style.md"), "Style.\n");
    write(&mk.join("plugins/unapproved/work-sizes/secret.md"), SECRET_MD);

    git(&mk, &["init", "-q", "-b", "main"]);
    git(&mk, &["add", "-A"]);
    git(&mk, &["commit", "-q", "-m", "market"]);
    git(&mk, &["tag", "v1.0.0"]);

    let src = toml::Value::String(mk.display().to_string());
    write(
        &rig.paths.config_file,
        &format!(
            "[[marketplace]]\nname = \"mk\"\nsource = {src}\nref = \"v1.0.0\"\ndefault_on = [\"sizing\", \"alt\", \"unapproved\"]\n\n[user]\nwork_size = \"mk:alt:points\"\n"
        ),
    );
    let cfg = load_with_builtin(&LoadContext { paths: rig.paths.clone(), repo: None, team: None }, harness::builtin()).unwrap();
    let empty_cfg = rig.root.join("empty-gitconfig");
    write(&empty_cfg, "");
    let wide = Duration::from_secs(60);
    let rep = sync_with(&cfg, &rig.paths, wide, &SyncOpts { per_marketplace: wide, git_config_global: Some(empty_cfg), ..Default::default() });
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    if approve_alt {
        let st = store::state(&rig.paths.plugin_store);
        for name in ["sizing", "alt"] {
            if let Some(p) = st.plugins.iter().find(|p| p.entry.marketplace == "mk" && p.entry.plugin == name)
                && let Some(digest) = p.entry.digest.as_deref()
            {
                approve_in(&rig.paths.approvals_file, "mk", name, digest).unwrap();
            }
        }
    }
}

fn launch_client(rig: &harness::Rig, client: &str, version: &str, tweak: impl FnOnce(&mut LaunchOpts)) -> harness::Run {
    if client == "agy" {
        let agy = rig.bin.join(format!("agy{}", std::env::consts::EXE_SUFFIX));
        if !agy.exists() {
            std::fs::copy(env!("CARGO_BIN_EXE_stub-agent"), agy).unwrap();
        }
    }
    let adapter = adapter_for(client.parse::<Agent>().unwrap(), rig.zygo.clone());
    harness::launch(rig, adapter.as_ref(), version, |opts| {
        opts.transport = Some(Transport::LocalOnly);
        opts.top = Some(Some(rig.cwd.clone()));
        if client == "agy" {
            opts.env.0.push(("ZYGO_PREVIEW_CLIENT".into(), "agy".into()));
        }
        tweak(opts);
    })
}

fn assert_no_proxy(run: &harness::Run) {
    assert!(run.cap.env.contains_key("ZYGO_SESSION_DIR"), "child must receive ZYGO_SESSION_DIR");
    assert!(!run.cap.env.contains_key("ZYGO_URL"), "local launch must not receive ZYGO_URL");
    assert!(!run.cap.session.contains_key("url"), "local session must not contain url");
    assert!(!run.cap.session.contains_key("token"), "local session must not contain token");
}

fn assert_work_size_json(run: &harness::Run, id: &str, name: &str, symbol: &str, scale: &[u32], body: &str) {
    let raw = run.cap.session.get("work-size.json").unwrap_or_else(|| panic!("expected work-size.json in {:?}", run.cap.session.keys()));
    let value: Value = serde_json::from_str(raw).unwrap();
    let obj = value.as_object().expect("work-size.json must be a JSON object");
    assert_eq!(obj.len(), 5, "expected exact five WorkSize fields: {obj:?}");
    assert_eq!(value["id"], id);
    assert_eq!(value["name"], name);
    assert_eq!(value["symbol"], symbol);
    assert_eq!(value["scale"], serde_json::json!(scale));
    assert_eq!(value["body"], body);
    assert!(
        !run.cap.session.keys().any(|k| k.contains("/skills/") && k.ends_with("work-size.json")),
        "definition must not depend on native skill folder copy"
    );
}

#[test]
fn delivered_session_definition() {
    let rig = harness::rig();
    harness::git_repo(&rig.cwd, "main", "https://example.com/org/repo.git");
    commit_repo_config(&rig.cwd, "[plugins]\nwork_size = \"mk:sizing:units\"\n");
    setup_marketplace(&rig, true);

    let clients = [
        ("claude-code", harness::CLAUDE_VERSION, "11111111-1111-4111-8111-111111111111"),
        ("opencode", harness::OPENCODE_VERSION, "ses_work_size_resume"),
        ("agy", "1.6.1", "22222222-2222-4222-8222-222222222222"),
    ];

    for (client, version, resume_id) in clients {
        // 1. Repository wins over user config: approved winning definition and body reach the child.
        let repo_wins = launch_client(&rig, client, version, |_| {});
        assert_eq!(repo_wins.code, 0, "{client}: {}", repo_wins.stderr);
        assert!(repo_wins.outcome.spawned, "{client} must spawn");
        assert_no_proxy(&repo_wins);
        assert_work_size_json(&repo_wins, "mk:sizing:units", "Units", "◆", &[1, 2, 5], "Estimate work in ◆ units.\n");

        // 2. Launch flag overrides repository choice and selects another approved definition.
        let flag_wins = launch_client(&rig, client, version, |opts| {
            opts.work_size = Some("mk:alt:points".into());
        });
        assert_eq!(flag_wins.code, 0, "{client}: {}", flag_wins.stderr);
        assert!(flag_wins.outcome.spawned, "{client} must spawn");
        assert_no_proxy(&flag_wins);
        assert_work_size_json(&flag_wins, "mk:alt:points", "Points", "●", &[1, 3, 8], "Estimate work in ● points.\n");

        // 3. Resume clears any stale work-size.json when selection is `none`.
        let cleared = launch_client(&rig, client, version, |opts| {
            opts.agent_session = Some(AgentSession::Resume(resume_id.into()));
            opts.session_work_size = Some("none".into());
            opts.on_session = Some(Box::new(|sd, _, _, _, _| {
                std::fs::write(sd.work_size_json(), r#"{"id":"stale","name":"Stale","symbol":"x","scale":[1],"body":"stale"}"#)?;
                Ok(())
            }));
        });
        assert_eq!(cleared.code, 0, "{client}: {}", cleared.stderr);
        assert!(cleared.outcome.spawned, "{client} must spawn");
        assert_no_proxy(&cleared);
        assert!(!cleared.cap.session.contains_key("work-size.json"), "{client}: resume with none must clear stale work-size.json");

        // 4. Unapproved plugin yields no file and clears any stale copy.
        let unapproved = launch_client(&rig, client, version, |opts| {
            opts.work_size = Some("mk:unapproved:secret".into());
            opts.on_session = Some(Box::new(|sd, _, _, _, _| {
                std::fs::write(sd.work_size_json(), r#"{"id":"stale","name":"Stale","symbol":"x","scale":[1],"body":"stale"}"#)?;
                Ok(())
            }));
        });
        assert_eq!(unapproved.code, 0, "{client}: {}", unapproved.stderr);
        assert!(unapproved.outcome.spawned, "{client} must spawn");
        assert_no_proxy(&unapproved);
        assert!(!unapproved.cap.session.contains_key("work-size.json"), "{client}: unapproved definition must yield no file");

        // 5. Missing definition in an approved plugin yields no file.
        let missing = launch_client(&rig, client, version, |opts| {
            opts.work_size = Some("mk:sizing:missing".into());
        });
        assert_eq!(missing.code, 0, "{client}: {}", missing.stderr);
        assert!(missing.outcome.spawned, "{client} must spawn");
        assert_no_proxy(&missing);
        assert!(!missing.cap.session.contains_key("work-size.json"), "{client}: missing definition must yield no file");
    }

    // 6. Without repository opt-in, no user/flag override writes work-size.json.
    commit_repo_config(&rig.cwd, "[plugins]\n");
    for (client, version, _) in clients {
        let off = launch_client(&rig, client, version, |opts| {
            opts.work_size = Some("mk:sizing:units".into());
        });
        assert_eq!(off.code, 0, "{client}: {}", off.stderr);
        assert!(off.outcome.spawned, "{client} must spawn");
        assert_no_proxy(&off);
        assert!(!off.cap.session.contains_key("work-size.json"), "{client}: not opted in must yield no file");
    }

    // 7. Re-opt-in, then tamper `skills/helper/SKILL.md` in `mk:sizing`: neither Claude snapshot delivery nor
    // OpenCode converted build keeps work-size.json when the owning plugin fails copy/install.
    commit_repo_config(&rig.cwd, "[plugins]\nwork_size = \"mk:sizing:units\"\n");
    let cfg = load_with_builtin(&LoadContext { paths: rig.paths.clone(), repo: Some(rig.cwd.clone()), team: None }, harness::builtin()).unwrap();
    let sel = selection(&cfg, None);
    let st = store::state(&rig.paths.plugin_store);
    let sizing = st.plugins.iter().find(|p| p.entry.marketplace == "mk" && p.entry.plugin == "sizing").unwrap();
    let skill_path = sizing.dir.join("skills/helper/SKILL.md");
    let original_skill = std::fs::read(&skill_path).unwrap();

    // OpenCode: delivery succeeds and writes work-size.json, then `read_plugin` fails on the tampered skill during build.
    let oc_sd = SessionDir::new(rig.root.join("oc-tampered"));
    oc_sd.create().unwrap();
    let oc = adapter_for("opencode".parse().unwrap(), rig.zygo.clone());
    let oc_delivery = oc.deliver_plugins(&PluginRequest {
        paths: &rig.paths,
        session_dir: &oc_sd,
        selection: &sel,
        search: None,
        deadline: Instant::now() + Duration::from_secs(10),
        work_size: Some("mk:sizing:units"),
    });
    assert!(oc_sd.work_size_json().exists(), "delivery writes verified work-size.json while store is intact");
    std::fs::write(&skill_path, "tampered").unwrap();
    let view = zygo_core::session_view::SessionView {
        session: "oc-tampered".into(),
        agent: "opencode".parse().unwrap(),
        transport: Transport::LocalOnly,
        ..Default::default()
    };
    view.save(&oc_sd).unwrap();
    let oc_ctx = zygo_launch::LaunchCtx {
        agent: "opencode".parse().unwrap(),
        program: PathBuf::from("opencode"),
        agent_version: harness::OPENCODE_VERSION.into(),
        cfg: std::sync::Arc::new(cfg.clone()),
        profile: None,
        session: "oc-tampered".into(),
        session_dir: oc_sd.clone(),
        transport: Transport::LocalOnly,
        proxy: None,
        role_effort: Default::default(),
        config: zygo_proxy::session::SessionConfig {
            main_role: cfg.config.main_role.clone(),
            roles: cfg.config.role.clone(),
            custom_roles: Default::default(),
            models: vec![],
            guards: cfg.config.guards.clone(),
        },
        view,
        effective_role: Some(cfg.config.main_role.clone()),
        repo: None,
        work: None,
        plugins: oc_delivery.value,
        args: vec![],
        yolo: false,
        compact: None,
        cwd: rig.cwd.clone(),
        repo_root: Some(rig.cwd.clone()),
        env: zygo_launch::env::Env::default(),
        paths: rig.paths.clone(),
    };
    let _ = oc.build(&oc_ctx).unwrap();
    drop(oc_ctx);
    assert!(!oc_sd.work_size_json().exists(), "opencode: failed plugin install must remove work-size.json");

    // Claude Code: snapshot skips tampered plugin, so Snapshot::work_size is None and no work-size.json is written.
    let sd = SessionDir::new(rig.root.join("snap-tampered"));
    sd.create().unwrap();
    let claude = adapter_for("claude-code".parse().unwrap(), rig.zygo.clone());
    let delivery = claude.deliver_plugins(&PluginRequest {
        paths: &rig.paths,
        session_dir: &sd,
        selection: &sel,
        search: None,
        deadline: Instant::now() + Duration::from_secs(10),
        work_size: Some("mk:sizing:units"),
    });
    let snap: &Snapshot = delivery.value.get().unwrap();
    assert!(snap.work_size.is_none());
    assert!(!sd.work_size_json().exists(), "claude-code: tampered/uncopied plugin must yield no file");
    let _: &[SnapshotPlugin] = &snap.plugins;

    // Restore original skill bytes before tempdir drops.
    std::fs::write(&skill_path, original_skill).unwrap();
}
