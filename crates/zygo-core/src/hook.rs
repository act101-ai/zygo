use std::io::Write;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Once, OnceLock};

use serde_json::Value;

use crate::Agent;

pub struct HookInput {
    pub agent: Agent,
    pub event: Option<String>,
    pub tool_name: Option<String>,
    pub tool_input: Option<Value>,
    pub has_agent_id: bool,
    pub agent_id: Option<String>,
    pub cli_event: Option<String>,
    pub raw: Value,
}

impl HookInput {
    pub fn parse(agent: Agent, bytes: &[u8]) -> anyhow::Result<HookInput> {
        let mut v: Value = serde_json::from_slice(bytes)?;
        v = (agent.spec().hook_input)(v);
        let Some(obj) = v.as_object() else {
            anyhow::bail!("hook input is not a JSON object");
        };
        let text = |k: &str| obj.get(k).and_then(Value::as_str).map(str::to_owned);
        Ok(HookInput {
            agent,
            event: text("hook_event_name"),
            tool_name: text("tool_name"),
            tool_input: obj.get("tool_input").cloned(),
            has_agent_id: obj.contains_key("agent_id"),
            agent_id: text("agent_id"),
            cli_event: None,
            raw: v,
        })
    }

    /// Input for a hook that reads no stdin.
    pub fn empty(agent: Agent) -> HookInput {
        HookInput {
            agent,
            event: None,
            tool_name: None,
            tool_input: None,
            has_agent_id: false,
            agent_id: None,
            cli_event: None,
            raw: Value::Object(Default::default()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum HookOutput {
    None,
    Json(Value),
    Text(String),
}

impl HookOutput {
    pub fn to_stdout(&self) -> String {
        match self {
            HookOutput::None => String::new(),
            HookOutput::Json(v) => v.to_string(),
            HookOutput::Text(s) => s.clone(),
        }
    }
}

/// A hook's reply in the common form (K§6.1.2 concern 3); `ClientSpec::hook_output` renders it in the client's shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HookReply<'a> {
    /// Text the model gets as context at the hook event `event`.
    Context { event: &'a str, text: &'a str },
    /// A `PreToolUse` refusal of the tool call.
    Deny { reason: &'a str },
    /// A blocked prompt or stop; `suppress_prompt` also drops the user's prompt (`UserPromptSubmit`).
    Block { reason: &'a str, suppress_prompt: bool },
    /// A `PostToolUse` replacement of the tool output, with optional context text.
    ToolOutput { output: &'a Value, context: Option<&'a str> },
    /// A `PreToolUse` replacement of the whole tool input (D70: the rewrite of a subagent's background `Bash` call).
    Rewrite { input: &'a Value },
}

pub type HookFn = fn(&HookInput) -> anyhow::Result<HookOutput>;

thread_local! {
    /// Set while [`silently`] runs on this thread: the panic hook of [`silent_while_flagged`] prints nothing for a panic of this thread.
    static SILENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with the panic output of this thread silent. It swaps no hook: the process hook ([`silent_while_flagged`])
/// reads the flag, and a panic of another thread keeps its output.
pub fn silently<T>(f: impl FnOnce() -> T) -> T {
    let was = SILENT.with(|s| s.replace(true));
    let result = f();
    SILENT.with(|s| s.set(was));
    result
}

/// A panic hook that calls `print` unless the flag of the panicking thread is set by [`silently`].
pub fn silent_while_flagged(
    print: impl Fn(&panic::PanicHookInfo<'_>) + Send + Sync + 'static,
) -> Box<dyn Fn(&panic::PanicHookInfo<'_>) + Send + Sync + 'static> {
    Box::new(move |i| {
        if !SILENT.with(|s| s.get()) {
            print(i);
        }
    })
}

static FLAG_HOOK: Once = Once::new();

/// C6 wrapper: a hook never breaks the agent. Exit code is always 0. It swaps no hook per call: the first call
/// installs once a flag-aware hook over the previous one (for a process that has none, such as a test binary).
pub fn guarded(f: &dyn Fn(&[u8]) -> anyhow::Result<HookOutput>, stdin: &[u8]) -> (String, i32) {
    FLAG_HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(silent_while_flagged(move |i| previous(i)));
    });
    let result = silently(|| panic::catch_unwind(AssertUnwindSafe(|| f(stdin))));
    let msg = match result {
        Ok(Ok(out)) => return (out.to_stdout(), 0),
        Ok(Err(e)) => format!("{e:#}"),
        Err(p) => {
            p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| "panic".to_string())
        }
    };
    error_line(&msg);
    (String::new(), 0)
}

/// One line to stderr, `zygo hook: <msg>` with each newline and CR in `msg` a space; a write error is ignored (C6).
pub fn error_line(msg: &str) {
    let _ = writeln!(std::io::stderr(), "zygo hook: {}", msg.replace(['\n', '\r'], " "));
}

/// `args` is the text after the verb, unsplit.
pub type SlashDispatch = fn(verb: &str, args: &str) -> anyhow::Result<String>;

static SLASH: OnceLock<SlashDispatch> = OnceLock::new();

pub fn set_slash_dispatch(f: SlashDispatch) {
    let _ = SLASH.set(f);
}

pub fn slash_dispatch() -> Option<SlashDispatch> {
    SLASH.get().copied()
}
