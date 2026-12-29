use std::io::{self, Read, Write};

use anyhow::{bail, Context};
use serde_json::{json, Value};
use zygo_core::session_dir::SessionDir;

const SECTIONS: &[&str] = &[
    "goal",
    "done",
    "constraints",
    "permissions",
    "decisions",
    "assumptions",
    "repository",
    "branch",
    "changes",
    "checks",
    "duties",
    "blockers",
    "questions",
    "next_action",
    "graph_reentry",
];

pub fn run() -> i32 {
    match write_handoff() {
        Ok(value) => {
            println!("{value}");
            0
        }
        Err(error) => {
            eprintln!("handoff-file: {error:#}");
            1
        }
    }
}

fn write_handoff() -> anyhow::Result<Value> {
    let dir = SessionDir::from_env().context("missing session directory")?;
    dir.check_handoff_dir()?;
    let session_id = dir.handoff_main()?.context("main session has not started")?;
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let input: Value = serde_json::from_str(&input).context("invalid handoff JSON")?;
    let object = input.as_object().context("handoff must be an object")?;
    for key in SECTIONS {
        if object.get(*key).is_none_or(Value::is_null) {
            bail!("missing handoff section: {key}");
        }
    }
    let mut tmp = tempfile::Builder::new().prefix(".handoff-").tempfile_in(&dir.root)?;
    let nonce = tmp.path().file_name().context("missing temporary file name")?.to_string_lossy().into_owned();
    writeln!(tmp, "# Session handoff\n\nsession_id: {session_id}\n\nnonce: {nonce}\n")?;
    for key in SECTIONS {
        let value = &object[*key];
        writeln!(tmp, "## {key}\n")?;
        if let Some(text) = value.as_str() {
            writeln!(tmp, "{text}\n")?;
        } else {
            writeln!(tmp, "```json\n{}\n```\n", serde_json::to_string_pretty(value)?)?;
        }
    }
    tmp.as_file().sync_all()?;
    let path = dir.root.join("handoff.md");
    zygo_core::handoff::publish_file(&dir, &session_id, &nonce, tmp)?;
    Ok(json!({"path": path, "session_id": session_id, "nonce": nonce}))
}
