#![allow(dead_code)] // each test binary uses a part of this module

use std::env::consts::EXE_SUFFIX;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// Points every per-user location of `zygo` at `home` (see `Paths::from_env`; the unix and the Windows cache), so a
/// test never reads or sweeps the real cache.
pub fn scratch_home<'a>(cmd: &'a mut Command, home: &Path) -> &'a mut Command {
    cmd.env("HOME", home).env("LOCALAPPDATA", home).env("APPDATA", home).env("ZYGO_CONFIG", home.join("config.toml"))
}

/// [`scratch_home`], and the home holds the default set of first-party plugins, as an install selects it (PH-16,
/// plugin host design PH§6.13): the plugins built from `plugins/` (`sh scripts/build-plugins.sh`) in the store,
/// approved and precompiled, and the user config lines that select them, appended to `home/config.toml`. A test that
/// writes that file again after this call has no default set.
pub fn default_set_home<'a>(cmd: &'a mut Command, home: &Path) -> &'a mut Command {
    zygo_plugins::testing::install_default_set(&home_paths(home)).unwrap_or_else(|e| panic!("the default set: {e:#}"));
    scratch_home(cmd, home)
}

/// The default set installed in `home` ([`default_set_home`]) and the session `sd` with its `plugins.json`, as a launch
/// writes it, with the `[features]` keys `toggles` on at the launch (PH-24: the verbs `plan` and `lead-edit` and the
/// hooks of `zygo-work` run from the session's plugins).
pub fn default_set_in_session(home: &Path, sd: &zygo_core::session_dir::SessionDir, toggles: &[&str]) {
    let paths = home_paths(home);
    zygo_plugins::testing::install_default_set(&paths).unwrap_or_else(|e| panic!("the default set: {e:#}"));
    zygo_plugins::testing::default_set_active(&paths, toggles).and_then(|set| set.save(sd)).unwrap_or_else(|e| panic!("plugins.json: {e:#}"));
}

/// The paths that `Paths::from_env` gives a `zygo` run with the environment of [`scratch_home`].
pub fn home_paths(home: &Path) -> zygo_core::paths::Paths {
    let (cache_dir, data_dir) =
        if cfg!(windows) { (home.join("zygo").join("cache"), home.join("zygo")) } else { (home.join(".cache/zygo"), home.join(".local/share/zygo")) };
    zygo_core::paths::Paths {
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

/// The user config that turns the built-in marketplace off (FX-23; WD-14 review F1). A user `zygo` entry with an
/// empty `ref` (the built-in source stays, §15.1), and sync skips a built-in entry without a `ref` (`zygo-plugins`
/// `sync.rs` `engine`), so no launch clones `github:act101-ai/zygo-marketplace` or reaches the network. Its `[[marketplace]]`
/// header closes any open table, so it goes after the other keys of a config.
pub const NO_MARKETPLACE: &str = "[[marketplace]]\nname = \"zygo\"\nref = \"\"\n";

/// FX-23 review F1: no `zygo` run with the scratch home `home` ([`scratch_home`]) ran a marketplace sync. A sync takes
/// `<marketplaces_dir>/<name>.lock` (`zygo-plugins` `sync.rs` `lock_marketplace`), which makes the folder.
pub fn assert_no_marketplace_sync(home: &Path) {
    let d = if cfg!(windows) { home.join("zygo").join("cache").join("marketplaces") } else { home.join(".cache/zygo/marketplaces") };
    assert!(!d.exists(), "a marketplace sync ran (FX-23): {} exists", d.display());
}

/// The stub agent in `dir`, or the message that names the command which builds it.
pub fn stub_agent_in(dir: &Path) -> Result<PathBuf, String> {
    let p = dir.join(format!("stub-agent{EXE_SUFFIX}"));
    if p.is_file() {
        Ok(p)
    } else {
        Err(format!("stub-agent is not built at {}; run `cargo build -p zygo-launch --bin stub-agent` (or `cargo test --workspace`)", p.display()))
    }
}

/// The built stub agent of `zygo-launch` (`crates/zygo-launch/tests/stub_agent/stub.rs`). A test binary is
/// `<target>/<profile>/deps/<name>-<hash>` and cargo puts `stub-agent` in `<target>/<profile>/`. `cargo test -p zygo`
/// alone does not build it, so when the file is missing this builds it once per test process: `cargo build -p
/// zygo-launch --bin stub-agent --locked` with the `cargo` that runs the tests (`CARGO`) in this workspace, and the
/// inherited environment, so the build uses the same target dir (`CARGO_TARGET_DIR`, else the workspace `target`).
/// Panics with the cargo output when the build fails or the file is still missing; it never skips.
pub fn stub_agent() -> PathBuf {
    // The tests of `zygo` have the stub as a binary of the package (`zygo-stub-agent`, feature `stub-agent`): no build.
    if let Some(p) = option_env!("CARGO_BIN_EXE_zygo-stub-agent") {
        return PathBuf::from(p);
    }
    static BUILT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    let built = BUILT.get_or_init(|| {
        let exe = std::env::current_exe().map_err(|e| format!("the path of the test binary: {e}"))?;
        let dir = exe.parent().and_then(Path::parent).ok_or("a test binary is in <target>/<profile>/deps")?;
        if let Ok(p) = stub_agent_in(dir) {
            return Ok(p);
        }
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let args = ["build", "-p", "zygo-launch", "--bin", "stub-agent", "--locked"];
        let o = Command::new(&cargo)
            .args(args)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {} to build stub-agent: {e}", Path::new(&cargo).display()))?;
        if !o.status.success() {
            return Err(format!("`cargo {}` failed ({}):\n{}", args.join(" "), o.status, String::from_utf8_lossy(&o.stderr)));
        }
        stub_agent_in(dir)
    });
    built.clone().unwrap_or_else(|e| panic!("{e}"))
}

/// Appends one step line to `dir/steps`, the control file of a stub agent started with `ZYGO_STUB_CONTROL=dir`
/// (the protocol is in the head of `stub.rs`). It makes `dir` and checks nothing else.
pub fn stub_control(dir: &Path, step: &str) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    std::fs::OpenOptions::new().create(true).append(true).open(dir.join("steps"))?.write_all(format!("{step}\n").as_bytes())
}

/// Writes `bytes` to a child's stdin and then drops `w`. The child gets EOF only when `w` is an owned handle;
/// a caller that passes `&mut` must drop the handle itself. A child can exit before it reads its stdin; the
/// write then fails with `BrokenPipe`, which this ignores. Any other error panics. The caller still asserts the
/// child's output and exit status.
pub fn write_stdin(mut w: impl std::io::Write, bytes: &[u8]) {
    match w.write_all(bytes) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => panic!("write to the child's stdin: {e}"),
        _ => {}
    }
}

/// The workspace test harness (M2, W§18 preamble).
#[cfg(unix)]
pub mod workspace;
