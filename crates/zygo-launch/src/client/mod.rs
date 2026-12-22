pub mod agy;
pub mod claude_code;
pub mod opencode;

use std::path::{Path, PathBuf};

use zygo_core::session_dir::SessionDir;
use zygo_core::Agent;
use zygo_plugins::select::NAV_PLUGINS;

use crate::adapter::AgentAdapter;
use crate::env::Env;

/// Makes a client's adapter for one launch; the argument is the zygo binary that the hooks and the plugin run.
pub type MakeAdapter = fn(PathBuf) -> Box<dyn AgentAdapter>;

/// The behavior registry (K§6.1.1, upper layer): one row per client of `Agent::ALL`, keyed by client id.
pub const ADAPTERS: &[(&str, MakeAdapter)] = &[(claude_code::ID, claude_code::adapter), (opencode::ID, opencode::adapter), (agy::ID, agy::adapter)];

/// The adapter of `agent` for one launch, from its row of [`ADAPTERS`]; `zygo` is the zygo binary that the hooks and
/// the plugin run.
pub fn adapter_for(agent: Agent, zygo: PathBuf) -> Box<dyn AgentAdapter> {
    let id = agent.spec().id;
    match ADAPTERS.iter().find(|(row, _)| *row == id) {
        Some((_, make)) => make(zygo),
        None => panic!("client {id}: no row in the adapter table (test the_adapter_table_has_one_row_per_client)"),
    }
}

/// The folders in `dir`, sorted by name.
fn folders(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

/// The folder of the delivered plugins of an Antigravity session.
fn bundle_plugins(sd: &SessionDir) -> PathBuf {
    sd.root.join(agy::BUNDLE_SUBDIR).join(".agents").join("plugins")
}

/// VG§7.2 step 4: the runtime of the skill `ci-verify` in the first delivered plugin of the session that holds it. The
/// folders are those of the deliveries of each client: the plugin snapshot (Claude Code), the skill folders
/// `<plugin>-ci-verify` (OpenCode, Antigravity). No `PATH` search and nothing of the repository.
pub fn delivered_runtime(sd: &SessionDir) -> Option<PathBuf> {
    let script = |skill: PathBuf| Some(skill.join("scripts").join("verification.py")).filter(|p| p.is_file());
    let renamed = |skills: PathBuf| {
        folders(&skills).into_iter().filter(|s| s.file_name().is_some_and(|n| n.to_string_lossy().ends_with("-ci-verify"))).find_map(script)
    };
    folders(&sd.root.join("plugins"))
        .into_iter()
        .find_map(|p| script(p.join("skills").join("ci-verify")))
        .or_else(|| renamed(sd.root.join(opencode::ID).join("skills")))
        .or_else(|| folders(&bundle_plugins(sd)).into_iter().find_map(|p| renamed(p.join("skills"))))
}

/// The file name of the act-lite server in `bin/`.
fn act_lite_mcp(windows: bool) -> &'static str {
    if windows {
        "act-lite-mcp.cmd"
    } else {
        "act-lite-mcp"
    }
}

/// `bin/act-lite-mcp` (Windows: `bin/act-lite-mcp.cmd`) of the delivered act-lite plugin, in the same three deliveries.
pub fn delivered_act_lite(sd: &SessionDir) -> Option<PathBuf> {
    let (marketplace, name) = NAV_PLUGINS.0;
    [
        sd.root.join("plugins").join(name),
        sd.root.join(opencode::ID).join("plugin-root").join(name),
        bundle_plugins(sd).join(format!("zygo-plugin-{marketplace}-{name}")),
    ]
    .into_iter()
    .map(|d| d.join("bin").join(act_lite_mcp(cfg!(windows))))
    .find(|p| p.is_file())
}

/// AU61 (D8, at a resume): `None` when the launch `PATH` has `program`; else `saved` when it is an existing file.
pub fn saved_program(env: &Env, program: &str, saved: Option<&Path>, cwd: &Path) -> Option<PathBuf> {
    if which::which_in(program, env.get("PATH"), cwd).is_ok() {
        return None;
    }
    saved.filter(|p| p.is_file()).map(Path::to_path_buf)
}

/// The resolved reasoning effort for a built-in role (D15, D17): `ctx.role_effort` when present, else the built-in
/// default (`high` for `triage`, `medium` for all other built-in roles). Returns `None` for custom or non-built-in
/// roles so their declarations stay unchanged.
pub(crate) fn role_effort_for(ctx: &crate::adapter::LaunchCtx, role: &str) -> Option<zygo_core::RoleEffort> {
    if !zygo_core::role_effort::is_builtin_role(role) {
        return None;
    }
    Some(ctx.role_effort.get(role).copied().unwrap_or_else(|| zygo_core::RoleEffort::default_for(role)))
}

/// The size limit of `zygo/plugin.toml` (§15.6: every file other than the component).
const MANIFEST_LIMIT: u64 = 1 << 20;

/// The hook names of the session's plugins that the client wiring lists (PH§6.3 row "Hook", PH-C10).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PluginHooks {
    /// The hook names that no core hook has, in the order of `plugins.json` and of each manifest, each once. A plugin
    /// hook with the name of a core hook runs in the core hook's process and needs no entry of its own.
    pub names: Vec<String>,
    /// One launch log line for each hook name that is not a plain name and so gets no entry.
    pub log: Vec<String>,
}

/// A plain hook name: a lowercase ASCII letter, then at most 63 lowercase ASCII letters, digits, `-` and `_`. Only a
/// plain name goes into a hook command, which the client runs through a shell.
fn plain_hook_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-' || *c == b'_')
}

/// The hooks of the session's plugins (PH§6.3 row "Hook"): the active set of `plugins.json` in `sd`, which the
/// launcher wrote before the client wiring, and the `[contributes] hooks` of each plugin's `zygo/plugin.toml` in its
/// store copy. A plugin whose manifest cannot be read, is not a plain file within its limit, or names another plugin
/// or version is left out: its hook process gives the line. No `plugins.json` gives no name. Each plugin hook is
/// listed whatever its toggle, as the toggle can change in the session; the hook process applies it.
pub fn plugin_hooks(sd: &zygo_core::session_dir::SessionDir) -> PluginHooks {
    let mut out = PluginHooks::default();
    let Some(set) = zygo_core::plugin_set::ActiveSet::load(sd) else { return out };
    let core = zygo_core::module::declared(zygo_core::module::Contribution::Hook);
    for p in &set.plugins {
        let Some(m) = read_manifest(&p.store_dir.join("zygo").join("plugin.toml")) else { continue };
        if m.name != p.name || m.version != p.version {
            continue;
        }
        for h in &m.contributes.hooks {
            if core.contains(&h.as_str()) || out.names.contains(h) {
                continue;
            }
            if plain_hook_name(h) {
                out.names.push(h.clone());
            } else {
                out.log.push(format!("plugin {}: hook {}: not a plain name; no client entry", p.label(), zygo_core::esc(h)));
            }
        }
    }
    out
}

/// The manifest at `path`: a regular file, not a link, of at most [`MANIFEST_LIMIT`] bytes, that parses.
fn read_manifest(path: &Path) -> Option<zygo_plugin_host::Manifest> {
    use std::io::Read;
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > MANIFEST_LIMIT {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path).ok()?.take(MANIFEST_LIMIT).read_to_string(&mut text).ok()?;
    toml::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_core::registry::{table_faults, Words};

    #[test] // PH§6.16: only a plain name goes into a hook command
    fn a_plain_hook_name_is_lowercase_letters_digits_dash_and_underscore() {
        for ok in ["stop-rule", "a", "rule_2", &"a".repeat(64)] {
            assert!(plain_hook_name(ok), "{ok}");
        }
        for bad in ["", "Stop", "-x", "2x", "a b", "a;b", "a$(b)", "a/b", "ä", &"a".repeat(65)] {
            assert!(!plain_hook_name(bad), "{bad}");
        }
    }

    const WORDS: Words = Words { entry: "client", table: "adapter", set: "Agent::ALL" };

    fn ids() -> Vec<&'static str> {
        Agent::ALL.iter().map(|a| a.spec().id).collect()
    }

    #[test] // K§6.1.1: one row per client of Agent::ALL
    fn the_adapter_table_has_one_row_per_client() {
        let rows: Vec<&str> = ADAPTERS.iter().map(|(id, _)| *id).collect();
        assert_eq!(table_faults(&WORDS, &ids(), &rows), Vec::<String>::new());
        for a in Agent::ALL {
            let adapter = adapter_for(a, PathBuf::new());
            assert_eq!(adapter.agent(), a);
            assert_eq!(adapter.program(), a.spec().program);
            assert_eq!(adapter.install_hint(), a.spec().install_hint);
        }
    }

    #[test] // K§6.1.1: the table check fails on a table with a client of Agent::ALL missing
    fn a_table_with_a_client_missing_fails() {
        let ids = ids();
        let (last, head) = ids.split_last().unwrap();
        assert_eq!(table_faults(&WORDS, &ids, head), [format!("client {last}: no row in the adapter table")]);
    }

    #[test] // K§6.1.1: the table check fails on a client with two rows
    fn a_client_with_two_rows_fails() {
        let mut rows = ids();
        rows.push(rows[0]);
        assert_eq!(table_faults(&WORDS, &ids(), &rows), [format!("client {}: 2 rows in the adapter table", rows[0])]);
    }

    #[test]
    fn a_row_that_names_no_client_fails() {
        let mut rows = ids();
        rows.push("no-such-client");
        assert_eq!(table_faults(&WORDS, &ids(), &rows), ["adapter row no-such-client: no client of Agent::ALL has this id".to_string()]);
    }
}

#[cfg(test)]
mod act_lite_tests {
    use super::*;

    #[test]
    fn the_server_file_of_windows_is_the_cmd_script() {
        assert_eq!(act_lite_mcp(true), "act-lite-mcp.cmd");
        let t = tempfile::tempdir().unwrap();
        let sd = SessionDir::new(t.path().to_path_buf());
        let bin = sd.root.join("plugins").join(NAV_PLUGINS.0 .1).join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(act_lite_mcp(cfg!(windows))), "").unwrap();
        assert_eq!(delivered_act_lite(&sd), Some(bin.join(act_lite_mcp(cfg!(windows)))));
    }
}
