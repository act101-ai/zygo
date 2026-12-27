use std::io::{Read, Write};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Instant;

use zygo_core::esc;
use zygo_core::hook::{guarded, HookFn, HookInput, HookOutput};
use zygo_core::module::Toggles;
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_hooks::statusline;
use zygo_plugin_host::hook_reply::contract_keys;
use zygo_plugin_host::session::Session;
use zygo_plugin_host::{Call, GitBuilder, Outcome, Point, Reply};

pub struct Hook {
    pub name: &'static str,
    pub run: HookFn,
    /// False for `token` (apiKeyHelper gives no stdin) and for `statusline`, which reads its own stdin with a
    /// bound (AU24).
    pub reads_stdin: bool,
}

pub static TABLE: &[Hook] = &[
    Hook { name: "token", run: zygo_hooks::token::run, reads_stdin: false },
    Hook { name: STATUSLINE, run: statusline_hud, reads_stdin: false },
    Hook { name: "trim", run: zygo_hooks::trim::run, reads_stdin: true },
    Hook { name: "session-start", run: zygo_hooks::session_start::run, reads_stdin: true },
    Hook { name: "execute-run", run: zygo_hooks::execute_run::run, reads_stdin: true },
    Hook { name: "prompt", run: prompt_hook, reads_stdin: true },
    Hook { name: "pre-compact", run: zygo_hooks::pre_compact::run, reads_stdin: true },
    Hook { name: WORK, run: zygo_work::hooks::run, reads_stdin: true },
    Hook { name: "guard", run: guard_hook, reads_stdin: true },
    Hook { name: "workspace", run: workspace_hook, reads_stdin: true },
];

pub use zygo_core::hook::error_line;

/// How long the second `SubagentStop` waits after SIGTERM before SIGKILL (D70 item 3); with the wait after SIGKILL,
/// well inside the hook limit.
const BG_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// `zygo hook guard` (§13.4, D70): `PreToolUse` runs the guards of `zygo_work::guards`, then the rewrite of a
/// subagent's background `Bash` call (`zygo_hooks::bg::pre_tool`), which keeps a refusal as it is; `SubagentStop`
/// blocks a first stop with running background tasks of the subagent and kills their process groups at the second
/// (`zygo_hooks::bg::subagent_stop`); `PostToolUse` of a subagent's `Bash` call records the live members of its group
/// (`zygo_hooks::bg::post_tool`). Outside a session it does nothing.
fn guard_hook(input: &HookInput) -> anyhow::Result<HookOutput> {
    let Some(sd) = session_dir_from_env() else { return Ok(HookOutput::None) };
    match input.event.as_deref() {
        Some("SubagentStop") => Ok(zygo_hooks::bg::subagent_stop(input, &sd, BG_GRACE)),
        Some("PostToolUse") => {
            zygo_hooks::bg::post_tool(input, &sd);
            Ok(HookOutput::None)
        }
        _ => {
            let out = zygo_work::guards::run(input)?;
            match std::env::current_exe() {
                Ok(zygo) => Ok(zygo_hooks::bg::pre_tool(out, input, &sd, &zygo)),
                Err(_) => Ok(out),
            }
        }
    }
}

/// `zygo bg-mark <file>` (D70 item 1): the record of the process group of the calling shell; silent, exit 0, so the
/// command after the mark line always runs. Windows has no process groups and no mark line.
pub fn bg_mark(file: &std::path::Path) -> i32 {
    #[cfg(unix)]
    zygo_hooks::bg::mark(file);
    #[cfg(not(unix))]
    let _ = file;
    0
}

/// The name of the status line hook in `TABLE`.
const STATUSLINE: &str = "statusline";

/// `zygo hook statusline` (H§7): the HUD on stdout, line 1 and, when it has content, line 2 (SL§6.2), with no final
/// newline. Without `ZYGO_SESSION_DIR` it prints nothing (H§6.8). This is the one place that reads the real
/// environment, the real stdin and the terminal for the HUD. The version compare of segment 16 (K§6.5.5) is
/// `update::newer`, the semver compare of `zygo update`. The settings come from `overrides.json`, then `view.json`
/// (SL§6.5): the hook reads the two files by their own rules (`Overrides::load`: a regular file only;
/// `SessionView::load`: a FIFO does not make the read wait) and loads no config (SL-C4); the icon set takes their
/// `icons` key (SL-D7).
fn statusline_hud(_input: &HookInput) -> anyhow::Result<HookOutput> {
    statusline_with_stdin(Box::new(std::io::stdin()))
}

fn statusline_with_stdin(stdin: Box<dyn Read + Send + 'static>) -> anyhow::Result<HookOutput> {
    let start = Instant::now();
    let env = |key: &str| std::env::var_os(key);
    let Some(root) = env("ZYGO_SESSION_DIR").filter(|v| !v.is_empty()).map(PathBuf::from) else {
        return Ok(HookOutput::None);
    };
    let dir = SessionDir::new(root);
    let (source, width) = statusline::data::width_source(&env, &statusline::width::tty_columns);
    statusline::data::log_width(&dir, source, width);
    let data = statusline::data::collect(stdin, &dir.root, &Paths::from_env(), &env, start + statusline::BOUND, &super::update::newer);
    let settings = statusline::settings(&Overrides::load(&dir), data.view.as_ref());
    let render_env = statusline::render::RenderEnv::from_env(&env, &settings);
    Ok(HookOutput::Text(statusline::render::render(&data, &render_env, &settings)))
}

/// `zygo hook prompt` (§17.1, W§9.1): the registered dispatcher, the paths and the real environment for
/// `prompt::run_in_env`, which reads `ZYGO_WORKSPACE` only after a verb panicked (H1 attempt-2 review round 4, T2).
fn prompt_hook(input: &HookInput) -> anyhow::Result<HookOutput> {
    zygo_hooks::prompt::run_in_env(input, zygo_core::hook::slash_dispatch(), zygo_hooks::prompt::HOOK_DEADLINE, &Paths::from_env(), &|k| {
        std::env::var_os(k)
    })
}

/// The name of the member hook in `TABLE`. Its code is the hook `workspace` of the plugin `zygo-workspace` (PH-23);
/// the core part is [`workspace_hook`], and the plugin pass of `run` does not run it a second time.
const WORKSPACE: &str = "workspace";

/// The name of the hook `work` in `TABLE`: its code is the hook `work` of the plugin `zygo-work`, called by the core's
/// work seam (`zygo_work::hooks::run_with`, PH-24) with the facts of the call; the plugin pass of `run` does not run
/// it a second time.
const WORK: &str = "work";

/// `zygo hook workspace --event <event>` (workspaces design W§9.1, H1 D18; PH-23). The core keeps the parts that are
/// its own: `--event` is required and must be one of `workspace::EVENTS`; a `prompt` line that `zygo hook prompt`
/// consumes ends here (D4, R1: the rule is the core dispatcher's, `prompt::consumes`); no or an empty
/// `ZYGO_SESSION_DIR` gives nothing. Then the plugin hooks `workspace` run with the CLI event (the client's
/// `hook_event_name` does not name the member event) and their replies give the output by the rules of
/// [`workspace_output`].
fn workspace_hook(input: &HookInput) -> anyhow::Result<HookOutput> {
    let Some(event) = input.cli_event.as_deref() else { anyhow::bail!("workspace: --event is required") };
    if !zygo_hooks::workspace::EVENTS.contains(&event) {
        anyhow::bail!("workspace: unknown event \"{}\"", esc(event));
    }
    let consumed = |p: &str| zygo_hooks::prompt::consumes(p, zygo_core::hook::slash_dispatch());
    if event == "prompt" && input.raw.get("prompt").and_then(serde_json::Value::as_str).is_some_and(consumed) {
        return Ok(HookOutput::None);
    }
    let Some(sd) = session_dir_from_env() else { return Ok(HookOutput::None) };
    // The refusals of the old core hook (W§9.1, C6): a folder that is relative, a link or not a folder, and a member
    // session that has no plugin set to run the member code. Each is the one error line.
    zygo_hooks::workspace::check_folder(&sd)?;
    let paths = Paths::from_env();
    let ctx = HookCtx { session_dir: &sd, paths: &paths };
    zygo_hooks::workspace::peer_preflight(event, &input.raw, &sd, &paths);
    let output = match plugin_texts(WORKSPACE, event, input, &ctx) {
        Some(texts) => workspace_output(event, texts, &ctx),
        None if ActiveSet::load(&sd).is_none() && zygo_hooks::workspace::read_view(&sd).ok().flatten().is_some_and(|v| v.workspace.is_some()) => {
            anyhow::bail!("workspace: this member session has no readable plugins.json; the member hook did not run")
        }
        None => Ok(HookOutput::None),
    };
    // S§8.1 rows 1 and 2, S-C1: the sync child starts after the replies are merged and prints nothing. The plugin
    // `zygo-mail` holds the gate (the host has no plugin-to-plugin call, so the core makes the call).
    if let Ok(zygo) = std::env::current_exe() {
        zygo_hooks::mail::start_for_event(&sd, &paths, &zygo, event, &input.raw, None, None);
    }
    if input.agent.spec().id == "agy"
        && event == "prompt"
        && let Some(style) = zygo_hooks::agy_style::pre_invocation_style_reply(&sd, &input.raw)
    {
        return match output {
            Ok(HookOutput::None) => Ok(HookOutput::Json(style)),
            Ok(HookOutput::Json(serde_json::Value::Object(mut obj))) => {
                if let serde_json::Value::Object(s) = style {
                    if let (Some(serde_json::Value::Array(existing)), Some(serde_json::Value::Array(added))) =
                        (obj.get_mut("injectSteps"), s.get("injectSteps"))
                    {
                        existing.extend(added.iter().cloned());
                        let mut rest = s;
                        rest.remove("injectSteps");
                        merge(&mut obj, rest);
                    } else {
                        merge(&mut obj, s);
                    }
                }
                Ok(HookOutput::Json(serde_json::Value::Object(obj)))
            }
            Ok(other) => Ok(other),
            Err(e) => Err(e),
        };
    }
    output
}

/// The event whose member hook reply is plain text (FX-33): the OpenCode plugin's `chat.message` call takes the
/// delivery line as it is.
const TEXT_EVENT: &str = "message";

/// The output of the replies of the plugin hooks `workspace` (PH-23): a reply that starts with a line feed is the
/// error of the call, the one stderr line of C6 (the rest of the text); a JSON object keeps the keys of the client
/// contract and is merged as in [`run_plugin_hooks`]; for the event [`TEXT_EVENT`] the first reply that is no JSON
/// object is the plain text output, on one line (`esc`: the OpenCode plugin reads the first line only); any other reply is
/// dropped with one session-log line. Each text passes the scrub of module text (PH§6.16); the texts of JSON objects
/// keep their line feeds (`esc_lines`, D6).
fn workspace_output(event: &str, texts: Vec<(String, String)>, ctx: &HookCtx) -> anyhow::Result<HookOutput> {
    let mut objects = Vec::new();
    let mut plain = None;
    for (label, text) in texts {
        if let Some(e) = text.strip_prefix('\n') {
            anyhow::bail!("{}", esc(e));
        }
        match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(serde_json::Value::Object(m)) => objects.push(contract_keys(m)),
            _ if event == TEXT_EVENT => {
                plain.get_or_insert_with(|| esc(&text));
            }
            _ => ctx.session_dir.append_log(&format!("plugin {label}: hook {WORKSPACE}: the reply is not a JSON object; output dropped")),
        }
    }
    Ok(match (plain, objects.is_empty()) {
        (Some(t), true) => HookOutput::Text(t),
        _ => output_of(merge_all(objects)),
    })
}

/// The text keys whose values of two replies are joined, core text first, with a newline. Any other key keeps the
/// value of the first reply that gives it.
const JOINED: &[&str] = &["additionalContext", "systemMessage", "reason", "stopReason", "permissionDecisionReason"];

/// What a plugin hook call needs besides its input: the session folder and the user's paths (usage store, plugin
/// cache, data root).
pub struct HookCtx<'a> {
    pub session_dir: &'a SessionDir,
    pub paths: &'a Paths,
}

/// The merged output of each plugin hook of `name`, in contribution order (PH§6.3 row "Hook"): each reply is a JSON
/// object that keeps the keys of the client contract, with each text through the scrub of module text
/// ([`zygo_core::esc_lines`], D6, PH§6.16: line feeds stay, other control characters are escaped). A fault is an absent contribution: the host writes its log line and counts it
/// (PH§6.5). A session with no `plugins.json`, or with no plugin, gives `None` and starts no engine. A plugin whose
/// `[features]` toggle is off is not called (D21).
pub fn run_plugin_hooks(name: &str, input: &HookInput, ctx: &HookCtx) -> HookOutput {
    match plugin_replies(name, input, ctx) {
        Some(replies) => output_of(merge_all(replies)),
        None => HookOutput::None,
    }
}

/// The replies of the plugin hooks of `name`, each one a scrubbed object; `None` when the session has no plugin hook of
/// that name.
fn plugin_replies(name: &str, input: &HookInput, ctx: &HookCtx) -> Option<Vec<serde_json::Map<String, serde_json::Value>>> {
    let event = input.event.clone().or_else(|| input.cli_event.clone()).unwrap_or_default();
    let mut replies = Vec::new();
    for (label, text) in plugin_texts(name, &event, input, ctx)? {
        match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(serde_json::Value::Object(m)) => replies.push(contract_keys(m)),
            _ => ctx.session_dir.append_log(&format!("plugin {label}: hook {}: the reply is not a JSON object; output dropped", esc(name))),
        }
    }
    Some(replies)
}

/// The reply texts of the plugin hooks of `name` for the event `event`, in contribution order, each with the label of
/// its plugin; a call that gives no reply or a fault gives none. `None` when the session has no plugin hook of that
/// name.
fn plugin_texts(name: &str, event: &str, input: &HookInput, ctx: &HookCtx) -> Option<Vec<(String, String)>> {
    let active = ActiveSet::load(ctx.session_dir).filter(|s| !s.plugins.is_empty())?;
    if !zygo_plugin_host::session::active_declares_point(ctx.session_dir, &active, Point::Hook, Some(name)) {
        return None;
    }
    let git: GitBuilder = zygo_plugin_host::hardened_git();
    let mut session = Session::open(ctx.session_dir, ctx.paths, git);
    let toggle_on = |key: &str| toggle_on(&active, ctx.session_dir, key);
    let mut hooks: Vec<_> = session.contributions(Point::Hook, &toggle_on).into_iter().filter(|c| c.name == name).collect();
    if let Some(owner) = zygo_plugin_host::first_party::hook_owner(name) {
        // The core routes this hook to its first-party owner only (D64); a line for a hook of another plugin is logged.
        let (kept, dropped) = session.first_party_hooks(owner, name);
        for line in &dropped {
            ctx.session_dir.append_log(line);
        }
        hooks.retain(|h| kept.iter().any(|k| k.plugin == h.plugin));
    }
    if hooks.is_empty() {
        return None;
    }
    let payload = input.raw.to_string();
    let mut texts = Vec::new();
    for c in &hooks {
        let Outcome::Contributed(Reply::Hook(Some(text))) = session.call(c, Call::Hook { event: event.to_string(), payload: payload.clone() }) else {
            continue;
        };
        let label = active.plugins.iter().find(|p| p.name == c.plugin).map_or_else(|| c.plugin.clone(), |p| p.label());
        texts.push((label, text));
    }
    Some(texts)
}

/// The effective value of the `[features]` key `key` of a plugin toggle (D21): for a key of `toggle_keys`, the rule of
/// `Toggles::on` over the launch values of `plugins.json`, the session view and the session overrides; for any other
/// key, the launch value.
fn toggle_on(active: &ActiveSet, sd: &SessionDir, key: &str) -> bool {
    let launch = active.toggles.iter().any(|t| t == key);
    if zygo_core::module::toggle_key(key).is_none() {
        return launch;
    }
    let config = |k: &str| Some(active.toggles.iter().any(|t| t == k));
    let view_value = SessionView::load(sd).ok();
    let view = || view_value.as_ref();
    let overrides_value = Overrides::load(sd);
    let overrides = || Some(&overrides_value);
    Toggles::new(&config, &view, &overrides).key_on(key).unwrap_or(launch)
}

/// `b` merged into `a`: a key that `a` lacks is added; two objects merge at depth; two texts of a [`JOINED`] key are
/// joined with a newline, `a` first; any other key keeps the value of `a`.
fn merge(a: &mut serde_json::Map<String, serde_json::Value>, b: serde_json::Map<String, serde_json::Value>) {
    use serde_json::Value;
    for (k, v) in b {
        match (a.get_mut(&k), v) {
            (None, v) => {
                a.insert(k, v);
            }
            (Some(Value::Object(x)), Value::Object(y)) => merge(x, y),
            (Some(Value::String(x)), Value::String(y)) if JOINED.contains(&k.as_str()) => {
                x.push('\n');
                x.push_str(&y);
            }
            _ => {}
        }
    }
}

fn merge_all(replies: Vec<serde_json::Map<String, serde_json::Value>>) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    for r in replies {
        merge(&mut out, r);
    }
    out
}

fn output_of(m: serde_json::Map<String, serde_json::Value>) -> HookOutput {
    if m.is_empty() {
        HookOutput::None
    } else {
        HookOutput::Json(serde_json::Value::Object(m))
    }
}

/// The stdout of a core hook, then the plugin output merged after it (PH§6.3 order rule: core first). A core output
/// that is not a JSON object stays as it is, and the plugin output is not added: one stdout holds one reply.
fn with_plugins(core: String, plugins: HookOutput) -> String {
    let HookOutput::Json(serde_json::Value::Object(p)) = plugins else { return core };
    if core.is_empty() {
        return serde_json::Value::Object(p).to_string();
    }
    match serde_json::from_str::<serde_json::Value>(&core) {
        Ok(serde_json::Value::Object(mut c)) => {
            merge(&mut c, p);
            serde_json::Value::Object(c).to_string()
        }
        _ => {
            error_line("plugin hook output dropped: the core output of this hook is not a JSON object");
            core
        }
    }
}

/// The session folder of a hook process: `ZYGO_SESSION_DIR`, when set and not empty.
fn session_dir_from_env() -> Option<SessionDir> {
    std::env::var_os("ZYGO_SESSION_DIR").filter(|v| !v.is_empty()).map(|v| SessionDir::new(PathBuf::from(v)))
}

/// Whether the session of `sd` names a plugin: only then does a hook process open the plugin host.
fn has_plugins(sd: Option<&SessionDir>) -> bool {
    sd.and_then(ActiveSet::load).is_some_and(|s| !s.plugins.is_empty())
}

/// The plugin hooks of `name` for the stdin `stdin`, inside `guarded`: a panic or an error gives one stderr line and
/// no output (C6). `None` when the session has no plugin hook of that name.
fn guarded_plugins(name: &str, agent: Agent, event: &Option<String>, sd: &SessionDir, stdin: &[u8]) -> Option<HookOutput> {
    let out = std::cell::RefCell::new(Some(HookOutput::None));
    let paths = Paths::from_env();
    let _ = guarded(
        &|b| {
            let mut i = HookInput::parse(agent, b)?;
            i.cli_event = event.clone();
            *out.borrow_mut() = plugin_replies(name, &i, &HookCtx { session_dir: sd, paths: &paths }).map(|r| output_of(merge_all(r)));
            Ok(HookOutput::None)
        },
        stdin,
    );
    out.into_inner()
}

#[cfg(test)]
mod agy_identity_tests {
    use super::*;

    #[test]
    fn agy_callback_rejects_null_and_mismatches() {
        let dir = tempfile::tempdir().unwrap();
        let sd = SessionDir::new(dir.path().to_path_buf());
        assert!(!agy_callback_allowed(&sd, br#"{"session_id":null,"conversation_id":null}"#, true, false));
        assert!(!agy_callback_allowed(&sd, br#"{"session_id":"11111111-1111-4111-8111-111111111111","conversation_id":null}"#, true, false));
        let a = br#"{"session_id":"11111111-1111-4111-8111-111111111111","conversation_id":"11111111-1111-4111-8111-111111111111"}"#;
        let b = br#"{"session_id":"22222222-2222-4222-8222-222222222222","conversation_id":"22222222-2222-4222-8222-222222222222"}"#;
        assert!(agy_callback_allowed(&sd, a, true, false));
        assert!(!agy_callback_allowed(&sd, b, true, false));
        assert!(agy_callback_allowed(&sd, a, true, false));
        // Child PreToolUse (guard) is allowed when rootConversationId matches the bound main conversation.
        let child_of_a = br#"{"rootConversationId":"11111111-1111-4111-8111-111111111111","conversationId":"33333333-3333-4333-8333-333333333333"}"#;
        let child_of_b = br#"{"rootConversationId":"22222222-2222-4222-8222-222222222222","conversationId":"33333333-3333-4333-8333-333333333333"}"#;
        assert!(agy_callback_allowed(&sd, child_of_a, false, true));
        assert!(!agy_callback_allowed(&sd, child_of_a, false, false));
        assert!(!agy_callback_allowed(&sd, child_of_b, false, true));
    }
}

fn agy_main_conversation_id(bytes: &[u8], statusline: bool) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let key = if statusline { "session_id" } else { "rootConversationId" };
    let id = v.get(key)?.as_str()?.trim();
    (!id.is_empty()).then(|| id.to_ascii_lowercase())
}

/// AP§9.1: record `Transport::Proxy` and the session's profile in `ResumeTransportStore` for the main conversation ID.
fn record_agy_proxy_mode(sd: &SessionDir, paths: &Paths, bytes: &[u8], statusline: bool) {
    let Ok(view) = SessionView::load(sd) else { return };
    if view.transport != zygo_core::Transport::Proxy {
        return;
    }
    let Some(id) = agy_main_conversation_id(bytes, statusline) else { return };
    let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()).map(PathBuf::from) else { return };
    let Some(store_path) = zygo_core::resume_transport::normalize_store_path(home.join(".gemini/antigravity-cli")) else { return };
    let Ok(key) = zygo_core::resume_transport::Key::new(view.agent.as_str(), &store_path, &id) else { return };
    let _ = zygo_core::resume_transport::ResumeTransportStore::at(paths).record_proxy_mode(&key, view.profile);
}

fn agy_callback_allowed(sd: &SessionDir, bytes: &[u8], statusline: bool, allow_child: bool) -> bool {
    serde_json::from_slice::<serde_json::Value>(bytes)
        .ok()
        .and_then(|v| {
            let (session_key, conversation_key) =
                if statusline { ("session_id", "conversation_id") } else { ("rootConversationId", "conversationId") };
            let session = v.get(session_key)?.as_str()?;
            let conversation = v.get(conversation_key)?.as_str()?;
            if allow_child && !statusline {
                sd.bind_agy_identity(session, session).ok()
            } else {
                sd.bind_agy_identity(session, conversation).ok()
            }
        })
        .unwrap_or(false)
}

/// `zygo hook <name>`: always exit 0 (C6).
pub fn run(name: &str, agent: Option<&str>, event: Option<String>) -> i32 {
    let agent = match agent {
        Some(a) => match Agent::from_str(a) {
            Ok(a) => a,
            Err(e) => {
                error_line(&format!("{e:#}"));
                return 0;
            }
        },
        None => std::env::var("ZYGO_AGENT").ok().and_then(|a| Agent::from_str(&a).ok()).unwrap_or(Agent::DEFAULT),
    };
    let agy = agent.spec().id == "agy";
    let mut agy_stdin = None;
    if agy {
        let Some(sd) = session_dir_from_env() else { return 0 };
        if name == "token" {
            return 0;
        }
        let bytes = if name == STATUSLINE {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = std::io::stdin().take(65537).read_to_end(&mut bytes);
                let _ = tx.send(bytes);
            });
            match rx.recv_timeout(std::time::Duration::from_millis(200)) {
                Ok(bytes) if bytes.len() <= 65536 => bytes,
                _ => return 0,
            }
        } else {
            let mut bytes = Vec::new();
            if std::io::stdin().read_to_end(&mut bytes).is_err() {
                return 0;
            }
            bytes
        };
        if name == STATUSLINE && zygo_workspace::selection::identity_pending(&sd) {
            return 0;
        }
        if !agy_callback_allowed(&sd, &bytes, name == STATUSLINE, name == "guard") {
            return 0;
        }
        if name != STATUSLINE && name != "guard" && zygo_workspace::selection::identity_pending(&sd) {
            let Some(id) = agy_main_conversation_id(&bytes, false) else { return 0 };
            let cwd = serde_json::from_slice::<serde_json::Value>(&bytes)
                .ok()
                .and_then(|v| v.get("cwd").and_then(|v| v.as_str()).map(PathBuf::from))
                .filter(|p| p.is_absolute())
                .or_else(|| std::env::current_dir().ok());
            let requested = std::env::var_os("ZYGO_CHECKOUT_REQUESTED").is_some_and(|v| v == "1");
            match zygo_workspace::selection::bind_identity_at(&sd, &Paths::from_env(), &id, cwd.as_deref(), requested) {
                Ok(true) if !zygo_workspace::selection::identity_pending(&sd) => {}
                Ok(_) => return 0,
                Err(e) => {
                    error_line(&format!("{e:#}; return to the saved checkout and retry"));
                    return 0;
                }
            }
        }
        record_agy_proxy_mode(&sd, &Paths::from_env(), &bytes, name == STATUSLINE);
        agy_stdin = Some(bytes);
    }
    if name == STATUSLINE && session_dir_from_env().is_some_and(|sd| zygo_workspace::selection::identity_pending(&sd)) {
        return 0;
    }
    // The session folder of the plugin hooks, read only for a hook that can have them (not `token`, `statusline`).
    let plugin_sd = || session_dir_from_env().filter(|sd| has_plugins(Some(sd)));
    let Some(hook) = TABLE.iter().find(|h| h.name == name) else {
        // A name that is no core hook runs only the plugin hooks of that name (PH§6.3 row "Hook").
        let out = match &plugin_sd() {
            Some(sd) => {
                let mut stdin = agy_stdin.clone().unwrap_or_default();
                if !agy {
                    let _ = std::io::stdin().read_to_end(&mut stdin);
                }
                match guarded_plugins(name, agent, &event, sd, &stdin) {
                    Some(out) => out,
                    None => {
                        error_line(&format!("unknown hook `{name}`"));
                        return 0;
                    }
                }
            }
            None => {
                error_line(&format!("unknown hook `{name}`"));
                return 0;
            }
        };
        let mut so = std::io::stdout();
        let _ = so.write_all(out.to_stdout().as_bytes());
        let _ = so.flush();
        return 0;
    };
    if hook.name == STATUSLINE {
        // The workers of the status line panic on other threads, where the flag of `guarded` is not set, so the
        // silent hook is set for the whole process first; a worker panic then writes only its own line (H§7.7, C6).
        std::panic::set_hook(Box::new(|_| {}));
    }
    let (out, code) = if hook.reads_stdin {
        let mut stdin = agy_stdin.clone().unwrap_or_default();
        if !agy {
            let _ = std::io::stdin().read_to_end(&mut stdin);
        }
        let (core, code) = guarded(
            &|b| {
                let mut i = HookInput::parse(agent, b)?;
                i.cli_event = event.clone();
                (hook.run)(&i)
            },
            &stdin,
        );
        // PH§6.3: the plugin hooks of the name run after the core hook; a hook with no stdin (`token`, `statusline`)
        // has no plugin hooks, as its output is not a hook reply. A stdin that does not parse already gave the core
        // hook's error line, so the plugin hooks do not run on it. The member hook ran its plugin hooks itself.
        match plugin_sd() {
            Some(sd)
                if (name != "session-start" || !zygo_workspace::selection::identity_pending(&sd))
                    && ![WORKSPACE, WORK].contains(&hook.name)
                    && HookInput::parse(agent, &stdin).is_ok() =>
            {
                (with_plugins(core, guarded_plugins(name, agent, &event, &sd, &stdin).unwrap_or(HookOutput::None)), code)
            }
            _ => (core, code),
        }
    } else {
        guarded(
            &|_| {
                let mut i = HookInput::empty(agent);
                i.cli_event = event.clone();
                if let Some(bytes) = &agy_stdin {
                    statusline_with_stdin(Box::new(std::io::Cursor::new(bytes.clone())))
                } else {
                    (hook.run)(&i)
                }
            },
            b"",
        )
    };
    let mut so = std::io::stdout();
    let _ = so.write_all(out.as_bytes());
    let _ = so.flush();
    code
}
