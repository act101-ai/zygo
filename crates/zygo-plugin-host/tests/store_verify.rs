//! PH-7 and review R10: a session process checks the store copy of each plugin against the store manifest before it
//! uses it. The manifest bytes are checked at each open (they hold the rights); the component bytes are checked before
//! a compile and so before the precompiled file is written under the digest. A store copy changed after the launch,
//! or a digest that is not the store entry's, turns the plugin off with one line, and no precompiled file is written.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_plugin_host::session::{cache_dir, Session};
use zygo_plugin_host::testing::component;
use zygo_plugin_host::{cache, GitBuilder, Point};
use zygo_usage::sha256_hex;

const POINTS: &str = include_str!("fixtures/points.wat");
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
// The fixture exports each point, so the manifest declares each one (PH§6.7 check at load).
const MANIFEST: &str = "name = \"cached\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n[contributes]\nstages = [\"x\"]\nhooks = [\"hook\"]\nguards = [\"x\"]\nsegments = [\"x\"]\nfilters = [\"x\"]\ntools = [\"x\"]\nverbs = [\"x\"]\nsentences = [\"x\"]\ndoctor = [\"x\"]\nconfig = [\"x\"]\nmetrics = [\"x\"]\n";

struct Rig {
    _tmp: tempfile::TempDir,
    paths: Paths,
    sd: SessionDir,
}

impl Rig {
    /// A store copy of plugin `cached` 0.1.0 of marketplace `m` with its store manifest (digest [`DIGEST`]), and a
    /// session whose `plugins.json` names it with `digest`.
    fn new(digest: &str) -> Rig {
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path().canonicalize().unwrap();
        let paths = Paths {
            config_file: t.join("config.toml"),
            cache_dir: t.join("cache"),
            data_dir: t.join("data"),
            sessions_dir: t.join("cache/sessions"),
            marketplaces_dir: t.join("cache/marketplaces"),
            plugin_store: t.join("data/plugins"),
            approvals_file: t.join("data/approvals.toml"),
            usage_db: t.join("data/usage.db"),
        };
        let store_dir = paths.plugin_store.join("m").join("cached").join("0.1.0");
        fs::create_dir_all(store_dir.join("zygo")).unwrap();
        let wasm = component(POINTS);
        fs::write(store_dir.join("zygo/plugin.toml"), MANIFEST).unwrap();
        fs::write(store_dir.join("zygo/plugin.wasm"), &wasm).unwrap();
        let manifest = serde_json::json!({
            "version": 1,
            "marketplaces": {},
            "plugins": [{
                "marketplace": "m", "plugin": "cached", "version": "0.1.0", "digest": DIGEST,
                "files": {
                    "zygo/plugin.toml": { "sha256": sha256_hex(MANIFEST.as_bytes()), "exec": false },
                    "zygo/plugin.wasm": { "sha256": sha256_hex(&wasm), "exec": false },
                },
            }],
        });
        fs::write(paths.plugin_store.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        let sd = SessionDir::new(paths.sessions_dir.join("S1"));
        sd.create().unwrap();
        let plugin = ActivePlugin {
            name: "cached".into(),
            marketplace: "m".into(),
            version: "0.1.0".into(),
            digest: digest.into(),
            interface: 1,
            toggle: None,
            store_dir,
            config: String::new(),
        };
        ActiveSet { set_id: "s".into(), plugins: vec![plugin], toggles: vec![] }.save(&sd).unwrap();
        Rig { _tmp: tmp, paths, sd }
    }

    fn store_file(&self, rel: &str) -> PathBuf {
        self.paths.plugin_store.join("m/cached/0.1.0").join(rel)
    }

    fn cwasm(&self, digest: &str) -> PathBuf {
        cache_dir(&self.paths).join(cache::file_name(digest))
    }

    fn open(&self) -> Session {
        let git: GitBuilder = Arc::new(|d: &Path| {
            let mut c = std::process::Command::new("git");
            c.current_dir(d);
            c
        });
        Session::open(&self.sd, &self.paths, git)
    }
}

fn loaded(s: &Session) -> bool {
    !s.contributions(Point::Hook, &|_| true).is_empty()
}

#[test]
fn an_intact_store_copy_loads_and_writes_its_precompiled_file() {
    let rig = Rig::new(DIGEST);
    let s = rig.open();
    assert!(loaded(&s), "{:?}", s.lines());
    assert!(rig.cwasm(DIGEST).is_file());
}

#[test]
fn a_component_changed_after_the_launch_is_not_compiled() {
    let rig = Rig::new(DIGEST);
    let mut other = component(POINTS);
    other.extend_from_slice(&[0, 4, 1, b'x', 0]); // a custom section: a valid component with other bytes
    fs::write(rig.store_file("zygo/plugin.wasm"), &other).unwrap();
    let s = rig.open();
    assert!(!loaded(&s), "a changed component loaded");
    assert!(s.lines().iter().any(|l| l.contains("plugin m:cached") && l.contains("store")), "{:?}", s.lines());
    assert!(!rig.cwasm(DIGEST).exists(), "a precompiled file was written under the approved digest");
}

#[test]
fn a_manifest_changed_after_the_launch_is_not_used() {
    let rig = Rig::new(DIGEST);
    assert!(loaded(&rig.open()));
    assert!(rig.cwasm(DIGEST).is_file(), "the precompiled file of the first open");
    fs::write(rig.store_file("zygo/plugin.toml"), format!("{MANIFEST}exec = [\"sh\"]\n")).unwrap();
    let s = rig.open();
    assert!(!loaded(&s), "a changed manifest loaded");
    assert!(s.lines().iter().any(|l| l.contains("plugin m:cached") && l.contains("store")), "{:?}", s.lines());
}

#[test]
fn a_digest_that_is_not_the_store_entry_s_is_not_used() {
    let other = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let rig = Rig::new(other);
    let s = rig.open();
    assert!(!loaded(&s));
    assert!(!rig.cwasm(other).exists());
}
