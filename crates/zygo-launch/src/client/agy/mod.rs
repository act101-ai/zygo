//! Native Antigravity launch adapter.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::adapter::{AgentAdapter, ChildSpec, LaunchCtx, PluginDelivery, PluginRequest, PluginValue, Preflight};
use zygo_core::hook::HookReply;
use zygo_core::session_dir::SessionDir;
use zygo_core::{Agent, Transport};

pub const ID: &str = "agy";

const STYLE_FILE: &str = "agy-style.json";
const STYLE_LIMIT: u64 = 1 << 20;
const TRANSCRIPT_LIMIT: u64 = 32 << 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionStyle {
    native_name: String,
    marker: String,
    body: String,
}

fn fnv1a_64_hex(native_name: &str, body: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in native_name.bytes().chain([0]).chain(body.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// Deterministic marker identifying the selected style and body inside AGY transcripts.
pub fn style_marker(native_name: &str, body: &str) -> String {
    format!("[zygo-style:{native_name}:{}]", fnv1a_64_hex(native_name, body))
}

fn style_message(marker: &str, body: &str) -> String {
    format!("{marker}\n{body}")
}

fn clear_session_style(session_dir: &SessionDir) -> anyhow::Result<()> {
    match std::fs::remove_file(session_dir.root.join(STYLE_FILE)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Write the resolved output style for the AGY session, or remove any stale file when empty.
pub fn write_session_style(session_dir: &SessionDir, native_name: &str, body: &str) -> anyhow::Result<()> {
    if body.trim().is_empty() {
        return clear_session_style(session_dir);
    }
    let marker = style_marker(native_name, body);
    let data = SessionStyle { native_name: native_name.to_owned(), marker, body: body.to_owned() };
    let path = session_dir.root.join(STYLE_FILE);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(&serde_json::to_vec(&data)?)?;
    Ok(())
}

fn read_regular_limited(path: &Path, limit: u64) -> Option<std::fs::File> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > limit {
        return None;
    }
    std::fs::File::open(path).ok()
}

fn read_session_style(session_dir: &SessionDir) -> Option<SessionStyle> {
    let file = read_regular_limited(&session_dir.root.join(STYLE_FILE), STYLE_LIMIT)?;
    let mut bytes = Vec::new();
    file.take(STYLE_LIMIT).read_to_end(&mut bytes).ok()?;
    let style: SessionStyle = serde_json::from_slice(&bytes).ok()?;
    (!style.marker.is_empty() && !style.body.trim().is_empty()).then_some(style)
}

fn is_main_conversation(payload: &Value) -> bool {
    let Some(conv) = payload.get("conversationId").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        return false;
    };
    let Some(root) = payload.get("rootConversationId").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        return false;
    };
    conv.eq_ignore_ascii_case(root)
}

fn style_active_in_transcript(path: &Path, marker: &str) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Some(file) = read_regular_limited(path, TRANSCRIPT_LIMIT) else {
        return false;
    };
    let mut active = false;
    for line in BufReader::new(file.take(TRANSCRIPT_LIMIT)).lines() {
        let Ok(line) = line else { break };
        let Ok(entry) = serde_json::from_str::<Value>(&line) else { continue };
        if entry.get("type").and_then(Value::as_str) == Some("CHECKPOINT") {
            active = false;
        } else if entry.get("source").and_then(Value::as_str) == Some("SYSTEM_SDK")
            && entry.get("type").and_then(Value::as_str) == Some("SYSTEM_MESSAGE")
            && entry.get("content").and_then(Value::as_str).is_some_and(|c| c.contains(marker))
        {
            active = true;
        }
    }
    active
}

/// Build the verified AGY 1.6.1 `PreInvocation` reply that keeps one active style marker in the main conversation.
/// Returns `None` for child subagents, absent/`none` style, or when the marker is already active after the last `CHECKPOINT`.
pub fn pre_invocation_style_reply(session_dir: &SessionDir, payload: &Value) -> Option<Value> {
    if !is_main_conversation(payload) {
        return None;
    }
    let style = read_session_style(session_dir)?;
    if let Some(tx) = payload.get("transcriptPath").and_then(Value::as_str).filter(|s| !s.is_empty())
        && style_active_in_transcript(Path::new(tx), &style.marker)
    {
        return None;
    }
    let text = style_message(&style.marker, &style.body);
    let agent: Agent = ID.parse().expect("registered agy client");
    match (agent.spec().hook_output)(&HookReply::Context { event: "PreInvocation", text: &text }) {
        Value::Null => None,
        value => Some(value),
    }
}

pub fn adapter(zygo: PathBuf) -> Box<dyn AgentAdapter> {
    Box::new(Agy { zygo })
}

struct Agy {
    zygo: PathBuf,
}

impl AgentAdapter for Agy {
    fn agent(&self) -> Agent {
        ID.parse().expect("registered agy client")
    }

    fn program(&self) -> &str {
        "agy"
    }

    fn install_hint(&self) -> &str {
        "Install Antigravity CLI and make agy available on PATH."
    }

    fn picked_model(&self, _args: &[String]) -> Option<String> {
        None
    }

    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        if ctx.transport != Transport::LocalOnly || ctx.proxy.is_some() {
            anyhow::bail!("agy supports local-only transport only");
        }
        let mut supplied = None;
        let mut forwarded = Vec::new();
        let mut args = ctx.args.iter();
        while let Some(arg) = args.next() {
            let value = if arg == "--settings" {
                Some(args.next().ok_or_else(|| anyhow::anyhow!("agy --settings requires a path"))?.as_str())
            } else {
                arg.strip_prefix("--settings=")
            };
            if let Some(value) = value {
                if value.is_empty() || supplied.replace(value).is_some() {
                    anyhow::bail!("agy requires one non-empty --settings path");
                }
            } else {
                forwarded.push(arg.clone());
            }
        }
        let mut merged = match supplied {
            Some(path) => serde_json::from_slice::<serde_json::Value>(&std::fs::read(ctx.cwd.join(path))?)?,
            None => serde_json::json!({}),
        };
        let object = merged.as_object_mut().ok_or_else(|| anyhow::anyhow!("agy settings must be a JSON object"))?;
        let z = crate::client::claude_code::shell_quote(&self.zygo);
        let session = crate::client::claude_code::shell_quote(&ctx.session_dir.root);
        let command = format!("env ZYGO_SESSION_DIR={session} ZYGO_AGENT=agy {z} hook statusline");
        object.insert("statusLine".into(), serde_json::json!({"type":"command","command":command,"enabled":true}));
        let settings = ctx.session_dir.settings_json();
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&settings)?;
        file.write_all(&serde_json::to_vec(&merged)?)?;
        match ctx.plugins.resolved_style() {
            Some(style) => write_session_style(&ctx.session_dir, &style.native_name, &style.body)?,
            None => clear_session_style(&ctx.session_dir)?,
        }
        let mut args = vec!["--settings".into(), settings.to_string_lossy().into_owned()];
        args.extend(forwarded);
        Ok(ChildSpec { args, env: vec![], lines: vec![], log: vec![] })
    }

    fn deliver_plugins(&self, req: &PluginRequest<'_>) -> PluginDelivery {
        let mut delivery = crate::adapter::converted_delivery(req);
        let style = delivery.value.resolved_style().cloned();
        delivery.value = PluginValue::with_style(style);
        delivery.navigation = false;
        delivery.navigation_plugin = None;
        delivery
    }

    fn preflight(&self, _ctx: &LaunchCtx) -> Result<(), Preflight> {
        Ok(())
    }

    fn refusal(&self, ctx: &LaunchCtx) -> Option<String> {
        (ctx.transport != Transport::LocalOnly || ctx.proxy.is_some()).then(|| "agy supports local-only transport only".into())
    }

    fn has_session_arg(&self, args: &[String]) -> bool {
        args.iter().any(|a| a == "--conversation" || a.starts_with("--conversation="))
    }

    fn resume_args(&self, id: &str) -> Vec<String> {
        vec!["--conversation".into(), id.into()]
    }
}
