use crate::tool::{Tool, ToolDef, ToolError};
use anyhow::Result;
use serde_json::{json, Value};
use std::cell::Cell;
use std::io::{self, BufRead, Read, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Mutex, Once, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zygo_core::module::tool_call_module;
use zygo_core::{session_dir::SessionDir, Agent};
use zygo_usage::ToolCallRow;

const MAX_LINE: u64 = 4 * 1024 * 1024;
const LATEST: &str = "2025-11-25";
const SUPPORTED: [&str; 4] = [LATEST, "2025-06-18", "2025-03-26", "2024-11-05"];

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

thread_local!(static IN_TOOL: Cell<bool> = const { Cell::new(false) });

/// Silences the default panic message for a panic inside a tool call; the server writes its own line.
fn quiet_tool_panics() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let prev = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !IN_TOOL.with(Cell::get) {
                prev(info)
            }
        }));
    });
}

/// One stderr line. A closed or full stderr is ignored: `eprintln!` panics on any write error.
fn note(agent: Agent, msg: &str) {
    let _ = writeln!(io::stderr().lock(), "zygo mcp ({agent}): {msg}");
}

enum Read_ {
    Eof,
    Line,
    TooLong,
}

/// Reads one line of at most MAX_LINE bytes; a longer line is discarded up to its newline.
fn read_line<R: BufRead>(input: &mut R, buf: &mut Vec<u8>) -> io::Result<Read_> {
    buf.clear();
    let n = input.by_ref().take(MAX_LINE + 1).read_until(b'\n', buf)?;
    if n == 0 {
        return Ok(Read_::Eof);
    }
    if buf.last() == Some(&b'\n') || n as u64 <= MAX_LINE {
        return Ok(Read_::Line);
    }
    buf.clear();
    let mut scratch = Vec::new();
    loop {
        scratch.clear();
        let m = input.by_ref().take(MAX_LINE).read_until(b'\n', &mut scratch)?;
        if m == 0 || scratch.last() == Some(&b'\n') {
            return Ok(Read_::TooLong);
        }
    }
}

/// The clock of the `tool_calls` row (HC§6.9, item 26): `wall_s` gives the Unix seconds of the row, `mono_ms` a
/// monotonic time in milliseconds. A test injects both; `zygo mcp` uses [`Clock::real`].
#[derive(Clone, Copy)]
pub struct Clock {
    pub wall_s: fn() -> i64,
    pub mono_ms: fn() -> u64,
}

impl Clock {
    /// `SystemTime` seconds since the Unix epoch (0 before it) and the milliseconds since a process-wide `Instant`.
    pub fn real() -> Clock {
        fn wall() -> i64 {
            SystemTime::now().duration_since(UNIX_EPOCH).map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX)).unwrap_or(0)
        }
        fn mono() -> u64 {
            static START: OnceLock<Instant> = OnceLock::new();
            u64::try_from(START.get_or_init(Instant::now).elapsed().as_millis()).unwrap_or(u64::MAX)
        }
        Clock { wall_s: wall, mono_ms: mono }
    }
}

/// The `tool_calls` writer of one MCP process (HC§6.9, HC§6.12): one row for each `tools/call` of a listed tool that
/// the module registry declares, of a plugin tool that moved out of a module (`PLUGIN_TOOLS`), or of any other plugin
/// tool (its `module` is the plugin label `<marketplace>:<name>`, D10). The row is written after the reply is written and flushed. It holds no argument and
/// no reply (HC-C3). The store opens at the first row and is kept; a failed open or insert drops it with no message
/// (HC§6.9), and the next row opens it again. Each statement waits at most `bound` for a busy database (HC-C6). In
/// serve mode the process writes its local database (HC-C7). No session id writes no row.
pub struct ToolCalls {
    db: PathBuf,
    session: Option<String>,
    bound: Duration,
    clock: Clock,
    store: Mutex<Option<zygo_usage::Store>>,
}

impl ToolCalls {
    /// `session` `Some("")` is no session id.
    pub fn new(db: PathBuf, session: Option<String>, bound: Duration, clock: Clock) -> ToolCalls {
        let session = session.filter(|s| !s.is_empty());
        ToolCalls { db, session, bound, clock, store: Mutex::new(None) }
    }

    /// Writes the row of one call of the listed tool `tool`; nothing when there is no session id, or when the registry
    /// does not declare `tool`, it is not a plugin tool of `PLUGIN_TOOLS` and it has no plugin label `label`. The
    /// registry row wins over the label. A failed open or insert drops the store with no message.
    fn record(&self, tool: &str, label: Option<String>, first_party: Option<String>, ok: bool, latency_ms: i64) {
        let Some(session) = self.session.as_ref() else { return };
        let Some(module) = tool_call_module(tool, label.as_deref(), first_party.as_deref()) else { return };
        let row = ToolCallRow { ts: (self.clock.wall_s)(), session: session.clone(), module, tool: tool.into(), ok, latency_ms };
        let mut kept = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let done = match kept.take() {
            Some(s) => Ok(s),
            None => zygo_usage::Store::open_bounded(&self.db, self.bound),
        }
        .and_then(|s| s.insert_tool_call(&row).map(|()| s));
        if let Ok(s) = done {
            *kept = Some(s);
        }
    }
}

/// [`serve`], and one `tools/call` row in `calls` for each call of a declared tool (HC§6.9). The reply bytes equal
/// the reply bytes of [`serve`].
pub fn serve_recorded<R: BufRead, W: Write>(agent: Agent, tools: &[Box<dyn Tool>], input: R, out: W, calls: &ToolCalls) -> Result<()> {
    serve_with(agent, tools, input, out, Some(calls), None)
}

/// Serve a session-bound AGY process with native request identity checks.
pub fn serve_agy_recorded<R: BufRead, W: Write>(tools: &[Box<dyn Tool>], input: R, out: W, calls: &ToolCalls, session: &SessionDir) -> Result<()> {
    serve_with("agy".parse()?, tools, input, out, Some(calls), Some(session))
}

pub fn serve<R: BufRead, W: Write>(agent: Agent, tools: &[Box<dyn Tool>], input: R, out: W) -> Result<()> {
    serve_with(agent, tools, input, out, None, None)
}

/// One call of the listed tool `defs[tool]`; `ok` is false for `isError` and for an invalid-parameters error.
struct Called {
    tool: usize,
    ok: bool,
}

/// The server loop. With `calls`, it reads the clock around `handle` and writes the row of a called tool after the
/// reply is written and flushed, before the next line is read. A failed reply write writes no row.
fn serve_with<R: BufRead, W: Write>(
    agent: Agent,
    tools: &[Box<dyn Tool>],
    mut input: R,
    mut out: W,
    calls: Option<&ToolCalls>,
    session: Option<&SessionDir>,
) -> Result<()> {
    quiet_tool_panics();
    let defs: Vec<ToolDef> = tools.iter().map(|t| t.def()).collect();
    let mut line = Vec::new();
    loop {
        let (reply, called, latency_ms) = match read_line(&mut input, &mut line)? {
            Read_::Eof => return Ok(()),
            Read_::TooLong => {
                note(agent, "discarded a line over 4 MiB");
                (Some(error(Value::Null, -32700, "Parse error: line over 4 MiB")), None, 0)
            }
            Read_::Line if line.iter().all(u8::is_ascii_whitespace) => continue,
            Read_::Line => {
                let before = calls.map(|c| (c.clock.mono_ms)());
                let (reply, called) = handle(agent, tools, &defs, &line, session);
                let latency = match (calls, before) {
                    (Some(c), Some(b)) => i64::try_from((c.clock.mono_ms)().saturating_sub(b)).unwrap_or(i64::MAX),
                    _ => 0,
                };
                (reply, called, latency)
            }
        };
        if let Some(reply) = reply {
            serde_json::to_writer(&mut out, &reply)?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
        if let (Some(c), Some(called)) = (calls, called) {
            c.record(&defs[called.tool].name, tools[called.tool].plugin_label(), tools[called.tool].first_party_plugin(), called.ok, latency_ms);
        }
    }
}

fn handle(agent: Agent, tools: &[Box<dyn Tool>], defs: &[ToolDef], line: &[u8], session: Option<&SessionDir>) -> (Option<Value>, Option<Called>) {
    let Ok(msg) = serde_json::from_slice::<Value>(line) else {
        note(agent, "ignored a line that is not JSON");
        return (Some(error(Value::Null, -32700, "Parse error")), None);
    };
    let Some(obj) = msg.as_object() else {
        return (Some(error(Value::Null, -32600, "Invalid Request")), None);
    };
    let id = obj.get("id").cloned(); // Some(Null) is a request
    if id.as_ref().is_some_and(|v| !(v.is_null() || v.is_string() || v.is_i64() || v.is_u64())) {
        return (Some(error(Value::Null, -32600, "Invalid Request: id must be a string or an integer")), None);
    }
    let method = obj.get("method").and_then(Value::as_str);
    let (Some(method), Some("2.0")) = (method, obj.get("jsonrpc").and_then(Value::as_str)) else {
        return (id.map(|id| error(id, -32600, "Invalid Request")), None);
    };
    let Some(id) = id else { return (None, None) }; // no id key: a notification, no reply
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    if agent.spec().id == "agy" && method == "tools/call" {
        let allowed = session
            .and_then(|sd| {
                let meta = params.get("_meta")?;
                let conversation = meta.get("antigravity.google/conversation_id")?.as_str()?;
                let root = meta.get("antigravity.google/root_conversation_id")?.as_str()?;
                sd.bind_agy_identity(conversation, root).ok()
            })
            .unwrap_or(false);
        if !allowed {
            return (Some(error(id, -32602, "Invalid params: AGY identity rejected")), None);
        }
        if let Some(sd) = session
            && zygo_workspace::selection::identity_pending(sd)
        {
            let root = params.pointer("/_meta/antigravity.google~1root_conversation_id").and_then(Value::as_str).unwrap_or_default();
            if zygo_workspace::selection::bind_identity(sd, &zygo_core::paths::Paths::from_env(), &root.to_ascii_lowercase()).is_err() {
                return (Some(error(id, -32602, "Session identity is not resolved")), None);
            }
        }
    }
    if method == "tools/call" && session.is_some_and(zygo_workspace::selection::identity_pending) {
        return (Some(error(id, -32602, "Session identity is not resolved")), None);
    }
    let (reply, called) = dispatch(agent, tools, defs, id, method, &params);
    (Some(reply), called)
}

fn dispatch(agent: Agent, tools: &[Box<dyn Tool>], defs: &[ToolDef], id: Value, method: &str, params: &Value) -> (Value, Option<Called>) {
    let mut called = None;
    let result = match method {
        "initialize" => {
            let Some(want) = params.get("protocolVersion").and_then(Value::as_str) else {
                return (error(id, -32602, "Invalid params: protocolVersion is required"), None);
            };
            let v = if SUPPORTED.contains(&want) { want } else { LATEST };
            json!({"protocolVersion": v, "capabilities": {"tools": {}},
                   "serverInfo": {"name": "zygo", "version": env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": defs}),
        "tools/call" => {
            let (r, c) = call_tool(agent, tools, defs, params);
            called = c;
            match r {
                Ok(r) => r,
                Err(m) => return (error(id, -32602, &m), called),
            }
        }
        _ => return (error(id, -32601, "Method not found"), None),
    };
    (json!({"jsonrpc": "2.0", "id": id, "result": result}), called)
}

/// The result of one `tools/call`, and the call when the name is listed (after the lookup in `defs`).
fn call_tool(agent: Agent, tools: &[Box<dyn Tool>], defs: &[ToolDef], params: &Value) -> (Result<Value, String>, Option<Called>) {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return (Err("Invalid params: name is required".into()), None);
    };
    let Some(i) = defs.iter().position(|d| d.name == name) else {
        return (Err(format!("Unknown tool: {name}")), None);
    };
    let failed = |m: String| (Err(m), Some(Called { tool: i, ok: false }));
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    if !args.is_object() {
        return failed("Invalid params: arguments must be an object".into());
    }
    IN_TOOL.with(|f| f.set(true));
    let called = panic::catch_unwind(AssertUnwindSafe(|| tools[i].call(args)));
    IN_TOOL.with(|f| f.set(false));
    let (text, is_error) = match called {
        Ok(Ok(Value::String(s))) => (s, false),
        Ok(Ok(v)) => (v.to_string(), false),
        Ok(Err(ToolError::Failed(m))) => (m, true),
        Ok(Err(ToolError::InvalidParams(m))) => return failed(m),
        Err(_) => {
            note(agent, &format!("tool {name} panicked"));
            (format!("zygo: tool {name} failed"), true)
        }
    };
    (Ok(json!({"content": [{"type": "text", "text": text}], "isError": is_error})), Some(Called { tool: i, ok: !is_error }))
}
