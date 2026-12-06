//! FM-28 (FM§6.1 item 2, FM§11 PF3, acceptance item 33): `units_on` reads the `work_units` toggle through `Toggles`
//! with the three sources overrides, view and config, and each value of today stays.

mod common {
    pub mod work_plugin;
}

use std::cell::Cell;
use std::path::{Path, PathBuf};

use zygo_config::{LoadContext, Merged};
use zygo_core::module::{owner, plugin_owner, Contribution};
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_work::hooks::{self, HookCtx};
use zygo_work::WorkItem;

const HOOKS_RS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/hooks.rs");

/// The override source of one case.
#[derive(Debug, Clone, Copy)]
enum Ov {
    None,
    On,
    Off,
}

/// The view source of one case.
#[derive(Debug, Clone, Copy)]
enum View {
    Absent,
    Unreadable,
    On,
    Off,
}

/// The config source of one case.
#[derive(Debug, Clone, Copy)]
enum Cfg {
    NoLoad,
    On,
    Off,
}

/// The value of today for each case (override, then view, then config, then on), written by hand (D45).
const CASES: [(Ov, View, Cfg, bool); 36] = [
    (Ov::None, View::Absent, Cfg::NoLoad, true),
    (Ov::None, View::Absent, Cfg::On, true),
    (Ov::None, View::Absent, Cfg::Off, false),
    (Ov::None, View::Unreadable, Cfg::NoLoad, true),
    (Ov::None, View::Unreadable, Cfg::On, true),
    (Ov::None, View::Unreadable, Cfg::Off, false),
    (Ov::None, View::On, Cfg::NoLoad, true),
    (Ov::None, View::On, Cfg::On, true),
    (Ov::None, View::On, Cfg::Off, true),
    (Ov::None, View::Off, Cfg::NoLoad, false),
    (Ov::None, View::Off, Cfg::On, false),
    (Ov::None, View::Off, Cfg::Off, false),
    (Ov::On, View::Absent, Cfg::NoLoad, true),
    (Ov::On, View::Absent, Cfg::On, true),
    (Ov::On, View::Absent, Cfg::Off, true),
    (Ov::On, View::Unreadable, Cfg::NoLoad, true),
    (Ov::On, View::Unreadable, Cfg::On, true),
    (Ov::On, View::Unreadable, Cfg::Off, true),
    (Ov::On, View::On, Cfg::NoLoad, true),
    (Ov::On, View::On, Cfg::On, true),
    (Ov::On, View::On, Cfg::Off, true),
    (Ov::On, View::Off, Cfg::NoLoad, true),
    (Ov::On, View::Off, Cfg::On, true),
    (Ov::On, View::Off, Cfg::Off, true),
    (Ov::Off, View::Absent, Cfg::NoLoad, false),
    (Ov::Off, View::Absent, Cfg::On, false),
    (Ov::Off, View::Absent, Cfg::Off, false),
    (Ov::Off, View::Unreadable, Cfg::NoLoad, false),
    (Ov::Off, View::Unreadable, Cfg::On, false),
    (Ov::Off, View::Unreadable, Cfg::Off, false),
    (Ov::Off, View::On, Cfg::NoLoad, false),
    (Ov::Off, View::On, Cfg::On, false),
    (Ov::Off, View::On, Cfg::Off, false),
    (Ov::Off, View::Off, Cfg::NoLoad, false),
    (Ov::Off, View::Off, Cfg::On, false),
    (Ov::Off, View::Off, Cfg::Off, false),
];

fn view(work_units: bool) -> SessionView {
    SessionView {
        session: "S1".into(),
        agent: "claude-code".parse().unwrap(),
        main_role: "lead".into(),
        work_units,
        results: true,
        compact_tool: true,
        trim_threshold_bytes: 16384,
        head_lines: 60,
        tail_lines: 20,
        ..Default::default()
    }
}

/// A merged config from `user` TOML, outside any repository.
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

fn no_item(_: &Path, _: &Merged) -> Option<WorkItem> {
    None
}

fn ctx<'a>(sd: &'a SessionDir, config: &'a dyn Fn(&Path) -> Option<Merged>) -> HookCtx<'a> {
    HookCtx {
        session_dir: sd,
        session: "S1".into(),
        usage_db: sd.root.join("usage.db"),
        now: 0,
        config,
        item: &no_item,
        warn: &|w: &str| panic!("unexpected warn line: {w}"),
        temp_roots: vec![],
    }
}

/// A fresh session directory with the override and view sources of one case.
fn session(ov: Ov, v: View) -> (tempfile::TempDir, SessionDir) {
    let t = tempfile::tempdir().unwrap();
    let sd = SessionDir::new(t.path().join("sessions").join("S1"));
    sd.create().unwrap();
    common::work_plugin::save(&sd);
    match ov {
        Ov::None => {}
        Ov::On => Overrides { work_units: Some(true), ..Default::default() }.save(&sd).unwrap(),
        Ov::Off => Overrides { work_units: Some(false), ..Default::default() }.save(&sd).unwrap(),
    }
    match v {
        View::Absent => {}
        View::Unreadable => std::fs::write(sd.view_json(), b"{").unwrap(),
        View::On => view(true).save(&sd).unwrap(),
        View::Off => view(false).save(&sd).unwrap(),
    }
    (t, sd)
}

/// PF3: for each case of (override, view, config), `units_on` gives the value of today.
#[test]
fn unitstoggle_each_case_gives_the_value_of_today() {
    let on = merged("[features]\nwork_units = true\n");
    let off = merged("[features]\nwork_units = false\n");
    for (ov, v, cfg, want) in CASES {
        let (_t, sd) = session(ov, v);
        let config = |_: &Path| match cfg {
            Cfg::NoLoad => None,
            Cfg::On => Some(on.clone()),
            Cfg::Off => Some(off.clone()),
        };
        let cwd = PathBuf::from("/");
        assert_eq!(hooks::units_on(&ctx(&sd, &config), &cwd), want, "case ({ov:?}, {v:?}, {cfg:?})");
    }
}

/// The config source is not called when an override or a view gives the value, and it is called one time otherwise.
#[test]
fn unitstoggle_config_is_not_called_when_an_override_or_a_view_gives_the_value() {
    for ov in [Ov::None, Ov::On, Ov::Off] {
        for v in [View::Absent, View::Unreadable, View::On, View::Off] {
            let (_t, sd) = session(ov, v);
            let calls = Cell::new(0u32);
            let config = |_: &Path| {
                calls.set(calls.get() + 1);
                None
            };
            hooks::units_on(&ctx(&sd, &config), Path::new("/"));
            let want = match (ov, v) {
                (Ov::None, View::Absent | View::Unreadable) => 1,
                _ => 0,
            };
            assert_eq!(calls.get(), want, "config calls for ({ov:?}, {v:?})");
        }
    }
}

/// D45 (plan D-b): the view source is lazy. When an override gives the value, `units_on` does not open `view.json`,
/// as today. The probe is an inotify watch for `IN_OPEN` on `view.json`: the kernel queues the event during the open,
/// so the event is in the queue when `units_on` returns. The case with no override is the control: there the view
/// gives the value, and the probe sees the open. Linux only (inotify); CI runs the cargo tests on ubuntu. A host at its
/// inotify limit (EMFILE, ENOSPC) skips the test with one line; any other error fails it.
#[cfg(target_os = "linux")]
#[test]
fn unitstoggle_view_is_not_read_when_an_override_gives_the_value() {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;

    /// The host is at its inotify limit.
    fn at_limit(e: &std::io::Error) -> bool {
        matches!(e.raw_os_error(), Some(libc::EMFILE | libc::ENOSPC))
    }

    let cases = [(Ov::None, View::Off, false, true), (Ov::On, View::Off, true, false), (Ov::Off, View::On, false, false)];
    for (ov, v, want, opened) in cases {
        let (_t, sd) = session(ov, v);
        let path = std::ffi::CString::new(sd.view_json().as_os_str().as_bytes()).unwrap();
        // SAFETY: a plain libc call with no pointer argument.
        let raw = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if raw < 0 {
            let e = std::io::Error::last_os_error();
            if at_limit(&e) {
                println!("skip unitstoggle_view_is_not_read_when_an_override_gives_the_value: inotify_init1: {e}");
                return;
            }
            panic!("inotify_init1: {e}");
        }
        // SAFETY: `raw` is a new open descriptor that nothing else owns; the `OwnedFd` closes it on each path.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        // SAFETY: `fd` is the open inotify descriptor; `path` is NUL-terminated and lives for the call.
        let wd = unsafe { libc::inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), libc::IN_OPEN) };
        if wd < 0 {
            let e = std::io::Error::last_os_error();
            if at_limit(&e) {
                println!("skip unitstoggle_view_is_not_read_when_an_override_gives_the_value: inotify_add_watch: {e}");
                return;
            }
            panic!("inotify_add_watch: {e}");
        }
        let config = |_: &Path| None;
        let got = hooks::units_on(&ctx(&sd, &config), Path::new("/"));
        // The `IN_OPEN` events of the watch `wd` in the queue; the queue is read until it is empty.
        let mut opens = 0;
        let mut buf = [0u8; 4096];
        loop {
            // SAFETY: `buf` is writable for `buf.len()` bytes; `fd` is open.
            let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n < 0 {
                let e = std::io::Error::last_os_error();
                assert_eq!(e.raw_os_error(), Some(libc::EAGAIN), "inotify read: {e}");
                break;
            }
            let n = n as usize;
            // Each event: `wd` (i32), `mask`, `cookie`, `len` (u32), then `len` bytes of name.
            let mut at = 0;
            while at + 16 <= n {
                let field = |o: usize| <[u8; 4]>::try_from(&buf[at + o..at + o + 4]).unwrap();
                let (ev_wd, mask, len) = (i32::from_ne_bytes(field(0)), u32::from_ne_bytes(field(4)), u32::from_ne_bytes(field(12)));
                if ev_wd == wd && mask & libc::IN_OPEN != 0 {
                    opens += 1;
                }
                at += 16 + len as usize;
            }
        }
        assert_eq!(got, want, "value for ({ov:?}, {v:?})");
        assert_eq!(opens > 0, opened, "view.json opened for ({ov:?}, {v:?})");
    }
}

/// Each `.work_units` field read in `src`: `.work_units` not followed by an identifier character or `(`.
fn field_reads(src: &str) -> Vec<usize> {
    src.match_indices(".work_units")
        .filter(|(i, m)| src[i + m.len()..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '(')))
        .map(|(i, _)| i)
        .collect()
}

/// The text of `hooks.rs` from `pub fn units_on(` to the end of `units_on_session`.
fn units_on_source() -> String {
    let src = std::fs::read_to_string(HOOKS_RS).unwrap();
    let start = src.find("pub fn units_on(").expect("`pub fn units_on(` in hooks.rs");
    let session = start + src[start..].find("pub fn units_on_session(").expect("`pub fn units_on_session(` after `units_on`");
    let end = session + src[session..].find("\n}\n").expect("end of `units_on_session`") + 3;
    src[start..end].to_string()
}

/// Item 33: `units_on` and `units_on_session` read `work_units` by no field of `Overrides`, `SessionView` or
/// `Features`; `units_on` reads the toggle through `Toggles`, and `units_on_session` still calls `units_on`. No read
/// of today is kept (PF3 holds in each case).
#[test]
fn unitstoggle_source_reads_no_toggle_field() {
    assert_eq!(field_reads("a.work_units\nb.work_units)\nc.work_units_x\nd.work_units()\n\"work_units\""), [1, 14]);
    let src = units_on_source();
    let reads: Vec<&str> =
        field_reads(&src).into_iter().map(|i| src[..i].lines().count()).map(|n| src.lines().nth(n.saturating_sub(1)).unwrap_or("").trim()).collect();
    assert!(reads.is_empty(), "field reads of `work_units` in `units_on` of {HOOKS_RS}: {reads:?}");
    assert!(src.contains("Toggles::new("), "`units_on` of {HOOKS_RS} does not read `Toggles`");
    let session = &src[src.find("pub fn units_on_session(").unwrap()..];
    assert!(session.contains("units_on("), "`units_on_session` does not call `units_on`");
}

/// D45 (plan D-c): the `work` hook is of the former module `work_units` (PH-24: a declaration of `PLUGIN_DECLS`, no
/// module owns it), so `units_on` reads the key `work_units`.
#[test]
fn unitstoggle_work_hook_is_of_the_module_work_units() {
    assert_eq!(owner(Contribution::Hook, "work"), None);
    assert_eq!(plugin_owner(Contribution::Hook, "work"), Some("work_units"));
    let src = std::fs::read_to_string(HOOKS_RS).unwrap();
    assert!(src.contains("toggles.key_on(\"work_units\")"), "`units_on` reads the key `work_units`");
}
