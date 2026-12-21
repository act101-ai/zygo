//! AGY 1.6.1 `PreInvocation` output-style retention helper (shared by hooks and launcher).

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use zygo_core::hook::HookReply;
use zygo_core::session_dir::SessionDir;
use zygo_core::Agent;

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

pub fn clear_session_style(session_dir: &SessionDir) -> anyhow::Result<()> {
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
    style_active_in_transcript_with_limit(path, marker, TRANSCRIPT_LIMIT)
}

fn style_active_in_transcript_with_limit(path: &Path, marker: &str, limit: u64) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.file_type().is_file() {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let len = meta.len();
    let mut discard_first_line = false;
    if len > limit {
        if file.seek(SeekFrom::Start(len - limit - 1)).is_err() {
            return false;
        }
        let mut prev = [0u8; 1];
        if file.read_exact(&mut prev).is_err() {
            return false;
        }
        discard_first_line = prev[0] != b'\n';
    }
    let mut reader = BufReader::new(file.take(limit));
    let mut buf = Vec::new();
    if discard_first_line {
        let _ = reader.read_until(b'\n', &mut buf);
    }
    let mut active = false;
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let Ok(line) = std::str::from_utf8(&buf) else { continue };
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn marker_line(marker: &str) -> String {
        format!(r#"{{"source":"SYSTEM_SDK","type":"SYSTEM_MESSAGE","content":"{marker}\nbody"}}"#) + "\n"
    }

    fn checkpoint_line() -> &'static str {
        "{\"type\":\"CHECKPOINT\"}\n"
    }

    fn filler_line(pad: usize) -> String {
        format!(r#"{{"type":"USER_INPUT","content":"{}"}}"#, "x".repeat(pad)) + "\n"
    }

    #[test]
    fn tail_scan_finds_active_marker_beyond_limit() {
        let dir = tempfile::tempdir().unwrap();
        let tx = dir.path().join("tx.jsonl");
        let marker = "[zygo-style:s:0123456789abcdef]";
        let mut content = filler_line(400);
        content.push_str(&filler_line(400));
        content.push_str(&marker_line(marker));
        content.push_str(&filler_line(40));
        std::fs::write(&tx, &content).unwrap();
        assert!(content.len() > 512);
        assert!(style_active_in_transcript_with_limit(&tx, marker, 512));
    }

    #[test]
    fn tail_scan_respects_checkpoint_and_restore_beyond_limit() {
        let dir = tempfile::tempdir().unwrap();
        let tx = dir.path().join("tx.jsonl");
        let marker = "[zygo-style:s:0123456789abcdef]";
        let mut content = filler_line(600);
        content.push_str(&marker_line(marker));
        content.push_str(checkpoint_line());
        content.push_str(&filler_line(20));
        std::fs::write(&tx, &content).unwrap();
        assert!(!style_active_in_transcript_with_limit(&tx, marker, 512));

        content.push_str(&marker_line(marker));
        std::fs::write(&tx, &content).unwrap();
        assert!(style_active_in_transcript_with_limit(&tx, marker, 512));
    }

    #[test]
    fn tail_scan_keeps_line_starting_exactly_at_limit_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let tx = dir.path().join("tx.jsonl");
        let marker = "[zygo-style:s:0123456789abcdef]";
        let prefix = filler_line(200);
        let tail = format!("{}{}", marker_line(marker), filler_line(40));
        let limit = tail.len() as u64;
        std::fs::write(&tx, format!("{prefix}{tail}")).unwrap();
        assert!(style_active_in_transcript_with_limit(&tx, marker, limit));
    }

    #[cfg(unix)]
    #[test]
    fn tail_scan_rejects_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.jsonl");
        let link = dir.path().join("link.jsonl");
        let marker = "[zygo-style:s:0123456789abcdef]";
        std::fs::write(&real, marker_line(marker)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(!style_active_in_transcript_with_limit(&link, marker, 512));
    }
}
