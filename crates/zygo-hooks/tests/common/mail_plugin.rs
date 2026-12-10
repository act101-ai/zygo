//! The plugin `zygo-mail` in a hook test: the remote addresses of the session text and the start of the sync child
//! are the plugin's (mail sync design S§10.4, S§8.1 row 2). [`save`] writes the session's `plugins.json` with its
//! build (`scripts/build-plugins.sh zygo-mail`, in `$ZYGO_PLUGINS_DIR` or `target/plugins`), as a launch writes it;
//! [`Starts`] is the exec seam of the plugin's program starts (D49): it records each detached `zygo mail sync --ws-id
//! <id> --background` and starts no child. A test binary uses it with `mod common { pub mod mail_plugin; }`.
#![allow(dead_code)]

use std::hash::{Hash, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_plugin_host::{Clock, ExecCall, ExecFn, ProcessOutput};

/// The `plugins.json` of `sd` with the built `zygo-mail`, the toggle `mail` on.
pub fn save(sd: &SessionDir) {
    let built = std::env::var_os("ZYGO_PLUGINS_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"));
    let dir = built.join("zygo-mail");
    let wasm = std::fs::read(dir.join("zygo/plugin.wasm")).expect("the build of zygo-mail: run scripts/build-plugins.sh zygo-mail");
    let mut h = std::collections::hash_map::DefaultHasher::new();
    wasm.hash(&mut h);
    let plugin = ActivePlugin {
        name: "zygo-mail".into(),
        marketplace: "zygo-default-set".into(),
        version: "1.0.0".into(),
        digest: format!("{:016x}", h.finish()),
        interface: 1,
        toggle: Some("mail".into()),
        store_dir: dir,
        config: String::new(),
    };
    ActiveSet { set_id: "default-set".into(), plugins: vec![plugin], toggles: vec!["mail".into()] }.save(sd).unwrap();
    static WARM: OnceLock<()> = OnceLock::new();
    WARM.get_or_init(|| {
        let git: zygo_plugin_host::GitBuilder = Arc::new(|_: &Path| std::process::Command::new(""));
        drop(zygo_plugin_host::session::Session::open(sd, &zygo_core::paths::Paths::from_env(), git));
    });
}

/// The clock of the plugin: always `secs` since the Unix epoch.
pub fn clock_at(secs: u64) -> Clock {
    Arc::new(move || UNIX_EPOCH + Duration::from_secs(secs))
}

/// The bytes a hook wrote to its stdout, readable while the hook runs: the seam can see how much was written when
/// the child started.
#[derive(Clone, Default)]
pub struct Out(pub Arc<Mutex<Vec<u8>>>);

impl Write for Out {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Out {
    pub fn bytes(&self) -> Vec<u8> {
        self.0.lock().unwrap().clone()
    }
}

/// The exec seam: the workspace id of each detached `zygo mail sync --ws-id <id> --background`, and how many bytes
/// `out` held at that moment. `fail` makes the start an error. Any other program is refused.
#[derive(Clone)]
pub struct Starts {
    pub started: Arc<Mutex<Vec<(String, usize)>>>,
    pub out: Out,
    pub fail: bool,
}

impl Starts {
    pub fn new(out: &Out, fail: bool) -> Starts {
        Starts { started: Arc::default(), out: out.clone(), fail }
    }

    pub fn count(&self) -> usize {
        self.started.lock().unwrap().len()
    }

    pub fn seam(&self) -> ExecFn {
        let me = self.clone();
        Arc::new(move |c: &ExecCall| match c.args.as_slice() {
            [mail, s, flag, id, bg]
                if c.detached && c.program == "zygo" && mail == "mail" && s == "sync" && flag == "--ws-id" && bg == "--background" =>
            {
                me.started.lock().unwrap().push((id.clone(), me.out.bytes().len()));
                if me.fail {
                    Err("refused".into())
                } else {
                    Ok(ProcessOutput { status: 0, stdout: Vec::new(), stderr: Vec::new() })
                }
            }
            _ => Err(format!("{} {:?}: not a program of the test seam", c.program, c.args)),
        })
    }
}

/// `secs` as a `SystemTime`.
pub fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}
