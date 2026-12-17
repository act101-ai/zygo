use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo::cmd::learn;
use zygo::cmd::verbs::VerbCtx;
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_redact::learn::{default_redaction_config, FrictionEvent, FrictionKind, LearnStore};
use zygo_redact::{compile, DeadlinePolicy};

mod common;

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

fn child(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    common::scratch_home(&mut cmd, home);
    cmd.env("GIT_CEILING_DIRECTORIES", home.parent().unwrap_or(home));
    cmd.env_remove("ZYGO_SESSION_DIR");
    cmd.env_remove("ZYGO_SESSION");
    cmd.env_remove("ZYGO_AGENT");
    cmd.env_remove("CLAUDE_CONFIG_DIR");
    cmd.env_remove("ACT_CONFIG_DIR");
    cmd
}

fn run_zygo(home: &Path, cwd: &Path, args: &[&str], extra_env: &[(&str, &Path)]) -> Output {
    let mut cmd = child(home);
    cmd.current_dir(cwd).args(args).stdin(Stdio::null());
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    cmd.output().expect("run zygo")
}

fn slash_learn(home: &Path, cwd: &Path, session_dir: Option<&Path>, line: &str) -> String {
    let mut cmd = child(home);
    cmd.current_dir(cwd).args(["hook", "prompt"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(sd) = session_dir {
        cmd.env("ZYGO_SESSION_DIR", sd);
    }
    let mut child = cmd.spawn().unwrap();
    let payload = json!({ "hook_event_name": "UserPromptSubmit", "prompt": format!("/zygo:{line}") }).to_string();
    common::write_stdin(child.stdin.take().unwrap(), payload.as_bytes());
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["decision"], "block");
    v["reason"].as_str().unwrap().strip_prefix("zygo: ").unwrap().to_string()
}

fn git_init(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    let ok = Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" })
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git init {}", dir.display());
}

fn write_claude_pair(file: &Path, repo: &Path, session_id: &str, pairs: &[(&str, &str, &str, &str)]) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut lines = Vec::new();
    for (idx, (ts, bad_cmd, err_txt, good_cmd)) in pairs.iter().enumerate() {
        let id1 = format!("u{idx}a");
        let id2 = format!("u{idx}b");
        lines.push(
            json!({
                "type": "assistant",
                "cwd": repo,
                "sessionId": session_id,
                "timestamp": ts,
                "message": { "role": "assistant", "content": [{ "type": "tool_use", "id": id1, "name": "Bash", "input": { "command": bad_cmd } }] }
            })
            .to_string(),
        );
        lines.push(
            json!({
                "type": "user",
                "cwd": repo,
                "sessionId": session_id,
                "timestamp": ts,
                "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": id1, "is_error": true, "content": err_txt }] }
            })
            .to_string(),
        );
        lines.push(
            json!({
                "type": "assistant",
                "cwd": repo,
                "sessionId": session_id,
                "timestamp": ts,
                "message": { "role": "assistant", "content": [{ "type": "tool_use", "id": id2, "name": "Bash", "input": { "command": good_cmd } }] }
            })
            .to_string(),
        );
        lines.push(
            json!({
                "type": "user",
                "cwd": repo,
                "sessionId": session_id,
                "timestamp": ts,
                "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": id2, "is_error": false, "content": "ok" }] }
            })
            .to_string(),
        );
    }
    fs::write(file, lines.join("\n")).unwrap();
}

#[test]
fn learn_scans_transcripts_and_merges_0600_captures() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path();
    fs::write(home.join("config.toml"), "").unwrap();
    let p = paths(home);

    let repo_a = home.join("repo-a");
    let repo_b = home.join("repo-b");
    git_init(&repo_a);
    git_init(&repo_b);

    // Claude Code transcript in repo_a: 2x rg flag correction + 1x single ls correction + 1x old rg before --since.
    write_claude_pair(
        &home.join(".claude/projects/repo-a/s1.jsonl"),
        &repo_a,
        "s1",
        &[
            ("2026-12-01T10:00:00Z", "rg --bad-old x", "unknown flag --bad-old", "rg x"),
            ("2026-12-16T10:00:00Z", "rg --bad-flag x", "unknown flag --bad-flag", "rg x"),
            ("2026-12-16T10:01:00Z", "rg --bad-flag x", "unknown flag --bad-flag", "rg x"),
            ("2026-12-16T10:02:00Z", "ls /missing", "No such file or directory", "ls ."),
        ],
    );

    // OpenCode export transcript in repo_b: 2x git subcommand typo.
    let oc_dir = home.join(".local/share/opencode");
    fs::create_dir_all(&oc_dir).unwrap();
    let oc_export = json!({
        "info": { "id": "oc-1", "directory": repo_b, "time": { "created": 1797415200 } },
        "messages": [
            {
                "info": { "id": "m1", "agent": "main", "time": { "created": 1797415200 } },
                "parts": [
                    { "tool": "bash", "state": { "status": "error", "input": { "command": "git stauts" }, "error": "git: 'stauts' is not a git command." } },
                    { "tool": "bash", "state": { "status": "completed", "input": { "command": "git status" }, "output": "ok" } },
                    { "tool": "bash", "state": { "status": "error", "input": { "command": "git stauts" }, "error": "git: 'stauts' is not a git command." } },
                    { "tool": "bash", "state": { "status": "completed", "input": { "command": "git status" }, "output": "ok" } }
                ]
            }
        ]
    });
    fs::write(oc_dir.join("oc-1.json"), oc_export.to_string()).unwrap();

    // 0600 live friction captures in LearnStore for repo_a.
    let compiled = compile(&default_redaction_config()).unwrap();
    let policy = DeadlinePolicy::default();
    let store = LearnStore::new(p.learn_dir());
    let repo_a_str = fs::canonicalize(&repo_a).unwrap().to_string_lossy().into_owned();
    let ts_recent = 1797418800; // 2026-12-16+
    for i in 0..2 {
        store
            .append_redacted(
                &FrictionEvent {
                    ts: ts_recent + i,
                    session: "s-live".into(),
                    repo: Some(repo_a_str.clone()),
                    kind: FrictionKind::ContentRedaction { category: "content_profane".into(), token: "zorblax".into(), active_episode: false },
                },
                &compiled,
                &policy,
            )
            .unwrap();
        store
            .append_redacted(
                &FrictionEvent {
                    ts: ts_recent + 10 + i,
                    session: "s-live".into(),
                    repo: Some(repo_a_str.clone()),
                    kind: FrictionKind::ContentRedaction { category: "content_profane".into(), token: "stallword".into(), active_episode: true },
                },
                &compiled,
                &policy,
            )
            .unwrap();
        store
            .append_redacted(
                &FrictionEvent {
                    ts: ts_recent + 20 + i,
                    session: "s-live".into(),
                    repo: Some(repo_a_str.clone()),
                    kind: FrictionKind::GuardFriction {
                        guard: "scope".into(),
                        level: "enforce".into(),
                        tool: "Edit".into(),
                        summary: "outside work item".into(),
                        next_category: Some("delegate".into()),
                    },
                },
                &compiled,
                &policy,
            )
            .unwrap();
        store
            .append_redacted(
                &FrictionEvent {
                    ts: ts_recent + 30 + i,
                    session: "s-live".into(),
                    repo: Some(repo_a_str.clone()),
                    kind: FrictionKind::ShaperReadback {
                        command: "cargo".into(),
                        shaper: "cargo-build".into(),
                        tool: "result_search".into(),
                        pattern: Some("error[E0308]".into()),
                        range_kind: None,
                    },
                },
                &compiled,
                &policy,
            )
            .unwrap();
    }

    // Default run in repo_a: merges transcripts + captures, min_occurrences = 2, filters to repo_a.
    let out = run_zygo(home, &repo_a, &["learn"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    let md = String::from_utf8(out.stdout).unwrap();
    assert!(md.contains("rg --bad-flag x") && md.contains("rg x"), "{md}");
    assert!(!md.contains("ls /missing"), "single occurrence should be filtered out: {md}");
    assert!(!md.contains("git stauts"), "repo_b should be excluded without --all: {md}");
    assert!(md.contains("zorblax"), "{md}");
    assert!(md.contains("[redaction.content]") && md.contains("allow ="), "{md}");
    assert!(md.contains("stallword"), "{md}");
    assert!(md.contains("scope") && md.contains("delegate"), "{md}");
    assert!(md.contains("cargo-build") && md.contains("error[E0308]"), "{md}");

    // --min-occurrences 1 includes ls /missing.
    let out1 = run_zygo(home, &repo_a, &["learn", "--min-occurrences", "1"], &[]);
    assert_eq!(out1.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out1.stdout).contains("ls /missing"));

    // --min-occurrences 3 drops 2-occurrence findings.
    let out3 = run_zygo(home, &repo_a, &["learn", "--min-occurrences", "3"], &[]);
    assert_eq!(out3.status.code(), Some(0));
    assert!(!String::from_utf8_lossy(&out3.stdout).contains("rg --bad-flag x"));

    // --all includes repo_b.
    let out_all = run_zygo(home, &repo_a, &["learn", "--all"], &[]);
    assert_eq!(out_all.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out_all.stdout).contains("git stauts"));

    // --since excludes 2026-12-01 pair even with --min-occurrences 1.
    let out_since = run_zygo(home, &repo_a, &["learn", "--since", "2026-12-15", "--min-occurrences", "1"], &[]);
    assert_eq!(out_since.status.code(), Some(0));
    assert!(!String::from_utf8_lossy(&out_since.stdout).contains("rg --bad-old x"));

    // --json emits valid JSON with all four sections.
    let out_json = run_zygo(home, &repo_a, &["learn", "--json"], &[]);
    assert_eq!(out_json.status.code(), Some(0));
    let j: Value = serde_json::from_slice(&out_json.stdout).unwrap();
    assert!(j["cli_corrections"].as_array().unwrap().iter().any(|x| x["program"] == "rg"));
    assert!(j["content_redaction"]["allow_candidates"].as_array().unwrap().iter().any(|x| x["token"] == "zorblax"));
    assert!(j["content_redaction"]["episode_correlated"].as_array().unwrap().iter().any(|x| x["token"] == "stallword"));
    assert!(j["guard_friction"].as_array().unwrap().iter().any(|x| x["guard"] == "scope"));
    assert!(j["shaper_calibration"].as_array().unwrap().iter().any(|x| x["shaper"] == "cargo-build"));

    // Usage errors exit 2.
    assert_eq!(run_zygo(home, &repo_a, &["learn", "--since", "not-a-date"], &[]).status.code(), Some(2));
    assert_eq!(run_zygo(home, &repo_a, &["learn", "--min-occurrences", "0"], &[]).status.code(), Some(2));
}

#[test]
fn learn_redacts_secrets_and_fails_closed() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path();
    // User config adds a block secret rule (repo config does not define redaction patterns).
    fs::write(
        home.join("config.toml"),
        "[redaction]\n[[redaction.pattern]]\nid = \"tracer_block\"\npattern = \"TRACERBLK_[0-9]{6}\"\naction = \"block\"\n",
    )
    .unwrap();
    let repo = home.join("repo");
    git_init(&repo);

    let api_key = ["sk-", "ant-api03-", &"Ab1_".repeat(24)].concat();
    let blk = format!("TRACERBLK_{}", 123456);

    // act-lite store secret.
    let act_cfg = home.join("act");
    fs::create_dir_all(act_cfg.join("secrets")).unwrap();
    let act_secret = ["actlearn", "-secret99"].concat();
    let proj_id = zygo_redact::act_lite_store::project_id(&fs::canonicalize(&repo).unwrap());
    let act_file = act_cfg.join("secrets").join(format!("{proj_id}.env"));
    fs::write(&act_file, format!("MY_LEARN_SECRET={act_secret}\n")).unwrap();

    write_claude_pair(
        &home.join(".claude/projects/repo/s1.jsonl"),
        &repo,
        "s1",
        &[
            ("2026-12-16T10:00:00Z", &format!("curl --bad {api_key}"), "unknown flag --bad", &format!("curl {api_key}")),
            ("2026-12-16T10:01:00Z", &format!("curl --bad {api_key}"), "unknown flag --bad", &format!("curl {api_key}")),
            ("2026-12-16T10:02:00Z", &format!("mytool --bad {act_secret}"), "unknown flag --bad", &format!("mytool {act_secret}")),
            ("2026-12-16T10:03:00Z", &format!("mytool --bad {act_secret}"), "unknown flag --bad", &format!("mytool {act_secret}")),
            ("2026-12-16T10:04:00Z", &format!("npm instll {blk}"), "unknown command", &format!("npm install {blk}")),
            ("2026-12-16T10:05:00Z", &format!("npm instll {blk}"), "unknown command", &format!("npm install {blk}")),
        ],
    );

    // Even if a JSONL file in learn/ somehow contains a raw block secret, learn must fail closed on emission.
    let p = paths(home);
    fs::create_dir_all(p.learn_dir()).unwrap();
    let raw_ev = json!({
        "ts": 1797418800,
        "session": "s-raw",
        "repo": fs::canonicalize(&repo).unwrap().to_string_lossy(),
        "kind": "shaper_readback",
        "command": "cargo",
        "shaper": "cargo-build",
        "tool": "result_search",
        "pattern": blk
    });
    fs::write(p.learn_dir().join("s-raw.jsonl"), format!("{raw_ev}\n{raw_ev}\n")).unwrap();

    let out = run_zygo(home, &repo, &["learn"], &[("ACT_CONFIG_DIR", &act_cfg)]);
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(!text.contains(&api_key), "API key leaked: {text}");
    assert!(!text.contains(&act_secret), "act-lite secret leaked: {text}");
    assert!(!text.contains(&blk), "blocked secret leaked: {text}");
    assert!(text.contains("[REDACTED:anthropic_api_key]"), "{text}");
    assert!(text.contains("[REDACTED:act_lite_secret]"), "{text}");
    assert!(!text.contains("npm instll"), "blocked pair should be dropped: {text}");
    assert!(!text.contains("cargo-build"), "blocked readback should be dropped: {text}");

    // Corrupt act-lite store fails closed!
    fs::write(&act_file, "CORRUPT_LINE_NO_EQUALS\n").unwrap();
    let bad_out = run_zygo(home, &repo, &["learn"], &[("ACT_CONFIG_DIR", &act_cfg)]);
    assert_ne!(bad_out.status.code(), Some(0));
    assert!(bad_out.stdout.is_empty());
}

#[test]
fn learn_writes_atomically_only_with_output() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path();
    fs::write(home.join("config.toml"), "").unwrap();
    let repo = home.join("repo");
    git_init(&repo);

    write_claude_pair(
        &home.join(".claude/projects/repo/s1.jsonl"),
        &repo,
        "s1",
        &[
            ("2026-12-16T10:00:00Z", "rg --nope x", "unknown flag --nope", "rg x"),
            ("2026-12-16T10:01:00Z", "rg --nope x", "unknown flag --nope", "rg x"),
        ],
    );

    let out_dir = home.join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let target = out_dir.join("rules.md");

    // Without --output, writes nothing to disk.
    let no_out = run_zygo(home, &repo, &["learn"], &[]);
    assert_eq!(no_out.status.code(), Some(0));
    assert!(!target.exists());
    assert!(!repo.join("CLAUDE.md").exists());

    // With --output, writes atomically and leaves no .tmp files.
    let with_out = run_zygo(home, &repo, &["learn", "--output", target.to_str().unwrap()], &[]);
    assert_eq!(with_out.status.code(), Some(0), "{}", String::from_utf8_lossy(&with_out.stderr));
    let written = fs::read_to_string(&target).unwrap();
    assert!(written.contains("rg --nope x"), "{written}");
    let entries: Vec<_> = fs::read_dir(&out_dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(entries, ["rules.md"]);

    // Missing parent directory fails without creating partial files.
    let missing = out_dir.join("missing/rules.md");
    let fail = run_zygo(home, &repo, &["learn", "--output", missing.to_str().unwrap()], &[]);
    assert_ne!(fail.status.code(), Some(0));
    assert!(!missing.exists());
}

#[test]
fn learn_capture_switches_live_capture_and_slash_parity() {
    use std::sync::Arc;
    use zygo_config::{load, LoadContext};
    use zygo_core::Agent;
    use zygo_proxy::session::{LaunchMode, SessionRequest};
    use zygo_proxy::Proxy;

    let tmp = TempDir::new().unwrap();
    let home = tmp.path();
    fs::write(home.join("config.toml"), "").unwrap();
    let p = paths(home);
    let m = load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap();
    let h = Proxy::start_local(Arc::new(m)).unwrap();
    let g = h
        .create_session(SessionRequest {
            agent: "claude-code".parse::<Agent>().unwrap(),
            agent_version: "2.1.328".into(),
            profile: None,
            mode: LaunchMode::Key,
            repo: None,
            work: None,
            pane_learn_capture: None,
            learn_capture: None,
            stored_values: vec![],
            known_plugins: Default::default(),
            plugin_set: None,
        })
        .unwrap();
    let sd_path = p.sessions_dir.join(&g.session);
    let sd = SessionDir::new(sd_path.clone());
    sd.create().unwrap();
    sd.write_token(&g.token).unwrap();
    fs::write(sd.url(), h.url().as_str()).unwrap();
    SessionView { session: g.session.clone(), ..Default::default() }.save(&sd).unwrap();
    assert!(!h.session(&g.session).unwrap().learn_capture());

    // Outside session: capture shows off; capture on without --save exits 2.
    let st = run_zygo(home, home, &["learn", "capture"], &[]);
    assert_eq!(st.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&st.stdout).contains("off"));
    assert_eq!(slash_learn(home, home, None, "learn capture"), String::from_utf8_lossy(&st.stdout).trim_end());

    let need_save = run_zygo(home, home, &["learn", "capture", "on"], &[]);
    assert_eq!(need_save.status.code(), Some(2));
    assert_eq!(slash_learn(home, home, None, "learn capture on"), String::from_utf8_lossy(&need_save.stderr).trim_end());

    // Outside session with --save: updates config.toml, reset removes it.
    let save_on = run_zygo(home, home, &["learn", "capture", "on", "--save"], &[]);
    assert_eq!(save_on.status.code(), Some(0), "{}", String::from_utf8_lossy(&save_on.stderr));
    let cfg_txt = fs::read_to_string(&p.config_file).unwrap();
    assert!(cfg_txt.contains("capture = true"), "{cfg_txt}");

    let save_reset = run_zygo(home, home, &["learn", "capture", "reset", "--save"], &[]);
    assert_eq!(save_reset.status.code(), Some(0));
    let cfg_after = fs::read_to_string(&p.config_file).unwrap();
    assert!(!cfg_after.contains("capture"), "{cfg_after}");

    // Inside session: CLI and /zygo:learn produce identical replies, update overrides.json, AND patch the live proxy.
    let ses_on = run_zygo(home, home, &["learn", "capture", "on"], &[("ZYGO_SESSION_DIR", &sd_path)]);
    assert_eq!(ses_on.status.code(), Some(0), "{}", String::from_utf8_lossy(&ses_on.stderr));
    assert_eq!(String::from_utf8_lossy(&ses_on.stdout).trim_end(), "learn capture on for this session");
    assert_eq!(Overrides::load(&sd).learn_capture, Some(true));
    assert!(h.session(&g.session).unwrap().learn_capture(), "proxy session learn_capture must turn on via PATCH");

    let slash_off = slash_learn(home, home, Some(&sd_path), "learn capture off");
    assert_eq!(slash_off, "learn capture off for this session");
    assert_eq!(Overrides::load(&sd).learn_capture, Some(false));
    assert!(!h.session(&g.session).unwrap().learn_capture(), "proxy session learn_capture must turn off via PATCH");

    let slash_reset = slash_learn(home, home, Some(&sd_path), "learn capture reset");
    assert_eq!(slash_reset, "learn capture reset for this session");
    assert_eq!(Overrides::load(&sd).learn_capture, None);
    assert!(!h.session(&g.session).unwrap().learn_capture());

    // Direct Rust API seam: team lock (on proxy and config) refuses capture on and rolls back.
    let ctx = VerbCtx { slash: false, save: false, session_dir: Some(sd.clone()), paths: p.clone() };
    let team_lock: toml::Table = "[learn]\ncapture = false\n".parse().unwrap();
    let err = learn::run(&ctx, &["capture".into(), "on".into()], Some(team_lock)).unwrap_err();
    assert!(err.to_string().contains("team config"), "{err}");
    assert_eq!(Overrides::load(&sd).learn_capture, None);

    // Team-locked proxy (403 Refusal) rolls back overrides.json and --save config.toml.
    let m_lock = load(&LoadContext { paths: p.clone(), repo: None, team: Some("[learn]\ncapture = false\n".parse().unwrap()) }).unwrap();
    let h_lock = Proxy::start_local(Arc::new(m_lock)).unwrap();
    let g_lock = h_lock
        .create_session(SessionRequest {
            agent: "claude-code".parse::<Agent>().unwrap(),
            agent_version: "2.1.328".into(),
            profile: None,
            mode: LaunchMode::Key,
            repo: None,
            work: None,
            pane_learn_capture: None,
            learn_capture: None,
            stored_values: vec![],
            known_plugins: Default::default(),
            plugin_set: None,
        })
        .unwrap();
    let sd_lock = SessionDir::new(p.sessions_dir.join(&g_lock.session));
    sd_lock.create().unwrap();
    sd_lock.write_token(&g_lock.token).unwrap();
    fs::write(sd_lock.url(), h_lock.url().as_str()).unwrap();
    let ctx_lock = VerbCtx { slash: false, save: true, session_dir: Some(sd_lock.clone()), paths: p.clone() };
    let err_proxy = learn::run(&ctx_lock, &["capture".into(), "on".into()], None).unwrap_err();
    assert!(err_proxy.to_string().contains("learn failed"), "{err_proxy}");
    assert_eq!(Overrides::load(&sd_lock).learn_capture, None);
    assert!(!fs::read_to_string(&p.config_file).unwrap().contains("capture"));
}

#[test]
fn learn_capture_launch_flag_on_claude_and_opencode() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path();
    fs::write(home.join("config.toml"), "").unwrap();

    for client in ["claude", "opencode"] {
        let help = run_zygo(home, home, &[client, "--help"], &[]);
        assert_eq!(help.status.code(), Some(0));
        let help_txt = String::from_utf8_lossy(&help.stdout);
        assert!(help_txt.contains("--learn-capture"), "{client} help missing --learn-capture:\n{help_txt}");

        let bad = run_zygo(home, home, &[client, "--learn-capture", "maybe"], &[]);
        assert_eq!(bad.status.code(), Some(2), "{client} bad --learn-capture should exit 2");
        assert!(String::from_utf8_lossy(&bad.stderr).contains("--learn-capture"), "{}", String::from_utf8_lossy(&bad.stderr));
    }
}

#[test]
fn loadout_pane_and_member_learn_capture_wire_through_workspace_and_resume() {
    use std::collections::BTreeMap;
    use zygo_config::repo_def::{repository_loadout, Definition, MemberDef, Pin, WorkspaceFile};
    use zygo_core::Agent;
    use zygo_workspace::loadout::{resolve, resolve_repository, PaneKind};
    use zygo_workspace::up::testing::fresh_member;

    let def = Definition {
        workspace: Some(WorkspaceFile {
            version: 1,
            layout: None,
            members: BTreeMap::from([(
                "lead".to_string(),
                MemberDef { kind: Some("claude-code".into()), job: Some("orchestrator".into()), learn_capture: Some(true), ..MemberDef::default() },
            )]),
        }),
        profiles: BTreeMap::new(),
        filters: None,
    };
    let l = repository_loadout(&def).unwrap();
    let pin = Pin::new("c".repeat(40), "d".repeat(64));
    let plan = resolve_repository(&l, &pin, Path::new("/srv/app"), &[]).unwrap();
    assert_eq!(plan.windows[0].panes[0].learn_capture, Some(true));

    let rec = fresh_member("claude-code".parse::<Agent>().unwrap(), &plan.windows[0].panes[0]);
    assert_eq!(rec.launch.learn_capture, Some(true));

    // User [loadout.<name>.window.pane] learn_capture = false overrides into PlanPane and fresh_member.
    let mut cfg = zygo_config::Config::default();
    let mut pane = zygo_config::LoadoutPane { kind: "opencode".into(), learn_capture: Some(toml::Value::Boolean(false)), ..Default::default() };
    pane.name = Some("dev".into());
    cfg.loadout.insert(
        "pair".into(),
        zygo_config::Loadout { slice: None, window: vec![zygo_config::LoadoutWindow { name: None, layout: None, pane: vec![pane] }] },
    );
    let user_plan = resolve(&cfg, Some("pair"), Path::new("/srv/app"), &[]).unwrap();
    let pp = &user_plan.windows[0].panes[0];
    assert!(matches!(pp.kind, PaneKind::Agent(_)));
    assert_eq!(pp.learn_capture, Some(false));
    let oc_rec = fresh_member("opencode".parse::<Agent>().unwrap(), pp);
    assert_eq!(oc_rec.launch.learn_capture, Some(false));
}

#[test]
fn learn_clear_and_gc_clean_captured_files() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path();
    fs::write(home.join("config.toml"), "").unwrap();
    let p = paths(home);
    let compiled = compile(&default_redaction_config()).unwrap();
    let policy = DeadlinePolicy::default();

    let seed = |sid: &str| {
        LearnStore::new(p.learn_dir())
            .append_redacted(
                &FrictionEvent {
                    ts: 1797418800,
                    session: sid.into(),
                    repo: None,
                    kind: FrictionKind::ContentRedaction { category: "content_profane".into(), token: "zorblax".into(), active_episode: false },
                },
                &compiled,
                &policy,
            )
            .unwrap();
        let ls_dir = p.sessions_dir.join(sid).join("learn-state");
        fs::create_dir_all(ls_dir.join("cli")).unwrap();
        fs::create_dir_all(ls_dir.join("guard")).unwrap();
        fs::create_dir_all(ls_dir.join("shaped")).unwrap();
        fs::write(ls_dir.join("cli/claude-code.json"), "{}").unwrap();
        fs::write(ls_dir.join("guard/claude-code.json"), "{}").unwrap();
        fs::write(ls_dir.join("shaped/r1.json"), "{}").unwrap();
    };

    // 1. zygo learn clear cleans both learn/ and learn-state/.
    seed("S1");
    let cleared = run_zygo(home, home, &["learn", "clear"], &[]);
    assert_eq!(cleared.status.code(), Some(0), "{}", String::from_utf8_lossy(&cleared.stderr));
    assert!(!p.learn_dir().join("S1.jsonl").exists());
    assert!(!p.sessions_dir.join("S1/learn-state").exists());

    // Slash form /zygo:learn clear also cleans them.
    seed("S2");
    let slash_cleared = slash_learn(home, home, None, "learn clear");
    assert!(slash_cleared.contains("cleared"), "{slash_cleared}");
    assert!(!p.learn_dir().join("S2.jsonl").exists());
    assert!(!p.sessions_dir.join("S2/learn-state").exists());

    // 2. zygo gc prunes stale (>24h) learn/ and learn-state/ files, keeping fresh ones and honoring --dry-run.
    seed("S-stale");
    seed("S-fresh");
    let old_time = SystemTime::now() - Duration::from_secs(48 * 3600);
    let stale_jsonl = p.learn_dir().join("S-stale.jsonl");
    let stale_state = p.sessions_dir.join("S-stale/learn-state");
    fs::File::options().write(true).open(&stale_jsonl).unwrap().set_modified(old_time).unwrap();
    for rel in ["cli/claude-code.json", "guard/claude-code.json", "shaped/r1.json"] {
        fs::File::options().write(true).open(stale_state.join(rel)).unwrap().set_modified(old_time).unwrap();
    }
    // Keep S-stale session dir recent via a marker file so results::sweep doesn't remove the whole session dir first,
    // proving gc directly sweeps stale learn-state/ too.
    fs::write(p.sessions_dir.join("S-stale/keep.txt"), "recent").unwrap();

    let dry = run_zygo(home, home, &["gc", "--dry-run", "--json"], &[]);
    assert_eq!(dry.status.code(), Some(0));
    let dry_j: Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert!(dry_j["learn"]["files"].as_u64().unwrap_or(0) >= 1, "{dry_j}");
    assert!(stale_jsonl.exists());
    assert!(stale_state.exists());

    let gc = run_zygo(home, home, &["gc"], &[]);
    assert_eq!(gc.status.code(), Some(0), "{}", String::from_utf8_lossy(&gc.stderr));
    assert!(!stale_jsonl.exists(), "stale learn jsonl should be removed");
    assert!(!stale_state.exists(), "stale learn-state should be removed");
    assert!(p.learn_dir().join("S-fresh.jsonl").exists(), "fresh learn jsonl should stay");
    assert!(p.sessions_dir.join("S-fresh/learn-state").exists(), "fresh learn-state should stay");
}
