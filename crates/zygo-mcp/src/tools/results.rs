use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::{json, Value};
use zygo_config::RedactionConfig;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_redact::learn::{compile_for_repo, default_redaction_config, now_unix_secs, FrictionEvent, FrictionKind, LearnStore};
use zygo_redact::DeadlinePolicy;
use zygo_results::{is_id, Store, Stored};
use zygo_usage::ReadbackRow;

use crate::tool::{McpCtx, Tool, ToolDef, ToolError};

#[derive(Clone)]
struct LearnTarget {
    session_dir: SessionDir,
    learn_dir: PathBuf,
    redaction: Option<RedactionConfig>,
}

/// Writes one read-back row for each successful result reply (O§6.4). The store opens at the first read-back and is
/// kept; a failed open or insert drops it, so the next read-back opens again. A store error never changes the reply.
pub struct Readbacks {
    usage_db: PathBuf,
    read_in: String,
    bound: Duration,
    store: Mutex<Option<zygo_usage::Store>>,
    learn: Option<LearnTarget>,
}

impl Readbacks {
    pub fn new(usage_db: PathBuf, read_in: String, bound: Duration) -> Readbacks {
        Readbacks { usage_db, read_in, bound, store: Mutex::new(None), learn: None }
    }

    /// Enables live `shaper_readback` capture into `learn_dir` when `learn.capture` is active on `session_dir` (D5, D12).
    pub fn with_learn(mut self, session_dir: SessionDir, learn_dir: PathBuf) -> Self {
        self.learn = Some(LearnTarget { session_dir, learn_dir, redaction: None });
        self
    }

    /// Sets the `RedactionConfig` used for secret redaction during `shaper_readback` capture.
    pub fn with_redaction(mut self, redaction: RedactionConfig) -> Self {
        if let Some(learn) = &mut self.learn {
            learn.redaction = Some(redaction);
        }
        self
    }

    fn record(&self, stored: &Stored, tool: &str, reply: &str, pattern: Option<&str>, range_kind: Option<&str>) {
        let mut kept = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let row = ReadbackRow {
            ts: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0),
            session: stored.session.clone().unwrap_or_else(|| self.read_in.clone()),
            read_in: self.read_in.clone(),
            result_id: stored.id.clone(),
            tool: tool.into(),
            bytes: reply.len() as u64,
        };
        let done = match kept.take() {
            Some(s) => Ok(s),
            None => zygo_usage::Store::open_bounded(&self.usage_db, self.bound),
        }
        .and_then(|s| s.insert_readback(&row).map(|()| s));
        match done {
            Ok(s) => *kept = Some(s),
            Err(_) => {
                let _ = writeln!(std::io::stderr().lock(), "zygo mcp: usage store unavailable; read-back not recorded");
            }
        }
        drop(kept);
        if let Some(learn) = &self.learn {
            let _ = record_shaper_readback_with(
                &learn.session_dir,
                &learn.learn_dir,
                Some(&self.usage_db),
                self.bound,
                &self.read_in,
                stored,
                tool,
                pattern,
                range_kind,
                learn.redaction.as_ref(),
            );
        }
    }
}

pub fn tools(ctx: &McpCtx) -> Vec<Box<dyn Tool>> {
    let Some(sd) = ctx.session_dir.as_ref() else { return Vec::new() };
    let paths = Paths::from_env();
    let repo_root = SessionView::load(sd).ok().and_then(|v| v.repo_root).filter(|s| !s.is_empty()).map(PathBuf::from);
    let team = zygo_config::read_team(&sd.root).ok().flatten();
    let redaction = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: repo_root, team })
        .map(|m| m.config.redaction)
        .unwrap_or_else(|_| default_redaction_config());
    let rb = Readbacks::new(paths.usage_db.clone(), zygo_work::hooks::session_id(sd), zygo_usage::store::HOOK_DB_BOUND)
        .with_learn(sd.clone(), paths.learn_dir())
        .with_redaction(redaction);
    tools_with(sd.results(), Some(rb))
}

pub fn tools_with(dir: PathBuf, rb: Option<Readbacks>) -> Vec<Box<dyn Tool>> {
    let rb = rb.map(Arc::new);
    vec![
        Box::new(ResultView { dir: dir.clone(), rb: rb.clone() }),
        Box::new(ResultSearch { dir: dir.clone(), rb: rb.clone() }),
        Box::new(ResultTree { dir, rb }),
    ]
}

/// The successful reply `Value`, after its read-back row (when `rb` is set).
fn reply(rb: &Option<Arc<Readbacks>>, stored: &Stored, tool: &str, text: String, pattern: Option<&str>, range_kind: Option<&str>) -> Value {
    if let Some(rb) = rb {
        rb.record(stored, tool, &text, pattern, range_kind);
    }
    Value::String(text)
}

fn classify_range(first: u64, last: u64, total_lines: u64) -> &'static str {
    if first <= 1 {
        "head"
    } else if last >= total_lines {
        "tail"
    } else {
        "middle"
    }
}

fn learn_capture_enabled(sd: &SessionDir) -> bool {
    zygo_work::hooks::learn_capture_enabled(sd)
}

#[derive(Deserialize)]
struct ShapedMeta {
    session: String,
    command: Option<String>,
    shaper: String,
}

fn read_shaped_meta(sd: &SessionDir, result_id: &str, read_in: &str) -> Option<(String, String)> {
    let path = sd.root.join("learn-state").join("shaped").join(format!("{result_id}.json"));
    let meta = fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return None;
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let mut f = opts.open(&path).ok()?;
    if !f.metadata().ok()?.file_type().is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let parsed: ShapedMeta = serde_json::from_slice(&bytes).ok()?;
    if parsed.session != read_in || parsed.shaper == "size" || parsed.shaper.is_empty() {
        return None;
    }
    Some((parsed.command.unwrap_or_else(|| "-".to_string()), parsed.shaper))
}

fn lookup_trim_shaper(usage_db: &Path, bound: Duration, result_id: &str, read_in: &str) -> Option<(String, String)> {
    if !usage_db.exists() {
        return None;
    }
    let conn = Connection::open_with_flags(usage_db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    let _ = conn.busy_timeout(bound);
    let mut stmt = conn.prepare("SELECT session, tool, command, shaper FROM trims WHERE result_id = ?1 ORDER BY rowid ASC LIMIT 1").ok()?;
    let (session, tool, command, shaper): (String, String, Option<String>, Option<String>) =
        stmt.query_row([result_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).ok()?;
    let shaper = shaper.filter(|s| !s.is_empty() && s != "size")?;
    if session != read_in || !tool.eq_ignore_ascii_case("Bash") {
        return None;
    }
    Some((command.unwrap_or_else(|| "-".to_string()), shaper))
}

/// Records a secret-redacted `shaper_readback` event into `learn_dir` when `learn.capture` is active on `sd`
/// and `tool` (`result_view` or `result_search`) reads back a shaped `Bash` result in the same session (D5, D12).
///
/// Fails closed on any secret `block` rule, timeout, or error, and writes nothing when `learn.capture` is inactive.
#[allow(clippy::too_many_arguments)]
pub fn record_shaper_readback(
    sd: &SessionDir,
    learn_dir: &Path,
    usage_db: Option<&Path>,
    read_in: &str,
    stored: &Stored,
    tool: &str,
    pattern: Option<&str>,
    range_kind: Option<&str>,
) -> anyhow::Result<bool> {
    record_shaper_readback_with(sd, learn_dir, usage_db, zygo_usage::store::HOOK_DB_BOUND, read_in, stored, tool, pattern, range_kind, None)
}

#[allow(clippy::too_many_arguments)]
fn record_shaper_readback_with(
    sd: &SessionDir,
    learn_dir: &Path,
    usage_db: Option<&Path>,
    bound: Duration,
    read_in: &str,
    stored: &Stored,
    tool: &str,
    pattern: Option<&str>,
    range_kind: Option<&str>,
    redaction: Option<&RedactionConfig>,
) -> anyhow::Result<bool> {
    if !learn_capture_enabled(sd)
        || !matches!(tool, "result_view" | "result_search")
        || !stored.tool.eq_ignore_ascii_case("Bash")
        || !is_id(&stored.id)
        || stored.session.as_deref() != Some(read_in)
    {
        return Ok(false);
    }
    let Some((command, shaper)) =
        read_shaped_meta(sd, &stored.id, read_in).or_else(|| usage_db.and_then(|db| lookup_trim_shaper(db, bound, &stored.id, read_in)))
    else {
        return Ok(false);
    };
    let repo = SessionView::load(sd).ok().and_then(|v| v.repo_root).filter(|s| !s.is_empty());
    let owned_cfg;
    let cfg = match redaction {
        Some(c) => c,
        None => {
            owned_cfg = default_redaction_config();
            &owned_cfg
        }
    };
    let compiled = compile_for_repo(cfg, repo.as_deref().map(Path::new))?;
    let ev = FrictionEvent {
        ts: now_unix_secs(),
        session: read_in.to_string(),
        repo,
        kind: FrictionKind::ShaperReadback {
            command,
            shaper,
            tool: tool.to_string(),
            pattern: pattern.map(str::to_string),
            range_kind: range_kind.map(str::to_string),
        },
    };
    LearnStore::new(learn_dir).append_redacted(&ev, &compiled, &DeadlinePolicy::default())
}

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

fn load(dir: &Path, args: &Value) -> Result<Stored, ToolError> {
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_id(id))
        .ok_or_else(|| ToolError::InvalidParams("id must be a result id".to_string()))?;
    Store::get(dir, id).map_err(|e| ToolError::Failed(e.to_string()))
}

fn parse_range(s: &str) -> Option<(u64, u64)> {
    let (a, b) = s.split_once('-')?;
    let digits = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
    if !digits(a) || !digits(b) {
        return None;
    }
    Some((a.parse().ok()?, b.parse().ok()?))
}

struct ResultView {
    dir: PathBuf,
    rb: Option<Arc<Readbacks>>,
}

/// The definitions of the row, with no session (FM§6.15). The member kind does not change them.
pub fn defs(_direct: bool) -> Vec<ToolDef> {
    vec![view_def(), search_def(), tree_def()]
}

fn view_def() -> ToolDef {
    ToolDef {
        name: "result_view".to_string(),
        description: "Read lines of a stored tool output. `lines` is a range such as \"61-120\" (at most 400 lines per call; default \"1-400\")."
            .to_string(),
        input_schema: schema(json!({"id": {"type": "string"}, "lines": {"type": "string"}}), &["id"]),
    }
}

fn search_def() -> ToolDef {
    ToolDef {
        name: "result_search".to_string(),
        description: "Search a stored tool output with a Rust regex. Returns at most 50 matches, each with its line number and one line of context."
            .to_string(),
        input_schema: schema(json!({"id": {"type": "string"}, "pattern": {"type": "string"}}), &["id", "pattern"]),
    }
}

fn tree_def() -> ToolDef {
    ToolDef {
        name: "result_tree".to_string(),
        description: "Outline of a stored tool output: JSON keys to depth 3 with array lengths, the files of a diff, the directories of a tree, the headings of text; nothing for a log.".to_string(),
        input_schema: schema(json!({"id": {"type": "string"}}), &["id"]),
    }
}

impl Tool for ResultView {
    fn def(&self) -> ToolDef {
        view_def()
    }
    fn call(&self, args: Value) -> Result<Value, ToolError> {
        let stored = load(&self.dir, &args)?;
        let (first, last) = match args.get("lines") {
            None => (1, zygo_results::store::MAX_RANGE_LINES),
            Some(v) => {
                v.as_str().and_then(parse_range).ok_or_else(|| ToolError::InvalidParams("lines must be a range such as \"61-120\"".to_string()))?
            }
        };
        let text = stored.range(first, last).map_err(ToolError::InvalidParams)?;
        let range_kind = classify_range(first, last, stored.lines);
        Ok(reply(&self.rb, &stored, "result_view", text, None, Some(range_kind)))
    }
}

struct ResultSearch {
    dir: PathBuf,
    rb: Option<Arc<Readbacks>>,
}

impl Tool for ResultSearch {
    fn def(&self) -> ToolDef {
        search_def()
    }
    fn call(&self, args: Value) -> Result<Value, ToolError> {
        let pattern = args.get("pattern").and_then(Value::as_str).ok_or_else(|| ToolError::InvalidParams("pattern must be a string".to_string()))?;
        let stored = load(&self.dir, &args)?;
        let text = stored.search(pattern).map_err(ToolError::InvalidParams)?;
        Ok(reply(&self.rb, &stored, "result_search", text, Some(pattern), None))
    }
}

struct ResultTree {
    dir: PathBuf,
    rb: Option<Arc<Readbacks>>,
}

impl Tool for ResultTree {
    fn def(&self) -> ToolDef {
        tree_def()
    }
    fn call(&self, args: Value) -> Result<Value, ToolError> {
        let stored = load(&self.dir, &args)?;
        let text = zygo_results::kind::tree(&stored).map_err(ToolError::Failed)?;
        Ok(reply(&self.rb, &stored, "result_tree", text, None, None))
    }
}
