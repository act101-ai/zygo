//! `zygo_core::update_state` (client model design K§6.5.3, K-D36; K§11 items 40 and 41). Each test uses its own temp
//! folder as the cache folder: no HOME, no real cache, no sleep, no clock.

use std::cell::Cell;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zygo_core::file_lock::{FileLock, Mode};
use zygo_core::update_state::{self, ClientResult, Zygo};

const ZYGO: &str = "update.json";
const CLIENTS: &str = "update-clients.json";
const LOCK: &str = "update.lock";
const HOUR: Duration = Duration::from_secs(60 * 60);

fn cache() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn lock_file(dir: &Path) -> File {
    OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join(LOCK)).unwrap()
}

/// The lock of `dir`, taken by the test (a second open file description, so it excludes the module in this process).
fn hold(dir: &Path) -> FileLock {
    FileLock::try_lock(lock_file(dir), Mode::Exclusive).expect("the lock is free")
}

fn json(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// 5 KiB of valid JSON: only the 4 KiB bound refuses it.
fn large() -> String {
    format!(r#"{{"checked_at":1,"latest":"1.0.0","skip":"1.0.0","claude":{{"checked_at":1,"latest":"1.0.0"}},"pad":"{}"}}"#, "x".repeat(5 * 1024))
}

/// The cases of a file that reads as an empty state, each made at the path it gets; the last one is a folder.
fn hostile() -> Vec<(&'static str, Box<dyn Fn(&Path)>)> {
    let write = |bytes: String| -> Box<dyn Fn(&Path)> { Box::new(move |p: &Path| std::fs::write(p, &bytes).unwrap()) };
    vec![
        ("large", write(large())),
        ("not json", write("not json".to_string())),
        ("an array", write("[1,2]".to_string())),
        (
            "a folder",
            Box::new(|p: &Path| {
                std::fs::remove_file(p).unwrap();
                std::fs::create_dir(p).unwrap()
            }),
        ),
    ]
}

#[test]
fn read_zygo_of_a_missing_large_or_unparsable_file_is_empty() {
    let d = cache();
    assert_eq!(update_state::read_zygo(d.path()), Zygo::default(), "missing");
    let p = d.path().join(ZYGO);
    for (case, make) in hostile() {
        make(&p);
        assert_eq!(update_state::read_zygo(d.path()), Zygo::default(), "{case}");
    }
    std::fs::remove_dir(&p).unwrap();
    std::fs::write(&p, r#"{"checked_at":"x","latest":1,"skip":"2.0.0"}"#).unwrap();
    assert_eq!(update_state::read_zygo(d.path()), Zygo { checked_at: None, latest: None, skip: Some("2.0.0".into()) });
    std::fs::write(&p, r#"{"checked_at":7,"latest":"1.2.3","skip":null}"#).unwrap();
    assert_eq!(update_state::read_zygo(d.path()), Zygo { checked_at: Some(7), latest: Some("1.2.3".into()), skip: None });
}

#[test]
fn read_client_of_a_missing_large_or_unparsable_file_is_empty() {
    let d = cache();
    assert_eq!(update_state::read_client(d.path(), "claude"), ClientResult::default(), "missing");
    let p = d.path().join(CLIENTS);
    for (case, make) in hostile() {
        make(&p);
        assert_eq!(update_state::read_client(d.path(), "claude"), ClientResult::default(), "{case}");
    }
    std::fs::remove_dir(&p).unwrap();
    std::fs::write(&p, r#"{"claude":"x","opencode":{"checked_at":"x","latest":"0.5.0"}}"#).unwrap();
    assert_eq!(update_state::read_client(d.path(), "claude"), ClientResult::default(), "not an object");
    assert_eq!(update_state::read_client(d.path(), "opencode"), ClientResult { checked_at: None, latest: Some("0.5.0".into()) });
    assert_eq!(update_state::read_client(d.path(), "codex"), ClientResult::default(), "no entry");
}

#[test]
fn write_zygo_keeps_each_key_it_does_not_know() {
    let d = cache();
    let p = d.path().join(ZYGO);
    std::fs::write(&p, r#"{"checked_at":1,"latest":"1.0.0","skip":null,"extra":{"a":1}}"#).unwrap();
    assert!(update_state::write_zygo(d.path(), &|z| z.latest = Some("2.0.0".into())));
    let v = json(&p);
    assert_eq!(v["extra"], serde_json::json!({"a": 1}), "{v}");
    assert_eq!(v["skip"], serde_json::Value::Null, "{v}");
    assert_eq!(update_state::read_zygo(d.path()), Zygo { checked_at: Some(1), latest: Some("2.0.0".into()), skip: None });
}

#[test]
fn write_client_keeps_other_clients_and_unknown_keys() {
    let d = cache();
    let p = d.path().join(CLIENTS);
    std::fs::write(&p, r#"{"claude":{"checked_at":1,"latest":"1.0.0","x":"c"},"opencode":{"checked_at":2,"latest":"0.5.0","y":[1]},"top":true}"#)
        .unwrap();
    assert!(update_state::write_client(d.path(), "claude", &|c| {
        c.checked_at = Some(3);
        c.latest = Some("1.1.0".into());
    }));
    let v = json(&p);
    assert_eq!(
        v,
        serde_json::json!({"claude":{"checked_at":3,"latest":"1.1.0","x":"c"},"opencode":{"checked_at":2,"latest":"0.5.0","y":[1]},"top":true})
    );
    assert_eq!(update_state::read_client(d.path(), "opencode"), ClientResult { checked_at: Some(2), latest: Some("0.5.0".into()) });
}

/// One try of the lock of `dir` by the test: `true` when the test took it (then it lets it go at once).
fn lock_is_free(dir: &Path) -> bool {
    FileLock::try_lock(lock_file(dir), Mode::Exclusive).is_ok()
}

#[test] // item 40: the second writer writes after the first; no write is lost
fn the_second_writer_writes_after_the_first() {
    let d = cache();
    let dir: PathBuf = d.path().to_path_buf();
    let order = Arc::new(Mutex::new(Vec::new()));
    let (in_tx, in_rx) = mpsc::channel::<()>();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    // Writer A stops inside its change, so under the lock, until the test lets it go on.
    let a = {
        let (dir, order) = (dir.clone(), order.clone());
        std::thread::spawn(move || {
            update_state::write_zygo_within(&dir, HOUR, &|z| {
                in_tx.send(()).unwrap();
                go_rx.recv().unwrap();
                z.latest = Some("2.0.0".into());
                order.lock().unwrap().push("A");
            })
        })
    };
    in_rx.recv().unwrap();
    assert!(!lock_is_free(&dir), "writer A is in its change and does not hold the lock");

    // Writer B, while A is stopped: it does not get the lock, so it writes nothing (one try, no clock).
    let b_ran = Cell::new(false);
    assert!(!update_state::write_zygo_within(&dir, Duration::ZERO, &|z| {
        b_ran.set(true);
        z.skip = Some("1.9.0".into());
    }));
    assert!(!b_ran.get(), "writer B wrote while writer A held the lock");

    go_tx.send(()).unwrap();
    assert!(a.join().unwrap());
    // A let the lock go: B can now wait for it without a hang.
    assert!(lock_is_free(&dir), "writer A did not let the lock go");
    assert!(update_state::write_zygo_within(&dir, HOUR, &|z| {
        z.skip = Some("1.9.0".into());
        order.lock().unwrap().push("B");
    }));
    assert_eq!(*order.lock().unwrap(), vec!["A", "B"]);
    assert_eq!(update_state::read_zygo(&dir), Zygo { checked_at: None, latest: Some("2.0.0".into()), skip: Some("1.9.0".into()) });
}

#[test] // item 40: a writer that does not get the lock in time skips its write
fn a_writer_skips_when_the_lock_is_not_taken_in_time() {
    let d = cache();
    std::fs::write(d.path().join(ZYGO), br#"{"checked_at":1}"#).unwrap();
    std::fs::write(d.path().join(CLIENTS), br#"{"claude":{"checked_at":1}}"#).unwrap();
    let guard = hold(d.path());
    let ran = Cell::new(false);
    assert!(!update_state::write_zygo_within(d.path(), Duration::ZERO, &|z| {
        ran.set(true);
        z.latest = Some("2.0.0".into());
    }));
    assert!(!update_state::write_client_within(d.path(), "claude", Duration::ZERO, &|c| {
        ran.set(true);
        c.latest = Some("2.0.0".into());
    }));
    drop(guard);
    assert!(!ran.get(), "a closure ran without the lock");
    assert_eq!(std::fs::read(d.path().join(ZYGO)).unwrap(), br#"{"checked_at":1}"#);
    assert_eq!(std::fs::read(d.path().join(CLIENTS)).unwrap(), br#"{"claude":{"checked_at":1}}"#);
}

#[test] // item 40: no lock is held while a closure of the test stands for the GET
fn no_lock_is_held_around_the_get() {
    let d = cache();
    let get = || drop(hold(d.path()));

    assert_eq!(update_state::read_zygo(d.path()), Zygo::default());
    get();
    assert!(update_state::write_zygo(d.path(), &|n| n.latest = Some("2.0.0".into())));
    get();
    assert_eq!(update_state::read_zygo(d.path()).latest.as_deref(), Some("2.0.0"));

    assert_eq!(update_state::read_client(d.path(), "claude"), ClientResult::default());
    get();
    assert!(update_state::write_client(d.path(), "claude", &|n| n.checked_at = Some(1)));
    get();
    assert_eq!(update_state::read_client(d.path(), "claude").checked_at, Some(1));
}

#[test] // item 41
fn an_older_form_write_of_update_json_leaves_update_clients_json() {
    let d = cache();
    assert!(update_state::write_client(d.path(), "claude", &|c| {
        c.checked_at = Some(5);
        c.latest = Some("1.2.3".into());
    }));
    let before = std::fs::read(d.path().join(CLIENTS)).unwrap();
    // An older binary rewrites update.json whole, with the U fields only.
    std::fs::write(d.path().join(ZYGO), br#"{"checked_at":9,"latest":"0.9.0","skip":null}"#).unwrap();
    assert_eq!(std::fs::read(d.path().join(CLIENTS)).unwrap(), before);
    assert_eq!(update_state::read_client(d.path(), "claude"), ClientResult { checked_at: Some(5), latest: Some("1.2.3".into()) });
    assert_eq!(update_state::read_zygo(d.path()).latest.as_deref(), Some("0.9.0"));
}

#[test]
fn pending_gives_latest_only_when_newer_and_not_skipped() {
    // A fixed table of the test: (latest, running) pairs where latest is newer. Not semver.
    let newer = |a: &str, b: &str| [("b", "a"), ("c", "a"), ("c", "b")].contains(&(a, b));
    let z = |latest: Option<&str>, skip: Option<&str>| Zygo { checked_at: Some(1), latest: latest.map(Into::into), skip: skip.map(Into::into) };
    assert_eq!(z(Some("b"), None).pending("a", &newer), Some("b"), "newer");
    assert_eq!(z(Some("a"), None).pending("a", &newer), None, "equal");
    assert_eq!(z(Some("a"), None).pending("b", &newer), None, "older");
    assert_eq!(z(Some("b"), Some("b")).pending("a", &newer), None, "skipped");
    assert_eq!(z(Some("c"), Some("b")).pending("a", &newer), Some("c"), "a newer one than the skipped one");
    assert_eq!(z(None, None).pending("a", &newer), None, "no latest");
}

#[test]
fn write_zygo_with_a_free_lock_writes() {
    let d = cache();
    assert!(update_state::write_zygo(d.path(), &|z| z.checked_at = Some(42)));
    assert_eq!(json(&d.path().join(ZYGO)), serde_json::json!({"checked_at": 42, "latest": null, "skip": null}));
    assert_only(d.path(), &[ZYGO, LOCK]);
    assert!(update_state::write_client(d.path(), "claude", &|c| c.checked_at = Some(42)));
    assert_only(d.path(), &[CLIENTS, ZYGO, LOCK]);
}

/// The cache folder holds only `names` (sorted): no temporary file is left after a write.
fn assert_only(dir: &Path, names: &[&str]) {
    let mut found: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    found.sort();
    assert_eq!(found, names, "a file other than the state files is in the cache folder");
}

/// A JSON object of exactly `len` bytes, with `checked_at` 1.
fn object_of(len: usize) -> String {
    let (head, tail) = (r#"{"checked_at":1,"pad":""#, r#""}"#);
    let s = format!("{head}{}{tail}", "x".repeat(len - head.len() - tail.len()));
    assert_eq!(s.len(), len);
    s
}

#[test] // the read bound is 4096 bytes: a file of the bound is read, one byte more is an empty state
fn a_file_of_the_read_bound_is_read_and_one_byte_more_is_empty() {
    let d = cache();
    std::fs::write(d.path().join(ZYGO), object_of(4096)).unwrap();
    assert_eq!(update_state::read_zygo(d.path()).checked_at, Some(1), "4096 bytes");
    std::fs::write(d.path().join(ZYGO), object_of(4097)).unwrap();
    assert_eq!(update_state::read_zygo(d.path()), Zygo::default(), "4097 bytes");

    std::fs::write(d.path().join(CLIENTS), format!(r#"{{"claude":{}}}"#, object_of(4096 - 11))).unwrap();
    assert_eq!(std::fs::metadata(d.path().join(CLIENTS)).unwrap().len(), 4096);
    assert_eq!(update_state::read_client(d.path(), "claude").checked_at, Some(1), "4096 bytes");
    std::fs::write(d.path().join(CLIENTS), format!(r#"{{"claude":{}}}"#, object_of(4097 - 11))).unwrap();
    assert_eq!(update_state::read_client(d.path(), "claude"), ClientResult::default(), "4097 bytes");
}

#[test] // a wait that the clock cannot add to the present time is cut; it does not overflow
fn a_wait_past_the_end_of_the_clock_writes_on_a_free_lock() {
    let d = cache();
    assert!(update_state::write_zygo_within(d.path(), Duration::MAX, &|z| z.checked_at = Some(1)));
    // The first write let the lock go: the second long wait cannot hang.
    assert!(lock_is_free(d.path()), "the write did not let the lock go");
    assert!(update_state::write_client_within(d.path(), "claude", Duration::MAX, &|c| c.checked_at = Some(1)));
    assert_eq!(update_state::read_zygo(d.path()).checked_at, Some(1));
}

#[cfg(unix)]
#[test]
fn write_makes_the_folder_0700_and_the_files_0600() {
    use std::os::unix::fs::PermissionsExt;
    let d = cache();
    let dir = d.path().join("cache").join("zygo");
    assert!(update_state::write_zygo(&dir, &|z| z.checked_at = Some(1)));
    assert!(update_state::write_client(&dir, "claude", &|c| c.checked_at = Some(1)));
    let mode = |p: PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(dir.clone()), 0o700);
    for f in [ZYGO, CLIENTS, LOCK] {
        assert_eq!(mode(dir.join(f)), 0o600, "{f}");
    }
}

#[test]
fn a_write_over_a_hostile_file_gives_a_valid_state() {
    for (name, case) in [(ZYGO, "large"), (ZYGO, "not json"), (CLIENTS, "large"), (CLIENTS, "not json")] {
        let d = cache();
        let p = d.path().join(name);
        std::fs::write(&p, if case == "large" { large() } else { "not json".to_string() }).unwrap();
        if name == ZYGO {
            assert!(update_state::write_zygo(d.path(), &|z| z.checked_at = Some(3)), "{name} {case}");
            assert_eq!(update_state::read_zygo(d.path()), Zygo { checked_at: Some(3), latest: None, skip: None }, "{name} {case}");
        } else {
            assert!(update_state::write_client(d.path(), "claude", &|c| c.checked_at = Some(3)), "{name} {case}");
            assert_eq!(update_state::read_client(d.path(), "claude"), ClientResult { checked_at: Some(3), latest: None }, "{name} {case}");
        }
    }
    // A client entry that is not an object is replaced; the other entries stay.
    let d = cache();
    std::fs::write(d.path().join(CLIENTS), r#"{"claude":"x","codex":{"checked_at":1}}"#).unwrap();
    assert!(update_state::write_client(d.path(), "claude", &|c| c.latest = Some("1.0.0".into())));
    assert_eq!(json(&d.path().join(CLIENTS)), serde_json::json!({"claude":{"checked_at":null,"latest":"1.0.0"},"codex":{"checked_at":1}}));
}

/// Runs `f` in a thread; a call that blocks fails the test after 5 s and does not hang it.
#[cfg(unix)]
fn within_5s<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| panic!("{what} blocks on a FIFO"))
}

#[cfg(unix)]
fn fifo(path: &Path) {
    let c = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str())).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0, "mkfifo");
}

#[cfg(unix)]
#[test]
fn fifo_at_update_json_reads_empty_and_a_write_does_not_block() {
    let d = cache();
    fifo(&d.path().join(ZYGO));
    let dir = d.path().to_path_buf();
    assert_eq!(
        within_5s("read_zygo", {
            let dir = dir.clone();
            move || update_state::read_zygo(&dir)
        }),
        Zygo::default()
    );
    let ok = within_5s("write_zygo", move || update_state::write_zygo(&dir, &|z| z.skip = Some("1.0.0".into())));
    let p = d.path().join(ZYGO);
    if ok {
        assert_eq!(update_state::read_zygo(d.path()).skip.as_deref(), Some("1.0.0"));
    } else {
        assert!(!std::fs::metadata(&p).unwrap().is_file(), "a failed write leaves the FIFO");
    }
}

#[cfg(unix)]
#[test]
fn fifo_at_update_clients_json_reads_empty_and_a_write_does_not_block() {
    let d = cache();
    fifo(&d.path().join(CLIENTS));
    let dir = d.path().to_path_buf();
    assert_eq!(
        within_5s("read_client", {
            let dir = dir.clone();
            move || update_state::read_client(&dir, "claude")
        }),
        ClientResult::default()
    );
    let ok = within_5s("write_client", move || update_state::write_client(&dir, "claude", &|r| r.latest = Some("1.0.0".into())));
    let p = d.path().join(CLIENTS);
    if ok {
        assert_eq!(update_state::read_client(d.path(), "claude").latest.as_deref(), Some("1.0.0"));
    } else {
        assert!(!std::fs::metadata(&p).unwrap().is_file(), "a failed write leaves the FIFO");
    }
}
