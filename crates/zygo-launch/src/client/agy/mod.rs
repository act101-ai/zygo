//! Native Antigravity launch adapter.
//!
//! Delivers zygo's MCP server, hooks, and approved plugins per session via `--add-dir <session_dir>/agy`
//! containing `.agents/plugins/`, with zero repository edits and zero global config edits.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use zygo_config::profile::Profile;
use zygo_config::{Merged, ProviderKind};
use zygo_core::{Agent, Transport};
use zygo_plugins::snapshot::{command_found, Delivered, DeliveredPlugin};
use zygo_plugins::store;
use zygo_proxy::provider::KeyResolver;

use crate::adapter::{AgentAdapter, ChildSpec, LaunchCtx, PluginDelivery, PluginRequest, Preflight};
use crate::env::Env;
use crate::launch_mode::LaunchKeys;
use crate::launcher::AgentSession;

pub use zygo_hooks::agy_style::{clear_session_style, pre_invocation_style_reply, style_marker, write_session_style, ID};

pub const PROXY_NEEDS_PROFILE: &str = "zygo: agy uses the proxy only with a profile; add --profile <name>";
pub const SERVER_FLAG_REFUSED: &str = "zygo: agy with a profile uses the local proxy only; remove --server";
pub const AGY_SERVER_ARG_REFUSED: &str = "zygo: agy --server is not available with a profile";
pub const PROOF_FAILED: &str =
    "zygo: agy did not use the zygo gateway; agy was not started. Look for a gateway in admin_settings.json and in ~/.gemini/config/config.json";
pub const SHARED_SERVER_RUNNING: &str = "zygo: a shared agy server is running; stop it with `agy server stop` before launching with a profile";

const ROOT_VAR: &str = "${CLAUDE_PLUGIN_ROOT}";
pub(crate) const BUNDLE_SUBDIR: &str = "agy";

fn before_double_dash(args: &[String]) -> &[String] {
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    &args[..end]
}

fn takes_value(arg: &str) -> bool {
    let spec = ID.parse::<Agent>().expect("agy client registered").spec();
    spec.arg_flags.iter().any(|f| f.arity == zygo_core::client::Arity::Required && f.names.contains(&arg))
}

pub(crate) fn has_server_arg(args: &[String]) -> bool {
    let mut iter = before_double_dash(args).iter();
    while let Some(arg) = iter.next() {
        if arg == "--server" || arg.starts_with("--server=") {
            return true;
        }
        if takes_value(arg) {
            let _ = iter.next();
        }
    }
    false
}

fn has_model_flag(args: &[String]) -> bool {
    let mut iter = before_double_dash(args).iter();
    while let Some(arg) = iter.next() {
        if arg == "--model" || arg.starts_with("--model=") {
            return true;
        }
        if takes_value(arg) {
            let _ = iter.next();
        }
    }
    false
}

/// Parsed resume argument for agy launches (AP§9.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ResumeTarget {
    Continue,
    Conversation(String),
    MissingId,
}

/// Extracts the resume target from `agent_session` or CLI arguments before `--` (last flag wins).
pub(crate) fn resume_target(args: &[String], agent_session: Option<&AgentSession>) -> Option<ResumeTarget> {
    if let Some(AgentSession::Resume(id)) = agent_session {
        return Some(ResumeTarget::Conversation(id.clone()));
    }
    let mut found = None;
    let mut iter = before_double_dash(args).iter();
    while let Some(arg) = iter.next() {
        if arg == "--continue" || arg == "-c" {
            found = Some(ResumeTarget::Continue);
        } else if matches!(arg.as_str(), "--conversation" | "--resume" | "-r") {
            found = Some(match iter.next().map(String::as_str).filter(|s| !s.is_empty()) {
                Some(id) => ResumeTarget::Conversation(id.to_owned()),
                None => ResumeTarget::MissingId,
            });
        } else if let Some(val) = arg.strip_prefix("--conversation=").or_else(|| arg.strip_prefix("--resume=")).or_else(|| arg.strip_prefix("-r=")) {
            found = Some(if val.is_empty() { ResumeTarget::MissingId } else { ResumeTarget::Conversation(val.to_owned()) });
        } else if let Some(val) = arg.strip_prefix("-r").filter(|v| !v.is_empty()) {
            found = Some(ResumeTarget::Conversation(val.to_owned()));
        } else if takes_value(arg) {
            let _ = iter.next();
        }
    }
    found
}

/// Enforces every row of AP§9.2 at launch using `ResumeTransportStore` and exact AP§10 messages.
pub(crate) fn check_resume(
    transport: Transport,
    target: Option<&ResumeTarget>,
    store_path: Option<&str>,
    resume_store: &zygo_core::resume_transport::ResumeTransportStore,
) -> Result<(), String> {
    const NAME_CONV: &str = "zygo: name the conversation: --conversation <id>";
    match target {
        None => Ok(()),
        Some(ResumeTarget::MissingId) => Err(NAME_CONV.into()),
        Some(ResumeTarget::Continue) => match transport {
            Transport::Proxy => Err(NAME_CONV.into()),
            Transport::LocalOnly => {
                let has_proxy = match store_path {
                    Some(store) => resume_store.has_transport(ID, store, Transport::Proxy),
                    None => resume_store.has_client_transport(ID, Transport::Proxy),
                }
                .map_err(|e| format!("zygo: cannot access saved transport overrides: {e}"))?;
                if has_proxy {
                    Err(NAME_CONV.into())
                } else {
                    Ok(())
                }
            }
        },
        Some(ResumeTarget::Conversation(id)) => {
            let key_id = id.to_ascii_lowercase();
            let entry_transport = match store_path {
                Some(store) => {
                    let key = zygo_core::resume_transport::Key::new(ID, store, &key_id)
                        .map_err(|_| format!("zygo: invalid agy conversation id {}", zygo_core::esc(id)))?;
                    let t = resume_store.get(&key).map_err(|e| format!("zygo: cannot access saved transport overrides: {e}"))?;
                    Some((key, t))
                }
                None => None,
            };
            match transport {
                Transport::Proxy => {
                    if matches!(entry_transport.as_ref().and_then(|(_, t)| *t), Some(Transport::Proxy)) {
                        Ok(())
                    } else {
                        Err(format!(
                            "zygo: conversation {} was made without a profile; resume it without --profile, or start a new conversation",
                            zygo_core::esc(id)
                        ))
                    }
                }
                Transport::LocalOnly => {
                    if let Some((key, Some(Transport::Proxy))) = entry_transport {
                        let profile = resume_store
                            .get_profile(&key)
                            .map_err(|e| format!("zygo: cannot access saved transport overrides: {e}"))?
                            .filter(|p| !p.is_empty());
                        match profile {
                            Some(p) => {
                                let pe = zygo_core::esc(&p);
                                Err(format!("zygo: conversation {} was made with profile {pe}; add --profile {pe}", zygo_core::esc(id)))
                            }
                            None => Err(format!("zygo: conversation {} was made with a profile; add --profile <name>", zygo_core::esc(id))),
                        }
                    } else {
                        Ok(())
                    }
                }
            }
        }
    }
}

/// Whether `role` resolves to at least one usable non-`claude` provider for `agent` (AP§6.3, AP§7.3).
pub(crate) fn role_has_usable_provider(cfg: &Merged, profile: Option<&Profile>, role: &str, agent: Agent, keys: &dyn KeyResolver) -> bool {
    let Some(dialect) = agent.spec().dialect else { return false };
    let Ok(r) = zygo_proxy::resolve::resolve_with(role, dialect, profile, &|_| None, cfg) else {
        return false;
    };
    let require_zdr = cfg.config.proxy.require_zdr;
    r.candidates.iter().any(|p| p.kind != ProviderKind::Claude && zygo_proxy::kind::usable(p, keys, agent, require_zdr))
}

fn gateway_env(ctx: &LaunchCtx) -> Vec<(String, String)> {
    let Some(proxy) = &ctx.proxy else { return Vec::new() };
    let url = format!("{}/genai", proxy.url.as_str().trim_end_matches('/'));
    let mut headers = Map::new();
    headers.insert("X-Zygo-Session".into(), json!(ctx.session));
    if !ctx.agent_version.is_empty() {
        headers.insert("X-Zygo-Agent-Version".into(), json!(ctx.agent_version));
    }
    if let Some(r) = &ctx.repo {
        headers.insert("X-Zygo-Repo".into(), json!(r));
    }
    if let Some(w) = &ctx.work {
        headers.insert("X-Zygo-Work".into(), json!(format!("{}:{}", w.source, w.id)));
    }
    let main = ctx.config.main_role.as_str();
    let keys = LaunchKeys { env: ctx.env.clone(), paths: ctx.paths.clone() };
    let tier = |role: &str| -> String {
        if ctx.config.roles.contains_key(role) && role_has_usable_provider(&ctx.cfg, ctx.profile.as_ref(), role, ctx.agent, &keys) {
            role.into()
        } else {
            main.into()
        }
    };
    vec![
        ("AGY_LLM_GATEWAY_URL".into(), url),
        ("AGY_LLM_GATEWAY_API_KEY".into(), proxy.token.clone()),
        ("AGY_LLM_GATEWAY_HEADERS".into(), Value::Object(headers).to_string()),
        ("AGY_LLM_GATEWAY_TIER_FLASH_LITE".into(), tier("read")),
        ("AGY_LLM_GATEWAY_TIER_FLASH".into(), tier("code")),
        ("AGY_LLM_GATEWAY_TIER_PRO".into(), main.into()),
    ]
}

fn proxy_child_env(ctx: &LaunchCtx) -> Env {
    let mut set: Vec<(String, String)> = vec![
        ("ZYGO_SESSION".into(), ctx.session.clone()),
        ("ZYGO_SESSION_DIR".into(), ctx.session_dir.root.to_string_lossy().into_owned()),
        ("ZYGO_AGENT".into(), ctx.agent.as_str().into()),
        ("ZYGO_REPO".into(), ctx.repo.clone().unwrap_or_default()),
        ("ZYGO_WORK".into(), ctx.work.as_ref().map(|w| format!("{}:{}", w.source, w.id)).unwrap_or_default()),
        ("ZYGO_MAIN_ROLE".into(), ctx.effective_role.clone().unwrap_or_default()),
    ];
    if let Some(proxy) = &ctx.proxy {
        set.push(("ZYGO_URL".into(), proxy.url.to_string()));
    }
    set.extend(gateway_env(ctx));
    if let Some(ws) = &ctx.view.workspace {
        set.push(("ZYGO_WORKSPACE".into(), ws.member.ws_id.clone()));
        set.push(("ZYGO_PANE".into(), ws.member.pane.clone()));
    }
    crate::env::child_env(&ctx.env, &ctx.cfg, ctx.agent.spec(), &set).0
}

fn kill_group_and_child(child: &mut std::process::Child) {
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(child.id()) {
        // SAFETY: `child` leads its own process group (`process_group(0)`) and has not been reaped yet.
        unsafe { libc::kill(-pid, libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Checks whether a shared `agy` server is currently running (P2 premise failure).
/// Returns `true` only if `<program> server status` exits 0 with stdout containing `Status: running`
/// (case-insensitive) within `limit`; errors, timeouts, and other outputs return `false`.
pub fn shared_server_running(program: &Path, env: &Env, cwd: &Path, limit: Duration) -> bool {
    let mut cmd = Command::new(program);
    cmd.args(["server", "status"])
        .env_clear()
        .envs(env.0.iter().map(|(k, v)| (k, v)))
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let Ok(mut child) = cmd.spawn() else { return false };
    let stdout = child.stdout.take();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(o) = stdout {
            let _ = o.take(64 * 1024).read_to_end(&mut buf);
        }
        let _ = tx.send(buf);
    });
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                kill_group_and_child(&mut child);
                return false;
            }
        }
    };
    if !status.success() {
        return false;
    }
    let Ok(bytes) = rx.recv_timeout(Duration::from_millis(100)) else { return false };
    String::from_utf8_lossy(&bytes).to_ascii_lowercase().contains("status: running")
}

/// Proves before launch that `agy` reads the zygo gateway with `auth_method=gateway` (AP§8.3).
/// Runs `<agy> models` with the exact session environment and cwd, stdin null, for at most `limit`.
/// Ignores the exit code and output of `agy models`; passes iff `SessionStatus.genai_model_reads >= 1`.
pub fn prove_gateway(ctx: &LaunchCtx, limit: Duration) -> Result<(), String> {
    if ctx.transport != Transport::Proxy || ctx.proxy.is_none() {
        return Err(PROOF_FAILED.into());
    }
    let env = proxy_child_env(ctx);
    let mut cmd = Command::new(&ctx.program);
    cmd.arg("models")
        .env_clear()
        .envs(env.0.iter().map(|(k, v)| (k, v)))
        .current_dir(&ctx.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|_| PROOF_FAILED.to_string())?;
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                kill_group_and_child(&mut child);
                break;
            }
        }
    }
    let status = zygo_proxy::client::SessionClient::from_session_dir(&ctx.session_dir.root)
        .map_err(|_| PROOF_FAILED.to_string())?
        .timeout(Duration::from_secs(5))
        .status()
        .map_err(|_| PROOF_FAILED.to_string())?;
    if status.genai_model_reads >= 1 {
        Ok(())
    } else {
        Err(PROOF_FAILED.into())
    }
}

type Files = Vec<(String, Vec<u8>, bool)>;

pub fn adapter(zygo: PathBuf) -> Box<dyn AgentAdapter> {
    Box::new(Agy { zygo })
}

struct Agy {
    zygo: PathBuf,
}

fn plain_abs(path: &Path) -> String {
    zygo_core::paths::plain(path).to_string_lossy().into_owned()
}

fn create_private_dir(path: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn write_bundle_file(dir: &Path, rel: &str, bytes: &[u8], exec: bool) -> anyhow::Result<PathBuf> {
    let dest = rel.split('/').fold(dir.to_path_buf(), |p, s| p.join(s));
    if let Some(parent) = dest.parent() {
        create_private_dir(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(if exec { 0o755 } else { 0o600 });
    }
    let mut file = options.open(&dest)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    if exec {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(dest)
}

fn hook_prefix(zygo: &Path, session_root: &Path) -> String {
    #[cfg(unix)]
    {
        let z = crate::client::claude_code::shell_quote(zygo);
        let session = crate::client::claude_code::shell_quote(session_root);
        format!("env ZYGO_SESSION_DIR={session} ZYGO_AGENT=agy {z}")
    }
    #[cfg(not(unix))]
    {
        let z = format!("\"{}\"", plain_abs(zygo).replace('"', "\\\""));
        let session = format!("\"{}\"", plain_abs(session_root).replace('"', "\\\""));
        format!("set ZYGO_SESSION_DIR={session}&& set ZYGO_AGENT=agy&& {z}")
    }
}

fn write_core_plugin(plugins_dir: &Path, zygo: &Path, session_root: &Path) -> anyhow::Result<()> {
    let core_dir = plugins_dir.join("zygo");
    create_private_dir(&core_dir)?;
    write_bundle_file(&core_dir, "plugin.json", &serde_json::to_vec(&json!({ "name": "zygo", "version": env!("CARGO_PKG_VERSION") }))?, false)?;
    let mcp = json!({
        "mcpServers": {
            "zygo": {
                "command": plain_abs(zygo),
                "args": ["mcp", "--agent", "agy"],
                "env": {
                    "ZYGO_SESSION_DIR": plain_abs(session_root),
                    "ZYGO_AGENT": "agy"
                }
            }
        }
    });
    write_bundle_file(&core_dir, "mcp_config.json", &serde_json::to_vec_pretty(&mcp)?, false)?;
    let pfx = hook_prefix(zygo, session_root);
    let hooks = json!({
        "zygo": {
            "enabled": true,
            "SessionStart": [
                { "type": "command", "command": format!("{pfx} hook session-start --agent agy"), "timeout": 5 }
            ],
            "PreInvocation": [
                { "type": "command", "command": format!("{pfx} hook workspace --event prompt --agent agy"), "timeout": 5 }
            ],
            "PreToolUse": [
                {
                    "matcher": ".*",
                    "hooks": [
                        { "type": "command", "command": format!("{pfx} hook guard --agent agy"), "timeout": 5 }
                    ]
                }
            ],
            "PostToolUse": [
                {
                    "matcher": ".*",
                    "hooks": [
                        { "type": "command", "command": format!("{pfx} hook workspace --event tool-end --agent agy"), "timeout": 5 }
                    ]
                }
            ],
            "Stop": [
                { "type": "command", "command": format!("{pfx} hook workspace --event stop --agent agy"), "timeout": 5 }
            ]
        }
    });
    write_bundle_file(&core_dir, "hooks.json", &serde_json::to_vec_pretty(&hooks)?, false)?;
    Ok(())
}

fn frontmatter(text: &str) -> Option<(usize, usize, usize)> {
    let line = |at: usize| text[at..].find('\n').map_or(text.len(), |i| at + i + 1);
    let is_fence = |a: usize, b: usize| text[a..b].trim_end_matches(['\r', '\n']) == "---";
    let first = line(0);
    if first == text.len() || !is_fence(0, first) {
        return None;
    }
    let mut at = first;
    while at < text.len() {
        let end = line(at);
        if is_fence(at, end) {
            return Some((first, at, end));
        }
        at = end;
    }
    None
}

fn unquote(v: &str) -> String {
    match (v.strip_prefix('"').and_then(|r| r.strip_suffix('"')), v.strip_prefix('\'').and_then(|r| r.strip_suffix('\''))) {
        (Some(d), _) => d.replace("\\\"", "\"").replace("\\\\", "\\"),
        (_, Some(s)) => s.to_string(),
        _ => v.to_string(),
    }
}

fn markdown(text: &str) -> (Option<String>, &str) {
    let Some((a, b, end)) = frontmatter(text) else { return (None, text) };
    let description = text[a..b].lines().find_map(|l| l.strip_prefix("description:")).map(|v| unquote(v.trim()));
    (description, &text[end..])
}

fn rewrite_skill_name(text: &str, name: &str) -> String {
    let Some((a, b, _)) = frontmatter(text) else { return format!("---\nname: {name}\n---\n{text}") };
    let mut out = text[..a].to_string();
    let eol = if text[..a].ends_with("\r\n") { "\r\n" } else { "\n" };
    let mut done = false;
    for l in text[a..b].split_inclusive('\n') {
        if !done && l.starts_with("name:") {
            out.push_str(&format!("name: {name}{}", &l[l.trim_end_matches(['\r', '\n']).len()..]));
            done = true;
        } else {
            out.push_str(l);
        }
    }
    if !done {
        out.insert_str(a, &format!("name: {name}{eol}"));
    }
    out.push_str(&text[b..]);
    out
}

fn is_client_plugin(id: &zygo_plugins::select::PluginId) -> bool {
    id.plugin == "zygo" && id.marketplace == zygo_config::marketplace_pin::MARKETPLACE
}

fn read_plugin(ctx: &LaunchCtx, p: &DeliveredPlugin) -> anyhow::Result<Files> {
    let used = |rel: &str| {
        ["skills/", "commands/", "rules/", "bin/", "scripts/"].iter().any(|d| rel.starts_with(d))
            || matches!(rel, ".mcp.json" | ".claude-plugin/plugin.json")
    };
    p.entry
        .files
        .iter()
        .filter(|(rel, _)| used(rel))
        .map(|(rel, fe)| Ok((rel.clone(), store::read_verified(&ctx.paths.plugin_store, &p.entry, rel)?, fe.exec)))
        .collect()
}

fn homepage(files: &Files) -> Option<String> {
    let (_, b, _) = files.iter().find(|(r, _, _)| r == ".claude-plugin/plugin.json")?;
    serde_json::from_slice::<Value>(b).ok()?.get("homepage")?.as_str().map(str::to_string)
}

fn claim(claimed: &mut BTreeMap<(&'static str, String), String>, lines: &mut Vec<String>, kind: &'static str, key: &str, id: &str) -> bool {
    match claimed.get(&(kind, key.to_string())) {
        Some(from) => {
            lines.push(format!("plugin {id}: {kind} {} already delivered from {from}", zygo_core::esc(key)));
            false
        }
        None => {
            claimed.insert((kind, key.to_string()), id.to_string());
            true
        }
    }
}

fn install_delivered_plugin(
    plugins_dir: &Path,
    p: &DeliveredPlugin,
    files: &Files,
    search: Option<&std::ffi::OsStr>,
    claimed: &mut BTreeMap<(&'static str, String), String>,
    lines: &mut Vec<String>,
) -> anyhow::Result<()> {
    let id = p.id.to_string();
    let plugin = &p.id.plugin;
    let is_core = is_client_plugin(&p.id);
    let dir_name = if is_core { "zygo".to_string() } else { format!("zygo-plugin-{}-{plugin}", p.id.marketplace) };
    let pdir = plugins_dir.join(&dir_name);
    create_private_dir(&pdir)?;
    if !is_core {
        let ver = if p.entry.version.is_empty() { "0.0.0" } else { p.entry.version.as_str() };
        write_bundle_file(&pdir, "plugin.json", &serde_json::to_vec(&json!({ "name": plugin, "version": ver }))?, false)?;
    }

    // Copy skills (namespaced on collision)
    let skills: BTreeSet<&str> =
        files.iter().filter_map(|(r, _, _)| r.strip_prefix("skills/")?.strip_suffix("/SKILL.md")).filter(|s| !s.contains('/')).collect();
    let mut written_skills: BTreeSet<String> = BTreeSet::new();
    for skill in skills {
        let key = format!("{plugin}-{skill}");
        if !claim(claimed, lines, "skill", &key, &id) {
            continue;
        }
        let prefix = format!("skills/{skill}/");
        for (rel, bytes, exec) in files.iter().filter(|(r, _, _)| r.starts_with(&prefix)) {
            let rest = &rel[prefix.len()..];
            let dest = format!("skills/{key}/{rest}");
            let bytes = if rest == "SKILL.md" { rewrite_skill_name(&String::from_utf8_lossy(bytes), &key).into_bytes() } else { bytes.clone() };
            write_bundle_file(&pdir, &dest, &bytes, *exec)?;
        }
        written_skills.insert(key);
    }

    // Convert commands/<cmd>.md to skills/<plugin>-<cmd>/SKILL.md if not already present.
    for (rel, bytes, _) in files {
        let Some(name) = rel.strip_prefix("commands/").and_then(|f| f.strip_suffix(".md")).filter(|n| !n.contains('/')) else {
            continue;
        };
        let key = format!("{plugin}-{name}");
        if written_skills.contains(&key) || !claim(claimed, lines, "skill", &key, &id) {
            continue;
        }
        let text = String::from_utf8_lossy(bytes);
        let (description, body) = markdown(&text);
        let desc = description.unwrap_or_else(|| format!("Run the {plugin} {name} command."));
        let desc_json = serde_json::to_string(&desc)?;
        let skill_md = format!("---\nname: {key}\ndescription: {desc_json}\n---\n{body}");
        write_bundle_file(&pdir, &format!("skills/{key}/SKILL.md"), skill_md.as_bytes(), false)?;
        written_skills.insert(key);
    }

    // Copy rules, bin, scripts preserving exec bits on bin/scripts.
    for (rel, bytes, exec) in files.iter().filter(|(r, _, _)| ["rules/", "bin/", "scripts/"].iter().any(|d| r.starts_with(d))) {
        write_bundle_file(&pdir, rel, bytes, *exec)?;
    }

    // Convert .mcp.json -> mcp_config.json with ${CLAUDE_PLUGIN_ROOT} substituted.
    if let Some((_, mcp_bytes, _)) = files.iter().find(|(r, _, _)| r == ".mcp.json")
        && let Ok(v) = serde_json::from_slice::<Value>(mcp_bytes)
    {
        let servers = v.get("mcpServers").filter(|s| s.is_object()).unwrap_or(&v);
        let home = homepage(files);
        let here = plain_abs(&pdir);
        let sub = |s: &str| s.replace(ROOT_VAR, &here);
        let mut out_servers = Map::new();
        let mut missing: Vec<&str> = Vec::new();
        for (name, s) in servers.as_object().into_iter().flatten() {
            let server_key = format!("{plugin}-{name}");
            if let Some(url) = s.get("url").or_else(|| s.get("serverUrl")).and_then(Value::as_str) {
                if !claim(claimed, lines, "mcp", &server_key, &id) {
                    continue;
                }
                let mut entry = Map::from_iter([("url".to_string(), json!(sub(url)))]);
                if let Some(headers) = s.get("headers").and_then(Value::as_object) {
                    let h: Map<String, Value> = headers.iter().filter_map(|(k, v)| Some((k.clone(), json!(sub(v.as_str()?))))).collect();
                    if !h.is_empty() {
                        entry.insert("headers".into(), Value::Object(h));
                    }
                }
                out_servers.insert(server_key, Value::Object(entry));
                continue;
            }
            let Some(command) = s.get("command").and_then(Value::as_str) else { continue };
            if !command_found(command, &pdir, search) {
                if !missing.contains(&command) {
                    missing.push(command);
                    lines.push(match &home {
                        Some(h) => format!("plugin {id}: {} not found ({})", zygo_core::esc(command), zygo_core::esc(h)),
                        None => format!("plugin {id}: {} not found", zygo_core::esc(command)),
                    });
                }
                continue;
            }
            if !claim(claimed, lines, "mcp", &server_key, &id) {
                continue;
            }
            let cmd = sub(command);
            let args: Vec<String> = s.get("args").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(sub).collect();
            let mut entry = Map::from_iter([("command".to_string(), json!(cmd)), ("args".to_string(), json!(args))]);
            let env: Map<String, Value> = s
                .get("env")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(k, v)| Some((k.clone(), json!(sub(v.as_str()?)))))
                .collect();
            if !env.is_empty() {
                entry.insert("env".into(), Value::Object(env));
            }
            out_servers.insert(server_key, Value::Object(entry));
        }
        if !out_servers.is_empty() {
            write_bundle_file(&pdir, "mcp_config.json", &serde_json::to_vec_pretty(&json!({ "mcpServers": out_servers }))?, false)?;
        }
    }
    Ok(())
}

fn deliver_bundle(ctx: &LaunchCtx, plugins_dir: &Path) -> anyhow::Result<(Vec<String>, Vec<String>, BTreeSet<String>)> {
    let mut lines = Vec::new();
    let mut log = Vec::new();
    let mut installed = BTreeSet::new();
    let Some(x) = ctx.plugins.get::<Delivered>() else {
        return Ok((lines, log, installed));
    };
    lines.extend(x.lines.iter().cloned());
    log.extend(x.details.iter().cloned());
    let mut claimed: BTreeMap<(&'static str, String), String> = BTreeMap::new();
    let search = ctx.env.get("PATH");
    for p in &x.plugins {
        let Ok(files) = read_plugin(ctx, p) else {
            log.push(format!("plugin {}: store copy differs from its manifest; run zygo plugins sync", p.id));
            continue;
        };
        let files = if is_client_plugin(&p.id) { files.into_iter().filter(|(r, _, _)| r.starts_with("skills/")).collect() } else { files };
        install_delivered_plugin(plugins_dir, p, &files, search, &mut claimed, &mut lines)?;
        installed.insert(p.id.to_string());
    }
    Ok((lines, log, installed))
}

impl AgentAdapter for Agy {
    fn agent(&self) -> Agent {
        ID.parse().expect("registered agy client")
    }

    fn program(&self) -> &str {
        "agy"
    }

    fn install_hint(&self) -> &str {
        self.agent().spec().install_hint
    }

    fn picked_model(&self, _args: &[String]) -> Option<String> {
        None
    }

    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        if (ctx.transport == Transport::Proxy) != ctx.proxy.is_some() {
            anyhow::bail!("agy proxy mode requires a proxy connection");
        }
        if ctx.transport == Transport::Proxy {
            if has_server_arg(&ctx.args) {
                anyhow::bail!("agy --server is not available with a profile");
            }
            if matches!(resume_target(&ctx.args, None), Some(ResumeTarget::Continue | ResumeTarget::MissingId)) {
                anyhow::bail!("name the conversation: --conversation <id>");
            }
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
            Some(path) => serde_json::from_slice::<Value>(&std::fs::read(ctx.cwd.join(path))?)?,
            None => json!({}),
        };
        let object = merged.as_object_mut().ok_or_else(|| anyhow::anyhow!("agy settings must be a JSON object"))?;
        let command = format!("{} hook statusline", hook_prefix(&self.zygo, &ctx.session_dir.root));
        object.insert("statusLine".into(), json!({"type":"command","command":command,"enabled":true}));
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

        // Materialize per-session `.agents/plugins/` under `<session_dir>/agy` and attach via `--add-dir`.
        let bundle_root = ctx.session_dir.root.join(BUNDLE_SUBDIR);
        let plugins_dir = bundle_root.join(".agents").join("plugins");
        if plugins_dir.exists() {
            let _ = std::fs::remove_dir_all(&plugins_dir);
        }
        create_private_dir(&plugins_dir)?;
        write_core_plugin(&plugins_dir, &self.zygo, &ctx.session_dir.root)?;
        let (lines, log, installed) = deliver_bundle(ctx, &plugins_dir)?;
        crate::adapter::retain_work_size_from(&ctx.session_dir, &installed);

        let mut args = vec!["--settings".into(), settings.to_string_lossy().into_owned(), "--add-dir".into(), plain_abs(&bundle_root)];
        if ctx.transport == Transport::Proxy {
            if !forwarded.iter().any(|a| a == "--no-server") {
                args.push("--no-server".into());
            }
            if !has_model_flag(&forwarded) {
                args.push("--model".into());
                args.push(ctx.config.main_role.clone());
            }
        }
        if ctx.yolo && !forwarded.iter().any(|a| a == "--dangerously-skip-permissions") {
            args.push("--dangerously-skip-permissions".into());
        }
        args.extend(forwarded);
        let env = if ctx.transport == Transport::Proxy { gateway_env(ctx) } else { vec![] };
        Ok(ChildSpec { args, env, lines, log })
    }

    fn deliver_plugins(&self, req: &PluginRequest<'_>) -> PluginDelivery {
        crate::adapter::converted_delivery(req)
    }

    fn preflight(&self, _ctx: &LaunchCtx) -> Result<(), Preflight> {
        Ok(())
    }

    fn refusal(&self, ctx: &LaunchCtx) -> Option<String> {
        if (ctx.transport == Transport::Proxy) != ctx.proxy.is_some() {
            return Some("agy proxy mode requires a proxy connection".into());
        }
        if ctx.transport == Transport::Proxy {
            if has_server_arg(&ctx.args) {
                return Some("agy --server is not available with a profile".into());
            }
            if matches!(resume_target(&ctx.args, None), Some(ResumeTarget::Continue | ResumeTarget::MissingId)) {
                return Some("name the conversation: --conversation <id>".into());
            }
        }
        None
    }

    fn has_session_arg(&self, args: &[String]) -> bool {
        before_double_dash(args).iter().any(|a| {
            matches!(a.as_str(), "--conversation" | "-r" | "--resume" | "-c" | "--continue")
                || a.starts_with("--conversation=")
                || a.starts_with("--resume=")
        })
    }

    fn resume_args(&self, id: &str) -> Vec<String> {
        vec!["--conversation".into(), id.into()]
    }
}
