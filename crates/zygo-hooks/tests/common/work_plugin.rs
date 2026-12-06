//! PH-24: the hooks `work` and `role-guard` and the guards of `zygo-work` are of the plugin `zygo-work` of the default
//! set. [`save`] writes the session's `plugins.json` with its build (`scripts/build-plugins.sh`, in
//! `$ZYGO_PLUGINS_DIR` or `target/plugins`), as a launch writes it; the digest is a hash of the component bytes. A test
//! binary uses it with `mod common { pub mod work_plugin; }`. The first call of a process loads the set one time, so
//! the precompiled file is in the user's cache before a test calls the plugin, as after a launch (PH§6.2).
#![allow(dead_code)]

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;

/// The `plugins.json` of `sd` with the built `zygo-work`, the toggle `work_units` on.
pub fn save(sd: &SessionDir) {
    let built = std::env::var_os("ZYGO_PLUGINS_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"));
    let dir = built.join("zygo-work");
    let wasm = std::fs::read(dir.join("zygo/plugin.wasm")).expect("the build of zygo-work: run scripts/build-plugins.sh");
    let mut h = std::collections::hash_map::DefaultHasher::new();
    wasm.hash(&mut h);
    let plugin = ActivePlugin {
        name: "zygo-work".into(),
        marketplace: "zygo-default-set".into(),
        version: "1.0.0".into(),
        digest: format!("{:016x}", h.finish()),
        interface: 1,
        toggle: Some("work_units".into()),
        store_dir: dir,
        config: String::new(),
    };
    ActiveSet { set_id: "default-set".into(), plugins: vec![plugin], toggles: vec!["work_units".into()] }.save(sd).unwrap();
    static WARM: OnceLock<()> = OnceLock::new();
    WARM.get_or_init(|| {
        let git: zygo_plugin_host::GitBuilder = Arc::new(|_: &Path| std::process::Command::new(""));
        drop(zygo_plugin_host::session::Session::open(sd, &zygo_core::paths::Paths::from_env(), git));
    });
}
