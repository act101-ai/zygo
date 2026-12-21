//! Optional work-size choices through launch, session verb, and member resume (S4).

use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_config::Config;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::{Agent, Transport};
use zygo_plugins::approve::approve_in;
use zygo_plugins::store::{self, PinEntry};
use zygo_workspace::loadout::{resolve, PaneKind as PlanKind};
use zygo_workspace::state::{Launch, MemberRecord, MemberState, Phase, Workspace};

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
const UNITS_MD: &str = "+++\nname = \"Units\"\nsymbol = \"◆\"\nscale = [1, 2, 5]\n+++\nEstimate work in ◆ units.\n";
const POINTS_MD: &str = "+++\nname = \"Points\"\nsymbol = \"●\"\nscale = [1, 3, 8]\n+++\nEstimate work in ● points.\n";

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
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

fn paths(home: &Path) -> Paths {
    #[cfg(unix)]
    let (cache_dir, data_dir) = (home.join(".cache/zygo"), home.join(".local/share/zygo"));
    #[cfg(windows)]
    let (cache_dir, data_dir) = (home.join("zygo").join("cache"), home.join("zygo"));
    Paths {
        config_file: home.join("config.toml"),
        sessions_dir: cache_dir.join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    }
}

fn install_sizing_plugin(p: &Paths) {
    let source = TempDir::new().unwrap();
    let files = [
        (".claude-plugin/plugin.json", r#"{"name":"sizing","version":"1.0.0","description":"Sizing"}"#),
        ("skills/helper/SKILL.md", "---\nname: helper\ndescription: Helper\n---\nHelper skill.\n"),
        ("work-sizes/units.md", UNITS_MD),
        ("work-sizes/points.md", POINTS_MD),
    ];
    for (rel, body) in files {
        write(&source.path().join(rel), body);
    }
    let names: Vec<String> = files.iter().map(|(rel, _)| rel.to_string()).collect();
    let staged = store::stage(&p.plugin_store, "mk", source.path(), &names, &Default::default(), Instant::now() + Duration::from_secs(60)).unwrap();
    store::swap_in(&p.plugin_store, &staged).unwrap();
    let mut manifest = store::read_manifest(&p.plugin_store).unwrap().unwrap_or_default();
    manifest.marketplaces.insert("mk".into(), PinEntry { source: "/x/mk".into(), ..Default::default() });
    manifest.plugins.push(staged.entry.clone());
    store::write_manifest(&p.plugin_store, &manifest).unwrap();
    if let Some(digest) = staged.entry.digest.as_deref() {
        approve_in(&p.approvals_file, "mk", "sizing", digest).unwrap();
    }
}

fn base_cmd(home: &Path, config: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    cmd.env_clear()
        .current_dir(home)
        .env("HOME", home)
        .env("ZYGO_CONFIG", config)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("GIT_CONFIG_GLOBAL", NULL)
        .env("GIT_CONFIG_NOSYSTEM", "1");
    cmd
}

#[test]
fn scoped_session_work_size() {
    // 1. Separate Launch::work_size and Launch::pane_work_size round-trip through JSON.
    for agent in ["claude-code", "opencode", "agy"] {
        let mut launch = Launch::new(agent.parse().unwrap());
        launch.pane_work_size = Some("mk:sizing:units".into());
        launch.work_size = Some("mk:sizing:points".into());
        let saved = serde_json::to_vec(&launch).unwrap();
        let restored: Launch = serde_json::from_slice(&saved).unwrap();
        assert_eq!(restored.pane_work_size.as_deref(), Some("mk:sizing:units"));
        assert_eq!(restored.work_size.as_deref(), Some("mk:sizing:points"));
    }

    // 2. PlanPane::work_size validates pane values (valid kept; invalid warns and is skipped).
    //    up::testing::fresh_member stores pane value in Launch::pane_work_size, not Launch::work_size.
    let cfg_good: Config = toml::from_str(
        r#"
[[loadout.team.window]]
[[loadout.team.window.pane]]
kind = "claude-code"
name = "lead"
work_size = "mk:sizing:units"
[[loadout.team.window.pane]]
kind = "opencode"
name = "badval"
work_size = "not-qualified"
[[loadout.team.window.pane]]
kind = "agy"
name = "badtype"
work_size = 42
"#,
    )
    .unwrap();
    let plan = resolve(&cfg_good, Some("team"), Path::new("/srv/app"), &[]).unwrap();
    let panes = &plan.windows[0].panes;
    assert_eq!(panes[0].kind, PlanKind::Agent("claude-code".parse().unwrap()));
    assert_eq!(panes[0].work_size.as_deref(), Some("mk:sizing:units"));
    assert_eq!(panes[1].work_size, None);
    assert_eq!(panes[2].work_size, None);
    assert_eq!(plan.warnings.iter().filter(|w| w.contains("pane.work_size")).count(), 2, "{:?}", plan.warnings);

    let fresh = zygo_workspace::up::testing::fresh_member("claude-code".parse().unwrap(), &panes[0]);
    assert_eq!(fresh.launch.pane_work_size.as_deref(), Some("mk:sizing:units"));
    assert_eq!(fresh.launch.work_size, None);

    // 3. member_launch_opts feeds pane, flag, and session override separately into LaunchOpts for all 3 clients.
    for id in ["claude-code", "opencode", "agy"] {
        let mut rec = MemberRecord::new(id.parse().unwrap());
        rec.launch.pane_work_size = Some("mk:sizing:units".into());
        rec.launch.work_size = Some("mk:sizing:points".into());
        rec.overrides = Some(json!({ "work_size": "none", "transport": "local-only", "results": false }));
        let opts = zygo::cmd::ws::member_launch_opts(
            &rec,
            true,
            zygo_launch::env::Env::default(),
            PathBuf::from("/srv/app"),
            paths(Path::new("/tmp/ws-test")),
        )
        .unwrap();
        assert_eq!(opts.pane_work_size, Some(toml::Value::String("mk:sizing:units".into())), "{id}");
        assert_eq!(opts.work_size.as_deref(), Some("mk:sizing:points"), "{id}");
        assert_eq!(opts.session_work_size.as_deref(), Some("none"), "{id}");
    }

    // 4. Malformed --work-size flag is refused on all three clients with exit 2.
    let home = TempDir::new().unwrap();
    let p = paths(home.path());
    write(&p.config_file, "");
    for client in ["claude", "opencode", "agy"] {
        let mut cmd = base_cmd(home.path(), &p.config_file);
        if client == "agy" {
            cmd.env("ZYGO_PREVIEW_CLIENT", "agy");
        }
        let out = cmd.args([client, "--work-size", "bad"]).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{client}: {}", String::from_utf8_lossy(&out.stderr));
        assert!(String::from_utf8_lossy(&out.stderr).contains("--work-size"), "{client}: {}", String::from_utf8_lossy(&out.stderr));
    }

    // 5. Local CLI `--json` returns null when missing session or no file, ignores broken config,
    //    and never connects to the proxy.
    let bad_cfg = home.path().join("broken.toml");
    write(&bad_cfg, "[broken");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let dead_url = format!("http://{}/", listener.local_addr().unwrap());
    let hits_bg = hits.clone();
    let stop_bg = stop.clone();
    let server = std::thread::spawn(move || {
        while !stop_bg.load(Ordering::Relaxed) {
            if let Ok((mut s, _)) = listener.accept() {
                hits_bg.fetch_add(1, Ordering::Relaxed);
                let mut buf = [0u8; 16];
                let _ = s.read(&mut buf);
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    });

    let no_session = base_cmd(home.path(), &bad_cfg).args(["work-size", "--json"]).env("ZYGO_URL", &dead_url).output().unwrap();
    assert_eq!(no_session.status.code(), Some(0), "{}", String::from_utf8_lossy(&no_session.stderr));
    assert_eq!(String::from_utf8(no_session.stdout).unwrap(), "null\n");

    let outside_set = base_cmd(home.path(), &p.config_file).args(["work-size", "none"]).output().unwrap();
    assert_eq!(outside_set.status.code(), Some(2));

    let empty_sd = SessionDir::new(home.path().join("empty-session"));
    empty_sd.create().unwrap();
    write(&empty_sd.url(), &dead_url);
    let no_file = base_cmd(home.path(), &bad_cfg)
        .args(["work-size", "--json"])
        .env("ZYGO_SESSION_DIR", &empty_sd.root)
        .env("ZYGO_URL", &dead_url)
        .output()
        .unwrap();
    assert_eq!(no_file.status.code(), Some(0), "{}", String::from_utf8_lossy(&no_file.stderr));
    assert_eq!(String::from_utf8(no_file.stdout).unwrap(), "null\n");

    // Save is not supported for work-size.
    let save_err =
        base_cmd(home.path(), &p.config_file).args(["work-size", "none", "--save"]).env("ZYGO_SESSION_DIR", &empty_sd.root).output().unwrap();
    assert_eq!(save_err.status.code(), Some(2));

    // Malformed choice inside a session is refused without modifying overrides.json.
    let ov_bytes = br#"{"transport":"local-only","results":false}"#;
    std::fs::write(empty_sd.overrides_json(), ov_bytes).unwrap();
    let bad_verb = base_cmd(home.path(), &p.config_file)
        .args(["work-size", "bad"])
        .env("ZYGO_SESSION_DIR", &empty_sd.root)
        .env("ZYGO_URL", &dead_url)
        .output()
        .unwrap();
    assert_eq!(bad_verb.status.code(), Some(2));
    assert_eq!(std::fs::read(empty_sd.overrides_json()).unwrap(), ov_bytes);

    #[cfg(unix)]
    run_recorded_member_flow(&dead_url);

    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    assert_eq!(hits.load(Ordering::Relaxed), 0, "work-size CLI/launch must never connect to proxy");
}

#[cfg(unix)]
fn run_recorded_member_flow(dead_url: &str) {
    use std::os::unix::fs::PermissionsExt;

    let home = TempDir::new().unwrap();
    let root = home.path();
    let p = paths(root);
    let repo = root.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo.join(".zygo.toml"), "[plugins]\nwork_size = \"mk:sizing:units\"\n");
    git(&repo, &["add", ".zygo.toml"]);
    git(&repo, &["commit", "-q", "-m", "opt in work sizing"]);

    install_sizing_plugin(&p);
    write(
        &p.config_file,
        "[[marketplace]]\nname = 'zygo'\nref = ''\n[[marketplace]]\nname = 'mk'\nsource = '/x/mk'\nref = 'v1'\n[plugins]\nenable = ['mk:sizing']\n",
    );

    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let out_dir = root.join("records");
    std::fs::create_dir_all(&out_dir).unwrap();
    let zygo = env!("CARGO_BIN_EXE_zygo");
    let script = format!(
        r#"#!/bin/sh
set -e
if [ "$1" = --version ]; then printf '2.1.328\n'; exit 0; fi
if [ -n "${{ZYGO_URL+x}}" ]; then echo "unexpected ZYGO_URL" >&2; exit 9; fi
if [ -e "$ZYGO_SESSION_DIR/url" ]; then echo "unexpected session url" >&2; exit 9; fi
if [ -e "$ZYGO_SESSION_DIR/token" ]; then echo "unexpected session token" >&2; exit 9; fi
printf '%s' '{{"session_id":"11111111-1111-4111-8111-111111111111","source":"startup"}}' | '{zygo}' hook session-start >/dev/null
if [ -f "$ZYGO_SESSION_DIR/work-size.json" ]; then
  cp "$ZYGO_SESSION_DIR/work-size.json" '{out}/'/"$STEP"-file.json
fi
ZYGO_CONFIG='{root}/does-not-exist.toml' ZYGO_URL='{dead_url}' '{zygo}' work-size --json > '{out}/'/"$STEP"-cli.json
if [ "$STEP" = "flag" ]; then
  if '{zygo}' work-size bad 2>/dev/null; then exit 11; fi
  '{zygo}' work-size none > '{out}/set-none.out'
  cp "$ZYGO_SESSION_DIR/work-size.json" '{out}/flag-after-set-file.json'
  ZYGO_CONFIG='{root}/does-not-exist.toml' ZYGO_URL='{dead_url}' '{zygo}' work-size --json > '{out}/flag-after-set-cli.json'
  cp "$ZYGO_SESSION_DIR/overrides.json" '{out}/flag-overrides.json'
fi
"#,
        zygo = zygo,
        root = root.display(),
        out = out_dir.display(),
        dead_url = dead_url,
    );
    let agent = bin.join("claude");
    std::fs::write(&agent, script).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();

    let ws_id = "0123456789abcdef";
    let pane_key = "kaaaaaaaa";
    let ws_file = root.join(".local/state/zygo/workspaces").join(ws_id).join("workspace.json");
    let read_ws = || -> Workspace { serde_json::from_slice(&std::fs::read(&ws_file).unwrap()).unwrap() };
    let write_ws = |ws: &Workspace| {
        std::fs::create_dir_all(ws_file.parent().unwrap()).unwrap();
        std::fs::write(&ws_file, serde_json::to_vec(ws).unwrap()).unwrap();
    };
    let run_ws = |step: &str| {
        let out = base_cmd(root, &p.config_file)
            .args(["ws", "run", "--ws-id", ws_id, "--pane", pane_key])
            .current_dir(&repo)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("STEP", step)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(out.status.success(), "{step}: stdout={} stderr={}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        if step != "resume" {
            assert!(
                out_dir.join(format!("{step}-file.json")).exists(),
                "{step}: missing work-size.json; stderr={}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    };

    // Seed workspace with pane_work_size = units, local-only transport, no flag or session override.
    let mut rec = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
    rec.state = MemberState::Ended;
    rec.launch.transport = Some(Transport::LocalOnly);
    rec.launch.pane_work_size = Some("mk:sizing:units".into());
    rec.overrides = Some(json!({ "transport": "local-only", "results": false }));
    let mut ws = Workspace::new(ws_id);
    ws.name = "app".into();
    ws.tmux_session = "zygo-app".into();
    ws.common_dir = repo.join(".git");
    ws.main_root = repo.clone();
    ws.loadout = "solo".into();
    ws.phase = Phase::Up;
    ws.panes.push(zygo_workspace::state::Pane {
        key: pane_key.into(),
        window: 0,
        index: 0,
        active: true,
        cwd: repo.clone(),
        kind: zygo_workspace::state::PaneKind::Agent("claude-code".parse().unwrap()),
        name: None,
        extra: Default::default(),
    });
    ws.members.insert(pane_key.into(), rec);
    write_ws(&ws);

    // Step 1: Pane choice wins over unset flag/override; CLI returns exact JSON body consumed by child.
    run_ws("pane");
    let pane_file: Value = serde_json::from_slice(&std::fs::read(out_dir.join("pane-file.json")).unwrap()).unwrap();
    let pane_cli: Value = serde_json::from_slice(&std::fs::read(out_dir.join("pane-cli.json")).unwrap()).unwrap();
    assert_eq!(pane_cli, pane_file);
    assert_eq!(pane_file["id"], "mk:sizing:units");
    assert_eq!(pane_file["body"], "Estimate work in ◆ units.\n");

    // Step 2: Explicit flag overrides pane choice; setting `zygo work-size none` preserves unrelated overrides
    //         and does NOT mutate the running session's resolved work-size.json.
    let mut ws = read_ws();
    let r = ws.members.get_mut(pane_key).unwrap();
    r.state = MemberState::Ended;
    r.launch.work_size = Some("mk:sizing:points".into());
    write_ws(&ws);
    run_ws("flag");
    let flag_file: Value = serde_json::from_slice(&std::fs::read(out_dir.join("flag-file.json")).unwrap()).unwrap();
    let flag_cli: Value = serde_json::from_slice(&std::fs::read(out_dir.join("flag-cli.json")).unwrap()).unwrap();
    let after_file: Value = serde_json::from_slice(&std::fs::read(out_dir.join("flag-after-set-file.json")).unwrap()).unwrap();
    let after_cli: Value = serde_json::from_slice(&std::fs::read(out_dir.join("flag-after-set-cli.json")).unwrap()).unwrap();
    assert_eq!(flag_cli, flag_file);
    assert_eq!(flag_file["id"], "mk:sizing:points");
    assert_eq!(flag_file["body"], "Estimate work in ● points.\n");
    assert_eq!(after_file, flag_file, "running session work-size.json must not change on next-start edit");
    assert_eq!(after_cli, flag_file, "running session --json must still return active definition");

    let saved_ov: Value = serde_json::from_slice(&std::fs::read(out_dir.join("flag-overrides.json")).unwrap()).unwrap();
    assert_eq!(saved_ov["work_size"], "none");
    assert_eq!(saved_ov["transport"], "local-only");
    assert_eq!(saved_ov["results"], false);

    // Step 3: Member resume reads mirrored session override `none`, which beats both flag and pane.
    let mut ws_after = read_ws();
    let after_rec = &ws_after.members[pane_key];
    assert_eq!(after_rec.launch.pane_work_size.as_deref(), Some("mk:sizing:units"));
    assert_eq!(after_rec.launch.work_size.as_deref(), Some("mk:sizing:points"));
    assert_eq!(after_rec.overrides.as_ref().and_then(|v| v.get("work_size")).and_then(Value::as_str), Some("none"));
    assert_eq!(after_rec.overrides.as_ref().and_then(|v| v.get("results")).and_then(Value::as_bool), Some(false));

    ws_after.members.get_mut(pane_key).unwrap().state = MemberState::Resumable;
    write_ws(&ws_after);
    run_ws("resume");
    assert!(!out_dir.join("resume-file.json").exists(), "session override none must yield no work-size.json on resume");
    assert_eq!(std::fs::read_to_string(out_dir.join("resume-cli.json")).unwrap(), "null\n");
}
