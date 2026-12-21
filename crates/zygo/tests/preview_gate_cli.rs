//! K§6.2.7 (CC-11): the help, the `zygo doctor` report and the `ws run` path of a client below the conformance bar.
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use zygo::cmd::client::listed;
use zygo::cmd::doctor::{agent_lines, Probe};
use zygo::cmd::member::{run_wrapped, MemberCtx};
use zygo::cmd::ws::member_launch_opts;
use zygo::cmd::{cli_command, hide_unlisted};
use zygo_core::paths::Paths;
use zygo_core::{Agent, ClientSpec};
use zygo_launch::client::adapter_for;
use zygo_launch::env::Env;
use zygo_workspace::state::{MemberRecord, Store};

const WS: &str = "0123456789abcdef";
const PANE: &str = "kaaaaaaaa";

fn below_bar(a: Agent) -> ClientSpec {
    ClientSpec { supported: false, ..a.spec().clone() }
}

/// True when the help of `cmd` has a line whose first word is `verb` (its list of commands).
fn help_lists(cmd: &clap::Command, verb: &str) -> bool {
    cmd.clone().render_help().to_string().lines().any(|l| l.split_whitespace().next() == Some(verb))
}

#[test] // K§6.2.7: an unsupported copy is not listed, and its subcommand is hidden from `zygo --help`
fn an_unlisted_client_is_hidden_from_help() {
    let mut checked = 0;
    for a in Agent::ALL {
        let copy = below_bar(a);
        assert!(!listed(&copy), "{a}");
        let cmd = hide_unlisted(cli_command(), &[&copy]);
        assert!(cmd.find_subcommand(a.spec().verb).expect("a subcommand per client").is_hide_set(), "{a}");
        assert!(!help_lists(&cmd, a.spec().verb), "{a}");
        for b in Agent::ALL.into_iter().filter(|b| *b != a && b.spec().supported) {
            assert!(help_lists(&cmd, b.spec().verb), "{a}: {b} stays");
        }
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
    assert!(checked > 0);
}

#[test] // K§6.2.7, §8.1 A-13: `zygo doctor` omits an unlisted client and keeps the others in order
fn zygo_doctor_omits_an_unlisted_client() {
    let mut checked = 0;
    for a in Agent::ALL {
        let copy = below_bar(a);
        let specs: Vec<&ClientSpec> = Agent::ALL.iter().map(|b| if *b == a { &copy } else { b.spec() }).collect();
        let want: Vec<String> =
            Agent::ALL.into_iter().filter(|b| *b != a && b.spec().supported).map(|b| format!("agent {}: not found", b.spec().id)).collect();
        assert_eq!(agent_lines(&specs, &|_| Probe::NotFound), want, "{a}");
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
    assert!(checked > 0);
}

#[test] // K§6.2.7, K-D3: shipped supported clients stay listed: in the help, not hidden, and in the doctor report
fn both_shipped_clients_stay_listed() {
    let cmd = cli_command();
    for a in Agent::ALL {
        if a.spec().supported {
            assert!(listed(a.spec()), "{a}");
            assert!(!cmd.find_subcommand(a.spec().verb).expect("a subcommand per client").is_hide_set(), "{a}");
            assert!(help_lists(&cmd, a.spec().verb), "{a}");
        } else {
            assert!(!listed(a.spec()), "{a}");
        }
    }
    let specs: Vec<&ClientSpec> = Agent::ALL.iter().map(|a| a.spec()).collect();
    assert_eq!(agent_lines(&specs, &|_| Probe::NotFound), ["agent agy: not found", "agent claude-code: not found", "agent opencode: not found"]);
}

#[test] // K§6.2.7: `member::run_wrapped` (the member wrapper that `ws run` calls) with the options of a saved launch and
        // a descriptor below the bar: the launcher's gate refuses it with exit 2, not spawned, before a proxy session and before
        // any member write. The whole `ws run` path is in `preview_gate_entry.rs`.
fn run_wrapped_below_the_bar_exits_2_before_a_proxy_session() {
    let mut checked = 0;
    for a in Agent::ALL {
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
        let mut vars = vec![(OsString::from("PATH"), OsString::from(&bin))];
        if cfg!(windows)
            && let Some(v) = std::env::var_os("SystemRoot")
        {
            vars.push(("SystemRoot".into(), v));
        }
        let rec = MemberRecord::new(a);
        let mut o = member_launch_opts(&rec, false, Env(vars), cwd, paths.clone()).expect("the saved launch maps");
        o.gate_spec = Some(below_bar(a));
        let buf: Arc<Mutex<Vec<u8>>> = Arc::default();
        o.stderr = Some(buf.clone());
        let ctx =
            MemberCtx { ws_id: WS.into(), pane: PANE.into(), store: Store::open(&paths, WS), launch: rec.launch.clone(), hand: None, name: None };
        let out = run_wrapped(adapter_for(a, PathBuf::from("zygo")).as_ref(), o, &ctx);
        assert_eq!((out.code, out.spawned), (2, false), "{a}");
        let err = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        assert_eq!(err, format!("zygo: {} is below the conformance bar; see docs/conformance.md\n", a.spec().name), "{a}");
        assert!(!paths.sessions_dir.exists(), "{a}: no session folder, so no proxy session");
        assert!(Store::open(&paths, WS).read().unwrap().is_none(), "{a}: no member record written");
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
    assert!(checked > 0);
}
