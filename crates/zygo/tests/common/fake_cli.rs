//! Fake `claude` and `codex` programs, a fake HTTP endpoint and fake JWTs for the `zygo auth` tests of the login kinds
//! (auth providers design A§6; node AP-15). No helper runs a real vendor program or reaches a real endpoint; every
//! token is made at run time from random bytes.
#![allow(dead_code)] // each test binary uses a part of this module

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The log line that a fake program writes: its name, its arguments, the account variable and whether that variable
/// named a directory when it started.
pub const LOG: &str = "FAKE_CLI_LOG";
/// What a fake program does: `login` (writes a login file, exits 0), `nologin` (exits 0), `fail` (exits 3), `kill`
/// (kills itself with SIGKILL).
pub const MODE: &str = "FAKE_CLI_MODE";
/// The text that the fake `codex login` writes to `$CODEX_HOME/auth.json` in the mode `login`.
pub const CODEX_AUTH: &str = "FAKE_CODEX_AUTH_JSON";

/// The shell text of a fake program `name` whose account variable is `var` and whose login file is `login`.
#[cfg(unix)]
fn script(name: &str, var: &str, login: &str, content: &str) -> String {
    format!(
        r#"#!/bin/sh
d="${var}"
if [ -d "$d" ]; then isdir=dir; else isdir=nodir; fi
printf '%s|%s|%s|%s\n' "{name}" "$*" "$d" "$isdir" >> "${LOG}"
case "${MODE}" in
  login) printf '%s' "{content}" > "$d/{login}"; exit 0 ;;
  nologin) exit 0 ;;
  fail) exit 3 ;;
  kill) kill -9 $$ ;;
esac
exit 4
"#
    )
}

/// A directory with a fake `claude` and a fake `codex` program, for the front of `PATH`.
#[cfg(unix)]
pub fn bin_dir(root: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = root.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    for (name, text) in [
        ("claude", script("claude", "CLAUDE_CONFIG_DIR", ".credentials.json", "{}")),
        ("codex", script("codex", "CODEX_HOME", "auth.json", &format!("${CODEX_AUTH}"))),
    ] {
        let p = bin.join(name);
        std::fs::write(&p, text).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    bin
}

/// The lines of the log `log`: (program, arguments, account variable, `dir` or `nodir`).
pub fn log_lines(log: &Path) -> Vec<(String, String, String, String)> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    text.lines()
        .map(|l| {
            let p: Vec<&str> = l.splitn(4, '|').collect();
            (p[0].to_string(), p[1].to_string(), p[2].to_string(), p[3].to_string())
        })
        .collect()
}

/// Base64url without padding.
pub fn b64url(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// A fresh random text of 24 bytes, base64url.
pub fn random_part() -> String {
    b64url(&rand::random::<[u8; 24]>())
}

/// A fake access token: a JWT whose `exp` claim is `exp` (seconds since the epoch) and whose other parts are random.
pub fn jwt(exp: u64) -> String {
    let head = b64url(br#"{"alg":"none","typ":"JWT"}"#);
    let claims = b64url(format!(r#"{{"exp":{exp},"n":"{}"}}"#, random_part()).as_bytes());
    format!("{head}.{claims}.{}", random_part())
}

/// Now, in seconds since the epoch.
pub fn now_s() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

/// The text of an `auth.json` in the vendor's form (premise PA2) with `access`, a refresh token `refresh` and the
/// account id `account`.
pub fn auth_json(access: &str, refresh: &str, account: &str) -> String {
    format!(
        r#"{{"auth_mode":"chatgpt","OPENAI_API_KEY":null,"tokens":{{"id_token":"{}","access_token":"{access}","refresh_token":"{refresh}","account_id":"{account}"}},"last_refresh":"2026-12-01T00:00:00Z"}}"#,
        jwt(now_s() + 3600)
    )
}

/// One request that the fake endpoint got.
#[derive(Debug, Clone)]
pub struct Req {
    /// The request line and the headers.
    pub head: String,
    pub body: String,
}

impl Req {
    /// The value of header `name` (case-insensitive), if present.
    pub fn header(&self, name: &str) -> Option<String> {
        self.head.lines().skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_string())
        })
    }
}

/// A local fake HTTP endpoint: each connection gets one request and the next answer of the list. It stops after the
/// last answer, or when dropped. Requests go to `requests`.
pub struct FakeHttp {
    pub base: String,
    reqs: Arc<Mutex<Vec<Req>>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl FakeHttp {
    /// Starts an endpoint that answers with each (status, JSON body) of `answers` in turn.
    pub fn start(answers: Vec<(u16, String)>) -> FakeHttp {
        let n = answers.len();
        let queue = Mutex::new(answers.into_iter());
        FakeHttp::start_by(n, move |_| queue.lock().unwrap().next().expect("one answer for each request"))
    }

    /// Starts an endpoint that answers `n` requests, each with the (status, JSON body) that `answer` gives for it.
    pub fn start_by(n: usize, answer: impl Fn(&Req) -> (u16, String) + Send + 'static) -> FakeHttp {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (keep, halt) = (reqs.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(9);
            let mut left = n;
            while left > 0 {
                if halt.load(Ordering::SeqCst) || Instant::now() > deadline {
                    return;
                }
                let mut c = match l.accept() {
                    Ok((c, _)) => c,
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                };
                c.set_nonblocking(false).unwrap();
                c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let req = read_request(&mut c);
                let (status, body) = answer(&req);
                keep.lock().unwrap().push(req);
                let _ = write!(
                    c,
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                left -= 1;
            }
        });
        FakeHttp { base, reqs, stop, thread: Some(thread) }
    }

    /// The requests so far.
    pub fn requests(&self) -> Vec<Req> {
        self.reqs.lock().unwrap().clone()
    }
}

impl Drop for FakeHttp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn read_request(c: &mut std::net::TcpStream) -> Req {
    let mut buf = Vec::new();
    let mut b = [0u8; 4096];
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        match c.read(&mut b) {
            Ok(0) | Err(_) => break buf.len(),
            Ok(n) => buf.extend_from_slice(&b[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    let len = head
        .lines()
        .find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length")).map(|(_, v)| v.trim().parse().unwrap_or(0)))
        .unwrap_or(0usize);
    let mut body = buf[end..].to_vec();
    while body.len() < len {
        match c.read(&mut b) {
            Ok(0) | Err(_) => break,
            Ok(n) => body.extend_from_slice(&b[..n]),
        }
    }
    Req { head, body: String::from_utf8_lossy(&body).into_owned() }
}
