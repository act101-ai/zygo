//! The stub agent for the launch tests (N34). One executable, three roles by argv: `zygo` (`hook` or `mcp`),
//! the version probe (`--version`), and the agent (anything else), which records what it received into `ZYGO_STUB_OUT`.
//! `session-arg.json` names the session argument (`--session-id`, `--resume`, `--session` or `-s`, split or, for all but `-s`, as `<flag>=<id>`) when the argv has one before its first `--`.
//!
//! Control mode (L3, the workspace tests): when `ZYGO_STUB_CONTROL` names a directory, the agent does not exit after the
//! capture. It serves the lines of `<dir>/steps` in order (a test appends them with `stub_control`) and appends to
//! `<dir>/done` the line `start <pid>` (after it called the `SessionStart` hooks of the `--settings` file), then the text
//! of each step when that step has finished. A step that cannot run ends the stub with code 2 and no `done` line. The
//! stub installs no signal handler: a signal ends it by the default action. `ZYGO_STUB_EXIT` and the `shell.json`
//! capture are not used in control mode. One control directory serves one stub process at a time. The steps:
//!
//! - `hook <Event>` or `hook <Event> <JSON object>`: calls the hooks of `UserPromptSubmit`, `PreToolUse`, `Stop`,
//!   `StopFailure`, `SubagentStart` or `SubagentStop`; the object replaces top-level keys of the input. Each call is
//!   one line of `hooks.jsonl` in `ZYGO_STUB_OUT`.
//! - `request <ms>`: one model request to the proxy at `ZYGO_URL`, open until the server ends the reply; its status is
//!   one line of `requests.jsonl`.
//! - `exit <code>`: ends the stub with that code.
//!
//! `ZYGO_STUB_SET_MODEL=<value>` writes `"model": "<value>"` into the user settings file (`set_model`), as `/model` does.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Map, Value};

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCommandLineW() -> *const u16;
}

fn var(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| v.to_string_lossy().into_owned())
}

fn text(p: &Path) -> Option<String> {
    std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Every file under `dir` as `/`-separated relative path -> text.
fn tree(dir: &Path) -> Value {
    fn walk(base: &Path, d: &Path, out: &mut Map<String, Value>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else if let Some(t) = text(&p) {
                let rel: Vec<String> = p.strip_prefix(base).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
                out.insert(rel.join("/"), Value::String(t));
            }
        }
    }
    let mut out = Map::new();
    walk(dir, dir, &mut out);
    Value::Object(out)
}

fn flag(argv: &[String], name: &str) -> Option<String> {
    argv.iter().position(|a| a == name).and_then(|i| argv.get(i + 1)).cloned()
}

/// The session argument: the first token of `argv` before the first `--` that is `--session-id <id>`, `--resume <id>`
/// (Claude Code), `--session <id>` or `-s <id>` (OpenCode) with a next token that does not start with `-`, or
/// `--session-id=<id>`, `--resume=<id>` or `--session=<id>` (one token, AU3) with an id that is not empty. The id of a
/// one-token form is the text after the first `=`, so `--session=-x` gives `-x`. Tokens after `--` are prompt words,
/// as in the launcher's `has_session_arg`.
fn session_arg(argv: &[String]) -> Option<(&'static str, String)> {
    let argv = &argv[..argv.iter().position(|a| a == "--").unwrap_or(argv.len())];
    argv.iter().enumerate().find_map(|(i, a)| {
        ["--session-id", "--resume", "--session", "-s"].into_iter().find_map(|f| {
            if a == f {
                return argv.get(i + 1).filter(|v| !v.starts_with('-')).map(|v| (f, v.clone()));
            }
            a.strip_prefix(f).and_then(|r| r.strip_prefix('=')).filter(|v| f != "-s" && !v.is_empty()).map(|v| (f, v.to_string()))
        })
    })
}

fn result(o: std::io::Result<std::process::Output>) -> Value {
    match o {
        Ok(o) => json!({"out": String::from_utf8_lossy(&o.stdout).trim(), "code": o.status.code().unwrap_or(-1)}),
        Err(_) => json!({"out": "", "code": -1}),
    }
}

fn commands(settings: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |v: &Value| out.extend(v.as_str().map(String::from));
    add(&settings["apiKeyHelper"]);
    add(&settings["statusLine"]["command"]);
    for list in settings["hooks"].as_object().into_iter().flat_map(|m| m.values()) {
        for entry in list.as_array().into_iter().flatten() {
            for h in entry["hooks"].as_array().into_iter().flatten() {
                add(&h["command"]);
            }
        }
    }
    out
}

/// The hook events a `hook` step can name (`SessionStart` is called once, by the stub itself).
const EVENTS: [&str; 6] = ["UserPromptSubmit", "PreToolUse", "Stop", "StopFailure", "SubagentStart", "SubagentStop"];

fn append(p: &Path, line: &str) {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).unwrap();
    f.write_all(format!("{line}\n").as_bytes()).unwrap();
}

/// The stdin JSON of one hook call, in the shapes of `fixtures/claude-code/hooks/*.json`. `overlay` replaces top-level keys.
fn hook_input(event: &str, argv: &[String], out: &Path, overlay: Option<&Map<String, Value>>) -> Value {
    let arg = session_arg(argv);
    let id = arg.as_ref().map(|(_, id)| id.clone()).unwrap_or_else(|| format!("00000000-0000-4000-8000-{:012x}", std::process::id()));
    let mut v = json!({
        "session_id": id,
        "transcript_path": out.join("transcript.jsonl").to_string_lossy(),
        "cwd": std::env::current_dir().unwrap().to_string_lossy(),
        "hook_event_name": event,
    });
    let stop = json!({"stop_hook_active": false, "background_tasks": []});
    let sub = json!({"agent_id": "stub-sub-1", "agent_type": "claude"});
    let added = match event {
        "SessionStart" => vec![json!({"source": if matches!(arg, Some(("--resume", _))) { "resume" } else { "startup" }})],
        "UserPromptSubmit" => vec![json!({"prompt": "stub prompt"})],
        "PreToolUse" => vec![json!({
            "tool_name": "Agent",
            "tool_input": {"description": "stub", "prompt": "stub", "subagent_type": "claude", "run_in_background": false},
            "tool_use_id": "toolu_stub",
        })],
        "Stop" => vec![stop],
        "SubagentStart" => vec![sub],
        "SubagentStop" => vec![sub, stop],
        _ => vec![],
    };
    let m = v.as_object_mut().unwrap();
    for a in added {
        m.extend(a.as_object().unwrap().clone());
    }
    m.extend(overlay.cloned().unwrap_or_default());
    v
}

/// Calls the hooks that `settings` (the `--settings` file) has for `event`, in order, each with `input` on stdin, and
/// appends one record per call to `hooks.jsonl`. A `PreToolUse` entry runs only when its `matcher` allows the tool name.
fn call_hooks(settings: &Value, event: &str, input: &Value, out: &Path) {
    use std::io::Write;
    use std::process::Stdio;
    let sh = var("ZYGO_STUB_SHELL").unwrap_or_else(|| "/bin/sh".into());
    let tool = input["tool_name"].as_str().unwrap_or_default();
    for entry in settings["hooks"][event].as_array().into_iter().flatten() {
        if event == "PreToolUse" && entry["matcher"].as_str().is_some_and(|m| m != "*" && !m.split('|').any(|p| p == tool)) {
            continue;
        }
        for c in entry["hooks"].as_array().into_iter().flatten().filter_map(|h| h["command"].as_str()) {
            let o = Command::new(&sh).arg("-c").arg(c).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().and_then(|mut child| {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(input.to_string().as_bytes());
                }
                child.wait_with_output()
            });
            let r = result(o);
            append(&out.join("hooks.jsonl"), &json!({"event": event, "command": c, "input": input, "out": r["out"], "code": r["code"]}).to_string());
        }
    }
}

/// One model request to the session's proxy (`ZYGO_URL`), as the agent makes it: a streaming Anthropic `messages` call with
/// the session headers. It returns when the server has ended the reply, so the server decides how long the request is open
/// (`stub hold <ms>` in the message text tells a test provider the time). Any HTTP status is a finished request.
fn request(ms: u64, out: &Path) -> Result<(), String> {
    use std::io::{Read, Write};
    let need = |name: &str| var(name).ok_or(format!("{name} is not set"));
    let url = need("ZYGO_URL")?;
    let rest = url.strip_prefix("http://").ok_or(format!("ZYGO_URL `{url}` is not an http:// URL"))?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let prefix = if path.trim_end_matches('/').is_empty() { String::new() } else { format!("/{}", path.trim_end_matches('/')) };
    let session = need("ZYGO_SESSION")?;
    let token_file = Path::new(&need("ZYGO_SESSION_DIR")?).join("token");
    let token = std::fs::read_to_string(&token_file).map_err(|e| format!("{}: {e}", token_file.display()))?;
    let body = json!({
        "model": var("ANTHROPIC_MODEL").unwrap_or_else(|| "lead".into()),
        "max_tokens": 1,
        "stream": true,
        "messages": [{"role": "user", "content": format!("stub hold {ms}")}],
    })
    .to_string();
    let head = format!(
        "POST {prefix}/anthropic/v1/messages HTTP/1.1\r\nhost: {authority}\r\ncontent-type: application/json\r\nanthropic-version: 2023-06-01\r\nx-zygo-session: {session}\r\nx-api-key: {}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        token.trim(),
        body.len()
    );
    let mut c = std::net::TcpStream::connect(authority).map_err(|e| format!("connect {authority}: {e}"))?;
    c.write_all(format!("{head}{body}").as_bytes()).map_err(|e| format!("send: {e}"))?;
    let mut reply = Vec::new();
    // A reset after the status line still ends the reply; the status decides.
    let _ = c.read_to_end(&mut reply);
    let reply = String::from_utf8_lossy(&reply);
    let status: u16 = reply
        .lines()
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or(format!("no HTTP status in the reply `{}`", reply.lines().next().unwrap_or_default()))?;
    append(&out.join("requests.jsonl"), &json!({"hold_ms": ms, "status": status}).to_string());
    Ok(())
}

/// Fetches `GET <AGY_LLM_GATEWAY_URL>/v1beta/models?pageSize=1000` with the gateway key, headers, and User-Agent
/// so `prove_gateway` sees an authenticated gateway model read.
fn fetch_gateway_models() -> Result<(), String> {
    use std::io::{Read, Write};
    let url = var("AGY_LLM_GATEWAY_URL").ok_or("AGY_LLM_GATEWAY_URL not set")?;
    let rest = url.strip_prefix("http://").ok_or("AGY_LLM_GATEWAY_URL must be http://")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let prefix = if path.trim_end_matches('/').is_empty() { String::new() } else { format!("/{}", path.trim_end_matches('/')) };
    let key = var("AGY_LLM_GATEWAY_API_KEY").unwrap_or_default();
    let ua = var("ZYGO_STUB_MODELS_USER_AGENT").unwrap_or_else(|| "antigravity/1.6.2 auth_method=gateway".into());
    let mut head =
        format!("GET {prefix}/v1beta/models?pageSize=1000 HTTP/1.1\r\nhost: {authority}\r\nuser-agent: {ua}\r\nauthorization: Bearer {key}\r\n");
    if let Some(raw) = var("AGY_LLM_GATEWAY_HEADERS")
        && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw)
    {
        for (k, v) in map {
            if let Some(val) = v.as_str() {
                head.push_str(&format!("{k}: {val}\r\n"));
            }
        }
    }
    head.push_str("connection: close\r\n\r\n");
    let mut c = std::net::TcpStream::connect(authority).map_err(|e| format!("connect {authority}: {e}"))?;
    c.write_all(head.as_bytes()).map_err(|e| format!("send: {e}"))?;
    let mut reply = Vec::new();
    let _ = c.read_to_end(&mut reply);
    Ok(())
}

/// Runs one step line. `Ok(Some(code))` is an `exit` step: the caller writes the `done` line, then exits.
fn step(line: &str, out: &Path, settings: &Value, argv: &[String]) -> Result<Option<i32>, String> {
    let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
    match verb {
        "hook" => {
            let (event, overlay) = match rest.split_once(' ') {
                Some((e, j)) => (e, Some(j)),
                None => (rest, None),
            };
            if !EVENTS.contains(&event) {
                return Err(format!("unknown hook event `{event}`"));
            }
            let overlay = match overlay {
                Some(j) => Some(serde_json::from_str::<Map<String, Value>>(j).map_err(|e| format!("the hook input is not a JSON object: {e}"))?),
                None => None,
            };
            call_hooks(settings, event, &hook_input(event, argv, out, overlay.as_ref()), out);
            Ok(None)
        }
        "request" => request(rest.parse::<u64>().map_err(|e| format!("hold time: {e}"))?, out).map(|()| None),
        "exit" => rest.parse::<i32>().map(Some).map_err(|e| format!("exit code: {e}")),
        _ => Err("unknown step".into()),
    }
}

/// Control mode: serves the lines of `ctl/steps` in order and writes each finished one to `ctl/done`.
fn control(ctl: &Path, out: &Path, settings: &Value, argv: &[String]) -> ! {
    let (steps, done) = (ctl.join("steps"), ctl.join("done"));
    std::fs::create_dir_all(ctl).unwrap();
    let mut cursor = text(&done).unwrap_or_default().lines().filter(|l| !l.starts_with("start ")).count();
    call_hooks(settings, "SessionStart", &hook_input("SessionStart", argv, out, None), out);
    append(&done, &format!("start {}", std::process::id()));
    loop {
        let all = text(&steps).unwrap_or_default();
        let Some(line) = all.split_inclusive('\n').filter_map(|l| l.strip_suffix('\n')).nth(cursor) else {
            std::thread::sleep(std::time::Duration::from_millis(20));
            continue;
        };
        match step(line, out, settings, argv) {
            Ok(code) => {
                append(&done, line);
                cursor += 1;
                if let Some(c) = code {
                    std::process::exit(c);
                }
            }
            Err(reason) => {
                eprintln!("stub-agent: bad step: {line}: {reason}");
                std::process::exit(2);
            }
        }
    }
}

/// `ZYGO_TEST_SIGDUMP=<path>` (M2, D13): the `SigIgn:` line of `/proc/self/status`, written to `<path>` before anything
/// else, so a test reads the signal handling this process got at `exec` with no shell in between (bash ignores
/// SIGQUIT by itself: bash manual, SIGNALS). Without `/proc` nothing is written.
fn sigdump() {
    let Some(path) = std::env::var_os("ZYGO_TEST_SIGDUMP") else { return };
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else { return };
    if let Some(line) = status.lines().find(|l| l.starts_with("SigIgn:")) {
        std::fs::write(path, format!("{line}\n")).unwrap();
    }
}

/// `ZYGO_STUB_SET_MODEL=<value>`: writes `"model": "<value>"` into the user settings file, as Claude Code's `/model` does:
/// `$CLAUDE_CONFIG_DIR/settings.json`, else `$HOME/.claude/settings.json`. The other keys stay; an absent file is made.
fn set_model(value: &str) {
    let dir = var("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()).map(PathBuf::from).or_else(|| var("HOME").map(|h| Path::new(&h).join(".claude")));
    let file = dir.expect("CLAUDE_CONFIG_DIR or HOME").join("settings.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut m = match text(&file).map(|t| serde_json::from_str::<Value>(&t)) {
        Some(Ok(Value::Object(m))) => m,
        _ => Map::new(),
    };
    m.insert("model".into(), json!(value));
    std::fs::write(&file, serde_json::to_string_pretty(&Value::Object(m)).unwrap()).unwrap();
}

fn main() {
    sigdump();
    let argv: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if argv == ["--version"] {
        println!("{}", var("ZYGO_STUB_VERSION").unwrap_or_default());
        return;
    }
    if matches!(argv.first().map(String::as_str), Some("hook" | "mcp")) {
        println!("{}", argv.join(" "));
        return;
    }
    if argv.len() == 2 && argv[0] == "server" && argv[1] == "status" {
        if let Some(status) = var("ZYGO_STUB_SERVER_STATUS") {
            print!("{status}");
            return;
        }
        std::process::exit(1);
    }
    if argv == ["models"] && var("AGY_LLM_GATEWAY_URL").is_some() {
        let code = var("ZYGO_STUB_MODELS_EXIT").and_then(|v| v.parse().ok()).unwrap_or(0);
        if let Some(ms) = var("ZYGO_STUB_MODELS_SLEEP_MS").and_then(|v| v.parse::<u64>().ok()) {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
        if var("ZYGO_STUB_SKIP_MODELS_READ").is_none() {
            let _ = fetch_gateway_models();
        }
        std::process::exit(code);
    }
    let out = PathBuf::from(var("ZYGO_STUB_OUT").expect("ZYGO_STUB_OUT"));
    std::fs::create_dir_all(&out).unwrap();
    let put = |name: &str, v: &Value| std::fs::write(out.join(name), v.to_string()).unwrap();
    put("argv.json", &json!(argv));
    let env: BTreeMap<String, String> =
        std::env::vars_os().map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())).collect();
    put("env.json", &json!(env));
    std::fs::write(out.join("cwd.txt"), std::env::current_dir().unwrap().to_string_lossy().as_bytes()).unwrap();
    if let Some((flag, id)) = session_arg(&argv) {
        put("session-arg.json", &json!({"flag": flag, "id": id}));
    }
    #[cfg(windows)]
    {
        let p = unsafe { GetCommandLineW() };
        let mut n = 0;
        while unsafe { *p.add(n) } != 0 {
            n += 1;
        }
        let line = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
        std::fs::write(out.join("cmdline.txt"), line).unwrap();
    }
    let mut settings = Value::Null;
    if let Some(p) = flag(&argv, "--settings") {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            std::fs::write(out.join("settings-mode.txt"), format!("{mode:o}")).unwrap();
        }
        let t = text(Path::new(&p)).unwrap_or_default();
        std::fs::write(out.join("settings.json"), &t).unwrap();
        settings = serde_json::from_str(&t).unwrap_or(Value::Null);
    }
    let mut mcp = Value::Null;
    if let Some(p) = flag(&argv, "--mcp-config") {
        let t = text(Path::new(&p)).unwrap_or_default();
        std::fs::write(out.join("mcp.json"), &t).unwrap();
        mcp = serde_json::from_str(&t).unwrap_or(Value::Null);
    }
    if let Some(p) = flag(&argv, "--plugin-dir") {
        put("plugins.json", &tree(Path::new(&p)));
    }
    if let Some(d) = var("ZYGO_SESSION_DIR") {
        put("session.json", &tree(Path::new(&d)));
    }
    // OpenCode's session folder (V§6.1.4): `<ZYGO_SESSION_DIR>/opencode`, named by path in the inline config.
    if let (Some(_), Some(d)) = (var("OPENCODE_CONFIG_CONTENT"), var("ZYGO_SESSION_DIR")) {
        put("ocdir.json", &tree(&Path::new(&d).join("opencode")));
    }
    if let Some(v) = var("ZYGO_STUB_SET_MODEL") {
        set_model(&v);
    }
    let ctl = var("ZYGO_STUB_CONTROL").map(PathBuf::from);
    if let Some(sh) = var("ZYGO_STUB_SHELL").filter(|_| ctl.is_none()) {
        let mut shell = Map::new();
        for c in commands(&settings) {
            let r = result(Command::new(&sh).arg("-c").arg(&c).output());
            shell.insert(c, r);
        }
        put("shell.json", &Value::Object(shell));
    }
    let mut run = Map::new();
    for (name, s) in mcp["mcpServers"].as_object().into_iter().flatten() {
        let args: Vec<&str> = s["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let r = result(Command::new(s["command"].as_str().unwrap_or_default()).args(args).output());
        run.insert(name.clone(), r["out"].clone());
    }
    put("mcp-run.json", &Value::Object(run));
    if let Some(c) = &ctl {
        control(c, &out, &settings, &argv)
    }
    std::process::exit(var("ZYGO_STUB_EXIT").and_then(|v| v.parse().ok()).unwrap_or(0));
}
