#![allow(dead_code)] // each test binary uses a part of this module

//! What the `zygo update` test targets (`update`, `update_bounds`) share: the release fixture server, the fake terminal,
//! and the temp home for the check at agent start.

use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::{Arc, Mutex};
use zygo::cmd::update::{start_check, PromptIo, StartOutcome};
use zygo_config::Config;
use zygo_core::paths::Paths;
use zygo_core::{Agent, ClientSpec};

/// Held while a copy of the binary is written and while a child is spawned, so no other test's `fork` holds a write
/// descriptor of an executable that is being exec'd (ETXTBSY).
pub static COPY_LOCK: Mutex<()> = Mutex::new(());

pub const CUR: &str = env!("CARGO_PKG_VERSION");

pub const NEW: &str = "9.9.9";

pub fn asset() -> String {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    match os {
        "macos" => format!("zygo-{arch}-apple-darwin"),
        "linux" => format!("zygo-{arch}-unknown-linux-musl"),
        _ => format!("zygo-{arch}-pc-windows-msvc.exe"),
    }
}

pub fn sums(name: &str, bytes: &[u8]) -> String {
    format!("{}  {name}\n", hex::encode(Sha256::digest(bytes)))
}

pub struct Fixture {
    pub port: u16,
    pub log: Arc<Mutex<Vec<String>>>,
}

impl Fixture {
    pub fn start(files: Vec<(String, Vec<u8>)>) -> Fixture {
        Fixture::start_failing(files, Vec::new())
    }

    /// [`Fixture::start`], and each path of `failing` answers `500 Internal Server Error`.
    pub fn start_failing(files: Vec<(String, Vec<u8>)>, failing: Vec<String>) -> Fixture {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let log2 = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&buf).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
                log2.lock().unwrap().push(path.clone());
                let hit = files.iter().find(|(p, _)| *p == path);
                let (status, body): (&str, &[u8]) = match hit {
                    _ if failing.contains(&path) => ("500 Internal Server Error", b"failed"),
                    Some((_, b)) => ("200 OK", b),
                    None => ("404 Not Found", b"not found"),
                };
                let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(body);
                let _ = s.flush();
            }
        });
        Fixture { port, log }
    }

    /// A server that answers each request with `version` (as the VERSION file) after one try of the exclusive lock of
    /// `lock`; the second value records, for each request, whether that try took the lock (then let it go).
    pub fn start_probing(version: &str, lock: PathBuf) -> (Fixture, Arc<Mutex<Vec<bool>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (log, probes) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
        let (log2, probes2) = (log.clone(), probes.clone());
        let body = format!("{version}\n");
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let path = String::from_utf8_lossy(&buf).split_whitespace().nth(1).unwrap_or("").to_string();
                log2.lock().unwrap().push(path);
                let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lock).unwrap();
                let taken = zygo_core::file_lock::FileLock::try_lock(file, zygo_core::file_lock::Mode::Exclusive).is_ok();
                probes2.lock().unwrap().push(taken);
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = s.flush();
            }
        });
        (Fixture { port, log }, probes)
    }

    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn requests(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

pub fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

pub fn no_temp(dir: &Path) {
    for e in std::fs::read_dir(dir).unwrap() {
        let n = e.unwrap().file_name().to_string_lossy().to_string();
        assert!(!n.starts_with(".zygo-update-"), "left over temp file {n}");
    }
}

pub fn version_file(v: &str) -> (String, Vec<u8>) {
    ("/latest/download/VERSION".to_string(), format!("{v}\n").into_bytes())
}

pub fn release(v: &str, bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    vec![(format!("/download/v{v}/SHA256SUMS"), sums(&asset(), bytes).into_bytes()), (format!("/download/v{v}/{}", asset()), bytes.to_vec())]
}

/// A terminal that is not one: the TTY flag, the answers to give, and what was asked and said.
pub struct FakeIo {
    pub tty: bool,
    pub answers: VecDeque<&'static str>,
    pub asked: Vec<String>,
    pub said: Vec<String>,
}

impl FakeIo {
    pub fn tty(answers: &[&'static str]) -> FakeIo {
        FakeIo { tty: true, answers: answers.iter().copied().collect(), asked: Vec::new(), said: Vec::new() }
    }
}

impl PromptIo for FakeIo {
    fn is_tty(&self) -> bool {
        self.tty
    }
    fn ask(&mut self, prompt: &str) -> std::io::Result<String> {
        self.asked.push(prompt.to_string());
        Ok(format!("{}\n", self.answers.pop_front().unwrap_or("")))
    }
    fn say(&mut self, line: &str) {
        self.said.push(line.to_string());
    }
}

/// A temp home: the zygo paths under it and a file that stands for the binary (never the test binary).
pub struct Home {
    pub dir: tempfile::TempDir,
    pub paths: Paths,
    pub exe: PathBuf,
}

pub const OLD: &[u8] = b"old-binary";

pub fn home() -> Home {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let data = dir.path().join("data");
    let paths = Paths {
        config_file: dir.path().join("config.toml"),
        sessions_dir: cache.join("sessions"),
        marketplaces_dir: cache.join("marketplaces"),
        plugin_store: data.join("plugins"),
        approvals_file: data.join("approvals.toml"),
        usage_db: data.join("usage.db"),
        cache_dir: cache,
        data_dir: data,
    };
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let exe = bin.join(if cfg!(windows) { "zygo.exe" } else { "zygo" });
    std::fs::write(&exe, OLD).unwrap();
    Home { dir, paths, exe }
}

pub fn spec(id: &str) -> &'static ClientSpec {
    id.parse::<Agent>().unwrap().spec()
}

pub fn check_cfg(h: &Home, spec: &ClientSpec, cfg: &Config, base: &str, args: &[&str], env: &[(&str, &str)], io: &mut FakeIo) -> StartOutcome {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let env = |k: &str| {
        if k == "ZYGO_RELEASE_BASE" {
            return Some(OsString::from(base));
        }
        env.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    };
    start_check(&h.paths, cfg, spec, &args, &env, &h.exe, io)
}

pub fn check(h: &Home, base: &str, io: &mut FakeIo) -> StartOutcome {
    check_cfg(h, spec("claude-code"), &Config::default(), base, &[], &[], io)
}

pub fn prompt(new: &str) -> String {
    format!("zygo {new} is available (you have {CUR}). Update now? [y/N/s]")
}

pub fn assert_not_installed(h: &Home) {
    assert_eq!(std::fs::read(&h.exe).unwrap(), OLD, "binary changed");
    no_temp(h.exe.parent().unwrap());
}
