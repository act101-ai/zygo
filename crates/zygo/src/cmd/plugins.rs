//! `zygo plugins sync|enable|disable|approve` (spec §15.2, §15.3, §15.7, §17, §17.1).

use std::io::{BufRead, Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail};
use zygo_config::{load, load_with_builtin, LoadContext, Merged};
use zygo_plugins::approve::{approval_text, approve_in, approve_source_in};
use zygo_plugins::select::{list, selection, set_enabled, PluginId, Selection};
use zygo_plugins::snapshot::{approval_of, delivered_in, source_approvable, Approval};
use zygo_plugins::store::{self, StoredEntry};
use zygo_plugins::sync::{sync_one_with, sync_with, SyncOpts, TOTAL};

use super::verbs::VerbCtx;
use super::UsageError;

const USAGE: &str = "zygo plugins: usage: plugins [list|ls [--json]|enable|disable|approve <m>:<p>|check <dir>] | sync";

pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    use super::update::PromptIo;
    // PS§6.11: only a person at a terminal, outside a slash command and an agent session, writes a source approval.
    let tty = !ctx.slash && ctx.session_dir.is_none() && super::terminal().is_tty();
    let team = super::verbs::team(ctx, "plugins")?;
    run_term(ctx, args, team, None, &mut std::io::stdin().lock(), &mut std::io::stderr(), &SyncOpts::default(), tty)
}

/// `team`: the fetched team table (N37); `None` without a server.
pub fn run(ctx: &VerbCtx, args: &[String], team: Option<toml::Table>, input: &mut dyn BufRead) -> anyhow::Result<String> {
    run_with(ctx, args, team, None, input)
}

/// `builtin`: `None` loads the real built-in layer; tests pass an empty table.
pub fn run_with(
    ctx: &VerbCtx,
    args: &[String],
    team: Option<toml::Table>,
    builtin: Option<toml::Table>,
    input: &mut dyn BufRead,
) -> anyhow::Result<String> {
    run_io(ctx, args, team, builtin, input, &mut std::io::stderr(), &SyncOpts::default())
}

/// `run_with` with the stream the approval prompt (code listing and question) is written to, and the sync options.
fn run_io(
    ctx: &VerbCtx,
    args: &[String],
    team: Option<toml::Table>,
    builtin: Option<toml::Table>,
    input: &mut dyn BufRead,
    prompt: &mut dyn Write,
    opts: &SyncOpts,
) -> anyhow::Result<String> {
    run_term(ctx, args, team, builtin, input, prompt, opts, false)
}

/// `run_io` with the terminal state of the answer (PS§6.11): `tty` is `true` only when a person answers at a
/// terminal; then the approval of the default style plugin is a source approval.
#[allow(clippy::too_many_arguments)]
pub fn run_term(
    ctx: &VerbCtx,
    args: &[String],
    team: Option<toml::Table>,
    builtin: Option<toml::Table>,
    input: &mut dyn BufRead,
    prompt: &mut dyn Write,
    opts: &SyncOpts,
    tty: bool,
) -> anyhow::Result<String> {
    let yes = args.iter().any(|a| a == "--yes");
    let json = args.iter().any(|a| a == "--json");
    let words: Vec<&str> = args.iter().map(String::as_str).filter(|a| *a != "--yes" && *a != "--json").collect();
    if let ["check", dir] = words.as_slice() {
        if ctx.slash {
            return Ok(format!("run in your shell: zygo plugins check {dir}"));
        }
        let r = zygo_plugins::check::check_dir(std::path::Path::new(dir));
        let rendered = r.render();
        if r.ok() {
            return Ok(rendered.trim_end_matches('\n').to_string());
        }
        super::print_out(&rendered);
        bail!("zygo plugins check: check failed for {}", zygo_core::esc(dir));
    }
    let load_cfg = |repository: bool| -> anyhow::Result<Merged> {
        let lc = LoadContext { paths: ctx.paths.clone(), repo: repository.then(|| std::env::current_dir().ok()).flatten(), team: team.clone() };
        match &builtin {
            None => load(&lc),
            Some(b) => load_with_builtin(&lc, b.clone()),
        }
        .map_err(|e| super::verbs::ConfigInvalidError(format!("zygo plugins: {e}")).into())
    };
    let id = |s: &str| s.parse::<PluginId>().map_err(|_| anyhow::Error::new(UsageError(USAGE.into())));
    match words.as_slice() {
        [] | ["list"] | ["ls"] => {
            let lines = list(&load_cfg(true)?, None, &ctx.paths, std::env::var_os("PATH").as_deref());
            if json {
                return Ok(serde_json::to_string_pretty(&serde_json::json!({ "plugins": lines }))?);
            }
            Ok(if lines.is_empty() { "no plugins".to_string() } else { lines.join("\n") })
        }
        ["sync"] => {
            if ctx.slash {
                return Ok("run in your shell: zygo plugins sync".into());
            }
            let cfg = load_cfg(false)?;
            let r = sync_with(&cfg, &ctx.paths, TOTAL, opts);
            let mut out = r.lines;
            out.extend(r.failures.iter().map(|(scope, why)| format!("  {}: {}", zygo_core::esc(scope), zygo_core::esc(why))));
            match delivered_in(&ctx.paths, &selection(&cfg, None), std::env::var_os("PATH").as_deref(), Instant::now() + TOTAL) {
                Ok(d) => out.extend(d.details.iter().map(|x| format!("  {x}"))),
                Err(e) => out.push(format!("  {e}")),
            }
            // PH§3: a changed plugin applies at the next launch; a sync never reloads a running session.
            if ctx.session_dir.is_some() {
                out.push("  this session keeps its plugin set; a new launch loads the synced plugins".into());
            }
            Ok(out.join("\n"))
        }
        [verb @ ("enable" | "disable" | "approve"), spec] => {
            let id = id(spec)?;
            let cfg = load_cfg(false)?;
            if !cfg.config.marketplaces.iter().any(|m| m.name == id.marketplace) {
                bail!("marketplace {} is not configured", id.marketplace);
            }
            let mut out: Vec<String> = vec![];
            match *verb {
                "disable" => {
                    set_enabled(&ctx.paths.config_file, &cfg, &id, false)?;
                    out.push(format!("disabled {id}"));
                }
                "enable" => {
                    if ctx.slash && inspected(ctx, &id)?.is_none() {
                        return Ok(format!("run in your shell: zygo plugins enable {id}"));
                    }
                    set_enabled(&ctx.paths.config_file, &cfg, &id, true)?;
                    out.push(format!("enabled {id}"));
                    let cfg = load_cfg(false)?;
                    let mut failures: Vec<String> = vec![];
                    if !ctx.slash {
                        let r = sync_one_with(&cfg, &ctx.paths, TOTAL, opts, &id);
                        out.extend(r.lines);
                        failures = r.failures.iter().map(|(scope, why)| format!("  {}: {}", zygo_core::esc(scope), zygo_core::esc(why))).collect();
                        out.extend(failures.iter().cloned());
                    }
                    match approval_term(ctx, &selection(&cfg, None), &id, yes, tty, input, prompt) {
                        Ok(s) => out.push(s),
                        Err(e) if failures.is_empty() => return Err(e),
                        Err(e) => return Err(super::EscapedLines::new(out.iter().cloned().chain([e.to_string()])).into()),
                    }
                }
                _ => out.push(approval_term(ctx, &selection(&cfg, None), &id, yes, tty, input, prompt)?),
            }
            if ctx.slash && *verb != "approve" {
                out.push("applies at next launch".into());
            }
            Ok(out.join("\n"))
        }
        _ => Err(UsageError(USAGE.into()).into()),
    }
}

/// `y` or `yes` (any case, trimmed) on the next line.
pub(crate) fn confirm(input: &mut dyn BufRead) -> bool {
    let mut s = String::new();
    input.read_line(&mut s).is_ok() && matches!(s.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// The stored entry of `id` and a fresh check of it, under the shared store lock (released on return); a slash reply
/// writes nothing, so it reads without the lock.
fn inspected(ctx: &VerbCtx, id: &PluginId) -> anyhow::Result<Option<(StoredEntry, zygo_plugins::check::CheckReport)>> {
    let root = &ctx.paths.plugin_store;
    let _lock = if ctx.slash {
        None
    } else {
        Some(store::lock_until(root, false, Instant::now() + TOTAL)?.ok_or_else(|| anyhow!("the plugin store is locked; try again"))?)
    };
    let m = store::read_manifest(root).map_err(|_| anyhow!("the plugin store manifest is invalid; run zygo plugins sync"))?;
    let Some(e) = m.and_then(|m| m.plugins.into_iter().find(|e| e.marketplace == id.marketplace && e.plugin == id.plugin)) else {
        return Ok(None);
    };
    let r = store::inspect(root, &e).map_err(|_| anyhow!("store copy differs from its manifest; run zygo plugins sync"))?;
    Ok(Some((e, r)))
}

/// What `approve_one` did.
pub(crate) enum Asked {
    /// The plugin has no code.
    NoCode,
    /// The plugin is approved (a version or a source approval).
    Already,
    /// A slash command: the code listing, nothing asked.
    Shown(String),
    /// The answer was not yes, or a stop signal came with the answer.
    Declined,
    /// The row is written: the output lines.
    Approved(String),
}

/// D14, PS§6.11: the one approval function. Shows the code of the stored copy and asks; never while holding a lock,
/// never inside an agent session. `tty`: a person answers at a terminal; then the default style plugin of the
/// built-in `zygo` gets a source approval (gate rules (a) and (b)); `--yes` and an answer with no terminal give a
/// version approval. `stop`: a stop signal recorded with the answer, or before the write, writes nothing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn approve_one(
    ctx: &VerbCtx,
    sel: &Selection,
    id: &PluginId,
    yes: bool,
    tty: bool,
    input: &mut dyn BufRead,
    prompt: &mut dyn Write,
    stop: &dyn Fn() -> bool,
) -> anyhow::Result<Asked> {
    let Some((entry, report)) = inspected(ctx, id)? else {
        bail!("{id} is not in the store; run zygo plugins sync");
    };
    let Some(digest) = entry.digest.clone() else { return Ok(Asked::NoCode) };
    let file = &ctx.paths.approvals_file;
    if matches!(approval_of(&ctx.paths, sel, &entry), Approval::Version | Approval::Source(_)) {
        return Ok(Asked::Already);
    }
    let shown = approval_text(&report);
    if ctx.slash {
        return Ok(Asked::Shown(shown));
    }
    if ctx.session_dir.is_some() {
        bail!("approval is not available inside an agent session; run it in your own shell: zygo plugins approve {id}");
    }
    let source = if yes || !tty { None } else { source_approvable(sel, &entry) };
    // With `--yes` the listing is part of the output; with a question it is written once, with the question, to
    // the prompt stream (stderr), so the person answering sees the code before the reply is read.
    let mut out = vec![];
    if yes {
        out.push(shown);
    } else {
        let question = match &source {
            Some(url) => format!("approve {id} and its later versions from {}? [y/N] ", zygo_core::esc(url)),
            None => format!("approve {id}? [y/N] "),
        };
        let _ = write!(prompt, "{shown}\n{question}");
        let _ = prompt.flush();
        if !confirm(input) || stop() {
            return Ok(Asked::Declined);
        }
    }
    let again = || anyhow!("store changed while waiting; run zygo plugins approve {id} again");
    let root = &ctx.paths.plugin_store;
    let _lock = store::lock_until(root, false, Instant::now() + TOTAL)?.ok_or_else(|| anyhow!("the plugin store is locked; try again"))?;
    let now = store::read_manifest(root)
        .ok()
        .flatten()
        .and_then(|m| m.plugins.into_iter().find(|e| e.marketplace == id.marketplace && e.plugin == id.plugin));
    if now.as_ref() != Some(&entry) {
        return Err(again());
    }
    let fresh = store::inspect(root, &entry).map_err(|_| again())?;
    if fresh.plugins.first().and_then(|p| p.digest.as_deref()) != Some(digest.as_str()) {
        return Err(again());
    }
    // A stop recorded while the lock was awaited or the copy was checked: nothing is written.
    if stop() {
        return Ok(Asked::Declined);
    }
    match &source {
        Some(url) => {
            approve_source_in(file, &id.marketplace, &id.plugin, &digest, url)?;
            out.push(format!("approved {id} {digest} (and its later versions from {})", zygo_core::esc(url)));
        }
        None => {
            approve_in(file, &id.marketplace, &id.plugin, &digest)?;
            out.push(format!("approved {id} {digest}"));
        }
    }
    Ok(Asked::Approved(out.join("\n")))
}

/// `approve_one` as the verbs print it.
#[allow(clippy::too_many_arguments)]
fn approval_term(
    ctx: &VerbCtx,
    sel: &Selection,
    id: &PluginId,
    yes: bool,
    tty: bool,
    input: &mut dyn BufRead,
    prompt: &mut dyn Write,
) -> anyhow::Result<String> {
    Ok(match approve_one(ctx, sel, id, yes, tty, input, prompt, &|| false)? {
        Asked::NoCode => format!("{id} has no code; nothing to approve"),
        Asked::Already => format!("{id} code already approved"),
        Asked::Shown(shown) => format!("{shown}\nrun: zygo plugins approve {id}"),
        Asked::Declined => format!("not approved; run zygo plugins approve {id}"),
        Asked::Approved(lines) => lines,
    })
}

/// D14: the approval of `zygo marketplace add` and `update` (no terminal state: a version approval, PS§6.11).
pub(super) fn approval(
    ctx: &VerbCtx,
    cfg: &Merged,
    id: &PluginId,
    yes: bool,
    input: &mut dyn BufRead,
    prompt: &mut dyn Write,
) -> anyhow::Result<String> {
    approval_term(ctx, &selection(cfg, None), id, yes, false, input, prompt)
}

/// The streams of the approval question of an interactive launch (PS§6.11): the answer, the prompt (code listing and
/// question), and the stop test.
pub struct AnswerIo {
    pub input: Box<dyn BufRead + Send>,
    pub prompt: Box<dyn Write + Send>,
    /// `true`: a stop signal is recorded; the read gives the end of the input and nothing more is asked.
    pub stop: Box<dyn Fn() -> bool + Send>,
}

impl AnswerIo {
    /// The process's terminal: the answer from stdin, read so that a stop signal ends the read (PS§10 item 7), the
    /// prompt to stderr, the stop test `stop` (the launcher's stop record: `client::terminal_answer`).
    pub(crate) fn terminal_with(stop: fn() -> bool) -> AnswerIo {
        let stdin_line = || -> LineSource {
            Box::new(|| {
                let mut line = String::new();
                std::io::stdin().read_line(&mut line).map(|_| line)
            })
        };
        let stdin = StopAwareStdin::new(Box::new(stdin_line), Box::new(stop));
        AnswerIo { input: Box::new(std::io::BufReader::new(stdin)), prompt: Box::new(std::io::stderr()), stop: Box::new(stop) }
    }
}

/// The poll period of the stop record while the answer is read.
const STOP_POLL: Duration = Duration::from_millis(100);

/// The read of one line of the answer (a blocking read of stdin for the terminal).
type LineSource = Box<dyn FnOnce() -> std::io::Result<String> + Send>;

/// The answer, one line at a time: a thread runs the line source and the reader waits for it, testing `stop` each
/// `STOP_POLL`. The launcher's signal handlers restart a blocked read (`SA_RESTART`), so the read itself never ends
/// at a signal; at a stop this gives the end of the input, and the thread stays blocked until the source returns.
struct StopAwareStdin {
    rx: Option<mpsc::Receiver<std::io::Result<String>>>,
    buf: Vec<u8>,
    pos: usize,
    /// Gives the line source of each new line.
    lines: Box<dyn FnMut() -> LineSource + Send>,
    stop: Box<dyn Fn() -> bool + Send>,
}

impl StopAwareStdin {
    fn new(lines: Box<dyn FnMut() -> LineSource + Send>, stop: Box<dyn Fn() -> bool + Send>) -> StopAwareStdin {
        StopAwareStdin { rx: None, buf: vec![], pos: 0, lines, stop }
    }
}

impl Read for StopAwareStdin {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.buf.len() {
            let rx = match self.rx.take() {
                Some(rx) => rx,
                None => {
                    let (tx, rx) = mpsc::channel();
                    let source = (self.lines)();
                    std::thread::spawn(move || {
                        let _ = tx.send(source());
                    });
                    rx
                }
            };
            loop {
                if (self.stop)() {
                    self.rx = Some(rx);
                    return Ok(0);
                }
                match rx.recv_timeout(STOP_POLL) {
                    Ok(Ok(line)) => {
                        self.buf = line.into_bytes();
                        self.pos = 0;
                        break;
                    }
                    Ok(Err(e)) => return Err(e),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(0),
                }
            }
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::{BufRead, Cursor, Read};
    use std::path::Path;
    use std::process::Command;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use tempfile::TempDir;
    use zygo_core::paths::Paths;
    use zygo_core::session_dir::SessionDir;
    use zygo_plugins::approve::is_approved_in;
    use zygo_plugins::store;

    const WIDE: Duration = Duration::from_secs(120);
    const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
    const USAGE: &str = "zygo plugins: usage: plugins [list|ls [--json]|enable|disable|approve <m>:<p>|check <dir>] | sync";
    const REFUSED: &str = "approval is not available inside an agent session; run it in your own shell: zygo plugins approve team:demo";

    fn ctx(slash: bool, session: bool) -> (VerbCtx, TempDir) {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let paths = Paths {
            config_file: r.join("config.toml"),
            cache_dir: r.join("cache"),
            data_dir: r.join("data"),
            sessions_dir: r.join("cache/sessions"),
            marketplaces_dir: r.join("cache/marketplaces"),
            plugin_store: r.join("data/plugins"),
            approvals_file: r.join("data/approvals.toml"),
            usage_db: r.join("data/usage.db"),
        };
        (with(&paths, slash, session), t)
    }

    /// Another context over the same paths.
    fn with(paths: &Paths, slash: bool, session: bool) -> VerbCtx {
        let session_dir = session.then(|| SessionDir::new(paths.sessions_dir.join("s1")));
        VerbCtx { slash, save: false, session_dir, paths: paths.clone() }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .env("GIT_CONFIG_GLOBAL", NULL)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn write(dir: &Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// Commits `plugins` (each 1.0.0; `scripts/run.sh` in each when `with_code`) and tags `v1.0.0`.
    fn commit_market(dir: &Path, plugins: &[&str], with_code: bool, skill: &str) {
        let entries: Vec<String> =
            plugins.iter().map(|n| format!(r#"{{"name":"{n}","source":"./plugins/{n}","description":"Demo","version":"1.0.0"}}"#)).collect();
        write(dir, ".claude-plugin/marketplace.json", &format!(r#"{{"name":"team","owner":{{"name":"Owner"}},"plugins":[{}]}}"#, entries.join(",")));
        for n in plugins {
            write(
                dir,
                &format!("plugins/{n}/.claude-plugin/plugin.json"),
                &format!(r#"{{"name":"{n}","version":"1.0.0","description":"Demo plugin","license":"MIT"}}"#),
            );
            write(dir, &format!("plugins/{n}/skills/hello/SKILL.md"), &format!("---\nname: hello\ndescription: Says hello\n---\n{skill}\n"));
            if with_code {
                write(dir, &format!("plugins/{n}/scripts/run.sh"), "echo hi\n");
            }
        }
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "c"]);
        git(dir, &["tag", "-f", "v1.0.0"]);
    }

    fn git_market_with(dir: &Path, plugins: &[&str], with_code: bool) -> String {
        std::fs::create_dir_all(dir).unwrap();
        git(dir, &["init", "-q", "-b", "main"]);
        commit_market(dir, plugins, with_code, "Say hello.");
        dir.display().to_string()
    }

    fn git_market(dir: &Path, with_code: bool) -> String {
        git_market_with(dir, &["demo"], with_code)
    }

    fn mp(src: &str, default_on: &[&str]) -> String {
        let on: Vec<String> = default_on.iter().map(|d| format!("\"{d}\"")).collect();
        format!(
            "[[marketplace]]\nname = \"team\"\nsource = {}\nref = \"v1.0.0\"\ndefault_on = [{}]\n",
            toml::Value::String(src.into()),
            on.join(", ")
        )
    }

    fn write_cfg(paths: &Paths, src: &str, default_on: &[&str]) {
        std::fs::write(&paths.config_file, mp(src, default_on)).unwrap();
    }

    fn run(c: &VerbCtx, args: &[&str], team: Option<&str>, input: &mut dyn BufRead) -> anyhow::Result<String> {
        prompted(c, args, team, input).0
    }

    /// The result and what was written to the prompt stream.
    fn prompted(c: &VerbCtx, args: &[&str], team: Option<&str>, input: &mut dyn BufRead) -> (anyhow::Result<String>, String) {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let mut prompt = vec![];
        let r = super::run_io(
            c,
            &args,
            team.map(|t| t.parse().unwrap()),
            Some(toml::Table::new()),
            input,
            &mut prompt,
            &SyncOpts { per_marketplace: WIDE, ..Default::default() },
        );
        (r, String::from_utf8(prompt).unwrap())
    }

    fn say(c: &VerbCtx, args: &[&str], text: &str) -> anyhow::Result<String> {
        run(c, args, None, &mut Cursor::new(text.to_string()))
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn sync_uses_the_given_opts() {
        use std::os::unix::fs::PermissionsExt;
        let (c, t) = ctx(false, false);
        write_cfg(&c.paths, "/nonexistent", &["demo"]);
        let ran = t.path().join("ran");
        let stub = t.path().join("fake-git");
        std::fs::write(&stub, format!("#!/bin/sh\ntouch '{}'\nexit 1\n", ran.display())).unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let opts = SyncOpts { git_program: Some(stub), per_marketplace: WIDE, ..Default::default() };
        let args = vec!["sync".to_string()];
        let _ = super::run_io(&c, &args, None, Some(toml::Table::new()), &mut Cursor::new(String::new()), &mut vec![], &opts);
        assert!(ran.exists());
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn sync_failure_is_scrubbed() {
        use std::os::unix::fs::PermissionsExt;
        let (c, t) = ctx(false, false);
        let tk = format!("tk{}", zygo_core::ids::ulid());
        write_cfg(&c.paths, &format!("git+https://bob:{tk}@h.example/o/r.git"), &["demo"]);
        let stub = t.path().join("failing-git");
        std::fs::write(&stub, format!(
            "#!/bin/sh\nfor a; do case \"$a\" in *://*) u=$a;; esac; done\ncase \" $* \" in *\" clone \"*) echo \"fatal: unable to access '$u/': boom\" >&2; exit 128;; esac\nexec '{}' \"$@\"\n",
            which::which("git").unwrap().display())).unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let opts = SyncOpts { git_program: Some(stub), per_marketplace: WIDE, ..Default::default() };
        let args = vec!["sync".to_string()];
        let out = super::run_io(&c, &args, None, Some(toml::Table::new()), &mut Cursor::new(String::new()), &mut vec![], &opts).unwrap();
        assert!(out.contains("  team: git failed: fatal: unable to access 'https://h.example/o/r.git/': boom"), "{out}");
        assert!(!out.contains(&tk), "{out}");
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn enable_uses_the_given_opts() {
        use std::os::unix::fs::PermissionsExt;
        let (c, t) = ctx(false, false);
        write_cfg(&c.paths, "/nonexistent", &[]);
        let ran = t.path().join("ran");
        let stub = t.path().join("fake-git");
        std::fs::write(&stub, format!("#!/bin/sh\ntouch '{}'\nexit 1\n", ran.display())).unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let opts = SyncOpts { git_program: Some(stub), per_marketplace: WIDE, ..Default::default() };
        let args = vec!["enable".to_string(), "team:demo".to_string()];
        let _ = super::run_io(&c, &args, None, Some(toml::Table::new()), &mut Cursor::new(String::new()), &mut vec![], &opts);
        assert!(ran.exists());
    }

    fn stored_entry(paths: &Paths, plugin: &str) -> store::StoredEntry {
        store::read_manifest(&paths.plugin_store).unwrap().unwrap().plugins.into_iter().find(|e| e.plugin == plugin).unwrap()
    }

    /// A code plugin `demo` stored by a full sync.
    fn synced(c: &VerbCtx, with_code: bool) -> String {
        let src = git_market(&c.paths.cache_dir.parent().unwrap().join("origin"), with_code);
        write_cfg(&c.paths, &src, &["demo"]);
        assert_eq!(say(&with(&c.paths, false, false), &["sync"], "").unwrap(), "");
        src
    }

    fn approvals_absent(c: &VerbCtx) -> bool {
        !c.paths.approvals_file.exists()
    }

    /// Calls `on_read` once, before the first byte is read.
    struct HookedInput {
        on_read: Option<Box<dyn FnMut()>>,
        text: Cursor<Vec<u8>>,
    }
    impl HookedInput {
        fn new(on_read: impl FnMut() + 'static, text: &str) -> Self {
            HookedInput { on_read: Some(Box::new(on_read)), text: Cursor::new(text.as_bytes().to_vec()) }
        }
        fn hook(&mut self) {
            if let Some(mut f) = self.on_read.take() {
                f();
            }
        }
    }
    impl Read for HookedInput {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.hook();
            self.text.read(b)
        }
    }
    impl BufRead for HookedInput {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            self.hook();
            self.text.fill_buf()
        }
        fn consume(&mut self, n: usize) {
            self.text.consume(n)
        }
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn sync_prints_the_launch_lines_and_failure_details() {
        let (c, t) = ctx(false, false);
        write_cfg(&c.paths, &t.path().join("missing").display().to_string(), &["demo"]);
        let out = say(&c, &["sync"], "").unwrap();
        let mut lines = out.lines();
        assert_eq!(lines.next(), Some("plugins: offline"));
        assert!(lines.next().unwrap().starts_with("  team: "), "{out}");
        let src = git_market(&t.path().join("origin"), false);
        write_cfg(&c.paths, &src, &["demo"]);
        assert_eq!(say(&c, &["sync"], "").unwrap(), "");
        std::fs::write(&c.paths.config_file, "").unwrap();
        assert_eq!(say(&c, &["sync"], "").unwrap(), "");
    }

    #[test]
    fn slash_sync_replies_with_the_shell_command() {
        let (c, t) = ctx(true, false);
        write_cfg(&c.paths, &git_market(&t.path().join("origin"), false), &["demo"]);
        assert_eq!(say(&c, &["sync"], "").unwrap(), "run in your shell: zygo plugins sync");
        assert!(!c.paths.marketplaces_dir.exists());
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn enable_syncs_shows_code_and_asks() {
        let (c, t) = ctx(false, false);
        write_cfg(&c.paths, &git_market(&t.path().join("origin"), true), &[]);
        let (out, shown) = prompted(&c, &["enable", "team:demo"], None, &mut Cursor::new("y\n"));
        let out = out.unwrap();
        assert!(std::fs::read_to_string(&c.paths.config_file).unwrap().contains("enable = [\"team:demo\"]"));
        let digest = stored_entry(&c.paths, "demo").digest.unwrap();
        assert!(shown.contains("code file scripts/run.sh") && shown.ends_with("approve team:demo? [y/N] "), "{shown}");
        assert!(out.ends_with(&format!("approved team:demo {digest}")), "{out}");
        assert!(is_approved_in(&c.paths.approvals_file, "team", "demo", &digest));
        let (c, t) = ctx(false, false);
        write_cfg(&c.paths, &git_market(&t.path().join("origin"), true), &[]);
        let out = say(&c, &["enable", "team:demo"], "n\n").unwrap();
        assert!(out.ends_with("not approved; run zygo plugins approve team:demo"), "{out}");
        assert!(approvals_absent(&c));
        let (c, t) = ctx(false, false);
        write_cfg(&c.paths, &git_market(&t.path().join("origin"), true), &[]);
        let (out, shown) = prompted(&c, &["enable", "team:demo", "--yes"], None, &mut Cursor::new(""));
        let out = out.unwrap();
        assert!(out.ends_with(&format!("approved team:demo {}", stored_entry(&c.paths, "demo").digest.unwrap())), "{out}");
        assert!(out.contains("code file scripts/run.sh") && !out.contains("[y/N]") && shown.is_empty(), "{out}");
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn enable_keeps_the_other_stored_plugins() {
        let (c, t) = ctx(false, false);
        let origin = t.path().join("origin");
        let src = git_market_with(&origin, &["demo", "other", "third"], false);
        let a = git(&origin, &["rev-parse", "HEAD"]);
        write_cfg(&c.paths, &src, &["demo", "other"]);
        assert_eq!(say(&c, &["sync"], "").unwrap(), "");
        let before = store::read_manifest(&c.paths.plugin_store).unwrap().unwrap();
        // Upstream moves on (other removed, tag moved); the pin stays A.
        std::fs::remove_dir_all(origin.join("plugins/other")).unwrap();
        commit_market(&origin, &["demo", "third"], false, "Say B.");
        let out = say(&c, &["enable", "team:third"], "").unwrap();
        assert!(out.contains("team:third has no code; nothing to approve"), "{out}");
        let after = store::read_manifest(&c.paths.plugin_store).unwrap().unwrap();
        for p in ["demo", "other"] {
            assert_eq!(after.plugins.iter().find(|e| e.plugin == p), before.plugins.iter().find(|e| e.plugin == p));
        }
        assert!(after.plugins.iter().any(|e| e.plugin == "third"));
        assert_eq!(after.marketplaces["team"].commit, a);
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn enable_of_a_plugin_without_code_needs_no_approval() {
        let (c, t) = ctx(false, false);
        write_cfg(&c.paths, &git_market(&t.path().join("origin"), false), &[]);
        assert_eq!(say(&c, &["enable", "team:demo"], "").unwrap(), "enabled team:demo\nteam:demo has no code; nothing to approve");
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn slash_enable_and_disable_reply_applies_at_next_launch() {
        let (c, t) = ctx(true, false);
        write_cfg(&c.paths, &git_market(&t.path().join("origin"), true), &[]);
        assert_eq!(say(&c, &["enable", "team:demo"], "").unwrap(), "run in your shell: zygo plugins enable team:demo");
        assert!(!std::fs::read_to_string(&c.paths.config_file).unwrap().contains("enable"));
        assert!(!c.paths.plugin_store.exists());
        say(&with(&c.paths, false, false), &["enable", "team:demo"], "n\n").unwrap();
        let out = say(&c, &["enable", "team:demo"], "").unwrap();
        assert!(out.contains("code file scripts/run.sh"), "{out}");
        assert!(out.ends_with("run: zygo plugins approve team:demo\napplies at next launch"), "{out}");
        assert!(approvals_absent(&c));
        assert_eq!(say(&c, &["disable", "team:demo"], "").unwrap(), "disabled team:demo\napplies at next launch");
        let cli = with(&c.paths, false, false);
        assert_eq!(say(&cli, &["disable", "team:demo"], "").unwrap(), "disabled team:demo");
        assert!(!say(&cli, &["enable", "team:demo"], "n\n").unwrap().contains("applies at next launch"));
    }

    #[test]
    fn disable_of_a_required_plugin_is_refused() {
        let (c, t) = ctx(false, false);
        let src = git_market(&t.path().join("origin"), false);
        let team = format!("[[marketplace]]\nname = \"team\"\nsource = {}\nref = \"v1.0.0\"\nrequired = [\"demo\"]\n", toml::Value::String(src));
        std::fs::write(&c.paths.config_file, "# mine\n").unwrap();
        let err = run(&c, &["disable", "team:demo"], Some(&team), &mut Cursor::new(String::new())).unwrap_err();
        assert_eq!(err.to_string(), "refused: team:demo is required by the team config");
        assert_eq!(std::fs::read_to_string(&c.paths.config_file).unwrap(), "# mine\n");
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn approve_shows_the_items_the_digest_covers_and_checks_the_fresh_digest() {
        let (c, _t) = ctx(false, false);
        synced(&c, true);
        let e = stored_entry(&c.paths, "demo");
        let dir = store::entry_dir(&c.paths.plugin_store, &e);
        let rendered = zygo_plugins::check::check_dir(&dir).render();
        let (out, shown) = prompted(&c, &["approve", "team:demo"], None, &mut Cursor::new("y\n"));
        let out = out.unwrap();
        // Round 2 item 10: the listing and the question are written once, to the prompt stream only.
        assert_eq!(shown, format!("{}\napprove team:demo? [y/N] ", rendered.trim_end()));
        assert_eq!(out, format!("approved team:demo {}", e.digest.clone().unwrap()));
        let (c, _t) = ctx(false, false);
        synced(&c, true);
        let e = stored_entry(&c.paths, "demo");
        let script = store::entry_dir(&c.paths.plugin_store, &e).join("scripts/run.sh");
        std::fs::write(&script, "echo hi\nx").unwrap();
        let err = say(&c, &["approve", "team:demo"], "y\n").unwrap_err().to_string();
        assert!(err.contains("store copy differs from its manifest; run zygo plugins sync"), "{err}");
        assert!(approvals_absent(&c));
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn approval_is_refused_inside_an_agent_session() {
        let (c, _t) = ctx(false, true);
        synced(&c, true);
        assert_eq!(say(&c, &["approve", "team:demo"], "y\n").unwrap_err().to_string(), REFUSED);
        assert_eq!(say(&c, &["approve", "team:demo", "--yes"], "").unwrap_err().to_string(), REFUSED);
        assert!(approvals_absent(&c));
        let (c, t) = ctx(false, true);
        write_cfg(&c.paths, &git_market(&t.path().join("origin"), true), &[]);
        assert_eq!(say(&c, &["enable", "team:demo", "--yes"], "").unwrap_err().to_string(), REFUSED);
        assert!(std::fs::read_to_string(&c.paths.config_file).unwrap().contains("enable = [\"team:demo\"]"));
        assert!(stored_entry(&c.paths, "demo").digest.is_some());
        assert!(approvals_absent(&c));
        let cli = with(&c.paths, false, false);
        assert!(say(&cli, &["approve", "team:demo", "--yes"], "").unwrap().contains("approved team:demo "));
        assert!(!approvals_absent(&c));
        let (c, _t) = ctx(false, false);
        synced(&c, true);
        assert!(say(&c, &["approve", "team:demo"], "y\n").unwrap().contains("approved team:demo "));
    }

    #[test]
    #[ignore = "timing: 5 s store lock wait contended by forked git children; git sync inside the 20 s TOTAL bound"]
    fn approval_prompt_holds_no_lock_and_rechecks_the_digest() {
        let (c, _t) = ctx(false, false);
        synced(&c, true);
        // A 5 s wait, as the product uses: a git child forked by a parallel test briefly holds a copy of the lock fd.
        let free = Rc::new(Cell::new(false));
        let (f, root) = (free.clone(), c.paths.plugin_store.clone());
        let mut input = HookedInput::new(
            move || f.set(store::lock_until(&root, true, Instant::now() + std::time::Duration::from_secs(5)).unwrap().is_some()),
            "y\n",
        );
        let out = run(&c, &["approve", "team:demo"], None, &mut input).unwrap();
        assert!(free.get(), "a store lock was held while waiting");
        assert!(out.contains("approved team:demo "), "{out}");
        let (c, _t) = ctx(false, false);
        synced(&c, true);
        let script = store::entry_dir(&c.paths.plugin_store, &stored_entry(&c.paths, "demo")).join("scripts/run.sh");
        let mut input = HookedInput::new(move || std::fs::write(&script, "echo hi\nx").unwrap(), "y\n");
        let err = run(&c, &["approve", "team:demo"], None, &mut input).unwrap_err().to_string();
        assert!(err.contains("store changed while waiting; run zygo plugins approve team:demo again"), "{err}");
        assert!(approvals_absent(&c));
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn slash_approve_lists_code_and_approves_nothing() {
        let (c, _t) = ctx(true, false);
        synced(&c, true);
        let out = say(&c, &["approve", "team:demo"], "y\n").unwrap();
        assert!(out.contains("code file scripts/run.sh") && out.ends_with("run: zygo plugins approve team:demo"), "{out}");
        assert!(approvals_absent(&c));
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn approve_of_a_plugin_without_code_or_not_in_the_store() {
        let (c, _t) = ctx(false, false);
        synced(&c, false);
        assert_eq!(say(&c, &["approve", "team:demo"], "").unwrap(), "team:demo has no code; nothing to approve");
        assert_eq!(say(&c, &["approve", "team:ghost"], "").unwrap_err().to_string(), "team:ghost is not in the store; run zygo plugins sync");
        assert_eq!(say(&c, &["approve", "nope:demo"], "").unwrap_err().to_string(), "marketplace nope is not configured");
        let (c, _t) = ctx(false, false);
        synced(&c, true);
        say(&c, &["approve", "team:demo", "--yes"], "").unwrap();
        assert_eq!(say(&c, &["approve", "team:demo"], "").unwrap(), "team:demo code already approved");
    }

    /// M33: a team pre-approval counts only for the stored digest.
    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn team_pre_approval_counts_only_for_the_same_digest() {
        let (c, t) = ctx(false, false);
        let src = git_market(&t.path().join("origin"), true);
        let team = |digest: &str| format!("{}approvals = [{{ plugin = \"demo\", digest = \"{digest}\" }}]\n", mp(&src, &["demo"]));
        let other = team(&"a".repeat(64));
        assert_eq!(run(&c, &["sync"], Some(&other), &mut Cursor::new("")).unwrap(), "");
        let digest = stored_entry(&c.paths, "demo").digest.unwrap();
        assert_ne!(digest, "a".repeat(64));
        assert_eq!(run(&c, &["approve", "team:demo"], Some(&team(&digest)), &mut Cursor::new("")).unwrap(), "team:demo code already approved");
        let out = run(&c, &["approve", "team:demo"], Some(&other), &mut Cursor::new("n\n")).unwrap();
        assert_eq!(out, "not approved; run zygo plugins approve team:demo");
    }

    /// M34: a manifest entry changed while the prompt waits refuses the approval, even when the old copy still checks.
    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn approval_refuses_a_manifest_entry_changed_during_the_prompt() {
        let (c, _t) = ctx(false, false);
        synced(&c, true);
        let root = c.paths.plugin_store.clone();
        let mut input = HookedInput::new(
            move || {
                let mut m = store::read_manifest(&root).unwrap().unwrap();
                m.plugins[0].commit = "0".repeat(40);
                store::write_manifest(&root, &m).unwrap();
            },
            "y\n",
        );
        let err = run(&c, &["approve", "team:demo"], None, &mut input).unwrap_err().to_string();
        assert!(err.contains("store changed while waiting; run zygo plugins approve team:demo again"), "{err}");
        assert!(approvals_absent(&c));
    }

    #[test]
    fn confirm_accepts_only_y_and_yes() {
        for (text, want) in [("y\n", true), ("YES\n", true), (" yes \n", true), ("n\n", false), ("", false), ("\n", false), ("yep\n", false)] {
            assert_eq!(super::confirm(&mut Cursor::new(text.to_string())), want, "{text:?}");
        }
    }

    #[test]
    fn usage_errors() {
        let (c, _t) = ctx(false, false);
        for args in [&["frobnicate"][..], &["enable"], &["approve", "a", "b"], &["enable", "nocolon"]] {
            let e = say(&c, args, "").unwrap_err();
            assert!(e.downcast_ref::<super::super::UsageError>().is_some(), "{args:?}");
            assert_eq!(e.to_string(), USAGE);
        }
    }

    const DEMO_ROW: &str = "team:demo 1.0.0 (default) skills: hello · styles: - · mcp: - · code: none · missing: -";

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn list_prints_the_lines_or_no_plugins() {
        let (c, _t) = ctx(false, false);
        std::fs::write(&c.paths.config_file, "").unwrap();
        assert_eq!(say(&c, &["list"], "").unwrap(), "no plugins");
        assert_eq!(say(&c, &[], "").unwrap(), "no plugins");
        synced(&c, false);
        assert_eq!(say(&c, &["list"], "").unwrap(), DEMO_ROW);
        assert_eq!(say(&c, &[], "").unwrap(), DEMO_ROW);
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn slash_list_is_allowed() {
        let (c, _t) = ctx(true, false);
        synced(&c, false);
        assert_eq!(say(&c, &["list"], "").unwrap(), DEMO_ROW);
        assert_eq!(say(&c, &[], "").unwrap(), DEMO_ROW);
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn sync_prints_the_delivery_details_after_the_failures() {
        let (c, t) = ctx(false, false);
        let root = t.path();
        let a = git_market(&root.join("origin-a"), false);
        let b = git_market(&root.join("origin-b"), false);
        let block = |name: &str, src: &str| mp(src, &["demo"]).replace("name = \"team\"", &format!("name = \"{name}\""));
        let gone = root.join("gone").display().to_string();
        std::fs::write(&c.paths.config_file, block("m1", &a) + &block("m2", &b) + &block("m3", &gone)).unwrap();
        let out = say(&c, &["sync"], "").unwrap();
        let lines: Vec<&str> = out.lines().collect();
        let detail = "  plugin m2:demo: name already delivered from m1";
        assert_eq!(lines.last(), Some(&detail), "{out}");
        let failure = lines.iter().position(|l| l.starts_with("  m3: ")).expect(&out);
        assert!(failure < lines.len() - 1, "{out}");
    }

    // ---- N72: printed plugin and marketplace text is escaped ----

    const FORGED_MP: &str = "[[marketplace]]\nname = \"x\\u001b[2K\\n  forged: line\"\nsource = \"/nonexistent\"\nref = \"v1.0.0\"\n";

    #[test]
    fn sync_failure_scope_is_escaped() {
        let (c, _t) = ctx(false, false);
        std::fs::write(&c.paths.config_file, FORGED_MP).unwrap();
        let out = say(&c, &["sync"], "").unwrap();
        assert!(out.contains("  x\\u{1b}[2K\\n  forged: line: unsafe marketplace name"), "{out}");
        assert!(!out.contains('\u{1b}') && !out.lines().any(|l| l.starts_with("  forged")), "{out}");
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn sync_failure_reason_is_escaped() {
        let (c, t) = ctx(false, false);
        let origin = t.path().join("origin");
        let src = git_market(&origin, false);
        write(&origin, "plugins/demo/skills/x\u{1b}[2K\n  forged/SKILL.md", "---\nname: hello\ndescription: Says hello\n---\n");
        git(&origin, &["add", "-A"]);
        git(&origin, &["commit", "-q", "-m", "forged"]);
        git(&origin, &["tag", "-f", "v1.0.0"]);
        write_cfg(&c.paths, &src, &["demo"]);
        let out = say(&c, &["sync"], "").unwrap();
        assert!(out.contains("  team:demo: check failed: bad-name skills/x\\u{1b}[2K\\n  forged/SKILL.md"), "{out}");
        assert!(!out.contains('\u{1b}') && !out.lines().any(|l| l.starts_with("  forged")), "{out}");
    }

    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn enable_shows_the_check_failure_reason() {
        let (c, t) = ctx(false, false);
        let origin = t.path().join("origin");
        let src = git_market(&origin, false);
        write(&origin, "plugins/demo/skills/Bad_Name/SKILL.md", "---\nname: Bad_Name\ndescription: Says hello\n---\n");
        git(&origin, &["add", "-A"]);
        git(&origin, &["commit", "-q", "-m", "bad"]);
        git(&origin, &["tag", "-f", "v1.0.0"]);
        write_cfg(&c.paths, &src, &[]);
        let e = say(&c, &["enable", "team:demo"], "").unwrap_err().to_string();
        assert!(e.starts_with("enabled team:demo\n"), "{e}");
        assert!(e.ends_with("\n  team:demo: check failed: bad-name skills/Bad_Name/SKILL.md (skill name \"Bad_Name\")\nteam:demo is not in the store; run zygo plugins sync"), "{e}");
    }

    /// M1: a git failure while the stored copy is kept; `approval` succeeds, so the failure lines go out through `out`.
    #[cfg(unix)]
    #[test]
    #[ignore = "timing: git sync inside the 20 s plugins TOTAL bound"]
    fn enable_escapes_a_git_failure_it_prints() {
        use std::os::unix::fs::PermissionsExt;
        let (c, t) = ctx(false, false);
        synced(&c, false);
        let stub = t.path().join("forging-git");
        std::fs::write(
            &stub,
            format!(
            "#!/bin/sh\ncase \" $* \" in *\" clone \"*|*\" fetch \"*) printf 'fatal: x\\033[2K forged\\n' >&2; exit 128;; esac\nexec '{}' \"$@\"\n",
            which::which("git").unwrap().display()),
        )
        .unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let opts = SyncOpts { git_program: Some(stub), per_marketplace: WIDE, ..Default::default() };
        let args = vec!["enable".to_string(), "team:demo".to_string()];
        let out = super::run_io(&c, &args, None, Some(toml::Table::new()), &mut Cursor::new(String::new()), &mut vec![], &opts).unwrap();
        assert!(out.contains("  team: git failed: fatal: x\\u{1b}[2K forged"), "{out}");
        assert!(out.ends_with("team:demo has no code; nothing to approve") && !out.contains('\u{1b}'), "{out}");
    }

    // ---- PS-4: the source approval at the verb (PS§6.11; items 36 to 40). The store is staged with no git. ----

    const SD: &str = "zygo:structured-dialog";
    const SD_URL: &str = "https://github.com/act101-ai/structured-dialog.git";
    const ACT_BUILTIN: &str = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";

    /// Stages `<mk>:<name>` with one style `style` (a code item), records it with the source `/x/<mk>` and `origin` =
    /// `repo`; gives its digest.
    fn stage_one(paths: &Paths, mk: &str, name: &str, style: &str, repo: Option<&str>) -> String {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), ".claude-plugin/plugin.json", &format!(r#"{{"name":"{name}","version":"1.0.0"}}"#));
        write(t.path(), "output-styles/a.md", style);
        let copied = vec![".claude-plugin/plugin.json".to_string(), "output-styles/a.md".to_string()];
        let deadline = Instant::now() + WIDE;
        let staged = store::stage(&paths.plugin_store, mk, t.path(), &copied, &Default::default(), deadline).unwrap();
        store::swap_in(&paths.plugin_store, &staged).unwrap();
        let mut e = staged.entry;
        e.origin = repo.map(|r| store::Origin { repo: r.into(), path: None, git_ref: None, sha: None, commit: "a".repeat(40) });
        if e.origin.is_some() {
            // An external copy: its digest is the one of the external check, as `store::inspect` checks it.
            let modes = e.files.keys().map(|k| (k.clone(), "100644".to_string())).collect();
            let dir = store::entry_dir(&paths.plugin_store, &e);
            e.digest = zygo_plugins::check::check_external(&dir, deadline, Some(modes)).digest;
        }
        let mut m = store::read_manifest(&paths.plugin_store).unwrap().unwrap_or_default();
        m.marketplaces.insert(mk.into(), store::PinEntry { source: format!("/x/{mk}"), ..Default::default() });
        m.plugins.retain(|x| !(x.marketplace == e.marketplace && x.plugin == e.plugin));
        m.plugins.push(e.clone());
        store::write_manifest(&paths.plugin_store, &m).unwrap();
        e.digest.unwrap()
    }

    /// The default fixture in `c.paths`: `zygo:structured-dialog` with `origin`; gives the digest.
    fn default_stored(c: &VerbCtx, style: &str) -> String {
        stage_one(&c.paths, "zygo", "structured-dialog", style, Some("act101-ai/structured-dialog"))
    }

    fn builtin_act101() -> toml::Table {
        ACT_BUILTIN.parse().unwrap()
    }

    /// `run_term` with the built-in `builtin`, the user config `user` and the terminal state `tty`; the result and the
    /// prompt text.
    fn term_with(
        c: &VerbCtx,
        args: &[&str],
        input: &str,
        tty: bool,
        user: &str,
        builtin: toml::Table,
        team: Option<&str>,
    ) -> (anyhow::Result<String>, String) {
        std::fs::create_dir_all(c.paths.config_file.parent().unwrap()).unwrap();
        std::fs::write(&c.paths.config_file, user).unwrap();
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let mut prompt = vec![];
        let opts = SyncOpts { per_marketplace: WIDE, ..Default::default() };
        let r =
            super::run_term(c, &args, team.map(|t| t.parse().unwrap()), Some(builtin), &mut Cursor::new(input.to_string()), &mut prompt, &opts, tty);
        (r, String::from_utf8(prompt).unwrap())
    }

    /// `term_with` over the default fixture's built-in layer and an empty user config.
    fn term(c: &VerbCtx, args: &[&str], input: &str, tty: bool) -> (anyhow::Result<String>, String) {
        term_with(c, args, input, tty, "", builtin_act101(), None)
    }

    fn rows(c: &VerbCtx) -> Vec<toml::Table> {
        let t: toml::Table = std::fs::read_to_string(&c.paths.approvals_file).unwrap().parse().unwrap();
        t["approval"].as_array().unwrap().iter().map(|r| r.as_table().unwrap().clone()).collect()
    }

    /// E6: the prompt holds each line of `approval_text` of the stored copy, then the question.
    #[test]
    fn approval_prompt_holds_each_line_of_approval_text() {
        let (c, _t) = ctx(false, false);
        default_stored(&c, "A.\n");
        let id = PluginId { marketplace: "zygo".into(), plugin: "structured-dialog".into() };
        let entry = stored_entry(&c.paths, "structured-dialog");
        let expected = approval_text(&store::inspect(&c.paths.plugin_store, &entry).unwrap());
        assert!(expected.lines().count() > 1, "{expected}");
        let (out, shown) = term(&c, &["approve", SD], "n\n", false);
        assert_eq!(out.unwrap(), "not approved; run zygo plugins approve zygo:structured-dialog");
        assert_eq!(shown, format!("{expected}\napprove {id}? [y/N] "));
        for line in expected.lines() {
            assert!(shown.lines().any(|l| l == line), "{line}\n{shown}");
        }
    }

    /// A4: a stop recorded after the answer `y` and before the write gives `Declined` and writes no row; a stop that
    /// comes with the answer does the same. The stop test is read twice: with the answer, and after the store lock.
    #[test]
    fn approve_stop_after_the_answer_writes_no_row() {
        for (tty, stops_at) in [(true, 2), (false, 2), (true, 1)] {
            let (c, _t) = ctx(false, false);
            default_stored(&c, "A.\n");
            std::fs::create_dir_all(c.paths.config_file.parent().unwrap()).unwrap();
            std::fs::write(&c.paths.config_file, "").unwrap();
            let cfg = load_with_builtin(&LoadContext { paths: c.paths.clone(), repo: None, team: None }, builtin_act101()).unwrap();
            let id = PluginId { marketplace: "zygo".into(), plugin: "structured-dialog".into() };
            let calls = Cell::new(0);
            let stop = || {
                calls.set(calls.get() + 1);
                calls.get() >= stops_at
            };
            let asked = approve_one(&c, &selection(&cfg, None), &id, false, tty, &mut Cursor::new("y\n"), &mut std::io::sink(), &stop).unwrap();
            assert!(matches!(asked, Asked::Declined), "tty {tty} stop at {stops_at}");
            assert!(!c.paths.approvals_file.exists(), "tty {tty} stop at {stops_at}");
        }
    }

    #[test] // item 36: a terminal answer `y` writes the source row and keeps each earlier byte
    fn source_approval_terminal_yes_writes_the_source_row() {
        let (c, _t) = ctx(false, false);
        let d1 = default_stored(&c, "A.\n");
        let before = format!("# mine\n[[approval]]\nmarketplace = \"mk\"\nplugin = \"p\"\ndigest = \"{}\"\n", "cd".repeat(32));
        std::fs::create_dir_all(c.paths.approvals_file.parent().unwrap()).unwrap();
        std::fs::write(&c.paths.approvals_file, &before).unwrap();
        let (out, shown) = term(&c, &["approve", SD], "y\n", true);
        let out = out.unwrap();
        let q = format!("approve {SD} and its later versions from {SD_URL}? [y/N] ");
        assert_eq!(shown.matches(&q).count(), 1, "{shown}");
        assert!(shown.ends_with(&q) && shown.contains("output-styles/a.md"), "{shown}");
        assert!(out.ends_with(&format!("approved {SD} {d1} (and its later versions from {SD_URL})")), "{out}");
        assert!(std::fs::read_to_string(&c.paths.approvals_file).unwrap().starts_with(&before));
        let r = rows(&c);
        assert_eq!(r.len(), 2);
        assert_eq!(r[1]["digest"].as_str(), Some(d1.as_str()));
        assert_eq!(r[1]["source"].as_str(), Some(SD_URL));
    }

    #[test] // item 38: another repository asks again with its URL and adds a second row
    fn source_approval_another_repository_terminal_yes_adds_a_second_row() {
        let (c, _t) = ctx(false, false);
        default_stored(&c, "A.\n");
        term(&c, &["approve", SD], "y\n", true).0.unwrap();
        let first = std::fs::read(&c.paths.approvals_file).unwrap();
        stage_one(&c.paths, "zygo", "structured-dialog", "B.\n", Some("other/structured-dialog"));
        let other = "https://github.com/other/structured-dialog.git";
        let (out, shown) = term(&c, &["approve", SD], "y\n", true);
        assert!(shown.ends_with(&format!("approve {SD} and its later versions from {other}? [y/N] ")), "{shown}");
        assert!(out.unwrap().ends_with(&format!("(and its later versions from {other})")));
        assert!(std::fs::read(&c.paths.approvals_file).unwrap().starts_with(&first));
        let r = rows(&c);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0]["source"].as_str(), Some(SD_URL));
        assert_eq!(r[1]["source"].as_str(), Some(other));
    }

    #[test] // item 39: each other plugin gets a version approval at a terminal
    fn source_approval_other_plugins_terminal_yes_writes_a_version_row() {
        let team_ext = "[[marketplace]]\nname = \"team\"\nsource = \"/x/team\"\nref = \"v1\"\ndefault_on = [\"ext\"]\n";
        let user_act = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"structured-dialog\"]\n";
        // (case, user, team, plugin, origin)
        let cases = [
            ("i: external", team_ext, None, "team:ext", "o/ext"),
            ("ii: team default", "", Some(team_ext), "team:ext", "o/ext"),
            ("iii: user-layer zygo", user_act, None, SD, "act101-ai/structured-dialog"),
        ];
        for (case, user, team, id, repo) in cases {
            let (c, _t) = ctx(false, false);
            let (mk, name) = id.split_once(':').unwrap();
            stage_one(&c.paths, mk, name, "A.\n", Some(repo));
            let (out, shown) = term_with(&c, &["approve", id], "y\n", true, user, toml::Table::new(), team);
            assert!(out.unwrap().contains(&format!("approved {id} ")), "{case}");
            assert!(shown.ends_with(&format!("approve {id}? [y/N] ")), "{case}: {shown}");
            let r = rows(&c);
            assert_eq!(r.len(), 1, "{case}");
            assert!(r[0].get("source").is_none(), "{case}: {r:?}");
        }
    }

    #[test] // item 40, focus 131: only a person at a terminal writes a source row
    fn source_approval_only_a_person_at_a_terminal() {
        let cases: [(&str, &[&str], &str, bool); 3] = [
            ("approve --yes", &["approve", SD, "--yes"], "", true),
            ("enable --yes", &["enable", SD, "--yes"], "", true),
            ("no terminal", &["approve", SD], "y\n", false),
        ];
        for (case, args, input, tty) in cases {
            let (c, _t) = ctx(false, false);
            default_stored(&c, "A.\n");
            let (out, _) = term(&c, args, input, tty);
            assert!(out.unwrap().contains(&format!("approved {SD} ")), "{case}");
            let r = rows(&c);
            assert_eq!(r.len(), 1, "{case}");
            assert!(r[0].get("source").is_none(), "{case}: {r:?}");
            default_stored(&c, "B.\n");
            let cfg = load_with_builtin(&LoadContext { paths: c.paths.clone(), repo: None, team: None }, builtin_act101()).unwrap();
            let e = stored_entry(&c.paths, "structured-dialog");
            assert_eq!(approval_of(&c.paths, &selection(&cfg, None), &e), Approval::Needed, "{case}");
        }
        // The public path of the tests (`run_with`): no terminal.
        let (c, _t) = ctx(false, false);
        default_stored(&c, "A.\n");
        std::fs::write(&c.paths.config_file, "").unwrap();
        let args = vec!["approve".to_string(), SD.to_string()];
        super::run_with(&c, &args, None, Some(builtin_act101()), &mut Cursor::new("y\n".to_string())).unwrap();
        assert!(rows(&c)[0].get("source").is_none());
    }

    #[test] // item 37: a later version from the same source is approved: the verb, `list` and `zygo doctor`
    fn source_approval_covered_plugin_is_already_approved() {
        use super::super::doctor::{report, Env, Probe};
        use zygo_config::keys::MemStore;
        use zygo_workspace::mux::MuxError;
        let (c, _t) = ctx(false, false);
        default_stored(&c, "A.\n");
        term(&c, &["approve", SD], "y\n", true).0.unwrap();
        default_stored(&c, "B.\n");
        let before = std::fs::read(&c.paths.approvals_file).unwrap();
        let (out, shown) = term(&c, &["approve", SD], "y\n", true);
        assert_eq!(out.unwrap(), format!("{SD} code already approved"));
        assert!(shown.is_empty(), "{shown}");
        assert_eq!(std::fs::read(&c.paths.approvals_file).unwrap(), before);
        let rows = term(&c, &["list"], "", true).0.unwrap();
        let row = rows.lines().find(|l| l.starts_with(&format!("{SD} "))).unwrap_or_else(|| panic!("{rows}"));
        assert!(row.contains(" · code: approved (source) · "), "{row}");
        let merged = load_with_builtin(&LoadContext { paths: c.paths.clone(), repo: None, team: None }, builtin_act101()).unwrap();
        let no_env = |_: &str| None;
        let never = |_: &str| Probe::NotFound;
        let env = Env {
            paths: &c.paths,
            repo: None,
            search_path: None,
            claude_config_dir: None,
            secrets: &MemStore::new(),
            env: &no_env,
            probe: &never,
            server: None,
            tmux: Err(MuxError::TimedOut),
            tty: false,
        };
        let lines = report(&env, &merged);
        let want = format!("plugin {SD}: each version from {SD_URL} is approved");
        assert_eq!(lines.iter().filter(|l| **l == want).count(), 1, "{lines:?}");
    }

    /// A reader of the answer whose one line source records the stop (after the first stop check of the reader), then
    /// blocks until the test drops the sender of `hold` (3 s at most), then gives `y`.
    fn stopping_reader(flag: &Arc<AtomicBool>, hold: mpsc::Receiver<()>) -> StopAwareStdin {
        let (f, s) = (flag.clone(), flag.clone());
        let mut hold = Some(hold);
        let lines = move || -> LineSource {
            let (f, hold) = (f.clone(), hold.take().expect("one line"));
            Box::new(move || {
                f.store(true, Ordering::SeqCst);
                let _ = hold.recv_timeout(Duration::from_secs(3));
                Ok("y\n".to_string())
            })
        };
        StopAwareStdin::new(Box::new(lines), Box::new(move || s.load(Ordering::SeqCst)))
    }

    #[test] // review M1, PS§10 item 7: a stop recorded while the answer is read ends the read; no line, no row
    fn launch_approval_stop_during_the_read_gives_the_end_of_the_input() {
        let flag = Arc::new(AtomicBool::new(false));
        let (keep, hold) = mpsc::channel::<()>();
        let mut out = [0u8; 8];
        assert_eq!(stopping_reader(&flag, hold).read(&mut out).unwrap(), 0);
        assert!(flag.load(Ordering::SeqCst));

        let (c, _t) = ctx(false, false);
        default_stored(&c, "A.\n");
        std::fs::create_dir_all(c.paths.config_file.parent().unwrap()).unwrap();
        std::fs::write(&c.paths.config_file, "").unwrap();
        let cfg = load_with_builtin(&LoadContext { paths: c.paths.clone(), repo: None, team: None }, builtin_act101()).unwrap();
        let flag2 = Arc::new(AtomicBool::new(false));
        let (keep2, hold2) = mpsc::channel::<()>();
        let s = flag2.clone();
        let io = AnswerIo {
            input: Box::new(std::io::BufReader::new(stopping_reader(&flag2, hold2))),
            prompt: Box::new(std::io::sink()),
            stop: Box::new(move || s.load(Ordering::SeqCst)),
        };
        let ask = super::super::client::launch_callback(c.paths.clone(), io);
        let id = PluginId { marketplace: "zygo".into(), plugin: "structured-dialog".into() };
        let lines = ask(&[id], &selection(&cfg, None));
        assert!(lines.is_empty(), "{lines:?}");
        assert!(flag2.load(Ordering::SeqCst), "the answer was read");
        assert!(!c.paths.approvals_file.exists());
        drop((keep, keep2));
    }
}
