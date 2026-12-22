//! The doctor check table `DOCTOR_CHECKS` (feature modules design FM§6.9, acceptance item 21; node FM-15).
use std::ffi::OsString;
use std::path::Path;
use std::process::Output;
#[cfg(unix)]
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use zygo::cmd::doctor::{definition_lines, lines_with, report, DoctorCheck, DoctorCtx, Env, Probe, DOCTOR_CHECKS};
use zygo_config::keys::MemStore;
use zygo_config::repo_def::{GitRunner, SystemGit};
use zygo_config::{load, LoadContext, Merged};
use zygo_core::module::{declared, gate_of, order, Contribution, HostCtx, Toggles};
use zygo_core::paths::Paths;
use zygo_core::registry::{table_faults, Words};
use zygo_core::Agent;
use zygo_hooks::mail_sync::{SyncPaths, TWIN_CHECK, TWIN_LINE};
use zygo_workspace::mux::MuxError;
use zygo_workspace::state::Store;

/// The command of `zygo doctor` in a temporary home whose `config.toml` holds `config`, with an empty `PATH` directory
/// (no probe finds a program, and no `git`).
#[cfg(unix)]
fn doctor_cmd(d: &Path, config: &str) -> Command {
    std::fs::write(d.join("config.toml"), config).unwrap();
    let bin = d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    cmd.arg("doctor")
        .env("HOME", d)
        .env("LOCALAPPDATA", d)
        .env("APPDATA", d)
        .env("ZYGO_CONFIG", d.join("config.toml"))
        .env("PATH", &bin)
        .env("CLAUDE_CONFIG_DIR", d.join("claude"))
        .env_remove("ZYGO_SESSION_DIR")
        .env_remove("ZYGO_AGENT")
        .env_remove("ZYGO_WORKSPACE")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .current_dir(d)
        .stdin(Stdio::null());
    cmd
}

/// The update line of `zygo doctor` when `update.json` holds the version 9999.0.0.
fn update_line() -> String {
    format!("update: zygo 9999.0.0 is available (you have {}); run zygo update", env!("CARGO_PKG_VERSION"))
}

/// Writes `update.json` with the version 9999.0.0 into the cache folder `cache`.
fn update_json(cache: &Path) {
    std::fs::create_dir_all(cache).unwrap();
    std::fs::write(cache.join("update.json"), r#"{"checked_at":1,"latest":"9999.0.0","skip":null}"#).unwrap();
}

#[cfg(unix)]
#[test] // acceptance item 21: `run` prints the lines of all checks, in `order::DOCTOR` order; the update line is last
fn doctortable_run_prints_the_lines_of_all_checks() {
    let d = TempDir::new().unwrap();
    let pool = d.path().join("pool");
    for sub in ["a", "b"] {
        std::fs::create_dir_all(pool.join(sub)).unwrap();
    }
    update_json(&d.path().join(".cache/zygo"));
    let o = doctor_cmd(d.path(), &format!("[workspace]\npool = \"{}\"\n", pool.display())).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let l: Vec<&str> = out.lines().collect();
    let at = |pre: &str| l.iter().position(|x| x.starts_with(pre)).unwrap_or_else(|| panic!("{pre}: {out}"));
    let pos: Vec<usize> = [
        "agent claude-code",
        "agent opencode",
        "act-lite: not found",
        "tmux: not found",
        "secret store",
        "server: local mode",
        "plugin store",
        "icons: ",
        "repo policy: defaults",
        "workspace files: unread (git not found)",
        "pool: ",
    ]
    .iter()
    .map(|x| at(x))
    .collect();
    assert!(pos.windows(2).all(|w| w[0] < w[1]), "{pos:?}: {out}");
    assert_eq!(l[at("pool: ")], format!("pool: {}: 2 directories", pool.display()), "{out}");
    assert_eq!(l.last().copied(), Some(update_line().as_str()), "{out}");
}

fn paths(root: &Path) -> Paths {
    Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    }
}
fn no_env(_: &str) -> Option<OsString> {
    None
}
fn never(_: &str) -> Probe {
    Probe::NotFound
}

const WORDS: Words = Words { entry: "doctor check", table: "DOCTOR_CHECKS", set: "the module registry" };

/// The rows of `report` (FM§6.9 "the first ten": `preview` directly after `icons`, D57 (c), D82 (a)).
const IN_REPORT: [&str; 10] = ["agents", "act-lite", "tmux", "secret-store", "providers", "server", "plugins", "icons", "preview", "repo-policy"];

fn rows() -> Vec<&'static str> {
    DOCTOR_CHECKS.iter().map(|c| c.name).collect()
}

fn row(name: &str) -> &'static DoctorCheck {
    DOCTOR_CHECKS.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no row {name}"))
}

/// The merged config of `config.toml` of `p` that holds `text`.
fn merged(p: &Paths, text: &str) -> Merged {
    std::fs::write(&p.config_file, text).unwrap();
    load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap()
}

/// One provider with a key reference.
const ONE_PROVIDER: &str = "[[model]]\nid = \"m1\"\n[model.facts]\nreasoning = \"always\"\neffort_levels = [\"low\", \"high\"]\ncontext_window = 200000\nmax_output_tokens = 64000\n[[model.route]]\nprovider = \"acme\"\nupstream_model = \"u\"\n[provider.acme]\nbase_url = \"https://p.example.invalid\"\ndialects = [\"anthropic\"]\nkey = \"env:ZYGO_FM15_KEY\"\n";

const ALL_OFF: &str = "[features]\nresults = false\nwork_units = false\ncompact_tool = false\nworkspace_tool = false\nmail = false\n";

fn stub_env<'a>(p: &'a Paths, secrets: &'a MemStore, env: &'a dyn Fn(&str) -> Option<OsString>) -> Env<'a> {
    Env {
        paths: p,
        repo: None,
        search_path: None,
        claude_config_dir: None,
        secrets,
        env,
        probe: &never,
        server: None,
        tmux: Err(MuxError::TimedOut),
        tty: false,
    }
}

/// A `GitRunner` that fails each call and spawns nothing.
struct NoGit;
impl GitRunner for NoGit {
    fn git(&self, _: &Path, _: &[&str], _: Instant) -> Result<Output, String> {
        Err("failed".into())
    }
}

#[test] // FM§6.9 "Each table has its `table_faults` test"; HC§6.7 rule 3
fn doctortable_rows_match_the_declared_doctor_checks() {
    let declared = declared(Contribution::DoctorCheck);
    assert_eq!(table_faults(&WORDS, &declared, &rows()), Vec::<String>::new());
    assert_eq!(rows(), order::DOCTOR, "one row for each name of order::DOCTOR, in that order");
    let mut planted = declared.clone();
    planted.push("planted");
    assert_eq!(table_faults(&WORDS, &planted, &rows()), ["doctor check planted: no row in the DOCTOR_CHECKS table"]);
}

#[test] // FM§6.9, D57 (c): `in_report` is true for each row but `workspace-files`, `verification` and `mail-twin`
fn doctortable_in_report_is_each_row_but_workspace_files_and_mail_twin() {
    let names: Vec<&str> = DOCTOR_CHECKS.iter().filter(|c| c.in_report).map(|c| c.name).collect();
    assert_eq!(names, IN_REPORT);
    assert_eq!(rows()[..IN_REPORT.len()], IN_REPORT, "the report rows are the first rows");
}

#[test] // acceptance item 21: `report` gives exactly the lines of the checks with `in_report: true`, in order
fn doctortable_report_gives_the_in_report_lines_in_order() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let m = merged(&p, ONE_PROVIDER);
    let secrets = MemStore::new();
    let env = stub_env(&p, &secrets, &no_env);
    let ctx = DoctorCtx { env: &env, merged: &m, cwd: None, git: &SystemGit };
    let want: Vec<String> = DOCTOR_CHECKS.iter().filter(|c| c.in_report).flat_map(|c| (c.lines)(&ctx)).collect();
    assert_eq!(report(&env, &m), want);
    for name in ["agents", "act-lite", "tmux", "secret-store", "server", "icons", "repo-policy"] {
        assert!(!(row(name).lines)(&ctx).is_empty(), "row {name} gives no line");
    }
    let providers = (row("providers").lines)(&ctx);
    assert!(providers.iter().any(|x| x == "provider acme: env:ZYGO_FM15_KEY unset"), "{providers:?}");
}

#[test] // FM§6.9 "The gate", FM-D16: each check is of an `Always` module, so no module toggle stops one
fn doctortable_all_module_toggles_off_still_give_each_check() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let secrets = MemStore::new();
    let env = stub_env(&p, &secrets, &no_env);
    let on = report(&env, &merged(&p, ONE_PROVIDER));
    let m = merged(&p, &format!("{ALL_OFF}{ONE_PROVIDER}"));
    assert_eq!(report(&env, &m), on);
    let config = |k: &str| m.config.features.toggle(k);
    let view = || None;
    let overrides = || None;
    let host = HostCtx::new(Agent::DEFAULT, false, Toggles::new(&config, &view, &overrides));
    for name in order::DOCTOR {
        let (module, gate) = gate_of(Contribution::DoctorCheck, name).unwrap_or_else(|| panic!("no gate for {name}"));
        assert!(host.active(module, gate), "{name} is off");
    }
}

#[test] // acceptance item 21: the lines of `workspace-files` are those of `definition_lines`, the pool lines included
fn doctortable_workspace_files_lines_are_definition_lines() {
    let d = TempDir::new().unwrap();
    let p = paths(&d.path().join("home"));
    let cwd = d.path().join("here");
    let pool = d.path().join("pool");
    std::fs::create_dir_all(&cwd).unwrap();
    for sub in ["a", "b"] {
        std::fs::create_dir_all(pool.join(sub)).unwrap();
    }
    std::fs::create_dir_all(d.path().join("home")).unwrap();
    let m = merged(&p, &format!("[workspace]\npool = \"{}\"\n", pool.display()));
    let secrets = MemStore::new();
    let env = stub_env(&p, &secrets, &no_env);
    let ctx = DoctorCtx { env: &env, merged: &m, cwd: Some(cwd.clone()), git: &NoGit };
    let got = (row("workspace-files").lines)(&ctx);
    assert_eq!(got, definition_lines(&cwd, &m, &p.approvals_file, &p.workspace_cache_dir(), &NoGit));
    assert!(got.contains(&format!("pool: {}: 2 directories", pool.display())), "{got:?}");
    let none = DoctorCtx { cwd: None, ..ctx };
    assert_eq!((row("workspace-files").lines)(&none), Vec::<String>::new());
}

#[test] // DR-1 (phase5:84): the update line is the declared check `update`, with or without a cwd; `mail-twin` has none
fn doctortable_update_check_gives_the_update_line() {
    let d = TempDir::new().unwrap();
    let p = paths(&d.path().join("home"));
    let cwd = d.path().join("here");
    std::fs::create_dir_all(&cwd).unwrap();
    let m = merged_in(&p);
    let secrets = MemStore::new();
    let ws = |n: &str| (n == "ZYGO_WORKSPACE").then(|| OsString::from("nothex"));
    let env = stub_env(&p, &secrets, &ws);
    let with = DoctorCtx { env: &env, merged: &m, cwd: Some(cwd.clone()), git: &NoGit };
    let without = DoctorCtx { env: &env, merged: &m, cwd: None, git: &NoGit };
    assert_eq!((row("update").lines)(&with), Vec::<String>::new());
    assert_eq!((row("update").lines)(&without), Vec::<String>::new());
    update_json(&p.cache_dir);
    assert_eq!((row("update").lines)(&with), [update_line()]);
    assert_eq!((row("update").lines)(&without), [update_line()]);
    assert_eq!((row("mail-twin").lines)(&with), Vec::<String>::new());
}

#[test] // DR-1: with a twin state and a pending update, the twin line comes first and the update line is last
fn doctortable_update_comes_after_the_twin_line() {
    const ID: &str = "0123456789abcdef";
    let d = TempDir::new().unwrap();
    let p = paths(&d.path().join("home"));
    let cwd = d.path().join("here");
    std::fs::create_dir_all(&cwd).unwrap();
    let m = merged_in(&p);
    Store::open(&p, ID)
        .update(Duration::from_secs(5), &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            Ok(())
        })
        .unwrap();
    let sp = SyncPaths::new(&p, ID).unwrap();
    zygo_workspace::mail::ensure_mail_dir(&sp.mail).unwrap();
    zygo_workspace::mail::ensure_mail_dir(&sp.sync).unwrap();
    std::fs::write(&sp.state, serde_json::json!({ "last_error": TWIN_CHECK }).to_string()).unwrap();
    update_json(&p.cache_dir);
    let secrets = MemStore::new();
    let ws = |n: &str| (n == "ZYGO_WORKSPACE").then(|| OsString::from(ID));
    let env = stub_env(&p, &secrets, &ws);
    let ctx = DoctorCtx { env: &env, merged: &m, cwd: Some(cwd), git: &NoGit };
    // PH-23: the twin line is the line of the doctor check `mail-twin` of the plugin `zygo-workspace`
    // (`plugins/zygo-workspace/tests/doctor.rs`); the core row `update` gives the update line, after the plugin's line.
    assert_eq!((row("update").lines)(&ctx), [update_line()]);
    assert_eq!((row("mail-twin").lines)(&ctx), Vec::<String>::new());
    let plugin = [("mail-twin".to_string(), TWIN_LINE.to_string())];
    let both: Vec<String> = lines_with(&ctx, &plugin).into_iter().filter(|l| l == TWIN_LINE || l.starts_with("update:")).collect();
    assert_eq!(both, [TWIN_LINE.to_string(), update_line()]);
}

#[test] // FM§6.9: `report` gives the rows with `in_report` only; the update line is not in it
fn doctortable_report_gives_no_line_of_a_row_out_of_the_report() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let m = merged(&p, "");
    update_json(&p.cache_dir);
    let secrets = MemStore::new();
    let env = stub_env(&p, &secrets, &no_env);
    let l = report(&env, &m);
    assert!(!l.iter().any(|x| x.starts_with("update:")), "{l:?}");
}

/// The merged config of an empty `config.toml` of `p`.
fn merged_in(p: &Paths) -> Merged {
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    merged(p, "")
}

#[test] // FM§6.9: `report` and `run` walk the table; they hold no block of one check
fn doctortable_report_and_run_hold_no_check_block() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/cmd/doctor.rs")).unwrap();
    let body = |sig: &str| {
        let start = src.find(sig).unwrap_or_else(|| panic!("{sig}"));
        src[start..start + src[start..].find("\n}\n").expect("end of the function")].to_string()
    };
    let marks = [
        "agent_lines",
        "compiled_act_lite_version",
        "MIN_VERSION",
        ".backend()",
        ".catalog",
        "\"server: ",
        "plugin_lines",
        "icon_line",
        "Policy::resolve",
        "definition_lines",
        "twin_line",
        "workspace_of",
        "update_line",
    ];
    for sig in ["pub fn report(", "pub fn run("] {
        let b = body(sig);
        for mark in marks {
            assert!(!b.contains(mark), "{sig} holds a check block ({mark})");
        }
        let code: Vec<&str> = b.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
        for add in [".push(", ".extend("] {
            let found: Vec<&&str> = code.iter().filter(|l| l.contains(add)).collect();
            assert!(found.is_empty(), "{sig} adds lines ({add:?}): {found:?}");
        }
        assert!(b.contains("check_lines("), "{sig} does not walk DOCTOR_CHECKS");
    }
}

/// PH-23: `zygo doctor` prints the twin line of the doctor check `mail-twin` of the plugin `zygo-workspace` at the place
/// `mail-twin`, once, for the workspace of `ZYGO_WORKSPACE` whose sync state names the twin check.
#[cfg(unix)]
#[test]
#[ignore = "timing: a debug zygo doctor runs for 30 s and more"]
fn doctortable_the_plugin_gives_the_twin_line() {
    const ID: &str = "0123456789abcdef";
    let d = TempDir::new().unwrap();
    // The built-in marketplace is off (`common::NO_MARKETPLACE`): no sync.
    let mut cmd = doctor_cmd(d.path(), "[[marketplace]]\nname = \"zygo\"\nref = \"\"\n");
    let home = d.path();
    let p = Paths {
        config_file: home.join("config.toml"),
        sessions_dir: home.join(".cache/zygo/sessions"),
        marketplaces_dir: home.join(".cache/zygo/marketplaces"),
        plugin_store: home.join(".local/share/zygo/plugins"),
        approvals_file: home.join(".local/share/zygo/approvals.toml"),
        usage_db: home.join(".local/share/zygo/usage.db"),
        cache_dir: home.join(".cache/zygo"),
        data_dir: home.join(".local/share/zygo"),
    };
    zygo_plugins::testing::install_default_set(&p).unwrap();
    Store::open(&p, ID)
        .update(Duration::from_secs(5), &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            Ok(())
        })
        .unwrap();
    let sp = SyncPaths::new(&p, ID).unwrap();
    zygo_workspace::mail::ensure_mail_dir(&sp.mail).unwrap();
    zygo_workspace::mail::ensure_mail_dir(&sp.sync).unwrap();
    std::fs::write(&sp.state, serde_json::json!({ "last_error": TWIN_CHECK }).to_string()).unwrap();
    // The test process's `HOME` is not `home`, so `Paths::state_dir` put the state under `<data_dir>/state`; the zygo
    // run's state folder is `<home>/.local/state/zygo`.
    std::fs::create_dir_all(home.join(".local/state")).unwrap();
    std::fs::rename(p.data_dir.join("state"), home.join(".local/state/zygo")).unwrap();
    let o = cmd.env("ZYGO_WORKSPACE", ID).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(out.lines().filter(|l| *l == TWIN_LINE).count(), 1, "{out}{}", String::from_utf8_lossy(&o.stderr));
}
