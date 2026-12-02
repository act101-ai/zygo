//! FM-2: the view write of the launcher reads the toggle keys from the registry (feature modules design FM§6.3,
//! acceptance items 8 and 9). The launch stops at the adapter's refusal, after the view write and before `build`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use zygo_core::module::{Module, Toggle, ToggleKey, ViewUse};
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_launch::env::Env;
use zygo_launch::{AgentAdapter, ChildSpec, LaunchCtx, LaunchOpts, Launcher, Preflight};

/// The toggle key of each module of `Module::ALL` that has one, in that order.
fn keys() -> Vec<ToggleKey> {
    Module::ALL
        .iter()
        .filter_map(|m| match m.spec().toggle {
            Toggle::Key(k) => Some(k),
            Toggle::Always => None,
        })
        .collect()
}

/// The view and the raw `view.json` text that the refusal read.
type Seen = Arc<Mutex<Option<(SessionView, String)>>>;

/// An adapter whose refusal reads the session view and stops the launch with exit 2.
struct Stub {
    program: String,
    seen: Seen,
}

impl AgentAdapter for Stub {
    fn agent(&self) -> Agent {
        "claude-code".parse::<Agent>().unwrap()
    }
    fn program(&self) -> &str {
        &self.program
    }
    fn install_hint(&self) -> &str {
        "install the stub agent"
    }
    fn picked_model(&self, _args: &[String]) -> Option<String> {
        None
    }
    fn build(&self, _ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        anyhow::bail!("stub: build is not reached")
    }
    fn preflight(&self, _ctx: &LaunchCtx) -> Result<(), Preflight> {
        Ok(())
    }
    fn refusal(&self, ctx: &LaunchCtx) -> Option<String> {
        let view = SessionView::load(&ctx.session_dir).unwrap();
        let raw = std::fs::read_to_string(ctx.session_dir.view_json()).unwrap();
        *self.seen.lock().unwrap() = Some((view, raw));
        Some("stop".into())
    }
}

/// The view of one launch whose user config file is `config`.
fn launch(config: &str) -> (SessionView, String) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    let h = root.join("home");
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
    let (cwd, bin) = (root.join("work"), root.join("bin"));
    for d in [&h, &cwd, &bin] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(&paths.config_file, config).unwrap();
    let mut env = vec![(OsString::from("PATH"), OsString::from(&bin)), (OsString::from("ACT_CONFIG_DIR"), OsString::from(root.join("act")))];
    if cfg!(windows)
        && let Some(v) = std::env::var_os("SystemRoot")
    {
        env.push(("SystemRoot".into(), v));
    }
    let mut o = LaunchOpts::new(Env(env), cwd, paths);
    // The built-in layer without its marketplace (no network).
    let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    builtin.remove("marketplace");
    o.builtin = Some(builtin);
    let err: Arc<Mutex<Vec<u8>>> = Arc::default();
    o.stderr = Some(err.clone());
    o.top = Some(None); // the test hook in place of the 2 s `checkout`
    let stub = Stub { program: std::env::current_exe().unwrap().display().to_string(), seen: Arc::default() };
    let code = Launcher::run(&stub, o).code;
    let err = String::from_utf8(err.lock().unwrap().clone()).unwrap();
    assert_eq!(code, 2, "{err}");
    stub.seen.lock().unwrap().take().expect("the refusal read the view")
}

/// For each key of class `view`: a launch with `[features] <key> = !default` gives a view whose copy of the key is
/// `!default` and whose other copies are their defaults.
fn view_holds_each_key_of(view: ViewUse) {
    let keys = keys();
    let class: Vec<&ToggleKey> = keys.iter().filter(|k| k.view == view).collect();
    assert!(!class.is_empty(), "a key with view {view:?} exists");
    for k in class {
        let (v, _) = launch(&format!("[features]\n{} = {}\n", k.key, !k.default));
        assert_eq!(v.toggle(k.key), Some(!k.default), "key {}", k.key);
        for o in keys.iter().filter(|o| o.key != k.key && o.view != ViewUse::No) {
            assert_eq!(v.toggle(o.key), Some(o.default), "other key {} with {}", o.key, k.key);
        }
    }
}

#[test]
fn togglekeys_view_holds_a_replaces_key() {
    view_holds_each_key_of(ViewUse::Replaces);
}

#[test]
fn togglekeys_view_holds_a_both_key() {
    view_holds_each_key_of(ViewUse::Both);
}

#[test]
fn togglekeys_view_holds_no_copy_of_a_no_key() {
    let keys = keys();
    let class: Vec<&ToggleKey> = keys.iter().filter(|k| k.view == ViewUse::No).collect();
    assert!(!class.is_empty(), "a key with view No exists");
    for k in class {
        let (v, raw) = launch(&format!("[features]\n{} = {}\n", k.key, !k.default));
        let json: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(json.get(k.key).is_none(), "view.json holds {}: {raw}", k.key);
        assert_eq!(v.toggle(k.key), None, "key {}", k.key);
    }
}

#[test]
fn togglekeys_session_override_sets_a_key_exactly_when_session_is_true() {
    let keys = keys();
    assert!(keys.iter().any(|k| k.session) && keys.iter().any(|k| !k.session), "both flag values occur: {keys:?}");
    for k in keys {
        let t = tempfile::tempdir().unwrap();
        let sd = SessionDir::new(PathBuf::from(t.path()));
        let mut o = Overrides::default();
        assert_eq!(o.set_toggle(k.key, true), k.session, "key {}", k.key);
        o.save(&sd).unwrap();
        assert_eq!(Overrides::load(&sd).toggle(k.key), k.session.then_some(true), "key {}", k.key);
    }
}

#[test]
fn togglekeys_view_write_names_no_toggle_key() {
    let keys: Vec<&str> = keys().iter().map(|k| k.key).collect();
    let src = include_str!("../src/launcher.rs");
    let marker = "view = SessionView {";
    assert_eq!(src.matches(marker).count(), 1, "marker {marker:?} occurs once");
    let start = src.find(marker).unwrap();
    let len = src[start..].find("view.save(sd)").expect("the view write ends");
    let found = toggle_names(&src[start..start + len], &keys);
    assert!(found.is_empty(), "the view write names toggle keys: {found:?}");
}

/// The names of toggle keys in `body` (D54 h): a string literal equal to a key, `.<key>` not followed by an identifier
/// character or `.`, and `<key>:` (not after an identifier character) not followed by `:`.
fn toggle_names(body: &str, keys: &[&str]) -> Vec<String> {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = Vec::new();
    for k in keys {
        if body.contains(&format!("\"{k}\"")) {
            out.push(format!("string literal \"{k}\""));
        }
        for (i, _) in body.match_indices(&format!(".{k}")) {
            let next = body[i + 1 + k.len()..].chars().next();
            if !next.is_some_and(|c| ident(c) || c == '.') {
                out.push(format!("field read .{k}"));
            }
        }
        for (i, _) in body.match_indices(&format!("{k}:")) {
            let prev = body[..i].chars().next_back();
            let next = body[i + k.len() + 1..].chars().next();
            if !prev.is_some_and(ident) && next != Some(':') {
                out.push(format!("field name {k}:"));
            }
        }
    }
    out
}
