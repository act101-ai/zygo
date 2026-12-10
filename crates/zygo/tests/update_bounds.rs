//! The update bound tests: each asserts a time bound of the update check (2 s) against a host that other tests must not
//! load, so they have their own target and run serially under the `SERIAL` lock.

use std::net::TcpListener;
use std::time::{Duration, Instant};
use zygo::cmd::update::StartOutcome;

mod common;
mod dead_port;
#[path = "common/update.rs"]
mod update_common;
#[cfg(unix)]
#[path = "common/update_ws.rs"]
mod update_ws;

use update_common::*;

/// Held for the whole of each test: the tests assert time bounds, so no two of them run at the same time, with or
/// without `--test-threads=1`.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

mod start_check {
    use super::*;

    #[test] // auto-update #6
    fn an_unreachable_server_is_silent_and_bounded() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // Nothing listens: the connection is refused.
        let closed = dead_port::closed_port();
        // Listens and never accepts: the connection opens (backlog) and no reply comes.
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let stalled = silent.local_addr().unwrap().port();
        for port in [closed, stalled] {
            let h = home();
            let mut io = FakeIo::tty(&["y"]);
            let t = Instant::now();
            let got = check(&h, &format!("http://127.0.0.1:{port}"), &mut io);
            let took = t.elapsed();
            assert_eq!(got, StartOutcome::Continue);
            // The limit is 2 s for the request; the margin covers the scheduler of a loaded test host.
            assert!(took < Duration::from_millis(2500), "{took:?}");
            assert!(io.asked.is_empty() && io.said.is_empty(), "{:?} {:?}", io.asked, io.said);
            assert_not_installed(&h);

            // The failed check counts as the check of these 24 h: the next launch does not wait again.
            let t = Instant::now();
            assert_eq!(check(&h, &format!("http://127.0.0.1:{port}"), &mut io), StartOutcome::Continue);
            assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
        }
        drop(silent);
    }
}

#[cfg(unix)]
mod workspace_check {
    use super::*;
    use crate::update_ws::*;
    use common::workspace::Harness;
    use std::ffi::{OsStr, OsString};
    use std::path::Path;

    #[test] // M5 round 2 finding 5, round 3 finding 3: a server that accepts and never answers ends at the 2 s bound
    fn ws_run_with_a_stalled_server_starts_the_member_at_the_bound() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // The total time limit of the check (auto-update design, "Check").
        const BOUND: Duration = Duration::from_secs(2);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        // Each connection is accepted and kept open with no answer.
        std::thread::spawn(move || {
            let mut held = Vec::new();
            for c in l.incoming().flatten() {
                held.push(c);
            }
        });
        let h = locked(Harness::no_tmux);
        let base = OsString::from(format!("http://127.0.0.1:{port}"));
        let r = ws_run_member(&h, Path::new(env!("CARGO_BIN_EXE_zygo")), &base, true, b"", &[]);
        let e = err(&r.o);
        assert!(!e.contains("is available") && !e.contains("zygo update"), "{e}");
        assert_member_ran(&h, &r);
        assert!(r.took >= BOUND - Duration::from_millis(200), "{:?}: the run did not wait for the bound", r.took);
        assert!(r.took < BOUND + Duration::from_secs(3), "{:?}", r.took);
    }

    #[test] // M5 round 2 finding 5: `n`, `s` and `skip` start the member and install nothing; `s` and `skip` keep the skip
    fn ws_run_other_answers_start_the_member() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        for (answer, skip) in [(&b"n\n"[..], None), (b"s\n", Some(NEW)), (b"skip\n", Some(NEW))] {
            let h = locked(Harness::no_tmux);
            let f = Fixture::start(vec![version_file(NEW)]);
            let r = ws_run_member(&h, Path::new(env!("CARGO_BIN_EXE_zygo")), OsStr::new(&f.base()), true, answer, &[]);
            let e = err(&r.o);
            assert!(e.starts_with(&format!("{} ", prompt(NEW))), "{e}");
            assert!(!e.contains("zygo update") && !e.contains("updated to"), "{e}");
            assert_member_ran(&h, &r);
            assert_eq!(f.requests(), vec!["/latest/download/VERSION"]);
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(update_json(&h)).unwrap()).unwrap();
            assert_eq!(v["skip"].as_str(), skip, "{answer:?}: {v}");
        }
    }
}
