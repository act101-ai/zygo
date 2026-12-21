//! The OpenCode adapter (§8.3, §8.7, §15.3): inline config, generated plugin, delivered plugins and preflight.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context};
use serde_json::{json, Map, Value};
use zygo_core::client::opencode;
use zygo_core::Agent;
use zygo_plugins::snapshot::{command_found, Delivered};
use zygo_plugins::store;
use zygo_proxy::client::WindowArg;

use crate::adapter::{AgentAdapter, ChildSpec, LaunchCtx, Preflight, ResumeCtx, Resumed};
use crate::client::saved_program;
use crate::env::Env;

/// OpenCode's built-in agents: name, the role it runs, and whether it is a primary agent.
const BUILTIN: [(&str, &str, bool); 4] = [("build", "lead", true), ("plan", "plan", true), ("general", "code", false), ("explore", "read", false)];

/// The window when the catalog model states none (§10.2.5).
const DEFAULT_WINDOW: u64 = 200_000;

/// The generated plugin; `__ZYGO_PATH__` is replaced by the zygo path as a JSON string.
const PLUGIN: &str = include_str!("opencode-plugin.js");

/// The place of the zygo plugin in the session folder (V§6.4.1); the inline `plugins` list names its folder.
const PLUGIN_FILE: &str = "plugins/zygo/index.js";

/// The plugin of the zygo plugin hooks (PH§6.3 row "Hook"); `__ZYGO_PATH__` is replaced as in [`PLUGIN`], and
/// `__ZYGO_PLUGIN_HOOKS__` by the hook names as a JSON list. Written only when the session has a plugin hook.
const PLUGIN_HOOKS: &str = include_str!("plugin-hooks.js");

/// The place of the plugin hooks' plugin in the session folder, next to the zygo plugin.
const PLUGIN_HOOKS_FILE: &str = "plugins/zygo-hooks/index.js";

/// The declared hooks that the V2 plugin (`PLUGIN`) runs, in the order of its `run` calls (FM§6.6, PF1). The tests
/// of `tests/opencode.rs` that see each call run: `workspace` `oc2_member_load_sends_session_with_no_id`; `guard` `oc2_plugin_before_runs_guard`; `trim`, `work` `oc2_plugin_after_runs_trim_then_work`;
/// `session-start` `oc2_plugin_context_receiver_rule`; `pre-compact` `oc2_plugin_compaction_pushes_the_text`.
/// Only the hook list tests read it (D58 (a)).
#[cfg_attr(not(test), allow(dead_code))]
const CALLED: &[&str] = &["workspace", "guard", "trim", "work", "session-start", "pre-compact"];

/// The declared hooks that the V2 plugin does not run, with the reason (FM§6.6 rule 5). Only the hook list tests read
/// it (D58 (a)).
#[cfg_attr(not(test), allow(dead_code))]
const NOT_CALLED: &[(&str, &str)] = &[
    ("token", "OpenCode has no key helper hook: the provider key is a {file:...} reference to the session token file"),
    ("statusline", "OpenCode has no status surface (the descriptor's status_line is false)"),
    ("execute-run", "the V2 plugin does not run it, and it never sends the prompt text to `zygo hook prompt` (the other start of an execute run), so OpenCode starts no execute run"),
    ("prompt", "OpenCode gets no /zygo:<verb> commands, only the zygo-cli skill (base spec §15.5); the plugin's prompt hook point gives the session id only, for the mail line and ws(\"prompt\"), and never sends the prompt text to zygo hook prompt"),
];

/// The client id of this adapter's row in `client::ADAPTERS` (K§6.1.1); the descriptor's `id`.
pub const ID: &str = "opencode";

/// The adapter of this client for one launch (its row in `client::ADAPTERS`).
pub fn adapter(zygo: PathBuf) -> Box<dyn AgentAdapter> {
    Box::new(OpenCode::new(zygo))
}

fn this_client() -> Agent {
    ID.parse().expect("the adapter's ID is the id of a client of Agent::ALL")
}

pub struct OpenCode {
    pub zygo: PathBuf,
}

impl OpenCode {
    /// An OpenCode adapter whose plugin and hooks run the zygo binary `zygo` (as `ClaudeCode::new` takes it).
    pub fn new(zygo: PathBuf) -> OpenCode {
        OpenCode { zygo }
    }
}

impl OpenCode {
    /// The preflight (§8.7, V§6.2.3) with the system config paths below `system_root`. A launch gives `/`
    /// (`AgentAdapter::preflight`); only a test gives another root (D43, D-a).
    #[doc(hidden)]
    pub fn preflight_in(&self, ctx: &LaunchCtx, system_root: &Path) -> Result<(), Preflight> {
        let names = agent_names(ctx);
        for file in config_files(ctx, system_root) {
            let Some(v) = read_json(&file) else { continue };
            if let Some(key) = conflict(&v, &names) {
                return Err(Preflight { file, key });
            }
        }
        Ok(())
    }
}

impl Default for OpenCode {
    fn default() -> Self {
        OpenCode::new(std::env::current_exe().unwrap_or_default())
    }
}

/// What delivered plugins add to the inline config and the launch output.
#[derive(Default)]
struct Delivery {
    agents: Map<String, Value>,
    commands: Map<String, Value>,
    mcp: Map<String, Value>,
    /// The absolute path of each plugin folder for the inline `plugins` list, the zygo plugin first (V§6.1.4).
    plugins: Vec<String>,
    /// The absolute path of each delivered skill folder for the inline `skills` list (V§6.1.4).
    skills: Vec<String>,
    lines: Vec<String>,
    log: Vec<String>,
    partial: bool,
}

/// The agent names zygo writes, and those that get the edit deny rule (V§6.2.2).
struct AgentNames {
    all: BTreeSet<String>,
    edit_deny: BTreeSet<String>,
}

fn agent_names(ctx: &LaunchCtx) -> AgentNames {
    let main = &ctx.config.main_role;
    let mut n = AgentNames { all: BTreeSet::new(), edit_deny: BTreeSet::new() };
    for (name, role, _) in BUILTIN {
        if ctx.config.roles.contains_key(role) {
            n.all.insert(name.into());
        }
    }
    let writes = ctx.config.roles.iter().map(|(k, r)| (k, r.writes)).chain(ctx.config.custom_roles.iter().map(|(k, r)| (k, r.writes)));
    for (role, writes) in writes.filter(|(k, _)| *k != main) {
        n.all.insert(format!("zygo-{role}"));
        if !writes {
            n.edit_deny.insert(format!("zygo-{role}"));
        }
    }
    if let Some(d) = ctx.plugins.get::<Delivered>() {
        for p in &d.plugins {
            for rel in p.entry.files.keys() {
                if let Some(a) = rel.strip_prefix("agents/").and_then(|f| f.strip_suffix(".md")).filter(|a| !a.contains('/')) {
                    n.all.insert(format!("{}-{a}", p.id.plugin));
                }
            }
        }
    }
    n
}

/// The edit deny rule of V§6.2.2: one native `permissions` rule set.
fn edit_deny() -> Value {
    json!([{ "action": "edit", "resource": "*", "effect": "deny" }])
}

/// The built-in agent mapped to `main_role` and whether it is primary.
fn main_agent(ctx: &LaunchCtx) -> Option<(&'static str, bool)> {
    BUILTIN.iter().find(|(_, role, _)| *role == ctx.config.main_role && ctx.config.roles.contains_key(*role)).map(|(n, _, p)| (*n, *p))
}

/// `model` is `<model>` or `<model>@<provider>` (A§5.3): the row of the model part.
fn limit(ctx: &LaunchCtx, model: &str) -> Value {
    let row = ctx.cfg.config.catalog.get(&zygo_config::pin::parse(model).model);
    let facts = row.and_then(|r| r.facts.as_ref());
    let window = facts.map(|f| f.context_window).filter(|w| *w > 0);
    let soft = row.and_then(|r| r.soft_context_window).filter(|w| *w > 0);
    let context = match ctx.compact {
        Some(WindowArg::Tokens(n)) => window.map_or(n, |w| n.min(w)),
        Some(WindowArg::Off) => window.unwrap_or(DEFAULT_WINDOW),
        None => soft.or(window).unwrap_or(DEFAULT_WINDOW),
    };
    json!({ "context": context, "output": facts.map_or(0, |f| f.max_output_tokens) })
}

/// The provider key as a reference to the session's `token` file (§8.7, premise POC1): OpenCode
/// reads the file when it loads its config, so the token is in no environment row. OpenCode matches
/// `{file:…}` on the raw config text, so the path uses `/` (Windows `\` becomes `/`; elsewhere a `\` is refused)
/// and may hold no `{`, `}`, `"` or control character. A path that is not absolute (on Windows: no `X:/` drive and
/// not UNC `//`) is refused, so OpenCode's own resolution (`~/`, relative to the project or the drive) never applies.
fn token_ref(t: &Path) -> anyhow::Result<String> {
    let raw = t.to_str().ok_or_else(|| anyhow!("cannot use the session directory path: it is not valid UTF-8"))?;
    let p = if cfg!(windows) { raw.replace('\\', "/") } else { raw.to_string() };
    let shown = p.escape_debug();
    if p.contains(['{', '}', '"', '\\']) || p.chars().any(|c| c < ' ' || c == '\u{7f}') {
        bail!("cannot reference the session token file {shown}: its path holds {{, }}, \", \\ or a control character");
    }
    let b = p.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/';
    let absolute = if cfg!(windows) { drive || p.starts_with("//") } else { p.starts_with('/') };
    if !absolute {
        bail!("cannot reference the session token file {shown}: its path is not absolute");
    }
    Ok(format!("{{file:{p}}}"))
}

fn merge_inline(user: &mut Value, zygo: Value) {
    match (user, zygo) {
        (Value::Object(user), Value::Object(zygo)) => {
            for (key, value) in zygo {
                merge_inline(user.entry(key).or_insert(Value::Null), value);
            }
        }
        (Value::Array(user), Value::Array(zygo)) => user.extend(zygo),
        (user, zygo) => *user = zygo,
    }
}

/// OpenCode model string for `role`, appending `#<effort>` for built-in roles (D15, D17; verified on OpenCode v2.4.3,
/// `fixtures/opencode/role-effort.json`). Custom roles stay plain `zygo/<role>`.
fn role_model(ctx: &LaunchCtx, role: &str) -> String {
    match crate::client::role_effort_for(ctx, role) {
        Some(effort) => format!("zygo/{role}#{}", effort.as_str()),
        None => format!("zygo/{role}"),
    }
}

/// The inline config in OpenCode 2's native keys (V§6.2.1): `providers`, `policies`, `agents`, `mcp.servers`, `commands`,
/// `plugins`, `skills`.
/// `pick` is the TUI pick of V§6.3.2 (model, agent), as typed: the model goes into `model` and into the model of the
/// default agent (the picked agent, else the inline `default_agent`); the agent goes into `default_agent`.
fn inline_config(ctx: &LaunchCtx, zygo: &str, d: &Delivery, key: Option<&str>, pick: &(Option<String>, Option<String>)) -> Value {
    let Some(proxy) = &ctx.proxy else {
        let mut servers = d.mcp.clone();
        servers.insert(
            "zygo".into(),
            json!({ "type": "local", "command": [zygo, "mcp", "--agent", this_client().spec().id], "codemode": false, "protocol": "legacy" }),
        );
        let mut cfg = json!({
            "$schema": "https://opencode.ai/config.json",
            "agents": d.agents,
            "mcp": { "servers": servers },
            "plugins": d.plugins,
            "skills": d.skills,
        });
        if !d.commands.is_empty() {
            cfg["commands"] = json!(d.commands);
        }
        if let Some(model) = &pick.0 {
            cfg["model"] = json!(model);
        }
        if let Some(agent) = &pick.1 {
            cfg["default_agent"] = json!(agent);
        }
        return cfg;
    };
    let c = &ctx.config;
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
    let mut models: Map<String, Value> = c
        .roles
        .iter()
        .map(|(k, r)| (k, &r.model))
        .chain(c.custom_roles.iter().map(|(k, r)| (k, &r.model)))
        .map(|(k, m)| (k.clone(), json!({ "name": k, "limit": limit(ctx, m) })))
        .collect();
    // V§6.3.2 (premise (c), OpenCode 2.4.3): a pick `zygo/<role>@<provider>` is a model key of its own; OpenCode sends the
    // key as the request model, where the proxy reads the pin.
    let typed = pick.0.as_deref().or_else(|| model_flags(&ctx.args).0);
    if let Some(key) = typed
        .and_then(|m| m.strip_prefix("zygo/"))
        .map(|m| m.split('#').next().unwrap_or(m))
        .filter(|k| zygo_config::pin::parse(k).provider.is_some_and(|p| !p.is_empty()))
    {
        if let Some(mut entry) = models.get(&zygo_config::pin::parse(key).model).cloned() {
            entry["name"] = json!(key);
            models.insert(key.to_string(), entry);
        }
    }
    let names = agent_names(ctx);
    let cap = zygo_work::policy::Policy::resolve(&ctx.cfg, ctx.repo_root.as_deref().unwrap_or(&ctx.cwd)).turn_cap();
    let mut agent = Map::new();
    for (name, role, primary) in BUILTIN {
        if c.roles.contains_key(role) {
            let mut a = json!({ "model": role_model(ctx, role) });
            if !primary && let Some(n) = cap {
                a["steps"] = json!(n);
            }
            if names.edit_deny.contains(name) {
                a["permissions"] = edit_deny();
            }
            agent.insert(name.into(), a);
        }
    }
    let title = if c.roles.contains_key("read") { "read" } else { &c.main_role };
    agent.insert("title".into(), json!({ "model": role_model(ctx, title) }));
    // ST4 verified (`docs/premises.md`, session text design T§7.2 item 3): `system` is the role prompt only; the
    // plugin's system-prompt transform gives the mechanics text (`--event subagent`).
    let roles = c.roles.iter().map(|(k, r)| (k, &r.description, &r.prompt)).chain(c.custom_roles.iter().map(|(k, r)| (k, &r.description, &r.prompt)));
    for (role, description, prompt) in roles.filter(|(k, _, _)| **k != c.main_role) {
        let key = format!("zygo-{role}");
        let mut a = json!({ "mode": "subagent", "description": description, "system": prompt, "model": role_model(ctx, role) });
        if let Some(n) = cap {
            a["steps"] = json!(n);
        }
        if names.edit_deny.contains(&key) {
            a["permissions"] = edit_deny();
        }
        agent.insert(key, a);
    }
    agent.extend(d.agents.clone());
    // V-D8: `codemode: false` keeps each MCP tool in the request as `<server>_<tool>`.
    let mut servers = Map::new();
    servers.insert(
        "zygo".into(),
        json!({ "type": "local", "command": [zygo, "mcp", "--agent", this_client().spec().id], "codemode": false, "protocol": "legacy" }),
    );
    servers.extend(d.mcp.clone());
    let mut cfg = json!({
        "$schema": "https://opencode.ai/config.json",
        "model": role_model(ctx, &c.main_role),
        "policies": [
            { "action": "provider.use", "resource": "*", "effect": "deny" },
            { "action": "provider.use", "resource": "zygo", "effect": "allow" },
        ],
        "providers": { "zygo": {
            "package": "aisdk:@ai-sdk/anthropic",
            "name": "zygo",
            "settings": {
                "baseURL": format!("{}/anthropic/v1", proxy.url.as_str().trim_end_matches('/')),
                "apiKey": key,
            },
            "headers": headers,
            "models": models,
        } },
        "agents": agent,
        "mcp": { "servers": servers },
        // V§6.1.4 (PV1 `holds`): the session folder by path, with no `OPENCODE_CONFIG_DIR`.
        "plugins": d.plugins,
        "skills": d.skills,
    });
    if let Some((name, true)) = main_agent(ctx) {
        cfg["default_agent"] = json!(name);
    } else if let Some(build) = cfg["agents"].as_object_mut().and_then(|a| a.get_mut("build")) {
        // When main_role is neither lead nor plan, OpenCode defaults to `build`; prevent `agents.build.model`
        // from silently overriding `cfg["model"]` with `zygo/lead`.
        build["model"] = json!(role_model(ctx, &c.main_role));
    }
    // V§6.3.2 (D61 g): the TUI pick, as typed; with no agent pick and no inline `default_agent`, only `model`.
    let (model, agent) = pick;
    if let Some(a) = agent {
        cfg["default_agent"] = json!(a);
    }
    if let Some(m) = model {
        cfg["model"] = json!(m);
        if let Some(name) = cfg.get("default_agent").and_then(Value::as_str).map(str::to_string) {
            let entry = cfg["agents"].as_object_mut().expect("agents is an object").entry(name).or_insert_with(|| json!({}));
            entry["model"] = json!(m);
        }
    }
    if !d.commands.is_empty() {
        cfg["commands"] = Value::Object(d.commands.clone());
    }
    cfg
}

const ROOT_VAR: &str = "${CLAUDE_PLUGIN_ROOT}";

/// A plugin's files as `(path, bytes, exec)`.
type Files = Vec<(String, Vec<u8>, bool)>;

/// The `---` frontmatter block at the start of `text`: where its inner text starts and ends, and where the body starts.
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

/// The frontmatter `description` and the text after the closing `---` line.
fn markdown(text: &str) -> (Option<String>, &str) {
    let Some((a, b, end)) = frontmatter(text) else { return (None, text) };
    let description = text[a..b].lines().find_map(|l| l.strip_prefix("description:")).map(|v| unquote(v.trim()));
    (description, &text[end..])
}

/// `text` with the top-level `name:` line of its frontmatter set to `name` (inserted when absent).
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

/// The plugin files that OpenCode delivery uses, read from the store; `Err` = a file differs from its manifest.
fn read_plugin(ctx: &LaunchCtx, p: &zygo_plugins::snapshot::DeliveredPlugin) -> anyhow::Result<Files> {
    let used = |rel: &str| {
        ["skills/", "agents/", "commands/", "bin/", "scripts/"].iter().any(|d| rel.starts_with(d))
            || matches!(rel, ".mcp.json" | "opencode/plugin.js" | ".claude-plugin/plugin.json")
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

/// The absolute path of `rel` (`/`-separated) under `dir`, in its plain form: a verbatim root (`\\?\C:\…`) does not
/// read `/` as a separator.
fn abs(dir: &Path, rel: &str) -> String {
    zygo_core::paths::plain(&rel.split('/').fold(dir.to_path_buf(), |p, s| p.join(s))).to_string_lossy().into_owned()
}

/// The skills, agents, commands, MCP servers and plugin files of the delivered plugins in the OpenCode forms of §15.3,
/// written under `dir` and added to `d`; the first plugin to hold a key keeps it. The client plugin `zygo:zygo` is a
/// delivered plugin (MK§6.7); OpenCode takes its skills only, since zygo handles the slash commands itself.
fn deliver(ctx: &LaunchCtx, dir: &Path, d: &mut Delivery) -> anyhow::Result<BTreeSet<String>> {
    let mut installed = BTreeSet::new();
    let delivered = ctx.plugins.get::<Delivered>();
    let Some(x) = delivered else {
        d.partial = true;
        return Ok(installed);
    };
    d.lines.extend(x.lines.iter().cloned());
    d.log.extend(x.details.iter().cloned());
    d.partial = !x.details.is_empty();
    let mut claimed: BTreeMap<(&'static str, String), String> = BTreeMap::new();
    let search = ctx.env.get("PATH");
    for p in &x.plugins {
        let Ok(files) = read_plugin(ctx, p) else {
            d.log.push(format!("plugin {}: store copy differs from its manifest; run zygo plugins sync", p.id));
            d.partial = true;
            continue;
        };
        let files = if is_client_plugin(&p.id) { files.into_iter().filter(|(r, _, _)| r.starts_with("skills/")).collect() } else { files };
        install_plugin(dir, &p.id.to_string(), &p.id.plugin, &files, search, &mut claimed, d)?;
        installed.insert(p.id.to_string());
    }
    Ok(installed)
}

/// The client plugin `zygo` of the built-in marketplace.
fn is_client_plugin(id: &zygo_plugins::select::PluginId) -> bool {
    id.plugin == "zygo" && id.marketplace == zygo_config::marketplace_pin::MARKETPLACE
}

/// Takes `key` of `kind` for `id`; `false` (and a launch line) when another plugin holds it.
fn claim(claimed: &mut BTreeMap<(&'static str, String), String>, d: &mut Delivery, kind: &'static str, key: &str, id: &str) -> bool {
    match claimed.get(&(kind, key.to_string())) {
        Some(from) => {
            d.lines.push(format!("plugin {id}: {kind} {} already delivered from {from}", zygo_core::esc(key)));
            false
        }
        None => {
            claimed.insert((kind, key.to_string()), id.to_string());
            true
        }
    }
}

fn install_skills(
    dir: &Path,
    id: &str,
    plugin: &str,
    files: &Files,
    claimed: &mut BTreeMap<(&'static str, String), String>,
    d: &mut Delivery,
) -> anyhow::Result<()> {
    let skills: BTreeSet<&str> =
        files.iter().filter_map(|(r, _, _)| r.strip_prefix("skills/")?.strip_suffix("/SKILL.md")).filter(|s| !s.contains('/')).collect();
    for skill in skills {
        let key = format!("{plugin}-{skill}");
        if !claim(claimed, d, "skill", &key, id) {
            continue;
        }
        let prefix = format!("skills/{skill}/");
        for (rel, bytes, exec) in files.iter().filter(|(r, _, _)| r.starts_with(&prefix)) {
            let rest = &rel[prefix.len()..];
            let dest = format!("skills/{key}/{rest}");
            let bytes = if rest == "SKILL.md" { rewrite_skill_name(&String::from_utf8_lossy(bytes), &key).into_bytes() } else { bytes.clone() };
            write_file(dir, &dest, &bytes, *exec)?;
        }
        d.skills.push(abs(dir, &format!("skills/{key}")));
    }
    Ok(())
}

fn install_plugin(
    dir: &Path,
    id: &str,
    plugin: &str,
    files: &Files,
    search: Option<&std::ffi::OsStr>,
    claimed: &mut BTreeMap<(&'static str, String), String>,
    d: &mut Delivery,
) -> anyhow::Result<()> {
    install_skills(dir, id, plugin, files, claimed, d)?;
    for (kind, folder) in [("agent", "agents"), ("command", "commands")] {
        for (rel, bytes, _) in files {
            let Some(name) =
                rel.strip_prefix(folder).and_then(|r| r.strip_prefix('/')).and_then(|f| f.strip_suffix(".md")).filter(|n| !n.contains('/'))
            else {
                continue;
            };
            let key = format!("{plugin}-{name}");
            if !claim(claimed, d, kind, &key, id) {
                continue;
            }
            let text = String::from_utf8_lossy(bytes);
            let (description, body) = markdown(&text);
            let mut v = Map::new();
            if kind == "agent" {
                v.insert("mode".into(), json!("subagent"));
            }
            if let Some(x) = description {
                v.insert("description".into(), json!(x));
            }
            v.insert(if kind == "agent" { "system" } else { "template" }.into(), json!(body));
            if kind == "agent" { &mut d.agents } else { &mut d.commands }.insert(key, Value::Object(v));
        }
    }
    // V§6.4.9: a byte copy, named by its folder in the inline `plugins` list.
    if let Some((_, bytes, exec)) = files.iter().find(|(r, _, _)| r == "opencode/plugin.js") {
        let folder = format!("plugins/plugin-{plugin}");
        write_file(dir, &format!("{folder}/index.js"), bytes, *exec)?;
        d.plugins.push(abs(dir, &folder));
    }
    let root = dir.join("plugin-root").join(plugin);
    for (rel, bytes, exec) in files.iter().filter(|(r, _, _)| r.starts_with("bin/") || r.starts_with("scripts/")) {
        write_file(&root, rel, bytes, *exec)?;
    }
    let Some((_, mcp, _)) = files.iter().find(|(r, _, _)| r == ".mcp.json") else { return Ok(()) };
    let Ok(v) = serde_json::from_slice::<Value>(mcp) else { return Ok(()) };
    let servers = v.get("mcpServers").filter(|s| s.is_object()).unwrap_or(&v);
    let home = homepage(files);
    // A verbatim root (`\\?\C:\…`) does not read `/` as a separator: hand out the plain form.
    let here = zygo_core::paths::plain(&root).to_string_lossy().into_owned();
    let sub = |s: &str| s.replace(ROOT_VAR, &here);
    let mut missing: Vec<&str> = vec![];
    for (name, s) in servers.as_object().into_iter().flatten() {
        let Some(command) = s.get("command").and_then(Value::as_str) else { continue };
        if !command_found(command, &root, search) {
            if !missing.contains(&command) {
                missing.push(command);
                d.lines.push(match &home {
                    Some(h) => format!("plugin {id}: {} not found ({})", zygo_core::esc(command), zygo_core::esc(h)),
                    None => format!("plugin {id}: {} not found", zygo_core::esc(command)),
                });
            }
            continue;
        }
        if !claim(claimed, d, "mcp", &format!("{plugin}-{name}"), id) {
            continue;
        }
        let args = s.get("args").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        let mut e = Map::from_iter([
            ("type".to_string(), json!("local")),
            ("command".to_string(), json!(std::iter::once(command).chain(args).map(&sub).collect::<Vec<_>>())),
        ]);
        e.insert("codemode".into(), json!(false));
        let env: Map<String, Value> =
            s.get("env").and_then(Value::as_object).into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), json!(sub(v.as_str()?))))).collect();
        if !env.is_empty() {
            e.insert("environment".into(), Value::Object(env));
        }
        d.mcp.insert(format!("{plugin}-{name}"), Value::Object(e));
    }
    Ok(())
}

/// The role an OpenCode agent name stands for.
fn role_of_agent(name: &str) -> &str {
    BUILTIN.iter().find(|(n, _, _)| *n == name).map_or_else(|| name.strip_prefix("zygo-").unwrap_or(name), |(_, role, _)| role)
}

/// The last model and the last agent that the tokens before `--` name: `-m <v>`, `--model <v>`, `--model=<v>`, `-m=<v>`
/// (OC-PARSE P9: `run -m=<v>` takes the model), `--agent <v>` and `--agent=<v>`, as typed (last-wins).
fn model_flags(args: &[String]) -> (Option<&str>, Option<&str>) {
    let (mut model, mut agent): (Option<&str>, Option<&str>) = (None, None);
    let mut it = args.iter().map(String::as_str);
    while let Some(a) = it.next() {
        match a {
            "--" => break,
            "-m" | "--model" => {
                if let Some(v) = it.next() {
                    model = Some(v);
                }
            }
            "--agent" => {
                if let Some(v) = it.next() {
                    agent = Some(v);
                }
            }
            _ => {
                if let Some(v) = a.strip_prefix("--model=").or_else(|| a.strip_prefix("-m=")) {
                    model = Some(v);
                } else if let Some(v) = a.strip_prefix("--agent=") {
                    agent = Some(v);
                }
            }
        }
    }
    (model, agent)
}

/// Replace each placeholder once in a single left-to-right pass so inserted values are never re-scanned.
fn render_template(template: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    let mut used = vec![false; pairs.len()];
    while let Some((idx, pos, key, val)) = pairs
        .iter()
        .enumerate()
        .filter(|(i, _)| !used[*i])
        .filter_map(|(i, (k, v))| rest.find(k).map(|p| (i, p, *k, *v)))
        .min_by_key(|(_, p, _, _)| *p)
    {
        out.push_str(&rest[..pos]);
        out.push_str(val);
        rest = &rest[pos + key.len()..];
        used[idx] = true;
    }
    out.push_str(rest);
    out
}

impl AgentAdapter for OpenCode {
    fn agent(&self) -> Agent {
        this_client()
    }
    fn program(&self) -> &str {
        this_client().spec().program
    }
    fn install_hint(&self) -> &str {
        this_client().spec().install_hint
    }
    fn picked_model(&self, args: &[String]) -> Option<String> {
        self.picked_pin(args).map(|m| zygo_config::pin::parse(&m).model)
    }
    /// The model flag without its `zygo/` provider prefix or `#<effort>` suffix and with its pin (A§5.3), else the role of the agent flag.
    fn picked_pin(&self, args: &[String]) -> Option<String> {
        match model_flags(args) {
            // The value itself goes on as typed (A§5.3).
            (Some(m), _) => {
                let s = m.strip_prefix("zygo/").unwrap_or(m);
                Some(s.split('#').next().unwrap_or(s).to_string())
            }
            (None, Some(a)) => Some(role_of_agent(a).to_string()),
            _ => None,
        }
    }
    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        let zygo = self.zygo.to_str().filter(|z| !z.is_empty()).ok_or_else(|| anyhow!("cannot find the path of the running zygo binary"))?;
        ctx.session_dir.root.to_str().ok_or_else(|| anyhow!("cannot use the session directory path: it is not valid UTF-8"))?;
        let key = ctx.proxy.as_ref().map(|_| token_ref(&ctx.session_dir.token())).transpose()?;
        let dir = ctx.session_dir.root.join("opencode");
        std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
        let path = serde_json::to_string(zygo)?;
        let style = serde_json::to_string(&ctx.plugins.resolved_style().map(|s| &s.body))?;
        let plugin = render_template(PLUGIN, &[("__ZYGO_PATH__", &path), ("__ZYGO_STYLE__", &style)]);
        write_file(&dir, PLUGIN_FILE, plugin.as_bytes(), false)?;
        if !ctx.plugins.is_none() && ctx.plugins.get::<Delivered>().is_none() {
            bail!("OpenCode takes delivered plugins, not a snapshot");
        }
        let mut d = Delivery { plugins: vec![abs(&dir, PLUGIN_FILE.trim_end_matches("/index.js"))], ..Delivery::default() };
        // PH§6.3 row "Hook": the hooks of the session's zygo plugins, in a plugin of their own after the zygo plugin.
        let hooks = crate::client::plugin_hooks(&ctx.session_dir);
        if !hooks.names.is_empty() {
            let hooks_json = serde_json::to_string(&hooks.names)?;
            let text = render_template(PLUGIN_HOOKS, &[("__ZYGO_PATH__", &path), ("__ZYGO_PLUGIN_HOOKS__", &hooks_json)]);
            write_file(&dir, PLUGIN_HOOKS_FILE, text.as_bytes(), false)?;
            d.plugins.push(abs(&dir, PLUGIN_HOOKS_FILE.trim_end_matches("/index.js")));
        }
        let installed = deliver(ctx, &dir, &mut d)?;
        crate::adapter::retain_work_size_from(&ctx.session_dir, &installed);
        let mut log = std::mem::take(&mut d.log);
        log.extend(hooks.log);
        let mut lines = std::mem::take(&mut d.lines);
        if d.partial {
            lines.push("plugins: partial".into());
        }
        let mut args = ctx.args.clone();
        // V§6.3.2: the TUI refuses `-m` and `--agent`; their values go into the inline config.
        let pick = tui_pick(&mut args);
        if ctx.yolo
            && let Some(Some(n)) = place_auto(&mut args)
        {
            log.push(format!("degraded: --yolo (opencode {n} has no --auto)"));
            lines.push(format!("zygo: --yolo has no effect for opencode {n}"));
        }
        // After `place_auto`, so zygo writes `--standalone --auto` (V§6.3.3).
        place_standalone(&mut args);
        let mut cfg = inline_config(ctx, zygo, &d, key.as_deref(), &pick);
        if ctx.proxy.is_none()
            && let Some(raw) = ctx.env.get("OPENCODE_CONFIG_CONTENT")
        {
            let mut user: Value = serde_json::from_str(raw.to_str().ok_or_else(|| anyhow!("OpenCode inline config is not UTF-8"))?)
                .context("invalid OpenCode inline config")?;
            if !user.is_object() {
                bail!("OpenCode inline config must be an object");
            }
            merge_inline(&mut user, cfg);
            cfg = user;
        }
        Ok(ChildSpec {
            args,
            // V§6.1.4, V-D5, V-G4: no `OPENCODE_CONFIG_DIR`, so OpenCode keeps the user's own config folder.
            env: vec![("OPENCODE_CONFIG_CONTENT".into(), cfg.to_string())],
            lines,
            log,
        })
    }
    fn preflight(&self, ctx: &LaunchCtx) -> Result<(), Preflight> {
        self.preflight_in(ctx, Path::new("/"))
    }
    /// The refusals of V§6.1.3, in the order of its table; the first match gives the line (the launcher adds `zygo: `
    /// and exits 2). Only the tokens before `--` count; a token that starts with `-` is a flag, named by its text
    /// before any `=`.
    fn refusal(&self, ctx: &LaunchCtx) -> Option<String> {
        let args = &ctx.args;
        let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
        let has = |n: &str| args[..end].iter().any(|t| t.starts_with('-') && t.split('=').next() == Some(n));
        let sub = opencode::subcommand(args).map(|(_, s)| s);
        let service = |s: &str| format!("opencode {s} manages the shared OpenCode service; run it without zygo");
        if has("--server") {
            return Some("--server is not supported; zygo starts OpenCode with its own server".into());
        }
        if has("--service") {
            return Some(service(sub.unwrap_or("--service")));
        }
        // OC-PARSE P11: OpenCode 2.4.3 accepts each of these three and then uses the shared service.
        let off = args[..end].iter().enumerate().any(|(i, t)| match t.as_str() {
            "--no-standalone" => true,
            "--standalone" => i + 1 < end && args[i + 1] == "false",
            // D11: the joined form is off for each value that is not `true`.
            _ => t.strip_prefix("--standalone=").is_some_and(|v| v != "true"),
        });
        if off {
            return Some("--standalone off is not supported; zygo starts OpenCode with its own private server".into());
        }
        match sub {
            // `machine`: OC-PARSE P12, OpenCode 2.4.3 refuses `--standalone` for it, so it has no private server.
            Some(s @ ("service" | "pair" | "machine")) => Some(service(s)),
            Some("acp") if !PV6_HOLDS => Some(service("acp")),
            _ => None,
        }
    }
    fn has_session_arg(&self, args: &[String]) -> bool {
        zygo_workspace::args::has_session_arg(this_client(), args)
    }
    /// `--session=<id>`: one token, so an id that starts with `-` stays the value; OpenCode 1.19.6 binds the `=` form
    /// to the session option (probe 2026-11-22, AU3).
    fn resume_args(&self, id: &str) -> Vec<String> {
        vec![format!("--session={id}")]
    }
    fn prepare_resume(&self, r: &mut ResumeCtx<'_>) -> Resumed {
        saved_program(r.env, self.program(), r.program, r.cwd).map_or(Resumed::Keep, Resumed::ProgramFolder)
    }
}

/// The OpenCode 2 subcommands that get no `--auto` (OpenCode 2 design V§6.3.3): each name of `SUBCOMMANDS` but `run`,
/// in the order of V§6.3.3.
pub const NO_AUTO: [&str; 18] = [
    "upgrade",
    "update",
    "uninstall",
    "acp",
    "api",
    "debug",
    "auth",
    "mcp",
    "plugin",
    "models",
    "stats",
    "mini",
    "session",
    "service",
    "reload",
    "machine",
    "pair",
    "serve",
];

/// Puts `--auto` where V§6.3.3 says (none when a token before `--` is named `--auto`), by the one rule of the command path (`opencode::subcommand`, V§6.1.2): directly
/// after `run`; first for a TUI launch (no subcommand, also when the arguments hold `--`; D61 v); nowhere for a name of
/// [`NO_AUTO`]. Returns `Some(Some(subcommand))` when it is left out; the inner `None` is no longer given (the 1.x
/// "after --" case ended, D61 v).
pub fn place_auto(args: &mut Vec<String>) -> Option<Option<String>> {
    // OC-PARSE P10: a second `--auto` is refused by OpenCode 2.4.3 (exit 1), so a typed one is the only one.
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let typed = args[..end].iter().any(|t| t.starts_with('-') && t.split('=').next() == Some("--auto"));
    match opencode::subcommand(args) {
        Some((_, "run")) | None if typed => {}
        Some((at, "run")) => args.insert(at + 1, "--auto".into()),
        Some((_, name)) => {
            debug_assert!(NO_AUTO.contains(&name), "subcommand gives only names of SUBCOMMANDS: {name}");
            return Some(Some(name.to_string()));
        }
        None => args.insert(0, "--auto".into()),
    }
    None
}

/// The model and the agent that a TUI launch picks (V§6.3.2): only when `args` have no subcommand, it removes `-m <v>`,
/// `--model <v>`, `--model=<v>`, `-m=<v>`, `--agent <v>` and `--agent=<v>` from the tokens before `--`, and gives the first
/// value of each as typed (the rule of `picked_model`). A flag with no value is removed and gives no pick. `run` and
/// `mini` take the tokens, so a launch with a subcommand keeps them.
fn tui_pick(args: &mut Vec<String>) -> (Option<String>, Option<String>) {
    let (mut model, mut agent) = (None, None);
    if opencode::subcommand(args).is_some() {
        return (model, agent);
    }
    let mut out = Vec::with_capacity(args.len());
    let mut it = std::mem::take(args).into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => {
                out.push(a);
                out.extend(it.by_ref());
            }
            "-m" | "--model" => {
                if let Some(v) = it.next() {
                    model = Some(v);
                }
            }
            "--agent" => {
                if let Some(v) = it.next() {
                    agent = Some(v);
                }
            }
            _ => {
                if let Some(v) = a.strip_prefix("--model=").or_else(|| a.strip_prefix("-m=")) {
                    model = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--agent=") {
                    agent = Some(v.to_string());
                } else {
                    out.push(a);
                }
            }
        }
    }
    *args = out;
    (model, agent)
}

/// Premise PV6 (`fixtures/opencode/result.json`, `v_premises.PV6`): `acp` reaches only a private server. The entry
/// is `holds` (run on OpenCode 2.4.3 in a private network namespace, `pv6-acp.txt`), so `refusal` passes `acp`; the value
/// and the stub launch test that reads the entry change together.
const PV6_HOLDS: bool = true;

/// Puts `--standalone` where V§6.1.2 says: first for a TUI launch (no subcommand, also when the first token is `--`);
/// directly after the last word of a command path of `STANDALONE`; nowhere for any other subcommand, or when a token
/// before `--` is already named `--standalone` (its text before any `=`).
fn place_standalone(args: &mut Vec<String>) {
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    if args[..end].iter().any(|t| t.starts_with('-') && t.split('=').next() == Some("--standalone")) {
        return;
    }
    let path = opencode::command_path(args);
    let words: Vec<&str> = path.iter().map(|(_, w)| *w).collect();
    match path.last() {
        None => args.insert(0, "--standalone".into()),
        Some((at, _)) if opencode::STANDALONE.contains(&words.as_slice()) => args.insert(at + 1, "--standalone".into()),
        Some(_) => {}
    }
}

/// Writes `rel` (`/`-separated) under `dest`, creating parents; mode 0755 or 0644 on unix.
fn write_file(dest: &Path, rel: &str, bytes: &[u8], exec: bool) -> anyhow::Result<()> {
    let p = rel.split('/').fold(dest.to_path_buf(), |p, s| p.join(s));
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).with_context(|| d.display().to_string())?;
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, if exec { 0o755 } else { 0o644 });
    let mut f = o.open(&p).with_context(|| p.display().to_string())?;
    f.write_all(bytes).with_context(|| p.display().to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(if exec { 0o755 } else { 0o644 })).with_context(|| p.display().to_string())?;
    }
    #[cfg(not(unix))]
    let _ = exec;
    Ok(())
}

/// The value of `n` in `env` as a path; `None` when it is absent or empty (an empty value names no path).
fn env_path(env: &Env, n: &str) -> Option<PathBuf> {
    env.get(n).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn home(env: &Env) -> Option<PathBuf> {
    env_path(env, "HOME").or_else(|| env_path(env, "USERPROFILE"))
}

/// OpenCode's global config folder (`Global.Path.config`).
fn user_dir(env: &Env) -> Option<PathBuf> {
    env_path(env, "XDG_CONFIG_HOME").or_else(|| home(env).map(|h| h.join(".config"))).map(|c| c.join("opencode"))
}

/// The OpenCode JSON config files that the preflight reads, a lower layer first (V§6.2.3):
/// 1. the files merged before the inline config (OpenCode 1.18.16 `config/config.ts:258-260`, `:401-410`, `:416-429`,
///    `config/paths.ts` `directories()`): the global folder's `config.json`, `opencode.json` and `opencode.jsonc`; the
///    `OPENCODE_CONFIG` file; in every directory from `cwd` up to the first one with a `.git` entry, `opencode.json(c)`
///    and `.opencode/opencode.json(c)`; `~/.opencode/opencode.json(c)`;
/// 2. PV1 `holds`: `opencode.json(c)` in the folder of the launch environment's `OPENCODE_CONFIG_DIR` (a relative value
///    is joined to `cwd`);
/// 3. PV7: the system config files of this platform, below `system_root` (`/` in a launch).
fn config_files(ctx: &LaunchCtx, system_root: &Path) -> Vec<PathBuf> {
    files_in(&ctx.env, &ctx.cwd, system_root)
}

/// `config_files` for the launch environment `env` and the launch folder `cwd`.
fn files_in(env: &Env, cwd: &Path, system_root: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> =
        user_dir(env).into_iter().flat_map(|d| ["config.json", "opencode.json", "opencode.jsonc"].map(|f| d.join(f))).collect();
    files.extend(env_path(env, "OPENCODE_CONFIG").map(|f| cwd.join(f)));
    let dirs: Vec<&Path> = match cwd.ancestors().position(|d| d.join(".git").exists()) {
        Some(i) => cwd.ancestors().take(i + 1).collect(),
        None => vec![cwd],
    };
    for dir in dirs {
        files.extend(["opencode.json", "opencode.jsonc", ".opencode/opencode.json", ".opencode/opencode.jsonc"].map(|f| dir.join(f)));
    }
    files.extend(home(env).into_iter().flat_map(|h| ["opencode.json", "opencode.jsonc"].map(|f| h.join(".opencode").join(f))));
    let dir = env_path(env, "OPENCODE_CONFIG_DIR").map(|d| cwd.join(d));
    files.extend(dir.into_iter().flat_map(|d| ["opencode.json", "opencode.jsonc"].map(|f| d.join(f))));
    files.extend(system_files(system_root, std::env::consts::OS));
    files
}

/// PV7 (`fixtures/opencode/result.json`, OpenCode 2.4.3): the system config paths of each platform. Windows: no path
/// is confirmed. A platform not in the table has none (D43, D-h). The managed config is not measured on any platform,
/// so none is read (D43, D-e).
const SYSTEM_CONFIG: [(&str, &[&str]); 3] = [
    ("linux", &["/etc/opencode/opencode.json", "/etc/opencode/opencode.jsonc"]),
    ("macos", &["/Library/Application Support/opencode/opencode.json", "/Library/Application Support/opencode/opencode.jsonc"]),
    ("windows", &[]),
];

/// The system config files of the platform `os` (`std::env::consts::OS`), below `system_root`.
fn system_files(system_root: &Path, os: &str) -> Vec<PathBuf> {
    SYSTEM_CONFIG.iter().filter(|(o, _)| *o == os).flat_map(|(_, l)| l.iter()).map(|p| system_root.join(p.trim_start_matches('/'))).collect()
}

/// The largest config file the preflight reads (1 MiB).
const READ_LIMIT: u64 = 1 << 20;

/// `file` as JSONC, after a leading byte order mark; `None` (the preflight skips it) when it is not a regular file (a
/// FIFO would block the read), is larger than `READ_LIMIT`, or cannot be read or parsed.
fn read_json(file: &Path) -> Option<Value> {
    use std::io::Read;
    if !std::fs::metadata(file).ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(file).ok()?.take(READ_LIMIT + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > READ_LIMIT {
        return None;
    }
    serde_json::from_str(&strip_jsonc(text.strip_prefix('\u{feff}').unwrap_or(&text))).ok()
}

/// The value at `path` (object keys) in `v`.
fn at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| v.get(*k))
}

/// The objects of the array `v[key]`.
fn rules<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}

/// `true` when the rule `r` has `action`, `effect` and `resource` with these values.
fn rule_is(r: &Value, action: &str, effect: &str, resource: &str) -> bool {
    r.get("action") == Some(&json!(action)) && r.get("effect") == Some(&json!(effect)) && r.get("resource") == Some(&json!(resource))
}

/// The first key of `v` that zygo sets or that disables `zygo` (§8.7 preflight; V§6.2.3, V-D7, PV2), each rule in the
/// V1 shape and then in the native shape; the result is the key as the file has it. A `policies` deny rule for `*` or
/// `zygo` is refused whatever other rules the file has, in `policies` and in `experimental.policies`; a glob resource is not refused (D43, D-c).
fn conflict(v: &Value, names: &AgentNames) -> Option<String> {
    // 1 to 3: the provider `zygo`, the main model, the small model (V1 `agent.title.model` too: D43, D-b)
    let fixed: [(&[&str], &str); 6] = [
        (&["provider", "zygo"], "provider.zygo"),
        (&["providers", "zygo"], "providers.zygo"),
        (&["model"], "model"),
        (&["small_model"], "small_model"),
        (&["agent", "title", "model"], "agent.title.model"),
        (&["agents", "title", "model"], "agents.title.model"),
    ];
    if let Some((_, key)) = fixed.iter().find(|(p, _)| at(v, p).is_some()) {
        return Some((*key).into());
    }
    // 4: the model of an agent zygo writes
    for n in &names.all {
        for a in ["agent", "agents"] {
            if at(v, &[a, n, "model"]).is_some() {
                return Some(format!("{a}.{n}.model"));
            }
        }
    }
    // 5: the edit rule of an agent with zygo's deny rule
    let glob_matches_edit = |pat: &str| -> bool {
        if pat == "edit" || pat == "*" {
            return true;
        }
        if !pat.contains(['*', '?']) {
            return false;
        }
        // Simple glob match against "edit" (`*` matches 0+, `?` matches 1).
        let (p, t) = (pat.as_bytes(), b"edit");
        let (mut dp, mut next) = (vec![false; t.len() + 1], vec![false; t.len() + 1]);
        dp[0] = true;
        for &pc in p {
            next.fill(false);
            if pc == b'*' {
                let mut any = false;
                for j in 0..=t.len() {
                    any |= dp[j];
                    next[j] = any;
                }
            } else {
                for j in 0..t.len() {
                    if dp[j] && (pc == b'?' || pc == t[j]) {
                        next[j + 1] = true;
                    }
                }
            }
            std::mem::swap(&mut dp, &mut next);
        }
        dp[t.len()]
    };
    let perm_obj_lifts_edit = |obj: &serde_json::Map<String, Value>| -> Option<String> {
        for (k, val) in obj {
            if k == "edit" {
                return Some(k.clone());
            }
            if glob_matches_edit(k) && val.as_str() != Some("deny") {
                return Some(k.clone());
            }
        }
        None
    };
    let rule_lifts_edit = |r: &Value| {
        let Some(action) = r.get("action").and_then(Value::as_str) else { return false };
        action == "edit" || (glob_matches_edit(action) && r.get("effect") != Some(&json!("deny")))
    };
    for n in &names.edit_deny {
        if let Some(perm) = at(v, &["agent", n, "permission"]) {
            if let Some(obj) = perm.as_object()
                && let Some(k) = perm_obj_lifts_edit(obj)
            {
                return Some(format!("agent.{n}.permission.{k}"));
            }
            // D5: a V1 `permission` string other than `deny` sets every action, `edit` too
            if perm.as_str().is_some_and(|s| s != "deny") {
                return Some(format!("agent.{n}.permission"));
            }
        }
        // a native rule for `edit`, or any glob matching `edit` with an effect other than `deny` (D5)
        let native = at(v, &["agents", n]).map(|a| rules(a, "permissions").any(rule_lifts_edit));
        if native == Some(true) {
            return Some(format!("agents.{n}.permissions"));
        }
    }
    // 6: a disable of `zygo` by name (V-D7)
    if rules(v, "disabled_providers").any(|p| p == "zygo") {
        return Some("disabled_providers".into());
    }
    if let Some(key) = POLICY_KEYS.into_iter().find(|k| policy_denies(v, k, "zygo")) {
        return Some(key.into());
    }
    // 7: an allow list without `zygo` (PV2 `fails`)
    if v.get("enabled_providers").and_then(Value::as_array).is_some_and(|l| !l.iter().any(|p| p == "zygo")) {
        return Some("enabled_providers".into());
    }
    if let Some(key) = POLICY_KEYS.into_iter().find(|k| policy_denies(v, k, "*")) {
        return Some(key.into());
    }
    None
}

/// The keys of the native policy list, as a file has them (D10: `experimental.policies` has the shape of `policies`).
const POLICY_KEYS: [&str; 2] = ["policies", "experimental.policies"];

/// `true` when the policy list at the dotted `key` has a `provider.use` deny rule for `resource`.
fn policy_denies(v: &Value, key: &str, resource: &str) -> bool {
    let path: Vec<&str> = key.split('.').collect();
    at(v, &path).is_some_and(|l| l.as_array().is_some_and(|l| l.iter().any(|r| rule_is(r, "provider.use", "deny", resource))))
}

/// `text` without `//` and `/* */` comments and trailing commas, both outside strings.
fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let (mut in_str, mut esc) = (false, false);
    while let Some(c) = chars.next() {
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_str = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => while chars.next_if(|n| *n != '\n').is_some() {},
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = ' ';
                for n in chars.by_ref() {
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
                out.push(' ');
            }
            '}' | ']' => {
                let t = out.trim_end().len();
                if out[..t].ends_with(',') {
                    out.remove(t - 1);
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_core::module::{declared, Contribution};
    use zygo_core::registry::{table_faults, Words};

    /// The words of the hook list test (D58 (c)).
    const HOOK_WORDS: Words = Words { entry: "hook", table: "CALLED and NOT_CALLED", set: "the module registry" };

    /// The rows of the hook list test: `CALLED`, then the names of `NOT_CALLED` (D58 (c)).
    fn hook_rows() -> Vec<&'static str> {
        CALLED.iter().copied().chain(NOT_CALLED.iter().map(|(name, _)| *name)).collect()
    }

    /// The text of a call of the hook `name` in the plugin text (D58 (d)).
    fn call_of(name: &str) -> String {
        format!("run(\"{name}\"")
    }

    /// FM§13 item 13: each declared hook is in one list, and each list entry is declared.
    #[test]
    fn opencode_hook_lists_table_faults_none() {
        assert_eq!(table_faults(&HOOK_WORDS, &declared(Contribution::Hook), &hook_rows()), Vec::<String>::new());
    }

    /// FM§13 item 13: a declared hook that no list names fails the table test.
    #[test]
    fn opencode_hook_lists_planted_hook_fails_table_faults() {
        let mut names = declared(Contribution::Hook);
        names.push("planted-hook");
        assert_eq!(table_faults(&HOOK_WORDS, &names, &hook_rows()), ["hook planted-hook: no row in the CALLED and NOT_CALLED table"]);
    }

    /// FM§13 item 14: the plugin text has a call of each `CALLED` hook; its one `spawn` is in `run`, and the names of
    /// its `run` calls are the names of `CALLED` (D58 (e)).
    #[test]
    fn opencode_hook_lists_called_hooks_run_in_the_plugin() {
        for name in CALLED {
            assert!(PLUGIN.contains(&call_of(name)), "{name}");
        }
        assert_eq!(PLUGIN.matches("spawn(").count(), 1);
        let names: BTreeSet<&str> =
            PLUGIN.split("run(").skip(1).map(|c| c.strip_prefix('"').and_then(|c| c.split('"').next()).unwrap_or("<no literal name>")).collect();
        assert_eq!(names, CALLED.iter().copied().collect::<BTreeSet<_>>());
    }

    /// FM§13 item 14: the plugin text has no call of a `NOT_CALLED` hook.
    #[test]
    fn opencode_hook_lists_not_called_hooks_do_not_run_in_the_plugin() {
        for (name, _) in NOT_CALLED {
            assert!(!PLUGIN.contains(&call_of(name)), "{name}");
        }
    }

    /// FM§6.6 rule 5: each `NOT_CALLED` entry has a reason.
    #[test]
    fn opencode_hook_lists_each_not_called_entry_has_a_reason() {
        for (name, reason) in NOT_CALLED {
            assert!(!reason.trim().is_empty(), "{name}");
        }
    }

    /// PV7, D43 (D-e, D-h): the system config paths of each platform are those of `result.json`; a root moves them; a
    /// platform not in the record has none.
    #[test]
    fn oc2_preflight_system_paths_match_pv7_for_each_platform() {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/opencode/result.json");
        let r: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        for os in ["linux", "macos", "windows"] {
            let want: Vec<&str> = r["v_premises"]["PV7"]["paths"][os].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
            let got: Vec<&str> = SYSTEM_CONFIG.iter().find(|(o, _)| *o == os).map(|(_, l)| l.to_vec()).unwrap_or_default();
            assert_eq!(got, want, "{os}");
        }
        assert_eq!(SYSTEM_CONFIG.len(), 3);
        let r = Path::new("/r");
        assert_eq!(system_files(r, "linux"), vec![r.join("etc/opencode/opencode.json"), r.join("etc/opencode/opencode.jsonc")]);
        assert_eq!(system_files(r, "freebsd"), Vec::<PathBuf>::new());
        assert_eq!(system_files(r, "windows"), Vec::<PathBuf>::new());
    }

    /// V§6.2.3 item 2: an empty `OPENCODE_CONFIG_DIR` names no folder, so the list is the list without the variable; a
    /// set value adds its two files (OC-3 review L1).
    #[test]
    fn oc2_preflight_an_empty_opencode_config_dir_adds_no_file() {
        let (cwd, root) = (Path::new("/w/repo/sub"), Path::new("/sys"));
        let env = |extra: &[(&str, &str)]| {
            let mut v = vec![("HOME".into(), "/h".into())];
            v.extend(extra.iter().map(|(k, x)| ((*k).into(), (*x).into())));
            Env(v)
        };
        let base = files_in(&env(&[]), cwd, root);
        assert_eq!(files_in(&env(&[("OPENCODE_CONFIG_DIR", "")]), cwd, root), base);
        let mut with = base.clone();
        let at = with.len() - system_files(root, std::env::consts::OS).len();
        with.splice(at..at, [cwd.join("d/opencode.json"), cwd.join("d/opencode.jsonc")]);
        assert_eq!(files_in(&env(&[("OPENCODE_CONFIG_DIR", "d")]), cwd, root), with);
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_token_path_uses_slashes() {
        assert_eq!(token_ref(Path::new(r"C:\h\a b\S1\token")).unwrap(), "{file:C:/h/a b/S1/token}");
        assert_eq!(token_ref(Path::new(r"\\srv\share\S1\token")).unwrap(), "{file://srv/share/S1/token}");
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_token_path_without_a_drive_is_refused() {
        for p in [r"\h\S1\token", "/h/S1/token", r"C:h\S1\token"] {
            let e = token_ref(Path::new(p)).unwrap_err().to_string();
            assert!(e.contains("not absolute"), "{p}: {e}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_unix_token_path_is_kept_and_a_backslash_is_refused() {
        assert_eq!(token_ref(Path::new("/h/a b/S1/token")).unwrap(), "{file:/h/a b/S1/token}");
        let e = token_ref(Path::new(r"/h/a\b/token")).unwrap_err().to_string();
        assert!(e.contains("cannot reference the session token file") && e.contains("its path holds"), "{e}");
    }

    #[test]
    fn render_template_does_not_rescan_inserted_values() {
        let rendered = render_template(
            "const A = __ZYGO_PATH__; const B = __ZYGO_STYLE__; const C = __ZYGO_PLUGIN_HOOKS__;",
            &[
                ("__ZYGO_PATH__", r#""/tmp/__ZYGO_STYLE__/__ZYGO_PLUGIN_HOOKS__/zygo""#),
                ("__ZYGO_STYLE__", r#""use __ZYGO_PATH__""#),
                ("__ZYGO_PLUGIN_HOOKS__", r#"["h1"]"#),
            ],
        );
        assert_eq!(rendered, r#"const A = "/tmp/__ZYGO_STYLE__/__ZYGO_PLUGIN_HOOKS__/zygo"; const B = "use __ZYGO_PATH__"; const C = ["h1"];"#);
    }
}
