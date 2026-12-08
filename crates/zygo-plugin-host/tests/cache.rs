//! The seams `Cache` and `Host::load_set_cached` (PH§6.2 precompiled cache, PH§6.16). "Used" is shown by the counts
//! of the cache, not by time (PH-C5).

use std::fs;
use std::path::Path;
use std::sync::Arc;

use zygo_plugin_host::cache::{self, Cache, Counts};
use zygo_plugin_host::testing::component;
use zygo_plugin_host::*;

const POINTS: &str = include_str!("fixtures/points.wat");

/// A verified digest: lowercase hex, as the plugin store writes it.
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const OTHER: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

/// A folder of its own for one test, removed at the end. The crate has no `tempfile` dependency.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!("zygo-plugin-cache-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("tmp");
        TempDir(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(self.0.join("plugins"), fs::Permissions::from_mode(0o700));
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn host() -> Host {
    Host::new(HostOpts { log: Arc::new(MemoryLog::default()), epoch: Epoch::Manual }).expect("host")
}

fn source(digest: &str) -> PluginSource {
    // The fixture exports each point, so the manifest declares each one (PH§6.7 check at load).
    let text = "name = \"cached\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n[contributes]\nstages = [\"x\"]\nhooks = [\"hook\"]\nguards = [\"x\"]\nsegments = [\"x\"]\nfilters = [\"x\"]\ntools = [\"x\"]\nverbs = [\"x\"]\nsentences = [\"x\"]\ndoctor = [\"x\"]\nconfig = [\"x\"]\nmetrics = [\"x\"]\n";
    let manifest: Manifest = toml::from_str(text).expect("manifest");
    PluginSource { marketplace: "act101".to_string(), manifest, wasm: component(POINTS), digest: digest.to_string() }
}

fn faults() -> Box<dyn FaultSink> {
    Box::new(Arc::new(MemoryFaults::default()))
}

/// A folder that only this user can write, as `Cache::precompile` makes it.
fn private_dir(root: &Path) -> std::path::PathBuf {
    let dir = root.join("plugins");
    fs::create_dir(&dir).expect("dir");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
    }
    dir
}

/// Load the one test plugin through the cache and call its hook: the load succeeds and the reply is the payload.
fn load_and_call(host: &Host, cache: &Cache, digest: &str) {
    let mut set = host.load_set_cached(vec![source(digest)], cache, faults());
    assert_eq!(set.lines, Vec::<String>::new());
    let hook = set.contributions(Point::Hook).remove(0);
    let got = set.call(&hook, Call::Hook { event: "Stop".into(), payload: "{\"a\":1}".into() });
    assert_eq!(got, Outcome::Contributed(Reply::Hook(Some("{\"a\":1}".into()))));
}

/// The engine part of a file name: what follows `<digest>-` and precedes `.cwasm`.
fn engine_part() -> String {
    let name = cache::file_name(DIGEST);
    name.strip_prefix(&format!("{DIGEST}-")).and_then(|n| n.strip_suffix(".cwasm")).expect("name form").to_string()
}

#[test]
fn the_file_name_holds_the_digest_the_wasmtime_version_and_the_target() {
    let engine = engine_part();
    let lock = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock")).expect("Cargo.lock");
    let version = lock
        .split("[[package]]")
        .find(|p| p.contains("\nname = \"wasmtime\"\n"))
        .and_then(|p| p.lines().find_map(|l| l.strip_prefix("version = \"")))
        .and_then(|v| v.strip_suffix('"'))
        .expect("wasmtime in Cargo.lock");
    assert!(engine.starts_with(&format!("wasmtime{version}-")), "{engine}");
    assert!(engine.ends_with(&format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS)), "{engine}");
}

#[test]
fn a_precompiled_file_is_used_on_the_next_load() {
    let tmp = TempDir::new();
    let dir = tmp.path().join("plugins");
    let host = host();
    let first = Cache::new(&dir);
    let path = first.precompile(&host, &source(DIGEST)).expect("precompile");
    assert_eq!(path, dir.join(cache::file_name(DIGEST)));
    assert!(path.is_file());
    assert_eq!(first.counts(), Counts { compiles: 1, writes: 1, ..Counts::default() });

    let next = Cache::new(&dir);
    load_and_call(&host, &next, DIGEST);
    assert_eq!(next.counts(), Counts { hits: 1, ..Counts::default() });
}

#[test]
fn a_missing_file_is_compiled_and_written() {
    let tmp = TempDir::new();
    let dir = private_dir(tmp.path());
    let host = host();
    let c = Cache::new(&dir);
    load_and_call(&host, &c, DIGEST);
    assert_eq!(c.counts(), Counts { compiles: 1, writes: 1, ..Counts::default() });
    assert!(dir.join(cache::file_name(DIGEST)).is_file());
    let names: Vec<_> = fs::read_dir(&dir).expect("dir").map(|e| e.expect("entry").file_name()).collect();
    assert_eq!(names.len(), 1, "no temporary file stays: {names:?}");

    load_and_call(&host, &c, DIGEST);
    assert_eq!(c.counts(), Counts { hits: 1, compiles: 1, writes: 1, ..Counts::default() });
}

#[test]
fn a_file_of_another_engine_name_is_not_used() {
    let tmp = TempDir::new();
    let dir = tmp.path().join("plugins");
    let host = host();
    let made = Cache::new(&dir).precompile(&host, &source(DIGEST)).expect("precompile");
    let other = dir.join(format!("{DIGEST}-wasmtime0.0.1-{}-{}.cwasm", std::env::consts::ARCH, std::env::consts::OS));
    fs::rename(&made, &other).expect("rename");

    let c = Cache::new(&dir);
    load_and_call(&host, &c, DIGEST);
    assert_eq!(c.counts(), Counts { compiles: 1, writes: 1, ..Counts::default() });
    assert!(made.is_file(), "the file of this engine is written");
}

#[test]
fn a_corrupt_file_is_compiled_again_and_the_load_succeeds() {
    let tmp = TempDir::new();
    let dir = private_dir(tmp.path());
    let path = dir.join(cache::file_name(DIGEST));
    fs::write(&path, b"not a precompiled component").expect("write");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("mode");
    }

    let host = host();
    let c = Cache::new(&dir);
    load_and_call(&host, &c, DIGEST);
    assert_eq!(c.counts(), Counts { bad: 1, compiles: 1, writes: 1, ..Counts::default() });

    let next = Cache::new(&dir);
    load_and_call(&host, &next, DIGEST);
    assert_eq!(next.counts(), Counts { hits: 1, ..Counts::default() }, "the file written again is good");
}

#[cfg(unix)]
#[test]
fn a_file_in_a_folder_that_another_user_can_write_is_not_trusted() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new();
    let dir = tmp.path().join("plugins");
    let host = host();
    let path = Cache::new(&dir).precompile(&host, &source(DIGEST)).expect("precompile");
    let before = fs::read(&path).expect("file");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).expect("mode");

    let c = Cache::new(&dir);
    load_and_call(&host, &c, DIGEST);
    assert_eq!(c.counts(), Counts { untrusted: 1, compiles: 1, ..Counts::default() });
    assert_eq!(fs::read(&path).expect("file"), before, "nothing is written into a folder that is not trusted");
    assert!(Cache::new(&dir).precompile(&host, &source(DIGEST)).is_err(), "precompile refuses the folder");

    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).expect("mode");
    let c = Cache::new(&dir);
    load_and_call(&host, &c, DIGEST);
    assert_eq!(c.counts(), Counts { untrusted: 1, compiles: 1, ..Counts::default() }, "a file that another user can write");
}

#[test]
fn a_file_whose_name_does_not_hold_the_verified_digest_is_not_used() {
    let tmp = TempDir::new();
    let dir = tmp.path().join("plugins");
    let host = host();
    Cache::new(&dir).precompile(&host, &source(OTHER)).expect("precompile");

    let c = Cache::new(&dir);
    load_and_call(&host, &c, DIGEST);
    assert_eq!(c.counts(), Counts { compiles: 1, writes: 1, ..Counts::default() });

    // A digest that is not a plain token names no file: it is compiled and nothing is written.
    for bad in ["", "../escape", "a/b", "abc-wasmtime"] {
        let c = Cache::new(&dir);
        load_and_call(&host, &c, bad);
        assert_eq!(c.counts(), Counts { compiles: 1, ..Counts::default() }, "{bad:?}");
        assert!(c.precompile(&host, &source(bad)).is_err(), "{bad:?}");
    }
    assert!(!tmp.path().join("escape").exists());
    let count = fs::read_dir(&dir).expect("dir").count();
    assert_eq!(count, 2, "only the two files of the two verified digests");
}

/// PH-2 (PH§6.16 "a folder that only the user can write"): a cache folder that another user owns is not trusted,
/// though no group or other write bit is set (`/`, owned by root). Nothing is read from it; the plugin is compiled in
/// memory.
#[cfg(unix)]
#[test]
fn a_folder_that_another_user_owns_is_not_trusted() {
    use std::os::unix::fs::MetadataExt;
    let root = Path::new("/");
    // SAFETY: `geteuid` has no side effect.
    let me = unsafe { libc::geteuid() };
    let meta = fs::metadata(root).expect("/");
    if meta.uid() == me || meta.mode() & 0o022 != 0 {
        return; // run as the owner of `/`: no other user's folder to test with
    }
    let cache = Cache::new(root);
    load_and_call(&host(), &cache, DIGEST);
    assert_eq!(cache.counts().untrusted, 1, "{:?}", cache.counts());
    assert!(cache.precompile(&host(), &source(DIGEST)).is_err());
}
