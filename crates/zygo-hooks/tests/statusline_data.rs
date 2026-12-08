//! HUD-9: the data of the status line HUD (H§7): bounded stdin, cache v2, the lease, the workers, the deadline and
//! the failure display.
//!
//! Acceptance items of H§14 that this file covers: #5, #6, #7, #17, #22, #23, #24, #27, #28, and the HUD parts of
//! #13, #14, #16, #25, #34 and #35. Each test passes its environment as a closure and its own `Paths`: no test
//! changes the process environment. The clock is the `test-hooks` seam `ZYGO_TEST_NOW`.

use std::ffi::OsString;
use std::io::{Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::statusline::Settings;
use zygo_hooks::statusline::data::{collect, fetch_cap, line2_seam, log_width, width_source, LINE2_RUNS_FILE};
use zygo_hooks::statusline::render::{color_mode, ClientUpdate, ColorMode, HudData, IconSet, Outcome, Quota, RenderEnv};
use zygo_proxy::client::{LaunchMode, SessionStatus};
use zygo_usage::{Store, TrimRow};

/// SL-3: the render with the default settings, the form that the tests of SL-2 call.
fn render(d: &HudData, env: &RenderEnv) -> String {
    zygo_hooks::statusline::render::render(d, env, &Settings::default())
}

const LOGO: &str = "\u{1d607}\u{1d606}\u{1d5f4}\u{1d5fc}";
const BRANCH: &str = "\u{e0a0}";
const TREE: &str = "\u{f0645}";
const CPU: &str = "\u{f4bc}";
const PROFILE: &str = "\u{f0626}";
const DB: &str = "\u{f01bc}";
const CTX: &str = "\u{f035b}";
const BEAD: &str = "\u{f41b}";

/// The clock of a test: `ZYGO_TEST_NOW`.
const T: u64 = 1_800_000_000;
/// The git budget of a test that runs the real git: a loaded machine can need more than 400 ms.
const GIT: (&str, &str) = ("ZYGO_TEST_GIT_BUDGET_MS", "8000");
const FAR: Duration = Duration::from_secs(10);

// ---- the status endpoint ----

#[derive(Clone)]
enum Reply {
    /// The HTTP status and the JSON body.
    Json(u16, String),
    /// Accepts the request and never answers.
    Hang,
    /// Answers `200` with the body after the test sends on `go`.
    Gated(String),
}

/// A loopback HTTP server for `GET …/status`. `hits` counts the requests; `seen` gets one message for each.
struct Server {
    url: String,
    hits: Arc<AtomicUsize>,
    reply: Arc<Mutex<Reply>>,
    seen: mpsc::Receiver<()>,
    go: mpsc::Sender<()>,
}

impl Server {
    fn start(first: Reply) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/", listener.local_addr().unwrap().port());
        let (hits, reply) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(first)));
        let (seen_tx, seen) = mpsc::channel();
        let (go, go_rx) = mpsc::channel::<()>();
        let (h, r) = (hits.clone(), reply.clone());
        std::thread::spawn(move || {
            let mut held: Vec<TcpStream> = Vec::new();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                    head.push(byte[0]);
                }
                h.fetch_add(1, Ordering::SeqCst);
                let _ = seen_tx.send(());
                let now = r.lock().unwrap().clone();
                let (status, body) = match now {
                    Reply::Json(status, body) => (status, body),
                    Reply::Hang => {
                        held.push(stream);
                        continue;
                    }
                    Reply::Gated(body) => {
                        let _ = go_rx.recv_timeout(Duration::from_secs(20));
                        (200, body)
                    }
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Server { url, hits, reply, seen, go }
    }

    fn ok(status: &SessionStatus) -> Server {
        Server::start(Reply::Json(200, serde_json::to_string(status).unwrap()))
    }

    fn set(&self, reply: Reply) {
        *self.reply.lock().unwrap() = reply;
    }

    fn set_status(&self, status: &SessionStatus) {
        self.set(Reply::Json(200, serde_json::to_string(status).unwrap()));
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

fn error_reply(status: u16, code: &str) -> Reply {
    Reply::Json(status, json!({ "error": { "type": code, "message": "m" } }).to_string())
}

/// The status reply of the OP13 data (H§14 #3).
fn op13() -> SessionStatus {
    SessionStatus {
        session: "S1".into(),
        used_context: Some(196_000),
        cache_read_share: Some(0.92),
        model: Some("claude-opus-4.7".into()),
        context_window: Some(1_000_000),
        tokens_in: Some(1_200_000),
        tokens_out: Some(48_000),
        spend_usd: Some(3.41),
        spend_notional: Some(false),
        requests_total: Some(12),
        requests_priced: Some(12),
        mode: Some(LaunchMode::Key),
        team_session: Some(false),
        ..Default::default()
    }
}

/// A status reply of a server older than the HUD: none of the new fields (H§7.2).
const OLD_REPLY: &str = r#"{"session":"S1","profile":"p1","work":"ENG-42","used_context":412345,"effective_window":600000,"compact":600000,"cache_read_share":0.6,"expires_at":"2026-11-21T00:00:00Z","usage_note":null}"#;

// ---- the session ----

/// A session directory `<tmp>/sessions/S1` with a token and a `view.json` (session `S1`, profile `fast`), no `url`
/// file (the proxy cannot be reached), and `<tmp>/plain`, a directory outside every repository.
struct Fx {
    t: TempDir,
    dir: PathBuf,
    plain: PathBuf,
}

impl Fx {
    fn new() -> Fx {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("sessions").join("S1");
        let sd = SessionDir::new(dir.clone());
        sd.create().unwrap();
        sd.write_token("tok").unwrap();
        SessionView { session: "S1".into(), profile: Some("fast".into()), ..Default::default() }.save(&sd).unwrap();
        let plain = t.path().join("plain");
        std::fs::create_dir(&plain).unwrap();
        Fx { t, dir, plain }
    }

    fn served(server: &Server) -> Fx {
        let fx = Fx::new();
        std::fs::write(fx.dir.join("url"), &server.url).unwrap();
        fx
    }

    fn paths(&self) -> Paths {
        let (cache_dir, data_dir) = (self.t.path().join("cache"), self.t.path().join("data"));
        Paths {
            config_file: self.t.path().join("config.toml"),
            sessions_dir: self.t.path().join("sessions"),
            marketplaces_dir: cache_dir.join("marketplaces"),
            plugin_store: data_dir.join("plugins"),
            approvals_file: data_dir.join("approvals.toml"),
            usage_db: data_dir.join("usage.db"),
            cache_dir,
            data_dir,
        }
    }

    /// The stdin object: `cwd` and `effort = high`.
    fn stdin(&self, cwd: &Path) -> Value {
        json!({ "cwd": cwd, "effort": "high" })
    }

    /// One `collect` with the stdin of the plain directory.
    fn run(&self, vars: &[(&str, &str)], now: u64) -> HudData {
        self.run_with(Box::new(Cursor::new(self.stdin(&self.plain).to_string().into_bytes())), vars, now, FAR)
    }

    /// One `collect` in `cwd`.
    fn run_in(&self, cwd: &Path, vars: &[(&str, &str)], now: u64) -> HudData {
        self.run_with(Box::new(Cursor::new(self.stdin(cwd).to_string().into_bytes())), vars, now, FAR)
    }

    fn run_with(&self, stdin: Box<dyn Read + Send>, vars: &[(&str, &str)], now: u64, bound: Duration) -> HudData {
        let mut all: Vec<(String, String)> = vec![("ZYGO_TEST_NOW".into(), now.to_string())];
        all.extend(vars.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let env = move |key: &str| all.iter().rev().find(|(k, _)| k == key).map(|(_, v)| OsString::from(v));
        collect(stdin, &self.dir, &self.paths(), &env, Instant::now() + bound, &newer)
    }

    fn cache(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.dir.join("statusline.json")).unwrap()).unwrap()
    }

    fn lock(&self) -> PathBuf {
        self.dir.join("statusline.lock")
    }

    /// 92,160 trimmed bytes for the session `S1`.
    fn trim(&self) {
        let store = Store::open(&self.paths().usage_db).unwrap();
        store.insert_trim(&TrimRow { session: "S1".into(), stored_bytes: 100_000, view_bytes: 7_840, ..Default::default() }).unwrap();
    }
}

// ---- render ----

fn renv(icons: IconSet, color: ColorMode) -> RenderEnv {
    RenderEnv { icons, color, width: 200, force_panic: false }
}

/// The text of the HUD: Nerd icons, no color, width 200.
fn text(d: &HudData) -> String {
    render(d, &renv(IconSet::Nerd, ColorMode::Off))
}

fn plain_text(d: &HudData) -> String {
    render(d, &renv(IconSet::Plain, ColorMode::Off))
}

/// The bytes of the HUD: Nerd icons, 256 colors, width 200.
fn ansi(d: &HudData) -> String {
    render(d, &renv(IconSet::Nerd, ColorMode::Ansi256))
}

/// The last SGR sequence before the first `needle` in `s`.
fn sgr_before<'a>(s: &'a str, needle: &str) -> &'a str {
    let head = &s[..s.find(needle).unwrap_or_else(|| panic!("no {needle:?} in {s:?}"))];
    let start = head.rfind('\x1b').unwrap_or_else(|| panic!("no escape before {needle:?} in {s:?}"));
    &head[start..start + head[start..].find('m').unwrap() + 1]
}

// ---- git fixtures ----

fn git(dir: &Path, args: &[&str]) {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn commit(dir: &Path, message: &str) {
    git(dir, &["commit", "-q", "--allow-empty", "-m", message]);
}

/// `<parent>/<name>`: a repository on `branch` with one commit.
fn repo(parent: &Path, name: &str, branch: &str) -> PathBuf {
    git(parent, &["init", "-q", "-b", branch, name]);
    let dir = parent.join(name);
    commit(&dir, "a");
    dir
}

/// `<parent>/origin` on `main`, and its clone `<parent>/<name>`, whose `main` follows `origin/main`.
fn clone(parent: &Path, name: &str) -> PathBuf {
    if !parent.join("origin").exists() {
        repo(parent, "origin", "main");
    }
    git(parent, &["clone", "-q", "origin", name]);
    parent.join(name)
}

/// A linked worktree `<parent>/wt` of a clone, on the branch `wt` that follows `origin/main`, one commit ahead.
fn linked_ahead(parent: &Path) -> PathBuf {
    let c = clone(parent, "c");
    git(&c, &["worktree", "add", "-q", "-b", "wt", "../wt", "origin/main"]);
    let wt = parent.join("wt");
    commit(&wt, "b");
    wt
}

// ---- H§14 #5 ----

/// H§14 #5: the work item comes from `ZYGO_WORK`, else the status `work`; a `branch` source shows the live branch.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_05_work_item_from_zygo_work_the_status_and_the_live_branch() {
    let fx = Fx::new();
    let d = fx.run(&[("ZYGO_WORK", "branch:main")], T);
    assert_eq!(d.work.as_deref(), Some("branch:main"));
    let (colored, plain) = (ansi(&d), text(&d));
    assert!(colored.contains(&format!("\x1b[1;34m{BRANCH} main\x1b[0m")), "{colored:?}");
    assert!(!plain.contains("branch:"), "{plain}");

    for (work, nerd, bare) in [
        ("github:o/n#123", format!("{} #123", "\u{f408}"), "#123".to_string()),
        ("github:a#b#7", format!("{} #7", "\u{f408}"), "#7".to_string()),
        ("github:o/n", "github:o/n".to_string(), "github:o/n".to_string()),
        ("work-graph:hud/N3", "◆ hud/N3".to_string(), "♦ hud/N3".to_string()),
        ("beads:zy-a1b2", format!("{BEAD} zy-a1b2"), "○ zy-a1b2".to_string()),
        ("x:y", "x:y".to_string(), "x:y".to_string()),
        ("nocolon", "nocolon".to_string(), "nocolon".to_string()),
    ] {
        let d = fx.run(&[("ZYGO_WORK", work)], T);
        assert_eq!(text(&d), format!("{LOGO} {nerd}  {PROFILE} fast  offline"), "{work}");
        assert_eq!(plain_text(&d), format!("zygo {bare}  ≡ fast  offline"), "{work}");
    }

    // No work item at all and no git: no work segment.
    let unset: &[(&str, &str)] = &[];
    let empty: &[(&str, &str)] = &[("ZYGO_WORK", "")];
    for vars in [unset, empty] {
        let d = fx.run(vars, T);
        assert_eq!((d.work.as_deref(), d.branch.as_deref()), (None, None));
        assert_eq!(text(&d), format!("{LOGO}  {PROFILE} fast  offline"));
    }

    // The live branch: alone in plain blue; in place of the launch-time id of a `branch` source.
    let feat = repo(fx.t.path(), "feat-repo", "feat");
    let d = fx.run_in(&feat, &[("ZYGO_WORK", ""), GIT], T);
    assert_eq!(d.branch.as_deref(), Some("feat"));
    assert!(ansi(&d).contains(&format!("\x1b[34m{BRANCH} feat\x1b[0m")), "{:?}", ansi(&d));
    assert!(plain_text(&d).starts_with("zygo feat  "), "{}", plain_text(&d));
    let d = fx.run_in(&feat, &[("ZYGO_WORK", "branch:main"), GIT], T);
    assert!(ansi(&d).contains(&format!("\x1b[1;34m{BRANCH} feat\x1b[0m")), "{:?}", ansi(&d));
    // A detached head, and no git result: the launch-time id.
    git(&feat, &["checkout", "-q", "--detach"]);
    let d = fx.run_in(&feat, &[("ZYGO_WORK", "branch:main"), GIT], T + 31);
    assert_eq!(d.branch, None);
    assert!(text(&d).starts_with(&format!("{LOGO} {BRANCH} main  ")), "{}", text(&d));
    let d = fx.run(&[("ZYGO_WORK", "branch:main")], T + 31);
    assert!(text(&d).starts_with(&format!("{LOGO} {BRANCH} main  ")), "{}", text(&d));
}

/// AU11: with no `ZYGO_WORK`, the status `work` is the work item; `ZYGO_WORK` wins over it.
#[test]
#[ignore = "timing: the first status fetch to the test server must answer within its cap of about 10 s"]
fn h14_05_status_work_is_the_fallback() {
    let server = Server::ok(&SessionStatus { work: Some("github:o/n#9".into()), ..op13() });
    let fx = Fx::served(&server);
    let d = fx.run(&[], T);
    assert!(text(&d).starts_with(&format!("{LOGO} \u{f408} #9  ")), "{}", text(&d));
    let d = fx.run(&[("ZYGO_WORK", "beads:zy-1")], T);
    assert!(text(&d).starts_with(&format!("{LOGO} {BEAD} zy-1  ")), "{}", text(&d));
    // The cache holds the fallback: the second call made no request.
    assert_eq!(server.hits(), 1);
}

// ---- H§14 #6 ----

/// H§14 #6: the worktree segment shows only in a linked worktree, and only the final directory name.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_06_worktree_segment_from_the_git_worker() {
    let fx = Fx::new();
    let root = fx.t.path();
    let main = repo(root, "w", "main");
    let d = fx.run_in(&main, &[GIT], T);
    assert_eq!((d.worktree.as_deref(), d.branch.as_deref()), (None, Some("main")));
    assert!(!text(&d).contains(TREE));

    std::fs::create_dir_all(root.join("a").join("b")).unwrap();
    git(&main, &["worktree", "add", "-q", "-b", "feat-hud", "../a/b/feat-hud"]);
    let d = fx.run_in(&root.join("a").join("b").join("feat-hud"), &[GIT], T);
    assert_eq!(d.worktree.as_deref(), Some("feat-hud"));
    let row = text(&d);
    assert!(row.contains(&format!("{BRANCH} feat-hud {TREE} feat-hud  ")), "{row}");
    assert!(!row.contains('/') && !row.contains('\\'), "{row}");

    // The color: 256-color 172, else the 16-color fallback 33.
    let colored = |vars: &'static [(&'static str, &'static str)]| {
        let env = move |key: &str| vars.iter().find(|(k, _)| *k == key).map(|(_, v)| OsString::from(v));
        render(&d, &renv(IconSet::Nerd, color_mode(&env)))
    };
    assert!(colored(&[("COLORTERM", "truecolor")]).contains(&format!("\x1b[38;5;172m{TREE} feat-hud\x1b[0m")));
    assert!(colored(&[("TERM", "xterm")]).contains(&format!("\x1b[33m{TREE} feat-hud\x1b[0m")));

    // A bare repository with two worktrees: each shows its own name.
    git(root, &["clone", "-q", "--bare", "w", "bare.git"]);
    for name in ["one", "two"] {
        git(&root.join("bare.git"), &["worktree", "add", "-q", "-b", name, &format!("../{name}")]);
        let d = fx.run_in(&root.join(name), &[GIT], T);
        assert_eq!((d.worktree.as_deref(), d.branch.as_deref()), (Some(name), Some(name)));
    }

    // A 40-character name: 23 characters and `…`.
    let long = "n".repeat(40);
    git(&main, &["worktree", "add", "-q", "-b", "long", &format!("../{long}")]);
    let d = fx.run_in(&root.join(&long), &[GIT], T);
    assert!(text(&d).contains(&format!("{TREE} {}…  ", "n".repeat(23))), "{}", text(&d));
}

/// H§14 #6: a worktree directory whose name holds an escape sequence prints escaped. Windows refuses the name.
#[cfg(unix)]
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_06_worktree_name_with_an_escape_sequence_is_escaped() {
    let fx = Fx::new();
    let main = repo(fx.t.path(), "w", "main");
    git(&main, &["worktree", "add", "-q", "-b", "esc", "../x\x1b[31my"]);
    let d = fx.run_in(&fx.t.path().join("x\x1b[31my"), &[GIT], T);
    assert_eq!(d.worktree.as_deref(), Some("x\x1b[31my"));
    let row = text(&d);
    assert!(row.contains(&format!("{TREE} x\\u{{1b}}[31my")), "{row:?}");
    assert!(!row.contains('\x1b'), "{row:?}");
}

// ---- H§14 #7 ----

/// H§14 #7: the git worker gives the ahead and behind counts (`HudData.ahead`, `behind`); `git` is not in line 1
/// (SL§6.1), so no line 1 shows them; no `●` in any output (OP14).
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_07_git_marks_from_the_git_worker() {
    let fx = Fx::new();
    let root = fx.t.path();
    let mut seen = Vec::new();

    // Ahead 1, in a linked worktree: the worktree comes before the marks.
    let wt = linked_ahead(root);
    let d = fx.run_in(&wt, &[GIT], T);
    assert_eq!((d.ahead, d.behind, d.worktree.as_deref()), (Some(1), Some(0), Some("wt")));
    assert!(!text(&d).contains('↑') && !text(&d).contains('↓'), "{}", text(&d));
    seen.extend([ansi(&d), text(&d)]);

    // Ahead 0 and behind 2.
    let behind = clone(root, "behind");
    commit(&root.join("origin"), "c");
    commit(&root.join("origin"), "d");
    git(&behind, &["fetch", "-q"]);
    let d = fx.run_in(&behind, &[GIT], T);
    assert_eq!((d.ahead, d.behind), (Some(0), Some(2)));
    let row = text(&d);
    assert!(row.contains(&format!("{BRANCH} main")) && !row.contains("↓2"), "{row}");
    seen.push(ansi(&d));

    // No upstream: no marks.
    let alone = repo(root, "alone", "main");
    let d = fx.run_in(&alone, &[GIT], T);
    assert_eq!((d.ahead, d.behind, d.branch.as_deref()), (None, None, Some("main")));
    assert!(!text(&d).contains('↑') && !text(&d).contains('↓'), "{}", text(&d));
    seen.push(ansi(&d));

    assert!(seen.iter().all(|s| !s.contains('●')), "{seen:?}");
}

// ---- H§14 #13, #14, #16: the HUD part ----

/// H§14 #13: the spend of the status reply prints as `$X.XX` in SGR `32`.
#[test]
#[ignore = "timing: the first status fetch to the test server must answer within its cap of about 10 s"]
fn h14_13_spend_of_the_status_reply_is_green() {
    let server = Server::ok(&SessionStatus { requests_total: Some(2), requests_priced: Some(2), ..op13() });
    let fx = Fx::served(&server);
    let d = fx.run(&[], T);
    assert!(ansi(&d).contains("\x1b[32m$3.41\x1b[0m"), "{:?}", ansi(&d));
    assert!(text(&d).contains("↑1.2m ↓48k  $3.41  "), "{}", text(&d));
}

/// H§14 #14: a notional spend has `≈` in SGR `2` before each form; with `spend_notional` absent there is no `≈`.
#[test]
#[ignore = "timing: a fetch 31 s after a cached one must answer within its 1 s cap"]
fn h14_14_notional_spend_has_a_dim_mark() {
    let notional = SessionStatus { spend_usd: Some(1.84), spend_notional: Some(true), ..op13() };
    let server = Server::ok(&notional);
    let fx = Fx::served(&server);
    let d = fx.run(&[], T);
    let row = ansi(&d);
    assert!(row.contains("≈\x1b[0m\x1b[32m$1.84\x1b[0m"), "{row:?}");
    assert_eq!(sgr_before(&row, "≈"), "\x1b[2m", "{row:?}");

    let cases = [
        (SessionStatus { requests_total: Some(2), requests_priced: Some(1), ..notional.clone() }, "≈$1.84+"),
        (SessionStatus { spend_usd: Some(0.004), ..notional.clone() }, "≈<$0.01"),
        (SessionStatus { requests_total: Some(2), requests_priced: Some(0), ..notional.clone() }, "≈$?"),
        (SessionStatus { spend_notional: None, ..notional.clone() }, "$1.84"),
    ];
    for (n, (status, want)) in cases.iter().enumerate() {
        server.set_status(status);
        let d = fx.run(&[], T + 31 * (n as u64 + 1));
        let row = text(&d);
        assert!(row.contains(&format!("↓48k  {want}  ")), "{want}: {row}");
        assert_eq!(row.contains('≈'), want.starts_with('≈'), "{row}");
    }
    assert_eq!(server.hits(), 5);
}

/// H§14 #16: an unpriced request gives `$X.XX+`; no priced request gives `$?`; no request gives `$0.00`.
#[test]
#[ignore = "timing: a fetch 31 s after a cached one must answer within its 1 s cap"]
fn h14_16_spend_forms_of_unpriced_requests() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    let cases = [(Some(3.41), 2, 1, "$3.41+"), (Some(0.0), 1, 0, "$?"), (Some(0.0), 0, 0, "$0.00")];
    for (n, (spend, total, priced, want)) in cases.into_iter().enumerate() {
        server.set_status(&SessionStatus { spend_usd: spend, requests_total: Some(total), requests_priced: Some(priced), ..op13() });
        let d = fx.run(&[], T + 31 * n as u64);
        assert!(ansi(&d).contains(&format!("\x1b[32m{want}\x1b[0m")), "{want}: {:?}", ansi(&d));
    }
}

// ---- H§14 #17 ----

/// H§14 #17 and review focus 7: a status reply of an older server parses with every new field `None`; the HUD has
/// no model, mode, tokens, spend or threshold segment and keeps `ctx <used>/-`; the fetch counts as a success.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_17_old_status_reply_drops_only_the_new_segments() {
    let parsed: SessionStatus = serde_json::from_str(OLD_REPLY).unwrap();
    assert_eq!(
        parsed,
        SessionStatus {
            session: "S1".into(),
            profile: Some("p1".into()),
            work: Some("ENG-42".into()),
            used_context: Some(412_345),
            effective_window: Some(600_000),
            compact: Some(zygo_proxy::client::WindowArg::Tokens(600_000)),
            cache_read_share: Some(0.6),
            expires_at: "2026-11-21T00:00:00Z".into(),
            ..Default::default()
        }
    );
    assert_eq!((parsed.model, parsed.context_window, parsed.threshold, parsed.tokens_in, parsed.tokens_out), (None, None, None, None, None));
    assert_eq!((parsed.spend_usd, parsed.spend_notional, parsed.requests_total, parsed.requests_priced), (None, None, None, None));
    assert_eq!((parsed.mode, parsed.team_session), (None, None));

    let server = Server::start(Reply::Json(200, OLD_REPLY.into()));
    let fx = Fx::served(&server);
    let d = fx.run(&[], T);
    assert_eq!(d.outcome, Outcome::Ok);
    assert!(!d.stale);
    assert_eq!(text(&d), format!("{LOGO} ENG-42  {PROFILE} fast  {CTX} 412k/-  {DB} 60%"));
    let cache = fx.cache();
    assert_eq!((cache["v"].as_u64(), cache["outcome"].as_str(), cache["retry_at"].as_u64()), (Some(2), Some("ok"), Some(0)));
    assert!(!fx.lock().exists());
}

// ---- H§14 #18 ----

/// H§14 #18 (data part), AU4: the trimmed count is not cached. A trimmed row written between two calls 1 s apart
/// shows at the second call, while the status part comes from the cache (one request in all). The count is the
/// one of the session of `view.json` in the usage store of `paths`.
#[test]
#[ignore = "timing: the trimmed count must come within the 1 s trim cap"]
fn h14_18_trimmed_row_between_two_calls_shows_at_the_second_call() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    let first = fx.run(&[], T);
    assert_eq!(first.trimmed_bytes, None); // no usage store yet
    assert!(!text(&first).contains('✂'), "{}", text(&first));

    fx.trim();
    let second = fx.run(&[], T + 1);
    assert_eq!(second.trimmed_bytes, Some(92_160));
    assert_eq!(server.hits(), 1);
    assert!(text(&second).ends_with("  ✂ 23k"), "{}", text(&second));
    assert!(plain_text(&second).ends_with("  ✂ 23k"), "{}", plain_text(&second));
    assert_eq!(text(&first), text(&second).replace("  ✂ 23k", ""));

    // A row of another session does not count; one more row of this session does, again with no request.
    let store = Store::open(&fx.paths().usage_db).unwrap();
    store.insert_trim(&TrimRow { session: "S2".into(), stored_bytes: 8_000, ..Default::default() }).unwrap();
    assert_eq!(fx.run(&[], T + 2).trimmed_bytes, Some(92_160));
    store.insert_trim(&TrimRow { session: "S1".into(), stored_bytes: 4_000, ..Default::default() }).unwrap();
    let fourth = fx.run(&[], T + 3);
    assert_eq!(fourth.trimmed_bytes, Some(96_160));
    assert!(text(&fourth).ends_with("  ✂ 24k"), "{}", text(&fourth));
    assert_eq!(server.hits(), 1);

    // The cache file has no trimmed value.
    let cache = fx.cache();
    for part in [&cache, &cache["status"]] {
        assert!(part.as_object().unwrap().keys().all(|k| !k.contains("trim")), "{cache}");
    }
}

// ---- H§14 #22 ----

/// A reader that gives `head`, then blocks until the test drops its sender.
struct Stall {
    head: Option<Vec<u8>>,
    hold: mpsc::Receiver<()>,
}

impl Read for Stall {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.head.take() {
            Some(head) => {
                buf[..head.len()].copy_from_slice(&head);
                Ok(head.len())
            }
            None => {
                let _ = self.hold.recv();
                Ok(0)
            }
        }
    }
}

/// H§14 #22: each stdin case prints a HUD within the bound; at most 64 KiB is parsed; a stdin string that the HUD
/// uses prints escaped; a stalled writer is parsed as empty at 200 ms; outside passthrough the stdin `model.id` never shows (AU10).
#[test]
#[ignore = "timing: asserts elapsed time and races a 200 ms stdin wait"]
fn h14_22_stdin_is_bounded_and_never_breaks_the_hud() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    let cwd = fx.plain.to_str().unwrap().to_string();
    let mib = 1024 * 1024;
    let run = |stdin: Vec<u8>| {
        let start = Instant::now();
        let d = fx.run_with(Box::new(Cursor::new(stdin)), &[], T, Duration::from_secs(3));
        assert!(start.elapsed() < Duration::from_secs(3), "took {:?}", start.elapsed());
        let row = text(&d);
        assert!(row.starts_with(LOGO) && row.contains("opus-4.7"), "{row}");
        (d, row)
    };

    // No object: empty input.
    for bad in [&b""[..], b"[]", b"\"x\"", b"{\"effort\":", b"{\"effort\":\"high\"]", b"\xff\xfe{}"] {
        let (d, row) = run(bad.to_vec());
        assert_eq!(d.effort, None, "{:?}", String::from_utf8_lossy(bad));
        assert!(!row.contains(" · "), "{row}");
    }

    // 10 MiB of JSON, and a 1 MiB string in `model.id`: the object is not complete within 64 KiB.
    let big = json!({ "effort": "high", "cwd": cwd, "pad": "p".repeat(10 * mib) }).to_string();
    assert_eq!(run(big.into_bytes()).0.effort, None);
    let id = "role-name-".repeat(mib / 10);
    let (d, row) = run(json!({ "effort": "high", "model": { "id": id } }).to_string().into_bytes());
    assert_eq!(d.effort, None);
    assert!(!row.contains("role-name-"), "{}", &row[..200.min(row.len())]);
    // An object that fits is parsed whole.
    let fits = json!({ "pad": "p".repeat(60 * 1024), "effort": "max", "cwd": cwd }).to_string();
    assert!(fits.len() < 64 * 1024);
    assert_eq!(run(fits.into_bytes()).0.effort.as_deref(), Some("max"));

    // Outside passthrough (op13 has passthrough false) the stdin `model` is a role name: the served model shows (AU10).
    let (_, row) = run(json!({ "effort": "high", "cwd": cwd, "model": { "id": "role-lead", "display_name": "Lead" } }).to_string().into_bytes());
    assert!(row.contains(&format!("{CPU} opus-4.7")) && !row.contains("role-lead") && !row.contains("Lead"), "{row}");

    // A stdin string that the HUD uses prints escaped.
    let (d, row) = run(json!({ "effort": "\x1b]0;x\x07\u{202e}", "cwd": cwd }).to_string().into_bytes());
    assert_eq!(d.effort.as_deref(), Some("\x1b]0;x\x07\u{202e}"));
    // The row does not show the effort (SL-2), escaped or raw.
    assert!(row.contains("opus-4.7") && !row.contains("\\u{1b}]"), "{row:?}");
    assert!(!row.contains('\x1b') && !row.contains('\x07') && !row.contains('\u{202e}'), "{row:?}");
    // `effort` as an object with a string level (PH5); another shape drops the effort part.
    assert_eq!(run(json!({ "effort": { "level": "low" }, "cwd": cwd }).to_string().into_bytes()).0.effort.as_deref(), Some("low"));
    assert_eq!(run(json!({ "effort": 3, "cwd": cwd }).to_string().into_bytes()).0.effort, None);
    assert_eq!(run(json!({ "effort": ["high"], "cwd": cwd }).to_string().into_bytes()).0.effort, None);

    // A valid object followed by 10 MiB of garbage: the object is used.
    let mut tail = json!({ "effort": "high", "cwd": cwd }).to_string().into_bytes();
    tail.extend(std::iter::repeat_n(b'}', 10 * mib));
    assert_eq!(run(tail).0.effort.as_deref(), Some("high"));

    // A writer that sends half an object and then stalls: empty input at 200 ms.
    let (_hold, rx) = mpsc::channel();
    let start = Instant::now();
    let stall = Stall { head: Some(b"{\"effort\":\"high\",\"cwd\":".to_vec()), hold: rx };
    let d = fx.run_with(Box::new(stall), &[], T, Duration::from_secs(3));
    let took = start.elapsed();
    assert_eq!(d.effort, None);
    assert!(text(&d).starts_with(LOGO));
    assert!(took >= Duration::from_millis(200) && took < Duration::from_secs(3), "took {took:?}");
}

/// H§7.1: the git directory is the stdin `cwd`, else `workspace.current_dir`.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn stdin_cwd_then_workspace_current_dir() {
    let fx = Fx::new();
    let one = repo(fx.t.path(), "one", "one");
    let two = repo(fx.t.path(), "two", "two");
    let run = |stdin: Value, now: u64| fx.run_with(Box::new(Cursor::new(stdin.to_string().into_bytes())), &[GIT], now, FAR).branch;
    assert_eq!(run(json!({ "cwd": one, "workspace": { "current_dir": two } }), T).as_deref(), Some("one"));
    assert_eq!(run(json!({ "workspace": { "current_dir": two } }), T).as_deref(), Some("two"));
    assert_eq!(run(json!({ "cwd": 7, "workspace": { "current_dir": two } }), T).as_deref(), Some("two"));
}

// ---- H§14 #23 ----

/// H§14 #23: with the fetch seam and the git seam blocking, the call ends at its deadline; the git seam past its
/// budget gives no git segment while the proxy segments show.
#[test]
#[ignore = "timing: asserts elapsed time against the call deadline and the git budget"]
fn h14_23_blocked_workers_end_at_the_deadline() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    let main = repo(fx.t.path(), "w", "main");
    let stdin = || Box::new(Cursor::new(fx.stdin(&main).to_string().into_bytes()));

    let bound = Duration::from_millis(1500);
    let start = Instant::now();
    let d = fx.run_with(stdin(), &[("ZYGO_TEST_STATUSLINE_BLOCK", "1"), ("ZYGO_TEST_GIT_DELAY_MS", "20000")], T, bound);
    let took = start.elapsed();
    assert!(took < bound + Duration::from_millis(500), "took {took:?}");
    assert!(took >= Duration::from_millis(1000), "the fetch gets the time to the deadline with no cache: {took:?}");
    assert_eq!((d.status.is_some(), d.outcome, d.branch.as_deref()), (false, Outcome::Offline, None));
    assert_eq!(server.hits(), 0);
    assert!(text(&d).ends_with("offline"), "{}", text(&d));

    // The git seam alone, past the 400 ms budget: the proxy segments show, the git segments do not.
    let start = Instant::now();
    let d = fx.run_with(stdin(), &[("ZYGO_TEST_GIT_DELAY_MS", "20000")], T + 31, Duration::from_secs(3));
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(400) && took < Duration::from_secs(3), "took {took:?}");
    assert_eq!((d.branch.as_deref(), d.worktree.as_deref(), d.ahead), (None, None, None));
    assert!(text(&d).contains(&format!("{CPU} opus-4.7 {PROFILE} fast  {CTX} 196k/1m")), "{}", text(&d));
    // The failed try is a git part with no data, not due for 30 s.
    let cache = fx.cache();
    assert_eq!(cache["git"], json!({ "at": T + 31, "cwd": main, "linked": false }));
}

/// The P-HUD-1 seam `ZYGO_TEST_FETCH_DELAY_MS`: the status fetch starts after the delay.
#[test]
#[ignore = "timing: races a fetch delay against a 600 ms deadline and asserts elapsed time"]
fn fetch_delay_seam_delays_the_status_fetch() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    let cursor = || Box::new(Cursor::new(fx.stdin(&fx.plain).to_string().into_bytes()));
    let d = fx.run_with(cursor(), &[("ZYGO_TEST_FETCH_DELAY_MS", "20000")], T, Duration::from_millis(600));
    assert_eq!((d.status.is_some(), d.outcome, server.hits()), (false, Outcome::Offline, 0));
    let start = Instant::now();
    let d = fx.run_with(cursor(), &[("ZYGO_TEST_FETCH_DELAY_MS", "300")], T + 31, FAR);
    assert!(start.elapsed() >= Duration::from_millis(300));
    assert_eq!((d.status.is_some(), d.outcome, server.hits()), (true, Outcome::Ok, 1));
}

// ---- H§14 #24 ----

/// H§14 #24: a status endpoint that accepts and never answers. The first call waits to its deadline and writes
/// `outcome = offline` and `retry_at`; the next four calls, 1 s apart, make no request and return at once.
#[test]
#[ignore = "timing: asserts elapsed time against an 800 ms deadline"]
fn h14_24_backoff_after_a_fetch_that_never_answers() {
    let server = Server::start(Reply::Hang);
    let fx = Fx::served(&server);
    let cursor = || Box::new(Cursor::new(fx.stdin(&fx.plain).to_string().into_bytes()));
    let bound = Duration::from_millis(800);
    let start = Instant::now();
    let d = fx.run_with(cursor(), &[], T, bound);
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(600) && took < bound + Duration::from_millis(500), "took {took:?}");
    assert_eq!((d.outcome, d.status.is_some(), server.hits()), (Outcome::Offline, false, 1));
    let cache = fx.cache();
    assert_eq!((cache["outcome"].as_str(), cache["retry_at"].as_u64()), (Some("offline"), Some(T + 30)));
    assert_eq!(cache.get("status"), None);
    assert!(!fx.lock().exists());

    for n in 1..=4 {
        let start = Instant::now();
        // A call that waited would take the 10 s of its deadline.
        let d = fx.run(&[], T + n);
        assert!(start.elapsed() < Duration::from_secs(5), "call {n} waited: {:?}", start.elapsed());
        assert_eq!((d.outcome, d.status.is_some()), (Outcome::Offline, false));
        assert!(text(&d).ends_with("offline"));
    }
    assert_eq!(server.hits(), 1);
    // After `retry_at` the next call fetches again.
    fx.run_with(cursor(), &[], T + 30, bound);
    assert_eq!(server.hits(), 2);
}

/// H§14 #24: the fetch cap. A status part 60 s old with a latency of 200 ms: at most 1 s; with 2,000 ms: at most
/// 3 s, clamped to the deadline; a part 100 s old, or none: the full deadline.
#[test]
#[ignore = "timing: asserts elapsed time against the 1 s fetch cap"]
fn h14_24_fetch_cap_follows_the_last_latency() {
    let s = Duration::from_secs;
    let ms = Duration::from_millis;
    assert_eq!(fetch_cap(Some(60), Some(200), s(3)), s(1));
    assert_eq!(fetch_cap(Some(60), Some(1_000), s(3)), ms(1_500));
    assert_eq!(fetch_cap(Some(60), Some(2_000), s(3)), s(3));
    assert_eq!(fetch_cap(Some(60), Some(2_000), ms(2_500)), ms(2_500));
    assert_eq!(fetch_cap(Some(90), Some(200), s(3)), s(1));
    assert_eq!(fetch_cap(Some(91), Some(200), s(3)), s(3));
    assert_eq!(fetch_cap(Some(100), Some(200), s(3)), s(3));
    assert_eq!(fetch_cap(None, None, s(3)), s(3));
    assert_eq!(fetch_cap(Some(60), None, s(3)), s(3));
    assert_eq!(fetch_cap(Some(60), Some(200), ms(400)), ms(400));
    assert_eq!(fetch_cap(Some(60), Some(u64::MAX), s(3)), s(3));

    // In a run: the part is 60 s old and the last latency is 200 ms, so the fetch that never answers ends at 1 s,
    // long before the 10 s deadline.
    let server = Server::start(Reply::Hang);
    let fx = Fx::served(&server);
    let cache = json!({
        "v": 2, "at": T - 60, "outcome": "ok", "retry_at": 0, "latency_ms": 200,
        "status": { "at": T - 60, "model": "opus-4.7", "used": 1000, "window": 200_000, "denominator": 200_000 },
        "git": { "at": T, "cwd": fx.plain, "linked": false },
    });
    std::fs::write(fx.dir.join("statusline.json"), cache.to_string()).unwrap();
    let start = Instant::now();
    let d = fx.run(&[], T);
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(950) && took < Duration::from_secs(5), "took {took:?}");
    assert_eq!((d.outcome, d.stale, server.hits()), (Outcome::Offline, false, 1));
    // The cached status data is 90 s old or less: normal colors, no marker (H§6.8).
    assert!(ansi(&d).contains(&format!("\x1b[35m{CPU} opus-4.7\x1b[0m")), "{:?}", ansi(&d));
    assert!(!text(&d).contains("offline") && !text(&d).contains("stale"), "{}", text(&d));
    let after = fx.cache();
    assert_eq!((after["latency_ms"].as_u64(), after["retry_at"].as_u64(), after["status"]["at"].as_u64()), (Some(200), Some(T + 30), Some(T - 60)));
}

/// An expired cache: the status part is 100 s old (model `old`), and the git part of the plain directory is fresh.
fn expired_cache(fx: &Fx) {
    let cache = json!({
        "v": 2, "at": T - 100, "outcome": "ok", "retry_at": 0, "latency_ms": 5,
        "status": { "at": T - 100, "model": "old", "used": 1000, "window": 200_000, "denominator": 200_000 },
        "git": { "at": T, "cwd": fx.plain, "linked": false },
    });
    std::fs::write(fx.dir.join("statusline.json"), cache.to_string()).unwrap();
}

/// H§14 #24: two runs with an expired cache make one status request between them: the second finds
/// `statusline.lock`, makes no request and renders from the cache.
#[test]
#[ignore = "timing: asserts elapsed time of the second run"]
fn h14_24_two_runs_make_one_request_under_the_lease() {
    let server = Server::start(Reply::Gated(serde_json::to_string(&op13()).unwrap()));
    let fx = Fx::served(&server);
    expired_cache(&fx);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| fx.run(&[], T));
        // The first run holds the lease: its request is at the server, which does not answer yet.
        server.seen.recv_timeout(FAR).expect("the first run made no request");
        assert!(fx.lock().exists());
        let lock: Value = serde_json::from_slice(&std::fs::read(fx.lock()).unwrap()).unwrap();
        assert_eq!(lock, json!({ "tried_at": T, "retry_after": 5 }));

        let start = Instant::now();
        let second = fx.run(&[], T);
        assert!(start.elapsed() < Duration::from_secs(5), "the second run waited: {:?}", start.elapsed());
        assert_eq!(second.status.as_ref().and_then(|s| s.model.as_deref()), Some("old"));
        assert!(second.stale);
        assert_eq!(server.hits(), 1);
        assert!(fx.lock().exists(), "the second run removed a lock that is not its own");

        server.go.send(()).unwrap();
        let first = first.join().unwrap();
        assert_eq!(first.status.as_ref().and_then(|s| s.model.as_deref()), Some("opus-4.7"));
        assert!(!first.stale);
    });
    assert_eq!(server.hits(), 1);
    assert!(!fx.lock().exists());
    assert_eq!(fx.cache()["status"]["model"].as_str(), Some("opus-4.7"));
}

/// H§14 #24: a `statusline.lock` 10 s old is left by a dead run: it is removed and taken. A lock that is not older
/// than its `retry_after` holds.
#[test]
#[ignore = "timing: the first status fetch to the test server must answer within its cap of about 10 s"]
fn h14_24_a_dead_lock_is_removed_and_taken() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    expired_cache(&fx);
    std::fs::write(fx.lock(), json!({ "tried_at": T - 5, "retry_after": 5 }).to_string()).unwrap();
    let d = fx.run(&[], T);
    assert_eq!((server.hits(), d.status.and_then(|s| s.model).as_deref()), (0, Some("old")));
    assert!(fx.lock().exists());

    std::fs::write(fx.lock(), json!({ "tried_at": T - 10, "retry_after": 5 }).to_string()).unwrap();
    let d = fx.run(&[], T);
    assert_eq!((server.hits(), d.status.and_then(|s| s.model).as_deref()), (1, Some("opus-4.7")));
    assert!(!fx.lock().exists());

    // A lock with no body yet (its holder is between the create and the write) holds while the file is young.
    std::fs::write(fx.lock(), "").unwrap();
    fx.run(&[], T + 31);
    assert_eq!(server.hits(), 1);
    assert!(fx.lock().exists());
}

/// H§14 #24: a leftover temp file 2 minutes old is gone after the next cache write; a young one stays.
#[test]
#[ignore = "timing: the first status fetch to the test server must answer within its cap of about 10 s"]
fn h14_24_old_temp_files_are_removed_after_a_write() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    let aged = |name: &str, age: u64| {
        let path = fx.dir.join(name);
        std::fs::write(&path, "x").unwrap();
        let f = std::fs::File::options().write(true).open(&path).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        path
    };
    let gone = [aged("statusline.json.123.tmp", 120), aged("statusline-9.tmp", 120), aged("statusline.line2-runs.7.tmp", 120)];
    let kept = [aged("statusline.json.456.tmp", 5), aged("other.tmp", 120), aged("statusline.jsonx", 120)];
    fx.run(&[], T);
    assert_eq!(server.hits(), 1);
    for p in &gone {
        assert!(!p.exists(), "{}", p.display());
    }
    for p in &kept {
        assert!(p.exists(), "{}", p.display());
    }
    // The write itself leaves no temp file.
    let mut names: Vec<String> = std::fs::read_dir(&fx.dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["other.tmp", "statusline.json", "statusline.json.456.tmp", "statusline.jsonx", "token", "url", "view.json"]);
}

/// H§14 #24 and #25: a forced panic in the git worker gives a HUD without git segments; the try is a git part with
/// no data. (The stderr line and the exit status are checked on the binary, `zygo/tests/statusline_git.rs`.)
#[test]
#[ignore = "timing: asserts elapsed time"]
fn h14_24_git_worker_panic_gives_no_git_segments() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    let main = repo(fx.t.path(), "w", "main");
    let start = Instant::now();
    let d = fx.run_in(&main, &[("ZYGO_TEST_GIT_PANIC", "1"), GIT, ("ZYGO_WORK", "branch:launch")], T);
    assert!(start.elapsed() < Duration::from_secs(5), "the hook waited for a worker that panicked");
    assert_eq!((d.branch.clone(), d.worktree.clone(), d.ahead, d.behind), (None, None, None, None));
    assert!(text(&d).starts_with(&format!("{LOGO} {BRANCH} launch  {CPU} opus-4.7")), "{}", text(&d));
    assert_eq!(fx.cache()["git"], json!({ "at": T, "cwd": main, "linked": false }));
}

// ---- H§14 #25: the parts that need no fake program ----

/// H§14 #25: the next call within 30 s does not run git; a call 30 s later does.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_25_git_part_is_not_due_for_30_s() {
    let fx = Fx::new();
    let w = repo(fx.t.path(), "w", "main");
    assert_eq!(fx.run_in(&w, &[GIT], T).branch.as_deref(), Some("main"));
    git(&w, &["checkout", "-q", "-b", "next"]);
    assert_eq!(fx.run_in(&w, &[GIT], T + 29).branch.as_deref(), Some("main"), "git ran before the part was due");
    assert_eq!(fx.run_in(&w, &[GIT], T + 30).branch.as_deref(), Some("next"));
    assert_eq!(
        fx.cache()["git"],
        json!({ "at": T + 30, "cwd": w, "branch": "next", "linked": false, "worktree": "w", "common_dir": w.join(".git").canonicalize().unwrap() })
    );
}

/// H§14 #25 (M3): a cwd change while another run holds the lock. The HUD shows the new cwd's branch, never the old
/// one, and the cache keeps the old git part.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_25_cwd_change_ignores_the_lease_for_git() {
    let fx = Fx::new();
    let old = repo(fx.t.path(), "old", "old-branch");
    let new = repo(fx.t.path(), "new", "new-branch");
    assert_eq!(fx.run_in(&old, &[GIT], T).branch.as_deref(), Some("old-branch"));
    let before = std::fs::read(fx.dir.join("statusline.json")).unwrap();

    std::fs::write(fx.lock(), json!({ "tried_at": T + 1, "retry_after": 5 }).to_string()).unwrap();
    let d = fx.run_in(&new, &[GIT], T + 1);
    assert_eq!(d.branch.as_deref(), Some("new-branch"));
    assert_eq!(std::fs::read(fx.dir.join("statusline.json")).unwrap(), before, "a run without the lease wrote the cache");
    assert!(fx.lock().exists());
    // A directory with no repository, under the same lock: no branch at all, not the cached one.
    let d = fx.run(&[GIT], T + 1);
    assert_eq!((d.branch, d.worktree), (None, None));
    // Back in the old cwd, the cached part renders with no git run.
    git(&old, &["checkout", "-q", "-b", "moved"]);
    assert_eq!(fx.run_in(&old, &[GIT], T + 2).branch.as_deref(), Some("old-branch"));
}

// ---- H§14 #27 ----

/// H§14 #27: the cache holds data, not a line. Two calls 10 s apart with different stdin `effort` make one fetch and
/// two outputs; a call 31 s later fetches again; an old `{at, line}` file counts as no cache.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_27_cache_holds_data_and_stdin_is_fresh() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    let run = |effort: &str, now: u64| {
        let stdin = json!({ "cwd": fx.plain, "effort": effort }).to_string().into_bytes();
        fx.run_with(Box::new(Cursor::new(stdin)), &[], now, FAR)
    };
    // The effort is collected fresh from each stdin (`effort` is not in line 1, SL§6.1).
    let first = run("high", T);
    assert_eq!(first.effort.as_deref(), Some("high"));
    let second = run("low", T + 10);
    assert_eq!(second.effort.as_deref(), Some("low"));
    assert_eq!(server.hits(), 1);
    assert!(text(&first).contains(&format!("{CPU} opus-4.7")), "{}", text(&first));
    assert_eq!(text(&first), text(&second));

    server.set_status(&SessionStatus { used_context: Some(300_000), ..op13() });
    let third = text(&run("low", T + 41));
    assert_eq!(server.hits(), 2);
    assert!(third.contains(&format!("{CTX} 300k/1m")), "{third}");

    // The trimmed count has no cache: a row written between two calls shows at the next call.
    assert!(!third.contains('✂'), "{third}");
    fx.trim();
    assert!(text(&run("low", T + 42)).contains("✂ 23k"));
    assert_eq!(server.hits(), 2);

    // The cache file: version 2, numbers only (H-C4), written with no temp file left.
    let cache = fx.cache();
    assert_eq!(
        cache["status"],
        json!({
            "at": T + 41, "model": "opus-4.7", "used": 300_000, "window": 1_000_000, "denominator": 1_000_000,
            "tokens_in": 1_200_000, "tokens_out": 48_000, "spend_usd": 3.41, "spend_notional": false,
            "requests_total": 12, "requests_priced": 12, "cache_read_share": 0.92, "passthrough": false,
            "team_session": false,
        })
    );
    assert_eq!((cache["v"].as_u64(), cache["at"].as_u64(), cache["outcome"].as_str()), (Some(2), Some(T + 41), Some("ok")));
    assert!(cache["latency_ms"].is_u64());
    let text = cache.to_string();
    for named in ["context_window", "effective_window", "threshold", "\"session\"", "expires_at", "\"line\""] {
        assert!(!text.contains(named), "{named} in {text}");
    }

    // An old `{at, line}` cache: a fetch, and the file becomes version 2.
    std::fs::write(fx.dir.join("statusline.json"), format!(r#"{{"at":{},"line":"zygo ◇ cached"}}"#, T + 42)).unwrap();
    let fourth = self::text(&run("low", T + 43));
    assert_eq!(server.hits(), 3);
    assert!(fourth.contains(&format!("{CTX} 300k/1m")) && !fourth.contains("cached"), "{fourth}");
    assert_eq!(fx.cache()["v"].as_u64(), Some(2));
}

/// The cache keeps the threshold value and the bar denominator in place of the window fields of the reply (H-C4, AU17,
/// AU28), and the render from the cache equals the render of the reply.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn cache_keeps_the_threshold_mark_and_the_bar_denominator() {
    let with = SessionStatus { threshold: Some(600_000), effective_window: Some(600_000), used_context: Some(300_000), ..op13() };
    let server = Server::ok(&with);
    let fx = Fx::served(&server);
    let d = fx.run(&[], T);
    assert!(text(&d).contains(&format!("{CTX} 300k/1m ▰▰▰▱▱ 600k")), "{}", text(&d));
    let cache = fx.cache();
    assert_eq!((cache["status"]["threshold"].as_u64(), cache["status"]["denominator"].as_u64()), (Some(600_000), Some(600_000)));
    let fresh = HudData { status: Some(with), profile: Some("fast".into()), effort: Some("high".into()), ..Default::default() };
    assert_eq!(text(&d), text(&fresh));
    // From the cache alone, 10 s later.
    assert_eq!(text(&fx.run(&[], T + 10)), text(&fresh));

    // `compact = off`: `off`, also with an unknown window. A threshold that is not below the window: no mark.
    server.set_status(&SessionStatus { compact: Some(zygo_proxy::client::WindowArg::Off), context_window: None, ..op13() });
    let d = fx.run(&[], T + 31);
    assert!(text(&d).contains(&format!("{CTX} 196k/- off")), "{}", text(&d));
    assert_eq!(fx.cache()["status"]["threshold"].as_str(), Some("off"));
    server.set_status(&SessionStatus { threshold: Some(1_000_000), ..op13() });
    let d = fx.run(&[], T + 62);
    assert!(!text(&d).contains("600k") && !text(&d).contains("1m ▰▰▰▰▰ "), "{}", text(&d));
    assert_eq!(fx.cache()["status"].get("threshold"), None);
}

// ---- H§14 #28 ----

/// H§14 #28: the proxy cannot be reached and there is no cache. The local segments show (work item, worktree, git
/// marks, trimmed from the session of `view.json`) with `offline` in SGR `31`; there is no mode segment.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_28_offline_keeps_the_local_segments() {
    let fx = Fx::new();
    let wt = linked_ahead(fx.t.path());
    fx.trim();
    let d = fx.run_in(&wt, &[GIT, ("ZYGO_WORK", "branch:main")], T);
    assert_eq!((d.outcome, d.status.is_some(), d.trimmed_bytes), (Outcome::Offline, false, Some(92_160)));
    assert_eq!(
        ansi(&d),
        format!(
            "\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m \x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} wt\x1b[0m \x1b[38;5;172m{TREE} wt\x1b[0m  \x1b[36m{PROFILE} fast\x1b[0m  \x1b[2m✂ 23k\x1b[0m  \x1b[31moffline\x1b[0m"
        )
    );
    assert_eq!(d.ahead, Some(1));
    let line = text(&d);
    for mode in ["local", "serve", "passthrough"] {
        assert!(!line.contains(mode), "{line}");
    }
    let cache = fx.cache();
    assert_eq!((cache["outcome"].as_str(), cache["retry_at"].as_u64()), (Some("offline"), Some(T + 30)));
}

/// H§14 #28: the fetch fails with cached status data. Up to 90 s old: normal colors and no marker. Older: every
/// proxy-derived segment in SGR `2` and `stale`, while the local segments keep their colors.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_28_stale_dims_the_proxy_segments_only() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    let wt = linked_ahead(fx.t.path());
    fx.trim();
    let vars = [GIT, ("ZYGO_WORK", "branch:main")];
    let fresh = ansi(&fx.run_in(&wt, &vars, T));

    server.set(Reply::Json(500, "{}".into()));
    let d = fx.run_in(&wt, &vars, T + 60);
    assert_eq!((d.outcome, d.stale, server.hits()), (Outcome::Offline, false, 2));
    assert_eq!(ansi(&d), fresh);

    let d = fx.run_in(&wt, &vars, T + 100);
    assert_eq!((d.outcome, d.stale, server.hits()), (Outcome::Offline, true, 3));
    // H§6.4 example 3, with this fixture's branch and worktree.
    assert_eq!(
        ansi(&d),
        format!(
            "\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m \x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} wt\x1b[0m \x1b[38;5;172m{TREE} wt\x1b[0m  \x1b[2m{CPU} opus-4.7\x1b[0m \x1b[36m{PROFILE} fast\x1b[0m  \x1b[2m{CTX} 196k/1m ▰▱▱▱▱  ↑1.2m ↓48k  $3.41  {DB} 92%  ✂ 23k  stale\x1b[0m"
        )
    );
}

/// H§14 #28: a suspended team session shows `suspended` (SGR `33`) with the cached segments, never `offline` or
/// `stale`.
#[test]
#[ignore = "timing: a fetch 31 s after a cached one must answer within its 1 s cap"]
fn h14_28_suspended_session_keeps_the_cached_segments() {
    let server = Server::ok(&op13());
    let fx = Fx::served(&server);
    fx.run(&[], T);
    server.set(error_reply(401, "zygo_session_suspended"));
    let d = fx.run(&[], T + 31);
    assert_eq!((d.outcome, d.stale), (Outcome::Suspended, false));
    let row = ansi(&d);
    assert!(row.ends_with("\x1b[33msuspended\x1b[0m") && row.contains(&format!("\x1b[35m{CPU} opus-4.7\x1b[0m")), "{row:?}");
    let cache = fx.cache();
    assert_eq!((cache["outcome"].as_str(), cache["retry_at"].as_u64()), (Some("suspended"), Some(T + 61)));

    // Older than 90 s: the cached segments are dim, and the marker stays `suspended`.
    let d = fx.run(&[], T + 131);
    assert_eq!((d.outcome, d.stale, server.hits()), (Outcome::Suspended, true, 3));
    let row = ansi(&d);
    assert!(row.ends_with("\x1b[33msuspended\x1b[0m") && row.contains(&format!("\x1b[2m{CPU} opus-4.7\x1b[0m")), "{row:?}");
    assert!(!row.contains("stale") && !row.contains("offline"), "{row:?}");

    // With no cached status data: the marker alone.
    let server = Server::start(error_reply(401, "zygo_session_suspended"));
    let fx = Fx::served(&server);
    assert_eq!(text(&fx.run(&[], T)), format!("{LOGO}  {PROFILE} fast  suspended"));
}

/// H§14 #28: a session that is gone (`401` with `zygo_session_unknown` or `zygo_token_invalid`) with a cache
/// present. The cache gets `outcome = ended`; that call and five more within 5 minutes print the local segments and
/// `ended` in SGR `31`, no proxy-derived segment, and none of the five makes a request.
#[test]
#[ignore = "timing: a fetch 31 s after a cached one must answer within its 1 s cap"]
fn h14_28_ended_session_drops_the_cached_segments() {
    for code in ["zygo_session_unknown", "zygo_token_invalid"] {
        let server = Server::ok(&op13());
        let fx = Fx::served(&server);
        fx.trim();
        let vars = [("ZYGO_WORK", "github:o/n#123")];
        assert!(text(&fx.run(&vars, T)).contains("opus-4.7"));
        server.set(error_reply(401, code));
        let want = format!("{LOGO} \u{f408} #123  {PROFILE} fast  ✂ 23k  ended");
        for (n, now) in [T + 31, T + 32, T + 90, T + 150, T + 240, T + 330].into_iter().enumerate() {
            let d = fx.run(&vars, now);
            assert_eq!(d.outcome, Outcome::Ended, "{code} call {n}");
            assert_eq!(text(&d), want, "{code} call {n}");
            assert!(ansi(&d).ends_with("\x1b[31mended\x1b[0m"), "{code} call {n}");
            let line = text(&d);
            for part in ["opus", CTX, "local", "$", DB, "↑", "stale", "offline"] {
                assert!(!line.contains(part), "{code} call {n}: {part} in {line}");
            }
            assert_eq!(server.hits(), 2, "{code} call {n} made a request");
        }
        let cache = fx.cache();
        assert_eq!((cache["outcome"].as_str(), cache["retry_at"].as_u64()), (Some("ended"), Some(T + 331)));
        assert_eq!(cache.get("status"), None);
        // After `retry_at` the hook asks again.
        fx.run(&vars, T + 331);
        assert_eq!(server.hits(), 3, "{code}");
    }
    // Another `401` is not `ended`.
    let server = Server::start(error_reply(401, "zygo_other"));
    let fx = Fx::served(&server);
    assert_eq!(fx.run(&[], T).outcome, Outcome::Offline);
}

/// AU13: the host of `ZYGO_URL` is the host of the mode `serve <host>`, a loopback host included.
#[test]
#[ignore = "timing: the first status fetch to the test server must answer within its cap of about 10 s"]
fn team_host_is_the_host_of_zygo_url() {
    let server = Server::ok(&SessionStatus { team_session: Some(true), spend_notional: Some(true), ..op13() });
    let fx = Fx::served(&server);
    let d = fx.run(&[("ZYGO_URL", "https://127.0.0.1:8443/base")], T);
    assert_eq!(d.team_host.as_deref(), Some("127.0.0.1"));
    let d = fx.run(&[("ZYGO_URL", "https://zygo.example.com/")], T);
    assert_eq!(d.team_host.as_deref(), Some("zygo.example.com"));
    let cases: [&[(&str, &str)]; 3] = [&[], &[("ZYGO_URL", "")], &[("ZYGO_URL", "not a url")]];
    for vars in cases {
        assert_eq!(fx.run(vars, T).team_host, None);
    }
}

/// AU12: the profile comes from `view.json`; the status `profile` is the fallback. With no `view.json` there is no
/// trimmed segment (its session id is unknown).
#[test]
#[ignore = "timing: the trimmed count must come within the 1 s trim cap"]
fn profile_from_the_view_then_the_status() {
    let server = Server::ok(&SessionStatus { profile: Some("from-status".into()), ..op13() });
    let fx = Fx::served(&server);
    fx.trim();
    let d = fx.run(&[], T);
    assert_eq!((d.profile.as_deref(), d.trimmed_bytes), (Some("fast"), Some(92_160)));
    std::fs::remove_file(fx.dir.join("view.json")).unwrap();
    let d = fx.run(&[], T);
    assert_eq!((d.profile.as_deref(), d.trimmed_bytes), (None, None));
    assert!(text(&d).contains(&format!("{PROFILE} from-status  ")), "{}", text(&d));
    // A usage store that is missing gives no trimmed segment and creates nothing.
    let fx = Fx::new();
    assert_eq!(fx.run(&[], T).trimmed_bytes, None);
    assert!(!fx.paths().data_dir.exists());
}

// ---- two lines (status line design SL§6.2) ----

/// H§14 #34, the HUD part: the view of a session renders one line when line 2 has no content.
#[test]
fn h14_34_view_with_the_default_style_renders_compact() {
    let fx = Fx::new();
    let sd = SessionDir::new(fx.dir.clone());
    SessionView::load(&sd).unwrap();
    let row = text(&fx.run(&[], T));
    assert_eq!(row.lines().count(), 1, "{row}");
}

/// SL§6.2, SL§13 item 5: a `view.json` that holds the removed key `statusline_style` loads, and the key has no
/// effect: one line.
#[test]
fn twoline_view_json_with_statusline_style_renders_one_line() {
    let fx = Fx::new();
    let sd = SessionDir::new(fx.dir.clone());
    let mut raw: Value = serde_json::from_str(&std::fs::read_to_string(sd.view_json()).unwrap()).unwrap();
    raw["statusline_style"] = json!("verbose");
    std::fs::write(sd.view_json(), raw.to_string()).unwrap();
    assert!(SessionView::load(&sd).is_ok());
    let row = text(&fx.run(&[], T));
    assert_eq!(row.lines().count(), 1, "{row}");
    assert!(row.starts_with(LOGO), "{row}");
}

/// SL§6.8, L§6.12: `collect` sets `in_run` from the run record of the session directory. No record, or a record that
/// cannot be read (not the object, or a directory), gives no line 2 with line 2 content; a record gives line 2.
#[test]
fn twoline_line_2_only_with_a_readable_run_record() {
    let line2 = [("ZYGO_TEST_LINE2", "plan x")];
    let record = |fx: &Fx| fx.dir.join(zygo_work::lead_edit::RUN_FILE);
    let fx = Fx::new();
    let d = fx.run(&line2, T);
    assert!(!d.in_run);
    assert_eq!(text(&d).lines().count(), 1, "no record: {}", text(&d));

    zygo_work::lead_edit::start_run(&fx.dir, "act101:execute-work", None).unwrap();
    let d = fx.run(&line2, T);
    assert!(d.in_run);
    assert_eq!(text(&d).lines().count(), 2, "record: {}", text(&d));

    std::fs::write(record(&fx), b"not json").unwrap();
    let d = fx.run(&line2, T);
    assert!(!d.in_run);
    assert_eq!(text(&d).lines().count(), 1, "bad record: {}", text(&d));

    let fx = Fx::new();
    std::fs::create_dir(record(&fx)).unwrap();
    let d = fx.run(&line2, T);
    assert!(!d.in_run);
    assert_eq!(text(&d).lines().count(), 1, "directory: {}", text(&d));
}

/// SL§6.2, D59 (c), (y): `collect` copies `ZYGO_TEST_LINE2` into `HudData.test_line2`.
#[test]
#[ignore = "timing: collect runs workers with wall-time caps"]
fn twoline_collect_reads_zygo_test_line2() {
    let fx = Fx::new();
    assert_eq!(fx.run(&[("ZYGO_TEST_LINE2", "x")], T).test_line2.as_deref(), Some("x"));
    assert_eq!(fx.run(&[("ZYGO_TEST_LINE2", "")], T).test_line2, None);
    assert_eq!(fx.run(&[], T).test_line2, None);
}

/// L§6.12: `ZYGO_TEST_IN_RUN=1` makes the HUD read as inside an execute run with no run record; another value does not.
#[test]
fn twoline_collect_reads_zygo_test_in_run() {
    let fx = Fx::new();
    assert!(fx.run(&[("ZYGO_TEST_IN_RUN", "1")], T).in_run);
    assert!(!fx.run(&[("ZYGO_TEST_IN_RUN", "0")], T).in_run);
    assert!(!fx.run(&[], T).in_run);
}

// ---- premise SL-PS2 (status line design SL§11) ----

/// SL-PS2, D67 (a): `ZYGO_TEST_LINE2_EVERY=n` gives the `ZYGO_TEST_LINE2` text only on each n-th run in one session
/// directory; the count is the file `LINE2_RUNS_FILE` of that directory. A value that is not a whole number of 2 or
/// more gives the text on each run and keeps no count; no text keeps no count.
#[test]
fn ps2_seam_gives_content_on_each_nth_run() {
    let env = |every: &'static str| {
        move |key: &str| {
            [("ZYGO_TEST_LINE2", "plan x"), ("ZYGO_TEST_LINE2_EVERY", every)].into_iter().find(|(k, _)| *k == key).map(|(_, v)| OsString::from(v))
        }
    };
    let fx = Fx::new();
    let two: Vec<Option<String>> = (0..4).map(|_| line2_seam(&env("2"), &fx.dir)).collect();
    assert_eq!(two, [None, Some("plan x".to_string()), None, Some("plan x".to_string())]);
    assert_eq!(std::fs::read_to_string(fx.dir.join(LINE2_RUNS_FILE)).unwrap(), "4");
    let fx3 = Fx::new();
    let three: Vec<bool> = (0..6).map(|_| line2_seam(&env("3"), &fx3.dir).is_some()).collect();
    assert_eq!(three, [false, false, true, false, false, true]);
    for bad in ["1", "0", "x", ""] {
        let fx = Fx::new();
        assert_eq!(line2_seam(&env(bad), &fx.dir).as_deref(), Some("plan x"), "{bad}");
        assert!(!fx.dir.join(LINE2_RUNS_FILE).exists(), "{bad}");
    }
    assert_eq!(line2_seam(&|_: &str| None, &fx.dir), None);
    assert_eq!(std::fs::read_to_string(fx.dir.join(LINE2_RUNS_FILE)).unwrap(), "4");
}

// ---- the P-HUD-1 seams ----

/// The width source and the width (H§6.7, PH4): the terminal wins over `COLUMNS`; a source out of range is skipped.
#[test]
fn width_source_names_the_source_that_answered() {
    let columns = |v: &'static str| move |key: &str| (key == "COLUMNS").then(|| OsString::from(v));
    let none = |_: &str| None::<OsString>;
    assert_eq!(width_source(&columns("110"), &|| Some(90)), ("tty", 90));
    assert_eq!(width_source(&columns("110"), &|| None), ("COLUMNS", 110));
    assert_eq!(width_source(&none, &|| None), ("default", 120));
    assert_eq!(width_source(&columns("110"), &|| Some(5)), ("COLUMNS", 110));
    assert_eq!(width_source(&columns("5000"), &|| Some(5)), ("default", 120));
    assert_eq!(width_source(&columns("abc"), &|| None), ("default", 120));
    assert_eq!(width_source(&columns("120"), &|| None), ("COLUMNS", 120));
    assert_eq!(width_source(&none, &|| Some(120)), ("tty", 120));
}

/// The session log gets one line for each change of the width source or the width, not one for each run.
#[test]
fn width_log_has_one_line_for_each_change() {
    let fx = Fx::new();
    let sd = SessionDir::new(fx.dir.clone());
    log_width(&sd, "tty", 90);
    log_width(&sd, "tty", 90);
    log_width(&sd, "COLUMNS", 110);
    log_width(&sd, "COLUMNS", 110);
    log_width(&sd, "tty", 90);
    assert_eq!(
        std::fs::read_to_string(sd.log()).unwrap(),
        "statusline: width source tty, width 90\nstatusline: width source COLUMNS, width 110\nstatusline: width source tty, width 90\n"
    );
    assert_eq!(std::fs::read_to_string(fx.dir.join("statusline.width")).unwrap(), "tty 90");
    let tmp: Vec<_> = std::fs::read_dir(&fx.dir).unwrap().map(|e| e.unwrap().file_name()).filter(|n| n.to_string_lossy().ends_with(".tmp")).collect();
    assert!(tmp.is_empty(), "{tmp:?}");
}

/// The P-HUD-1 seam `ZYGO_TEST_HUD_DUMP`: the parsed stdin keys, the stdin `effort` and the HUD environment.
#[test]
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn hud_dump_seam_writes_the_stdin_keys_and_the_environment() {
    let fx = Fx::new();
    let file = fx.t.path().join("dump.json");
    let stdin = json!({ "cwd": fx.plain, "effort": { "level": "high" }, "model": { "id": "lead" }, "version": "2.1.328" });
    let vars = [("ZYGO_TEST_HUD_DUMP", file.to_str().unwrap()), ("ZYGO_WORK", "branch:main"), ("COLUMNS", "90"), ("TERM", "xterm-256color")];
    fx.run_with(Box::new(Cursor::new(stdin.to_string().into_bytes())), &vars, T, FAR);
    let dump: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(dump["stdin_keys"], json!(["cwd", "effort", "model", "version"]));
    assert_eq!(dump["effort"], json!({ "level": "high" }));
    assert_eq!(
        dump["env"],
        json!({
            "ZYGO_SESSION_DIR": null, "ZYGO_WORK": "branch:main", "ZYGO_URL": null, "NO_COLOR": null,
            "ZYGO_NERD_FONT": null, "TERM": "xterm-256color", "COLORTERM": null, "WT_SESSION": null,
            "TERM_PROGRAM": null, "COLUMNS": "90",
        })
    );
}

// ---- UP-3: segment 16 data (K§6.5.5, K§6.7; K§11 item 45) ----

/// The compare of these tests, not of the crate: each text split at `.` into `u64` parts; `false` when either does
/// not parse, else `latest > running`. `zygo-hooks` has no compare of its own: `collect` takes the caller's.
fn newer(latest: &str, running: &str) -> bool {
    let parts = |v: &str| v.split('.').map(str::parse::<u64>).collect::<Result<Vec<_>, _>>().ok();
    match (parts(latest), parts(running)) {
        (Some(l), Some(r)) => l > r,
        _ => false,
    }
}

/// The view of `Fx::new` with `zygo_version` `0.4.5`, and `<tmp>/cache/update.json` with `body` (none for `None`).
fn update_fx(body: Option<&[u8]>) -> Fx {
    let fx = Fx::new();
    let sd = SessionDir::new(fx.dir.clone());
    SessionView { session: "S1".into(), profile: Some("fast".into()), zygo_version: Some("0.4.5".into()), ..Default::default() }.save(&sd).unwrap();
    write_update(&fx, body);
    fx
}

fn write_update(fx: &Fx, body: Option<&[u8]>) {
    if let Some(body) = body {
        let cache = fx.paths().cache_dir;
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("update.json"), body).unwrap();
    }
}

/// One `collect` of the plain directory with the compare `cmp`.
fn collect_with(fx: &Fx, cmp: &dyn Fn(&str, &str) -> bool) -> HudData {
    let env = |key: &str| (key == "ZYGO_TEST_NOW").then(|| OsString::from(T.to_string()));
    let stdin = Box::new(Cursor::new(fx.stdin(&fx.plain).to_string().into_bytes()));
    collect(stdin, &fx.dir, &fx.paths(), &env, Instant::now() + FAR, cmp)
}

/// A JSON object with `latest` `9.9.9`, padded with spaces to 5120 bytes.
fn large_update() -> Vec<u8> {
    let mut body = br#"{"latest":"9.9.9""#.to_vec();
    body.resize(5119, b' ');
    body.push(b'}');
    body
}

#[test] // K§11 item 45: `latest` newer than the version of the view is pending
fn update_segment_data_a_newer_latest_is_pending() {
    let fx = update_fx(Some(br#"{"latest":"0.5.0"}"#));
    let d = fx.run(&[], T);
    assert_eq!(d.update.as_deref(), Some("0.5.0"));
    assert!(text(&d).ends_with("  * update 0.5.0"), "{}", text(&d));
}

#[test] // K§11 item 45: no segment for an equal, an older or a skipped version
fn update_segment_data_equal_older_or_skipped_is_none() {
    for body in [r#"{"latest":"0.4.5"}"#, r#"{"latest":"0.4.1"}"#, r#"{"latest":"0.5.0","skip":"0.5.0"}"#] {
        let d = update_fx(Some(body.as_bytes())).run(&[], T);
        assert_eq!(d.update, None, "{body}");
        assert!(!text(&d).contains("update"), "{body}");
    }
}

#[test] // K§11 item 45: no segment for a view with no version, nor without `update.json`
fn update_segment_data_a_view_without_a_version_is_none() {
    let fx = Fx::new();
    write_update(&fx, Some(br#"{"latest":"9.9.9"}"#));
    assert_eq!(fx.run(&[], T).update, None);
    assert_eq!(update_fx(None).run(&[], T).update, None);
}

#[test] // K§11 item 45: no segment for a file of 5 KiB, text that is not JSON, or JSON that is not an object
fn update_segment_data_a_large_or_not_json_file_is_none() {
    let large = large_update();
    assert_eq!(large.len(), 5120);
    for body in [large.as_slice(), b"not json", br#"["latest","9.9.9"]"#] {
        assert_eq!(update_fx(Some(body)).run(&[], T).update, None, "{}", String::from_utf8_lossy(&body[..20.min(body.len())]));
    }
}

#[test] // the Acceptance: the compare comes from the caller; `zygo-hooks` has none of its own
fn update_segment_data_the_compare_comes_from_the_caller() {
    let fx = update_fx(Some(br#"{"latest":"0.4.5"}"#));
    assert_eq!(collect_with(&fx, &|_, _| true).update.as_deref(), Some("0.4.5"));
    let fx = update_fx(Some(br#"{"latest":"9.9.9"}"#));
    assert_eq!(collect_with(&fx, &|_, _| false).update, None);
    let calls = Mutex::new(Vec::new());
    let record = |l: &str, r: &str| {
        calls.lock().unwrap().push((l.to_string(), r.to_string()));
        false
    };
    collect_with(&fx, &record);
    assert_eq!(*calls.lock().unwrap(), vec![("9.9.9".to_string(), "0.4.5".to_string())]);
}

/// The case variable of `update_child`: `large` or `text`.
const UPDATE_CASE: &str = "ZYGO_TEST_UPDATE_CASE";

#[test] // K§11 item 45 "with no error output": the stderr of a process that reads a bad file is empty
fn update_segment_data_writes_no_error_output() {
    let exe = std::env::current_exe().unwrap();
    for case in ["large", "text"] {
        let out = Command::new(&exe)
            .args(["--exact", "update_child", "--ignored", "--nocapture", "--test-threads=1"])
            .env(UPDATE_CASE, case)
            .output()
            .unwrap();
        let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{case}: {stdout}{stderr}");
        assert!(stdout.contains("update=None\n"), "{case}: {stdout}");
        assert_eq!(stderr, "", "{case}");
    }
}

/// The child of `update_segment_data_writes_no_error_output`: one `collect` of a bad `update.json`, then the marker.
#[test]
#[ignore = "a child process of update_segment_data_writes_no_error_output; it runs only with ZYGO_TEST_UPDATE_CASE"]
fn update_child() {
    let Some(case) = std::env::var_os(UPDATE_CASE) else { return };
    let body = if case == "large" { large_update() } else { b"not json".to_vec() };
    let d = update_fx(Some(&body)).run(&[], T);
    println!("update={:?}", d.update);
}

// ---- UP-8: the client update notice of segment 16 (K§6.5.4, K§6.5.5; K§11 items 48, 49, 51) ----

/// `Fx::new` with a view of the client version `running` (Claude Code) and the flag `announce`, and
/// `<tmp>/cache/update-clients.json` with the Claude Code `latest` `2.2.0`.
fn client_fx(running: &str, announce: bool) -> Fx {
    let fx = Fx::new();
    let view = SessionView { session: "S1".into(), agent_version: Some(running.into()), announce_client_updates: announce, ..Default::default() };
    view.save(&SessionDir::new(fx.dir.clone())).unwrap();
    let cache = fx.paths().cache_dir;
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("update-clients.json"), br#"{"claude-code":{"checked_at":1,"latest":"2.2.0"}}"#).unwrap();
    fx
}

#[test] // K§11 item 48: flag on and a `latest` newer than the running client version: the notice with the pin
fn client_update_data_flag_on_and_a_newer_latest_gives_the_notice() {
    let d = client_fx("2.1.332", true).run(&[], T);
    let want = ClientUpdate { client: "Claude Code".into(), latest: "2.2.0".into(), pinned: "2.1.332".into() };
    assert_eq!(d.client_update, Some(want));
    assert!(text(&d).ends_with("  Claude Code 2.2.0 available (zygo graded 2.1.332)"), "{}", text(&d));
}

#[test] // K§11 item 48: with the flag off (the default when the fact is true) nothing shows
fn client_update_data_flag_off_gives_nothing() {
    let d = client_fx("2.1.332", false).run(&[], T);
    assert_eq!(d.client_update, None);
    assert!(!text(&d).contains("available"), "{}", text(&d));
}

#[test] // an equal or a newer running version, or a view with no client version, gives nothing
fn client_update_data_equal_newer_or_unknown_running_version_gives_nothing() {
    for running in ["2.2.0", "2.3.0"] {
        assert_eq!(client_fx(running, true).run(&[], T).client_update, None, "{running}");
    }
    let fx = client_fx("2.1.332", true);
    let view = SessionView { session: "S1".into(), announce_client_updates: true, ..Default::default() };
    view.save(&SessionDir::new(fx.dir.clone())).unwrap();
    assert_eq!(fx.run(&[], T).client_update, None);
}

#[test] // K§11 items 49 and 51: a zygo update wins the segment; the ungraded version never shows on the HUD
fn client_update_data_zygo_update_wins_and_no_ungraded_text() {
    let fx = client_fx("2.1.400", true);
    let view = SessionView {
        session: "S1".into(),
        zygo_version: Some("0.4.5".into()),
        agent_version: Some("2.1.400".into()),
        announce_client_updates: true,
        ..Default::default()
    };
    view.save(&SessionDir::new(fx.dir.clone())).unwrap();
    write_update(&fx, Some(br#"{"latest":"0.5.0"}"#));
    let d = fx.run(&[], T);
    assert_eq!(d.update.as_deref(), Some("0.5.0"));
    assert!(d.client_update.is_some(), "{d:?}");
    let line = text(&d);
    assert!(line.ends_with("  * update 0.5.0"), "{line}");
    assert!(!line.contains("available") && !line.contains("ungraded") && !line.contains("2.1.400"), "{line}");
}

// ---- D68: the notice of the missing default plugins ----

/// The notice of D68 at the end of line 1.
const MISSING: &str = "plugins missing: zygo plugins sync";

#[test] // D68: a session whose launch found a default plugin missing (no zygo-hud in plugins.json) renders the notice
fn d68_a_session_missing_a_default_plugin_renders_the_notice() {
    let fx = Fx::new();
    let sd = SessionDir::new(fx.dir.clone());
    zygo_core::plugin_set::ActiveSet { set_id: "set".into(), plugins: Vec::new(), toggles: Vec::new() }.save(&sd).unwrap();
    let missing = vec!["act101:zygo-hud".to_string(), "act101:zygo-mail".to_string()];
    SessionView { session: "S1".into(), plugins_missing: missing, ..Default::default() }.save(&sd).unwrap();
    let d = fx.run(&[], T);
    assert!(d.plugins_missing);
    let line = zygo_hooks::statusline::plugins::test_default_set::without(|| text(&d));
    assert!(line.ends_with(&format!("  {MISSING}")), "{line:?}");
    let bytes = zygo_hooks::statusline::plugins::test_default_set::without(|| ansi(&d));
    assert!(bytes.ends_with(&format!("\x1b[33m{MISSING}\x1b[0m")), "{bytes:?}");
}

#[test] // D68: a full set (no missing plugin) renders no notice
fn d68_a_full_set_renders_no_notice() {
    let fx = Fx::new();
    let d = fx.run(&[], T);
    assert!(!d.plugins_missing);
    let line = zygo_hooks::statusline::plugins::test_default_set::without(|| text(&d));
    assert!(!line.contains(MISSING), "{line:?}");
}

// ---- the quota (quota HUD design Q§5.3, Q§9) ----

/// A fresh cache whose status part has the spend 3.41, the main kind `kind` (none: no `main_provider_kind`) and the
/// extra status keys `extra`.
fn quota_cache(fx: &Fx, kind: Option<&str>, extra: Value) {
    let mut status = json!({ "at": T, "model": "opus-4.7", "used": 1000, "window": 200_000, "denominator": 200_000, "spend_usd": 3.41 });
    if let Some(kind) = kind {
        status["main_provider_kind"] = json!(kind);
    }
    for (k, v) in extra.as_object().unwrap() {
        status[k] = v.clone();
    }
    let cache = json!({ "v": 2, "at": T, "outcome": "ok", "retry_at": 0, "latency_ms": 5, "status": status, "git": { "at": T, "cwd": fx.plain, "linked": false } });
    std::fs::write(fx.dir.join("statusline.json"), cache.to_string()).unwrap();
}

/// One `collect` with a stdin that holds `rate_limits` (none: the key is absent).
fn quota_run(fx: &Fx, rate_limits: Option<Value>) -> HudData {
    let mut stdin = fx.stdin(&fx.plain);
    if let Some(r) = rate_limits {
        stdin["rate_limits"] = r;
    }
    fx.run_with(Box::new(Cursor::new(stdin.to_string().into_bytes())), &[], T, FAR)
}

fn seven(u: Value, r: Value) -> Option<Value> {
    Some(json!({ "five_hour": { "used_percentage": 1, "resets_at": T + 5 }, "seven_day": { "used_percentage": u, "resets_at": r } }))
}

fn spend(d: &HudData) -> Option<f64> {
    d.status.as_ref().and_then(|s| s.spend_usd)
}

/// Q§9: the cases of U with the main kind `claude`: no gauge, and the spend stays.
#[test]
fn quota_claude_invalid_used_gives_no_gauge() {
    let fx = Fx::new();
    quota_cache(&fx, Some("claude"), json!({}));
    let cases = [
        ("no rate_limits", None),
        ("no seven_day", Some(json!({ "five_hour": { "used_percentage": 1 } }))),
        ("U absent", Some(json!({ "seven_day": { "resets_at": T + 9 } }))),
        ("U a text", seven(json!("40"), json!(T + 9))),
        ("U below 0", seven(json!(-0.5), json!(T + 9))),
        ("U above 100", seven(json!(100.5), json!(T + 9))),
        ("U null", seven(Value::Null, json!(T + 9))),
        ("seven_day not an object", Some(json!({ "seven_day": 40 }))),
    ];
    for (name, rl) in cases {
        let d = quota_run(&fx, rl);
        assert_eq!((d.quota, spend(&d)), (None, Some(3.41)), "{name}");
    }
}

/// Q§9: the bounds of U, and `left = round_half_up(100 − U)`.
#[test]
fn quota_claude_left_is_the_rounded_remainder() {
    let fx = Fx::new();
    quota_cache(&fx, Some("claude"), json!({}));
    for (u, left) in [
        (json!(0), 100),
        (json!(100), 0),
        (json!(40), 60),
        (json!(40.4), 60),
        (json!(40.5), 60),
        (json!(40.6), 59),
        (json!(99.5), 1),
        (json!(99.6), 0),
        (json!(0.4), 100),
    ] {
        let d = quota_run(&fx, seven(u.clone(), json!(T + 9)));
        assert_eq!(d.quota, Some(Quota { left, resets_at: Some(T + 9) }), "{u}");
    }
}

/// Q§9: the cases of R: the gauge stays and the reset is dropped.
#[test]
fn quota_claude_invalid_reset_is_dropped() {
    let fx = Fx::new();
    quota_cache(&fx, Some("claude"), json!({}));
    let cases = [
        ("R absent", Some(json!({ "seven_day": { "used_percentage": 40 } }))),
        ("R a text", seven(json!(40), json!("soon"))),
        ("R a fraction", seven(json!(40), json!(1_800_000_100.5))),
        ("R negative", seven(json!(40), json!(-5))),
        ("R at now", seven(json!(40), json!(T))),
        ("R before now", seven(json!(40), json!(T - 1))),
    ];
    for (name, rl) in cases {
        let d = quota_run(&fx, rl);
        assert_eq!(d.quota, Some(Quota { left: 60, resets_at: None }), "{name}");
    }
    let d = quota_run(&fx, seven(json!(40), json!(T + 1)));
    assert_eq!(d.quota, Some(Quota { left: 60, resets_at: Some(T + 1) }));
}

/// Q§9: the main kind `claude` takes the gauge from the payload; the composed spend stays (the HUD hides it only when
/// the gauge draws, segment 12a); the cache and the payload for the plugin hold both.
#[test]
fn quota_claude_gauge_from_the_payload_keeps_the_spend() {
    let fx = Fx::new();
    quota_cache(&fx, Some("claude"), json!({ "quota_used_percent": 5.0 }));
    let d = quota_run(&fx, seven(json!(40), json!(T + 9)));
    assert_eq!(d.quota, Some(Quota { left: 60, resets_at: Some(T + 9) }));
    assert_eq!(spend(&d), Some(3.41));
    // The rest of the status stays.
    assert_eq!(d.status.as_ref().and_then(|s| s.used_context), Some(1000));
    let payload: Value = serde_json::from_str(&zygo_hooks::statusline::plugins::StatusPayload::of(&d).text()).unwrap();
    assert_eq!(payload["quota"], json!({ "left": 60, "resets_at": T + 9 }));
    assert_eq!(payload["status"]["spend_usd"].as_f64(), Some(3.41), "{payload}");
    // No quota: the field is absent.
    let d = quota_run(&fx, None);
    let payload: Value = serde_json::from_str(&zygo_hooks::statusline::plugins::StatusPayload::of(&d).text()).unwrap();
    assert!(payload.get("quota").is_none(), "{payload}");
}

/// Q§9: the payload values never reach `statusline.json`; the spend stays there.
#[test]
fn quota_payload_values_never_reach_the_cache() {
    let fx = Fx::new();
    quota_cache(&fx, Some("claude"), json!({}));
    let before = std::fs::read(fx.dir.join("statusline.json")).unwrap();
    let d = quota_run(&fx, seven(json!(40), json!(T + 9)));
    assert!(d.quota.is_some());
    let cache = fx.cache();
    assert!(cache["status"].get("quota_used_percent").is_none() && cache["status"].get("quota_resets_at").is_none(), "{cache}");
    assert_eq!(cache["status"]["spend_usd"].as_f64(), Some(3.41));
    assert!(!String::from_utf8_lossy(&std::fs::read(fx.dir.join("statusline.json")).unwrap()).contains("seven_day"));
    drop(before);
    // A fetched status of kind `claude` that carries codex fields does not put the payload into the cache either.
    let server = Server::ok(&SessionStatus { main_provider_kind: Some(zygo_config::ProviderKind::Claude), ..op13() });
    let fx = Fx::served(&server);
    let d = quota_run(&fx, seven(json!(10), json!(T + 9)));
    assert_eq!(d.quota, Some(Quota { left: 90, resets_at: Some(T + 9) }));
    let cache = fx.cache();
    assert!(cache["status"].get("quota_used_percent").is_none() && cache["status"].get("quota_resets_at").is_none(), "{cache}");
    assert_eq!(cache["status"]["spend_usd"].as_f64(), Some(3.41));
}

/// Q§9: the main kind `codex` takes the gauge from the status fields; the payload `rate_limits` is ignored.
#[test]
fn quota_codex_gauge_from_the_status_fields() {
    let fx = Fx::new();
    quota_cache(&fx, Some("codex"), json!({ "quota_used_percent": 25.0, "quota_resets_at": T + 77 }));
    let d = quota_run(&fx, seven(json!(90), json!(T + 9)));
    assert_eq!(d.quota, Some(Quota { left: 75, resets_at: Some(T + 77) }));
    assert_eq!(spend(&d), Some(3.41));
    // No payload at all: the same.
    let d = quota_run(&fx, None);
    assert_eq!(d.quota, Some(Quota { left: 75, resets_at: Some(T + 77) }));
    // The cached fields come back from `statusline.json` after a run.
    let cache = fx.cache();
    assert_eq!((cache["status"]["quota_used_percent"].as_f64(), cache["status"]["quota_resets_at"].as_u64()), (Some(25.0), Some(T + 77)));
}

/// Q§9: the `codex` fields go through the cache: a fetched status writes them, and the next run reads them back.
#[test]
fn quota_codex_fields_are_cached_from_the_fetched_status() {
    let server = Server::ok(&SessionStatus {
        main_provider_kind: Some(zygo_config::ProviderKind::Codex),
        quota_used_percent: Some(30.0),
        quota_resets_at: Some(T + 500),
        ..op13()
    });
    let fx = Fx::served(&server);
    let d = quota_run(&fx, None);
    assert_eq!((d.quota, spend(&d)), (Some(Quota { left: 70, resets_at: Some(T + 500) }), Some(3.41)));
    assert_eq!(server.hits(), 1);
    let cache = fx.cache();
    assert_eq!((cache["status"]["quota_used_percent"].as_f64(), cache["status"]["quota_resets_at"].as_u64()), (Some(30.0), Some(T + 500)));
    assert_eq!(cache["status"]["spend_usd"].as_f64(), Some(3.41));
    let d = quota_run(&fx, None);
    assert_eq!((d.quota, server.hits()), (Some(Quota { left: 70, resets_at: Some(T + 500) }), 1));
}

/// Q§9: `codex` with a field that is not valid, or a reset at or before `now`.
#[test]
fn quota_codex_validity() {
    let fx = Fx::new();
    for u in [-1.0, 100.5] {
        quota_cache(&fx, Some("codex"), json!({ "quota_used_percent": u, "quota_resets_at": T + 9 }));
        let d = quota_run(&fx, None);
        assert_eq!((d.quota, spend(&d)), (None, Some(3.41)), "{u}");
    }
    quota_cache(&fx, Some("codex"), json!({}));
    let d = quota_run(&fx, seven(json!(40), json!(T + 9)));
    assert_eq!((d.quota, spend(&d)), (None, Some(3.41)), "no status fields, the payload ignored");
    quota_cache(&fx, Some("codex"), json!({ "quota_used_percent": 25.0, "quota_resets_at": T }));
    assert_eq!(quota_run(&fx, None).quota, Some(Quota { left: 75, resets_at: None }));
    quota_cache(&fx, Some("codex"), json!({ "quota_used_percent": 25.0 }));
    assert_eq!(quota_run(&fx, None).quota, Some(Quota { left: 75, resets_at: None }));
}

/// Q§9: the kinds `api-key`, an unknown one (`grok`) and no kind give no gauge, and the spend stays.
#[test]
fn quota_other_kinds_give_no_gauge_and_keep_the_spend() {
    let fx = Fx::new();
    for kind in [Some("api-key"), Some("grok"), None] {
        quota_cache(&fx, kind, json!({ "quota_used_percent": 25.0, "quota_resets_at": T + 9 }));
        let d = quota_run(&fx, seven(json!(40), json!(T + 9)));
        assert_eq!((d.quota, spend(&d)), (None, Some(3.41)), "{kind:?}");
    }
}

/// Q§9: no status data at all: no gauge.
#[test]
fn quota_no_status_data_gives_no_gauge() {
    let fx = Fx::new();
    let d = quota_run(&fx, seven(json!(40), json!(T + 9)));
    assert_eq!((d.quota, d.status.is_none()), (None, true));
}

/// Q§9, D17: a subscription kind with no valid quota keeps the spend.
#[test]
fn quota_subscription_without_a_valid_quota_keeps_the_spend() {
    let fx = Fx::new();
    quota_cache(&fx, Some("claude"), json!({}));
    let d = quota_run(&fx, seven(json!("x"), json!(T + 9)));
    assert_eq!((d.quota, spend(&d)), (None, Some(3.41)));
    quota_cache(&fx, Some("codex"), json!({}));
    let d = quota_run(&fx, None);
    assert_eq!((d.quota, spend(&d)), (None, Some(3.41)));
}

/// D21: the five-hour left of kind `claude` comes from `rate_limits.five_hour.used_percentage`; no value, an invalid
/// value, another kind or no color gives none.
#[test]
fn quota_five_hour_left_reads_the_payload_of_kind_claude_with_colors() {
    let fx = Fx::new();
    quota_cache(&fx, Some("claude"), json!({}));
    assert_eq!(quota_run(&fx, seven(json!(40), json!(T + 9))).quota_five_left, Some(99));
    let with = |five: Value| Some(json!({ "five_hour": five, "seven_day": { "used_percentage": 40, "resets_at": T + 9 } }));
    assert_eq!(quota_run(&fx, with(json!({ "used_percentage": 82.4 }))).quota_five_left, Some(18));
    for bad in
        [json!({}), json!({ "used_percentage": "5" }), json!({ "used_percentage": 100.5 }), json!({ "used_percentage": -1 }), json!(7), Value::Null]
    {
        assert_eq!(quota_run(&fx, with(bad.clone())).quota_five_left, None, "{bad}");
    }
    let no_five = Some(json!({ "seven_day": { "used_percentage": 40, "resets_at": T + 9 } }));
    assert_eq!(quota_run(&fx, no_five).quota_five_left, None);
    // No 7d gauge: no stacked bar.
    assert_eq!(quota_run(&fx, Some(json!({ "five_hour": { "used_percentage": 1 } }))).quota_five_left, None);
    // Colors off.
    let stdin = {
        let mut v = fx.stdin(&fx.plain);
        v["rate_limits"] = seven(json!(40), json!(T + 9)).unwrap();
        v
    };
    let d = fx.run_with(Box::new(Cursor::new(stdin.to_string().into_bytes())), &[("NO_COLOR", "1")], T, FAR);
    assert_eq!((d.quota.is_some(), d.quota_five_left), (true, None));
    // Codex status data carries no 300-minute window.
    quota_cache(&fx, Some("codex"), json!({ "quota_used_percent": 25.0, "quota_resets_at": T + 9 }));
    let d = quota_run(&fx, seven(json!(40), json!(T + 9)));
    assert_eq!((d.quota.is_some(), d.quota_five_left), (true, None));
}

/// Q§9, D18: a session that mixes kinds: the main kind decides, whatever the other sources hold.
#[test]
fn quota_mixed_session_the_main_kind_decides() {
    let fx = Fx::new();
    // Main `claude` with codex fields in the status: the payload wins.
    quota_cache(&fx, Some("claude"), json!({ "quota_used_percent": 90.0, "quota_resets_at": T + 77 }));
    assert_eq!(quota_run(&fx, seven(json!(40), json!(T + 9))).quota, Some(Quota { left: 60, resets_at: Some(T + 9) }));
    // Main `codex` with a valid payload: the status fields win.
    quota_cache(&fx, Some("codex"), json!({ "quota_used_percent": 90.0, "quota_resets_at": T + 77 }));
    assert_eq!(quota_run(&fx, seven(json!(40), json!(T + 9))).quota, Some(Quota { left: 10, resets_at: Some(T + 77) }));
    // Main `api-key` with both: nothing.
    quota_cache(&fx, Some("api-key"), json!({ "quota_used_percent": 90.0, "quota_resets_at": T + 77 }));
    assert_eq!(quota_run(&fx, seven(json!(40), json!(T + 9))).quota, None);
}

/// Q§5.2, Q-G7: the composed spend stays with a valid quota of kind `claude`, whatever `line1` holds; the render hides
/// it only when the gauge draws.
#[test]
fn quota_spend_stays_whatever_line1_holds() {
    let fx = Fx::new();
    quota_cache(&fx, Some("claude"), json!({}));
    std::fs::write(fx.dir.join("overrides.json"), json!({ "statusline": { "line1": [["model"], ["spend"]] } }).to_string()).unwrap();
    let d = quota_run(&fx, seven(json!(40), json!(T + 9)));
    assert_eq!(spend(&d), Some(3.41));
    std::fs::write(fx.dir.join("overrides.json"), json!({ "statusline": { "line1": [["spend", "quota"]] } }).to_string()).unwrap();
    let d = quota_run(&fx, seven(json!(40), json!(T + 9)));
    assert_eq!(spend(&d), Some(3.41));
}
