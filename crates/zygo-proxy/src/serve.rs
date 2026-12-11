//! Serve mode (§7.1, §7.2, C8, §14): the team server. No log line carries a config value (C3).

use std::collections::BTreeSet;
use std::fs::File;
use std::future::Future;
use std::io::{self, Read, Seek, Write};
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use anyhow::Context as _;
use axum_server::tls_rustls::RustlsAcceptor;
use axum_server::AddrListener;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use zygo_config::check::{check_with, serve_faults_in, RepositoryLoadout};
use zygo_config::{Merged, Severity};
use zygo_core::file_lock::{FileLock, Mode, NotLocked, TryLockError};
use zygo_usage::Store;

use crate::plugin_stage::{TeamPlugins, TeamStages};
use crate::routes;
use crate::server::{self, App, Served, StartOpts};
use crate::team::{self, Tokens};
use crate::Url;

/// The request-header read bound, the nginx `client_header_timeout` default. Spec §7 note 2026-11-19 (owner: follow
/// sensible standards).
pub const HEADER_READ: Duration = Duration::from_secs(60);
/// The bound between request body reads, the nginx `client_body_timeout` default, so a stalled upload does not hold a
/// connection slot forever. Spec §7 note 2026-11-19 (N60 plan review).
pub const BODY_READ_IDLE: Duration = Duration::from_secs(60);
/// The open client connection limit, the nginx `worker_connections` default; more connections wait in the accept
/// queue. Spec §7 note 2026-11-19 (owner: follow sensible standards).
pub const MAX_CONNECTIONS: usize = 512;

/// macOS refuses an `RLIM_INFINITY` soft open-file limit; `OPEN_MAX` from `<sys/syslimits.h>` (not in `libc`).
#[cfg(target_os = "macos")]
const OPEN_MAX: libc::rlim_t = 10240;

pub struct TlsFiles {
    pub cert: PathBuf,
    pub key: PathBuf,
}

pub struct ServeOpts {
    pub listen: String,
    pub tls: Option<TlsFiles>,
    /// Named in messages; `load` reads it.
    pub config_file: PathBuf,
    pub load: Arc<dyn Fn() -> anyhow::Result<Merged> + Send + Sync>,
    /// One line, no "\n".
    pub report: Arc<dyn Fn(&str) + Send + Sync>,
    pub pid_file: Option<PathBuf>,
    /// SIGHUP → reload, SIGINT and SIGTERM → stop (Windows: Ctrl+C → stop).
    pub signals: bool,
    /// `team` and `known_plugins` are not read: the config gives them.
    pub start: StartOpts,
}

#[derive(Debug, thiserror::Error)]
#[error("a non-loopback listen address needs --tls-cert and --tls-key (C8)")]
pub struct TlsRequired;

/// No error text from the config: it can quote a value (C3).
#[derive(Debug, thiserror::Error)]
#[error("config invalid ({}); run zygo config check", file.display())]
pub struct ConfigInvalid {
    pub file: PathBuf,
}

#[derive(Debug, thiserror::Error)]
#[error("zygo serve is already running")]
pub struct AlreadyRunning;

#[derive(Debug, thiserror::Error)]
#[error("no running zygo serve")]
pub struct NoServer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServeEvent {
    Reload,
    Stop,
}

pub struct ServeHandle {
    url: Url,
    app: Arc<App>,
    stop: tokio::sync::oneshot::Sender<()>,
    thread: std::thread::JoinHandle<()>,
    tx: mpsc::Sender<ServeEvent>,
    rx: Mutex<mpsc::Receiver<ServeEvent>>,
    config_file: PathBuf,
    load: Arc<dyn Fn() -> anyhow::Result<Merged> + Send + Sync>,
    report: Arc<dyn Fn(&str) + Send + Sync>,
    /// The loader of the team's plugins, run again at each reload (PH§6.12).
    team_plugins: Option<TeamPlugins>,
    /// The locked pid file, held for the server's life (D6).
    pid: Option<(PathBuf, FileLock)>,
    /// Reloads tried (done or failed).
    reloads: (Mutex<u64>, Condvar),
}

/// The config from `load`, refused on a load error, a `config check` error or a serve fault. Serve reads no workspace
/// files, so it checks as `zygo config check` does with no read ([`RepositoryLoadout::NotRead`]; workspace definition
/// design R§10, FX-29): at start and at reload, a serve agrees with the `config check` that its refusal names. The
/// serve faults (auth providers design A§5.9, D2) apply with or without a `[serve]` token. The config that passes
/// holds no subscription provider entry or route but the built-in ones, and the server drops those
/// ([`without_subscriptions`]).
fn checked(load: &(dyn Fn() -> anyhow::Result<Merged> + Send + Sync), file: &Path) -> Result<Merged, ConfigInvalid> {
    let invalid = || ConfigInvalid { file: file.to_path_buf() };
    let mut m = load().map_err(|_| invalid())?;
    if check_with(&m.config, RepositoryLoadout::NotRead).iter().any(|v| v.severity == Severity::Error)
        || !serve_faults_in(&m).is_empty()
        || !serve_tokens_valid(&m.config.serve.tokens)
    {
        return Err(invalid());
    }
    m.lock_served_policy();
    Ok(without_subscriptions(m))
}

fn serve_tokens_valid(tokens: &[zygo_config::ServeToken]) -> bool {
    let mut seen = BTreeSet::new();
    for t in tokens {
        let label_ok = !t.label.trim().is_empty() && !t.label.chars().any(|c| c.is_control());
        let hash_ok = t.sha256.len() == 64 && t.sha256.bytes().all(|b| b.is_ascii_hexdigit());
        if !label_ok || !hash_ok || !seen.insert(t.sha256.to_ascii_lowercase()) {
            return false;
        }
    }
    true
}

/// The config without its subscription provider entries and the routes to them (A§5.9, D2): a subscription
/// credential never passes through a shared server (§12.1), so no request on it gets a `claude` or `codex` candidate.
fn without_subscriptions(mut m: Merged) -> Merged {
    let c = &mut m.config;
    let gone: BTreeSet<String> = c.provider.iter().filter(|(_, d)| d.kind.is_subscription()).map(|(n, _)| n.clone()).collect();
    c.provider.retain(|n, _| !gone.contains(n));
    for row in &mut c.catalog.0 {
        row.route.retain(|r| !gone.contains(&r.provider));
    }
    c.join_routes();
    m
}

/// The snapshot of `m`: its tokens, its known plugins and the stages of its team plugins from `plugins` (PH§6.12,
/// D24). A user's own plugins never reach it: a session request over HTTP holds no plugin set.
fn served(m: Merged, plugins: Option<&TeamPlugins>, usage_db: Option<&Path>) -> Served {
    let team: Arc<dyn crate::session::TeamAuth> = Arc::new(Tokens::new(&m.config.serve.tokens));
    let stages = plugins.map(|p| Arc::new(TeamStages::load(p, &m, usage_db)));
    Served { known_plugins: team::known_plugins(&m.config), team: Some(team), stages, cfg: Arc::new(m) }
}

/// Usage rows past `retain_days` (§14); an error is ignored (the usage writer fails open).
fn prune(db: Option<&Path>, retain_days: u32) {
    if let Some(Ok(s)) = db.map(Store::open) {
        let _ = s.prune(retain_days);
    }
}

/// Starts the server: C8 on every resolved address, config and check, pid lock, then the steps that change state
/// (prune, usage sink, signals, bind), so a refused second instance changes nothing (N16 round 2).
pub fn start(opts: ServeOpts) -> anyhow::Result<ServeHandle> {
    let ServeOpts { listen, tls, config_file, load, report, pid_file, signals, start } = opts;
    let addrs: Vec<SocketAddr> = listen.to_socket_addrs().with_context(|| format!("listen address {listen}"))?.collect();
    if tls.is_none() && addrs.iter().any(|a| !a.ip().to_canonical().is_loopback()) {
        return Err(TlsRequired.into());
    }
    let m = checked(&*load, &config_file)?;
    let pid = pid_file.map(|p| lock_pid(&p).map(|f| (p, f))).transpose()?;
    prune(start.usage_db.as_deref(), m.config.usage.retain_days);
    #[cfg(feature = "test-hooks")]
    let (header_read, body_read_idle, max_connections) = (start.header_read, start.body_read_idle, start.max_connections);
    #[cfg(not(feature = "test-hooks"))]
    let (header_read, body_read_idle, max_connections) = (HEADER_READ, BODY_READ_IDLE, MAX_CONNECTIONS);
    let team_plugins = start.team_plugins.clone();
    let app = server::app(served(m, team_plugins.as_ref(), start.usage_db.as_deref()), start, Some(body_read_idle))?;

    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().context("serve runtime")?;
    let tls = match tls {
        Some(t) => {
            let c = rt.block_on(axum_server::tls_rustls::RustlsConfig::from_pem_file(&t.cert, &t.key)).context("TLS certificate or key")?;
            // HTTP/1.1 only (§7 note 2026-11-19, N60 review): ALPN offers no `h2`.
            let mut sc = (*c.get_inner()).clone();
            sc.alpn_protocols = vec![b"http/1.1".to_vec()];
            c.reload_from_config(Arc::new(sc));
            Some(c)
        }
        None => None,
    };
    let (tx, rx) = mpsc::channel();
    if signals {
        install_signals(&rt, &tx).context("signal handlers")?;
    }

    #[cfg(unix)]
    if let Err(e) = raise_open_files() {
        report(&format!("zygo serve: open-file limit not raised ({e})"));
    }
    let std_listener = std::net::TcpListener::bind(&addrs[..]).with_context(|| format!("bind {listen}"))?;
    std_listener.set_nonblocking(true)?;
    let bound = std_listener.local_addr()?;
    let url = Url::parse(&format!("{}://{bound}/", if tls.is_some() { "https" } else { "http" }))?;
    let router = routes::router(app.clone());
    let server: Pin<Box<dyn Future<Output = std::io::Result<()>> + Send>> = {
        let _guard = rt.enter();
        let limited = Limited { inner: tokio::net::TcpListener::from_std(std_listener)?, permits: Arc::new(Semaphore::new(max_connections)) };
        // HTTP/1.1 only (§7 note 2026-11-19, N60 review), so the http1 bound covers each later request head and an idle
        // kept-open connection; the first-request bound covers the first.
        let mut srv = axum_server::Server::<Peer>::from_listener(limited).http1_only().first_request_timeout(header_read);
        srv.http_builder().http1().header_read_timeout(header_read);
        let mk = router.into_make_service();
        match tls {
            Some(c) => Box::pin(srv.acceptor(RustlsAcceptor::new(c)).serve(mk)),
            None => Box::pin(srv.serve(mk)),
        }
    };
    let (stop, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let thread = std::thread::Builder::new().name("zygo-serve".into()).spawn(move || {
        rt.block_on(async move {
            tokio::select! {
                // An accept error ends the server; requests then fail as unreachable.
                _ = server => {}
                _ = stop_rx => {}
            }
        });
        // No graceful drain (N10 review): open connections close at once.
        drop(rt);
    })?;
    report(&format!("zygo serve: listening on {url}"));
    let reloads = (Mutex::new(0), Condvar::new());
    Ok(ServeHandle { url, app, stop, thread, tx, rx: Mutex::new(rx), config_file, load, report, team_plugins, pid, reloads })
}

/// Raises the soft open-file limit to the hard limit, as Go's runtime does, so `MAX_CONNECTIONS` clients and their
/// upstream sockets fit (spec §7 note 2026-11-19, N60 review). It never lowers the limit.
#[cfg(unix)]
fn raise_open_files() -> io::Result<()> {
    let mut l = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: `l` is a valid rlimit for the call to write.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut l) } != 0 {
        return Err(io::Error::last_os_error());
    }
    #[cfg(target_os = "macos")]
    let max = if l.rlim_max == libc::RLIM_INFINITY { OPEN_MAX } else { l.rlim_max };
    #[cfg(not(target_os = "macos"))]
    let max = l.rlim_max;
    if l.rlim_cur >= max {
        return Ok(());
    }
    l.rlim_cur = max;
    // SAFETY: `l` is a valid rlimit.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &l) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The `axum_server::Address` of the limited listener; no route reads the peer address, so it is not kept.
#[derive(Clone)]
struct Peer;

/// A listener that takes a connection permit before each accept, so a connection over the limit waits in the
/// kernel accept queue (§7 note: `MAX_CONNECTIONS`).
struct Limited {
    inner: tokio::net::TcpListener,
    permits: Arc<Semaphore>,
}

/// An accepted stream; dropping it releases its permit.
struct Held {
    io: tokio::net::TcpStream,
    _permit: OwnedSemaphorePermit,
}

impl axum_server::Address for Peer {
    type Stream = Held;
    type Listener = Limited;
}

impl AddrListener<Held, Peer> for Limited {
    async fn bind_to(_: Peer) -> io::Result<Self> {
        Err(io::Error::other("bound by serve::start"))
    }

    async fn accept_stream(&self) -> io::Result<(Held, Peer)> {
        let permit = self.permits.clone().acquire_owned().await.map_err(io::Error::other)?;
        let (io, _) = self.inner.accept().await?;
        Ok((Held { io, _permit: permit }, Peer))
    }

    fn get_local_addr(&self) -> io::Result<Peer> {
        self.inner.local_addr().map(|_| Peer)
    }
}

impl AsyncRead for Held {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl AsyncWrite for Held {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, buf)
    }

    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[io::IoSlice<'_>]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

/// Registers each handler before it returns, then forwards the signals into `tx`.
#[cfg(unix)]
fn install_signals(rt: &tokio::runtime::Runtime, tx: &mpsc::Sender<ServeEvent>) -> std::io::Result<()> {
    use tokio::signal::unix::{signal, SignalKind};
    let _guard = rt.enter();
    for (kind, ev) in
        [(SignalKind::hangup(), ServeEvent::Reload), (SignalKind::interrupt(), ServeEvent::Stop), (SignalKind::terminate(), ServeEvent::Stop)]
    {
        let mut s = signal(kind)?;
        let tx = tx.clone();
        rt.spawn(async move {
            while s.recv().await.is_some() {
                if tx.send(ev).is_err() {
                    break;
                }
            }
        });
    }
    Ok(())
}

#[cfg(not(unix))]
fn install_signals(rt: &tokio::runtime::Runtime, tx: &mpsc::Sender<ServeEvent>) -> std::io::Result<()> {
    let _guard = rt.enter();
    let mut s = tokio::signal::windows::ctrl_c()?;
    let tx = tx.clone();
    rt.spawn(async move {
        while s.recv().await.is_some() {
            if tx.send(ServeEvent::Stop).is_err() {
                break;
            }
        }
    });
    Ok(())
}

/// D6: opens `p` (create, no truncate; unix: no symlink followed), refuses anything but a regular file, takes its
/// lock or refuses with `AlreadyRunning` (the file untouched), then writes `"{pid}\n"`.
fn lock_pid(p: &Path) -> anyhow::Result<FileLock> {
    if let Some(d) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).with_context(|| d.display().to_string())?;
    }
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut o, libc::O_NOFOLLOW);
    let f = o.open(p).with_context(|| format!("pid file {}", p.display()))?;
    if !f.metadata().with_context(|| p.display().to_string())?.is_file() {
        anyhow::bail!("pid file {}: not a regular file", p.display());
    }
    let l = match FileLock::try_lock(f, Mode::Exclusive) {
        Ok(l) => l,
        Err(NotLocked { error: TryLockError::WouldBlock, .. }) => return Err(AlreadyRunning.into()),
        Err(NotLocked { error: TryLockError::Error(e), .. }) => return Err(e).with_context(|| p.display().to_string()),
    };
    let mut f = l.file();
    f.set_len(0).and_then(|()| f.write_all(format!("{}\n", std::process::id()).as_bytes())).with_context(|| p.display().to_string())?;
    Ok(l)
}

impl ServeHandle {
    /// `http://` or `https://` and the bound address.
    pub fn url(&self) -> Url {
        self.url.clone()
    }

    /// Reads the config again and runs `config check` (§7.2 N16 note). On an error the running config stays. On
    /// success one swap replaces the tokens, the config, the known plugins and the team's stages; the sessions of a
    /// removed label end; a session that stays keeps its stages, and the next session gets the new ones (PH§6.12); old
    /// usage rows are pruned.
    pub fn reload(&self) -> anyhow::Result<()> {
        let r = match checked(&*self.load, &self.config_file) {
            Err(e) => {
                (self.report)(&format!("zygo serve: reload failed ({}); run zygo config check", self.config_file.display()));
                Err(e.into())
            }
            Ok(m) => {
                let keep: BTreeSet<String> = m.config.serve.tokens.iter().map(|t| t.label.clone()).collect();
                let retain_days = m.config.usage.retain_days;
                self.app.swap(served(m, self.team_plugins.as_ref(), self.app.usage_db.as_deref()));
                self.app.sessions.retain_labels(&keep);
                prune(self.app.usage_db.as_deref(), retain_days);
                (self.report)("zygo serve: config reloaded");
                Ok(())
            }
        };
        *self.reloads.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.reloads.1.notify_all();
        r
    }

    pub fn sender(&self) -> mpsc::Sender<ServeEvent> {
        self.tx.clone()
    }

    /// Handles the events: `Reload` → `reload`; `Stop` or no sender left → returns.
    pub fn events(&self) {
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        while let Ok(ServeEvent::Reload) = rx.recv() {
            let _ = self.reload();
        }
    }

    /// Stops at once (open connections close), writes the queued usage rows, then removes the pid file when it
    /// still holds this process's pid.
    pub fn shutdown(self) {
        let _ = self.stop.send(());
        let _ = self.thread.join();
        self.app.usage.close();
        if let Some((p, l)) = self.pid {
            let mut f = l.file();
            let mut s = String::new();
            if f.rewind().and_then(|()| f.read_to_string(&mut s)).is_ok() && s == format!("{}\n", std::process::id()) {
                let _ = std::fs::remove_file(&p);
            }
            // Unlocks, then closes (§4 C11).
            drop(l);
        }
    }

    /// True once `n` reloads were tried, false after `limit`.
    #[cfg(feature = "test-hooks")]
    pub fn wait_reloads(&self, n: u64, limit: Duration) -> bool {
        let g = self.reloads.0.lock().unwrap_or_else(|e| e.into_inner());
        let (g, _) = self.reloads.1.wait_timeout_while(g, limit, |c| *c < n).unwrap_or_else(|e| e.into_inner());
        *g >= n
    }

    /// The config that the server serves now.
    #[cfg(feature = "test-hooks")]
    pub fn config(&self) -> Arc<Merged> {
        self.app.served().cfg.clone()
    }

    /// True once `n` usage rows were handled (inserted or dropped), false after `limit`.
    #[cfg(feature = "test-hooks")]
    pub fn usage_written(&self, n: u64, limit: Duration) -> bool {
        self.app.usage.wait(n, limit)
    }
}

/// `zygo serve`: start, handle the events, stop.
pub fn run(opts: ServeOpts) -> anyhow::Result<()> {
    let h = start(opts)?;
    h.events();
    h.shutdown();
    Ok(())
}

/// `zygo serve reload`: signals the server only when one holds the pid-file lock (D6); else `NoServer`.
pub fn reload_running(pid_file: &Path) -> anyhow::Result<u32> {
    reload_running_with(pid_file, &mut || {})
}

/// [`reload_running`] with a test seam: `probed` runs while the check holds the pid lock that no server holds.
fn reload_running_with(pid_file: &Path, probed: &mut dyn FnMut()) -> anyhow::Result<u32> {
    let f = match File::open(pid_file) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(NoServer.into()),
        Err(e) => return Err(e).with_context(|| pid_file.display().to_string()),
    };
    match FileLock::try_lock(f, Mode::Exclusive) {
        Ok(held) => {
            probed();
            // Unlocks, then closes (§4 C11).
            drop(held);
            Err(NoServer.into())
        }
        Err(NotLocked { mut file, error: TryLockError::WouldBlock }) => {
            // Windows: the locked file cannot be read, and `signal_reload` refuses anyway.
            let pid = if cfg!(unix) { read_pid(&mut file).with_context(|| pid_file.display().to_string())? } else { 0 };
            signal_reload(pid)?;
            Ok(pid)
        }
        Err(NotLocked { error: TryLockError::Error(e), .. }) => Err(e).with_context(|| pid_file.display().to_string()),
    }
}

/// A positive pid (0 would signal the whole process group).
fn read_pid(f: &mut File) -> anyhow::Result<u32> {
    let mut s = String::new();
    f.read_to_string(&mut s)?;
    s.trim().parse::<std::num::NonZeroU32>().map(|p| p.get()).map_err(|_| anyhow::anyhow!("no pid in the pid file"))
}

/// SIGHUP to `pid` (unix); Windows has no SIGHUP.
pub fn signal_reload(pid: u32) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let pid = i32::try_from(pid).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "pid out of range"))?;
        // SAFETY: kill takes no pointer.
        if unsafe { libc::kill(pid, libc::SIGHUP) } == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "not available on Windows; restart zygo serve"))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn nofile() -> libc::rlimit {
        let mut l = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: `l` is a valid rlimit for the call to write.
        assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut l) }, 0);
        l
    }

    fn set_nofile(l: &libc::rlimit) {
        // SAFETY: `l` is a valid rlimit.
        assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, l) }, 0);
    }

    #[test]
    fn open_file_soft_limit_is_raised_to_the_hard_limit() {
        // §7 note 2026-11-19 (N60 review)
        let before = nofile();
        // A low soft limit first, so the raise shows on a host whose soft limit is already high.
        let low = libc::rlimit { rlim_cur: before.rlim_cur.min(256), ..before };
        set_nofile(&low);
        raise_open_files().unwrap();
        let after = nofile();
        set_nofile(&before);
        #[cfg(target_os = "macos")]
        let want = if before.rlim_max == libc::RLIM_INFINITY { OPEN_MAX } else { before.rlim_max };
        #[cfg(not(target_os = "macos"))]
        let want = before.rlim_max;
        assert_eq!(after.rlim_cur, want.max(low.rlim_cur));
    } // mutation: no `setrlimit` call (the soft limit stays at 256)

    /// A child process held before its exec: from its fork it holds a copy of each descriptor of this process. No sleep.
    struct ExecWindow {
        go: Option<std::io::PipeWriter>,
        spawner: Option<std::thread::JoinHandle<std::process::ExitStatus>>,
        _one: OneWindow,
    }

    /// One open window at a time in this process: two children that wait at once would each hold a copy of the other's
    /// `go` write end, so neither read of `go` would end. Released after the window's child was joined.
    struct OneWindow;

    static WINDOW: (std::sync::Mutex<bool>, std::sync::Condvar) = (std::sync::Mutex::new(false), std::sync::Condvar::new());

    impl OneWindow {
        fn take() -> OneWindow {
            let mut open = WINDOW.0.lock().unwrap_or_else(|e| e.into_inner());
            while *open {
                open = WINDOW.1.wait(open).unwrap_or_else(|e| e.into_inner());
            }
            *open = true;
            OneWindow
        }
    }

    impl Drop for OneWindow {
        fn drop(&mut self) {
            *WINDOW.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
            WINDOW.1.notify_all();
        }
    }

    impl ExecWindow {
        /// Spawns `/bin/sh -c 'exit 0'` from another thread, with a `pre_exec` that closes each fd of `close_in_child`
        /// and its copy of the write end of `go`, writes one byte to `ready` and reads `go`; returns when `ready` gave its
        /// byte (a failed spawn ends that read with EOF).
        fn open(close_in_child: &[std::os::fd::RawFd]) -> ExecWindow {
            use std::io::Read;
            use std::os::fd::AsRawFd;
            use std::os::unix::process::CommandExt;
            let one = OneWindow::take();
            let (mut ready_r, ready_w) = std::io::pipe().unwrap();
            let (go_r, go_w) = std::io::pipe().unwrap();
            let (ready_fd, go_fd, go_w_fd) = (ready_w.as_raw_fd(), go_r.as_raw_fd(), go_w.as_raw_fd());
            let close = close_in_child.to_vec();
            let mut c = std::process::Command::new("/bin/sh");
            c.args(["-c", "exit 0"]);
            // SAFETY: the closure calls only `close`, `write` and `read`, which are async-signal-safe, on descriptors that
            // stay open in the child until its `exec`; it allocates nothing.
            unsafe {
                c.pre_exec(move || {
                    for &fd in &close {
                        libc::close(fd);
                    }
                    // The child's copy of the write end of `go` closes, so its read ends when the test closes `go`.
                    libc::close(go_w_fd);
                    let b = [1u8];
                    libc::write(ready_fd, b.as_ptr().cast(), 1);
                    let mut g = [0u8];
                    libc::read(go_fd, g.as_mut_ptr().cast(), 1);
                    Ok(())
                });
            }
            // The spawner owns the ends the child uses and closes them when `spawn` returns, so a failed spawn ends the
            // read of `ready` with EOF.
            let spawner = std::thread::spawn(move || {
                let child = c.spawn();
                drop((ready_w, go_r));
                child.expect("spawn /bin/sh").wait().expect("wait for the child")
            });
            // From here a panic drops the window: `go` closes and the spawner is joined.
            let w = ExecWindow { go: Some(go_w), spawner: Some(spawner), _one: one };
            let mut b = [0u8];
            ready_r.read_exact(&mut b).expect("the child waits before its exec");
            w
        }

        /// Closes `go` (the child execs and exits), joins, and asserts the child's exit status is success.
        fn close(mut self) {
            drop(self.go.take());
            let status = self.spawner.take().expect("the spawner").join().expect("the spawner thread");
            assert!(status.success(), "the child exits 0: {status:?}");
        }
    }

    impl Drop for ExecWindow {
        /// On a panic: closes `go` and joins, ignoring the result, so no test leaves a child or hangs.
        fn drop(&mut self) {
            drop(self.go.take());
            if let Some(s) = self.spawner.take() {
                let _ = s.join();
            }
        }
    }

    #[test] // §14 Serve-mode note, §4 C11: the serve pid lock is free when its value is dropped
    fn a_dropped_serve_pid_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("serve.pid");
        let l = lock_pid(&p).unwrap();
        assert!(lock_pid(&p).unwrap_err().is::<AlreadyRunning>(), "lock_pid must hold the pid lock");
        let w = ExecWindow::open(&[]);
        drop(l);
        let free = lock_pid(&p).is_ok();
        w.close();
        assert!(free, "the dropped serve pid lock must be free although a child holds a copy of its descriptor");
    }

    #[test] // §14 Serve-mode note, §4 C11: the reload check that locks a free pid file releases it
    fn reload_running_frees_the_free_pid_lock_it_probed_while_a_spawning_child_holds_a_copy() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("serve.pid");
        std::fs::write(&p, "4242\n").unwrap();
        let mut w = None;
        let r = reload_running_with(&p, &mut || {
            assert!(lock_pid(&p).unwrap_err().is::<AlreadyRunning>(), "reload_running must hold the pid lock while it probes");
            w = Some(ExecWindow::open(&[]));
        });
        assert!(r.as_ref().is_err_and(|e| e.is::<NoServer>()), "a pid file that no server locks is NoServer: {r:?}");
        let free = lock_pid(&p).is_ok();
        w.expect("the check probed").close();
        assert!(free, "the reload check's pid lock must be free although a child holds a copy of its descriptor");
    }
}
