//! The guard registry (FM§6.10, D48): `GUARDS` against the declared guards, `Guard::ALL`, the table values, the levels
//! and names of today, the no-policy path, and the walk of `guard_tool`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use zygo_config::{Level, LoadContext, Merged};
use zygo_core::{
    hook::{HookInput, HookOutput},
    module::{declared, order, Contribution},
    paths::Paths,
    registry::{table_faults, Words},
    session_dir::SessionDir,
    session_view::SessionView,
    Agent,
};
use zygo_work::{
    guards::{self, LevelRule, GUARDS},
    hooks::HookCtx,
    log::{self, Kind, LogLine},
    policy::{Guard, Policy},
    WorkItem,
};

const WORDS: Words = Words { entry: "guard", table: "GUARDS", set: "the module registry" };

fn rows() -> Vec<&'static str> {
    GUARDS.iter().map(|r| r.name).collect()
}

#[test]
fn guardtable_rows_match_the_declared_guards() {
    assert_eq!(table_faults(&WORDS, &declared(Contribution::Guard), &rows()), Vec::<String>::new());
}

#[test]
fn guardtable_planted_declared_guard_with_no_row_is_a_fault() {
    let mut names = declared(Contribution::Guard);
    names.push("planted");
    assert_eq!(table_faults(&WORDS, &names, &rows()), vec!["guard planted: no row in the GUARDS table".to_string()]);
}

#[test]
fn guardtable_each_guard_of_all_has_one_row() {
    for g in Guard::ALL {
        assert_eq!(GUARDS.iter().filter(|r| r.id == g).count(), 1, "{g:?}");
    }
    assert_eq!(GUARDS.len(), Guard::ALL.len());
    assert_eq!(GUARDS.iter().map(|r| r.id).collect::<Vec<_>>(), Guard::ALL.to_vec());
}

/// A new variant does not compile until it has an arm; its index is out of bounds until `ALL` has it.
#[test]
fn guardtable_all_has_every_guard() {
    fn at(g: Guard) -> Guard {
        match g {
            Guard::Redaction => Guard::ALL[0],
            Guard::Attribution => Guard::ALL[1],
            Guard::Scope => Guard::ALL[2],
            Guard::Navigation => Guard::ALL[3],
            Guard::Output => Guard::ALL[4],
            Guard::Trailers => Guard::ALL[5],
            Guard::Claims => Guard::ALL[6],
            Guard::Repeat => Guard::ALL[7],
            Guard::Dispositions => Guard::ALL[8],
            Guard::Lead => Guard::ALL[9],
        }
    }
    for g in Guard::ALL {
        assert_eq!(at(g), g);
    }
}

#[test]
fn guardtable_rows_are_in_order_with_the_table() {
    assert_eq!(rows(), order::GUARDS.to_vec());
    let got: Vec<(&str, LevelRule, bool)> = GUARDS.iter().map(|r| (r.name, r.level, r.pre_tool.is_some())).collect();
    let want = vec![
        ("redaction", LevelRule::Fixed(Level::Enforce), true),
        ("attribution", LevelRule::Fixed(Level::Enforce), true),
        // PH-24: the `PreToolUse` checks of `scope` and `trailers` are of the plugin `zygo-work`; the rows keep the
        // level rule that the chain gives them.
        ("scope", LevelRule::Policy, false),
        ("navigation", LevelRule::Policy, true),
        ("output", LevelRule::Policy, true),
        ("trailers", LevelRule::Policy, false),
        ("claims", LevelRule::Policy, false),
        ("repeat", LevelRule::Fixed(Level::Monitor), false),
        ("dispositions", LevelRule::Policy, false),
        ("lead", LevelRule::Fixed(Level::Enforce), false),
    ];
    assert_eq!(got, want);
}

#[test]
fn guardtable_name_gives_the_names_of_today() {
    let want = [
        (Guard::Claims, "claims"),
        (Guard::Scope, "scope"),
        (Guard::Navigation, "navigation"),
        (Guard::Output, "output"),
        (Guard::Trailers, "trailers"),
        (Guard::Repeat, "repeat"),
        (Guard::Dispositions, "dispositions"),
        (Guard::Lead, "lead"),
        (Guard::Redaction, "redaction"),
        (Guard::Attribution, "attribution"),
    ];
    for (g, n) in want {
        assert_eq!(g.name(), n);
    }
}

fn merged(user: &str) -> Merged {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    std::fs::write(p.join("config.toml"), user).unwrap();
    let paths = Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    };
    zygo_config::load(&LoadContext { paths, repo: None, team: None }).unwrap()
}

#[test]
fn guardtable_level_gives_the_levels_of_today() {
    let d = tempfile::tempdir().unwrap();
    let p = Policy::resolve(&merged(""), d.path());
    let want = [
        (Guard::Claims, Level::Monitor),
        (Guard::Scope, Level::Monitor),
        (Guard::Navigation, Level::Monitor),
        (Guard::Output, Level::Monitor),
        (Guard::Trailers, Level::Notify),
        (Guard::Repeat, Level::Monitor),
        (Guard::Dispositions, Level::Enforce),
        (Guard::Lead, Level::Enforce),
        (Guard::Redaction, Level::Enforce),
        (Guard::Attribution, Level::Enforce),
    ];
    for (g, l) in want {
        assert_eq!(p.level(g), l, "default {g:?}");
    }
    let all = ["claims", "scope", "navigation", "output", "trailers", "repeat", "dispositions"]
        .iter()
        .map(|k| format!("{k} = \"enforce\"\n"))
        .collect::<String>();
    let p = Policy::resolve(&merged(&format!("[guards]\n{all}")), d.path());
    for g in Guard::ALL {
        let l = if g == Guard::Repeat { Level::Monitor } else { Level::Enforce };
        assert_eq!(p.level(g), l, "enforce {g:?}");
    }
}

struct Env {
    t: tempfile::TempDir,
    sd: SessionDir,
    repo: PathBuf,
}

fn env() -> Env {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(base).unwrap();
    let t = tempfile::tempdir_in(base).unwrap();
    let sd = SessionDir::new(t.path().join("sessions").join("S1"));
    sd.create().unwrap();
    SessionView {
        session: "S1".into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        work_units: true,
        results: true,
        compact_tool: true,
        ..Default::default()
    }
    .save(&sd)
    .unwrap();
    let repo = t.path().join("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    work_plugin(&sd);
    Env { t, sd, repo }
}

/// PH-24: the session's `plugins.json` names the build of the plugin `zygo-work` (`scripts/build-plugins.sh`), whose
/// guards `scope` and `trailers` run in the chain; its digest is the SHA-256 of its component.
fn work_plugin(sd: &SessionDir) {
    use sha2::Digest;
    let built = std::env::var_os("ZYGO_PLUGINS_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"));
    let dir = built.join("zygo-work");
    let wasm = std::fs::read(dir.join("zygo/plugin.wasm")).expect("the build of zygo-work: run scripts/build-plugins.sh");
    let plugin = zygo_core::plugin_set::ActivePlugin {
        name: "zygo-work".into(),
        marketplace: "zygo-default-set".into(),
        version: "1.0.0".into(),
        digest: hex::encode(sha2::Sha256::digest(&wasm)),
        interface: 1,
        toggle: Some("work_units".into()),
        store_dir: dir,
        config: String::new(),
    };
    zygo_core::plugin_set::ActiveSet { set_id: "default-set".into(), plugins: vec![plugin], toggles: vec!["work_units".into()] }.save(sd).unwrap();
}

fn no_item(_: &Path, _: &Merged) -> Option<WorkItem> {
    None
}
fn quiet(_: &str) {}
fn ctx<'a>(e: &'a Env, config: &'a dyn Fn(&Path) -> Option<Merged>) -> HookCtx<'a> {
    HookCtx {
        session_dir: &e.sd,
        session: "S1".into(),
        usage_db: e.t.path().join("usage.db"),
        now: 1000,
        config,
        item: &no_item,
        warn: &quiet,
        temp_roots: vec![],
    }
}

fn bash(cmd: &str, cwd: &Path) -> HookInput {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude-code/hooks/PreToolUse-Bash-sub.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    let o = v.as_object_mut().unwrap();
    o.remove("agent_id");
    o.remove("agent_type");
    v["tool_name"] = json!("Bash");
    v["tool_input"] = json!({"command": cmd});
    v["cwd"] = json!(cwd);
    HookInput::parse("claude-code".parse::<Agent>().unwrap(), v.to_string().as_bytes()).unwrap()
}

fn guard_lines(e: &Env, agent: &str) -> Vec<(String, String)> {
    std::fs::read_to_string(log::log_path(&e.sd.work(), agent))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| match serde_json::from_str::<LogLine>(l).unwrap().kind {
            Kind::Guard { guard, level } => Some((guard, level)),
            _ => None,
        })
        .collect()
}

#[test]
fn guardtable_no_policy_runs_only_redaction_and_attribution() {
    let fixed: Vec<&str> = GUARDS.iter().filter(|r| r.pre_tool.is_some() && matches!(r.level, LevelRule::Fixed(_))).map(|r| r.name).collect();
    assert_eq!(fixed, ["redaction", "attribution"]);

    let none = |_: &Path| -> Option<Merged> { None };
    let e = env();
    let out = guards::run_with(&bash("git commit -m x | head", &e.repo), &ctx(&e, &none)).unwrap();
    assert!(matches!(out, HookOutput::None));
    assert_eq!(guard_lines(&e, "main"), Vec::<(String, String)>::new());

    let defaults = |_: &Path| Some(merged(""));
    let e = env();
    guards::run_with(&bash("git commit -m x | head", &e.repo), &ctx(&e, &defaults)).unwrap();
    let want = [("output", "monitor"), ("trailers", "notify")].map(|(g, l)| (g.to_string(), l.to_string()));
    assert_eq!(guard_lines(&e, "main"), want.to_vec());
}

/// Three rows fire on one call with a policy; their lines are in `order::GUARDS` order. (`scope` needs an edit tool and
/// `output` a shell command, so no one call fires both.)
#[test]
fn guardtable_rows_fire_in_the_walk_order() {
    let defaults = |_: &Path| Some(merged(""));
    let e = env();
    guards::run_with(&bash("git commit -m \"Co-Authored-By: Claude\" | head", &e.repo), &ctx(&e, &defaults)).unwrap();
    let got = guard_lines(&e, "main");
    let want = [("attribution", "enforce"), ("output", "monitor"), ("trailers", "notify")].map(|(g, l)| (g.to_string(), l.to_string()));
    assert_eq!(got, want.to_vec());
    let at = |g: &str| order::GUARDS.iter().position(|n| *n == g).unwrap();
    assert!(got.windows(2).all(|w| at(&w[0].0) < at(&w[1].0)), "{got:?}");
}

#[test]
fn guardtable_guard_tool_has_no_guard_block() {
    let src = include_str!("../src/guards.rs");
    let start = src.find("fn guard_tool(").expect("fn guard_tool");
    let body = &src[start..];
    let body = &body[..body.find("\n}\n").expect("end of guard_tool")];
    assert!(!body.contains("Guard::"), "guard_tool names a guard:\n{body}");
    assert!(!body.contains(".id =="), "guard_tool compares a guard id:\n{body}");
    for name in order::GUARDS {
        assert!(!body.contains(&format!("\"{name}\"")), "guard_tool names the guard {name}:\n{body}");
    }
}

/// D48 (i): `store_on` was a private item of `zygo-work`; the test reads this crate's `src` only.
#[test]
fn guardtable_store_on_is_gone() {
    let re = regex::Regex::new(r"\bstore_on\b").unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    for f in walkdir::WalkDir::new(&src).into_iter().map(Result::unwrap) {
        if f.path().extension().is_some_and(|x| x == "rs") && re.is_match(&std::fs::read_to_string(f.path()).unwrap()) {
            found.push(f.path().display().to_string());
        }
    }
    assert_eq!(found, Vec::<String>::new());
}
