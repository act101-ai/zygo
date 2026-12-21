//! K§6.2.7 (CC-11): the release gate at launch. A client whose descriptor is unsupported is refused with exit 2 and
//! the K§6.2.7 text before the config, the proxy and the session, unless ZYGO_PREVIEW_CLIENT is its id. Stub runs
//! only (K-C5): `PATH` is an empty folder, so a launch past the gate stops at the program lookup (exit 13).
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use zygo_core::paths::Paths;
use zygo_core::{Agent, ClientSpec};
use zygo_launch::client::adapter_for;
use zygo_launch::env::Env;
use zygo_launch::gate::preview_gate;
use zygo_launch::launcher::LaunchOutcome;
use zygo_launch::{LaunchOpts, Launcher};

struct Run {
    outcome: LaunchOutcome,
    err: String,
    /// The entries of the zygo home folder (config, cache, data, sessions) after the launch.
    home: usize,
}

fn below_bar(a: Agent) -> ClientSpec {
    ClientSpec { supported: false, ..a.spec().clone() }
}

fn text(a: Agent) -> String {
    format!("zygo: {} is below the conformance bar; see docs/conformance.md\n", a.spec().name)
}

fn hint(a: Agent) -> String {
    adapter_for(a, PathBuf::from("zygo")).install_hint().to_string()
}

/// The built-in layer without its marketplace (no network).
fn builtin() -> toml::Table {
    let mut t = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    t.remove("marketplace");
    t
}

/// One launch of `a`: `spec` in place of its descriptor at the gate (`None`: its own), `preview` as the value of
/// ZYGO_PREVIEW_CLIENT.
fn launch(a: Agent, spec: Option<ClientSpec>, preview: Option<&str>) -> Run {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    let h = root.join("home");
    let (cwd, bin) = (root.join("work"), root.join("bin"));
    for d in [&h, &cwd, &bin] {
        std::fs::create_dir_all(d).unwrap();
    }
    let paths = Paths {
        config_file: h.join("config.toml"),
        cache_dir: h.join("cache"),
        data_dir: h.join("data"),
        sessions_dir: h.join("cache/sessions"),
        marketplaces_dir: h.join("cache/marketplaces"),
        plugin_store: h.join("data/plugins"),
        approvals_file: h.join("data/approvals.toml"),
        usage_db: h.join("data/usage.db"),
    };
    let mut env = vec![(OsString::from("PATH"), OsString::from(&bin))];
    if let Some(p) = preview {
        env.push((OsString::from("ZYGO_PREVIEW_CLIENT"), OsString::from(p)));
    }
    if cfg!(windows)
        && let Some(v) = std::env::var_os("SystemRoot")
    {
        env.push(("SystemRoot".into(), v));
    }
    let mut o = LaunchOpts::new(Env(env), cwd, paths);
    o.builtin = Some(builtin());
    let buf: Arc<Mutex<Vec<u8>>> = Arc::default();
    o.stderr = Some(buf.clone());
    o.gate_spec = spec;
    let outcome = Launcher::run(adapter_for(a, PathBuf::from("zygo")).as_ref(), o);
    let err = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
    Run { outcome, err, home: std::fs::read_dir(&h).unwrap().count() }
}

#[test] // K§6.2.7, K§6.8 flow 1: exit 2 with the text, before the config read, the proxy and the session folder
fn an_unsupported_client_is_refused_before_the_proxy_session() {
    let mut checked = 0;
    for a in Agent::ALL {
        let r = launch(a, Some(below_bar(a)), None);
        assert_eq!((r.outcome.code, r.outcome.spawned), (2, false), "{a}");
        assert_eq!(r.err, text(a), "{a}");
        assert_eq!(r.home, 0, "{a}: nothing made under the zygo folders");
        assert_eq!(preview_gate(&below_bar(a), None), Err(text(a).trim_end().to_string()), "{a}");
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
    assert!(checked > 0);
}

#[test] // K§6.2.7, K§11 item 31: ZYGO_PREVIEW_CLIENT=<its id> lets it past the gate
fn the_preview_variable_with_the_client_id_lets_it_run() {
    let mut checked = 0;
    for a in Agent::ALL {
        let r = launch(a, Some(below_bar(a)), Some(a.spec().id));
        assert_eq!((r.outcome.code, r.outcome.spawned), (13, false), "{a}: past the gate, stopped at the program lookup");
        assert!(!r.err.contains("conformance bar"), "{a}: {}", r.err);
        assert_eq!(r.err.lines().last(), Some(hint(a).as_str()), "{a}");
        assert_eq!(preview_gate(&below_bar(a), Some(a.spec().id)), Ok(()), "{a}");
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
    assert!(checked > 0);
}

#[test] // K§6.2.7: another client's id, or an empty value, does not
fn another_client_id_does_not_let_it_run() {
    let mut pairs = 0;
    for a in Agent::ALL {
        for p in Agent::ALL.into_iter().filter(|b| *b != a).map(|b| b.spec().id).chain([""]) {
            let r = launch(a, Some(below_bar(a)), Some(p));
            assert_eq!((r.outcome.code, r.outcome.spawned), (2, false), "{a} with {p:?}");
            assert_eq!(r.err, text(a), "{a} with {p:?}");
            pairs += 1;
        }
    }
    assert_eq!(pairs, Agent::COUNT * Agent::COUNT);
    assert!(Agent::COUNT >= 2, "another client exists");
}

#[test] // K§6.2.7, ruling I1: the real supported descriptors run; preview-only descriptors require opt-in
fn the_real_descriptor_runs() {
    let mut checked = 0;
    for a in Agent::ALL {
        if a.spec().supported {
            assert_eq!(preview_gate(a.spec(), None), Ok(()), "{a}");
            let r = launch(a, None, None);
            assert_eq!((r.outcome.code, r.outcome.spawned), (13, false), "{a}");
            assert!(!r.err.contains("conformance bar"), "{a}: {}", r.err);
            assert_eq!(r.err.lines().last(), Some(hint(a).as_str()), "{a}");
        } else {
            assert!(preview_gate(a.spec(), None).is_err(), "{a}");
            assert_eq!(preview_gate(a.spec(), Some(a.spec().id)), Ok(()), "{a}");
            let r = launch(a, None, Some(a.spec().id));
            assert_eq!((r.outcome.code, r.outcome.spawned), (13, false), "{a}");
            assert!(!r.err.contains("conformance bar"), "{a}: {}", r.err);
        }
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
    assert!(checked > 0);
}
