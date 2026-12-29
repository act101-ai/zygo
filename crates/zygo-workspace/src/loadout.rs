//! Loadout resolution. Owner: node W5 (W§11).
//!
//! A loadout names the windows and panes that `zygo up` starts. `resolve` turns one loadout of the user config (or
//! the built-in `solo`) into a [`Plan`]: each pane has its kind, its directory and its launch fields. It reads no file
//! and starts no program. `resolve_repository` does the same for the repository loadout (R§9.1) and gives each pane
//! the pin of the approved read (R§7.4).

use std::fmt;
use std::path::{Path, PathBuf};

use zygo_config::repo_def::{Pin, REPOSITORY_LOADOUT};
use zygo_config::{or_list, Config, Loadout, LoadoutPane, LoadoutWindow, BUILTIN_LOADOUT, LOADOUT_KINDS};
use zygo_core::{esc, Agent};

use crate::identity::Worktree;

/// Where a loadout name comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The built-in `solo` ([`builtin_solo`]).
    Builtin,
    /// `[loadout.<name>]` of the user config.
    User,
    /// `[loadout.repository]` (R§9.1): the loadout of the approved workspace files, added to the config by
    /// `repo_def::apply_to_config`.
    Repository,
}

/// Why `zygo up` took the loadout name of a [`Plan`] (WS§6.2), not where the loadout is defined ([`Source`]). The loadout
/// line names it with [`PlanSource::word`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanSource {
    /// The name of `--loadout`.
    Flag,
    /// `[workspace] default_loadout` of the user config.
    DefaultLoadout,
    /// The name `repository`, taken with no name given because the default branch has approved workspace files (also
    /// when a user `[loadout.repository]` takes the place of the files).
    WorkspaceFiles,
    /// The name `solo`, taken because no other choice applies.
    Fallback,
}

impl PlanSource {
    /// The word of the loadout line: `--loadout`, `default_loadout`, `workspace files` or `fallback`.
    pub fn word(self) -> &'static str {
        match self {
            PlanSource::Flag => "--loadout",
            PlanSource::DefaultLoadout => "default_loadout",
            PlanSource::WorkspaceFiles => "workspace files",
            PlanSource::Fallback => "fallback",
        }
    }
}

/// What a pane runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKind {
    /// `zygo claude` or `zygo opencode`.
    Agent(Agent),
    /// The user's shell.
    Shell,
}

/// One pane of a [`Plan`]. A field the loadout does not set has the default of `zygo claude` / `zygo opencode` (AU45).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanPane {
    pub kind: PaneKind,
    /// The member name (M§6): none for a shell pane (AU53); for an agent pane, only when zygo_core::ids::valid_member_name
    /// passes (AU84) and no earlier agent pane of the plan took it (the first wins; `zygo up` does not run `config check`).
    pub name: Option<String>,
    /// R§9.3: the pane's `job`, copied; none: no job.
    pub job: Option<String>,
    /// The pane's directory: the main worktree when the loadout sets no `cwd`.
    pub cwd: PathBuf,
    pub profile: Option<String>,
    pub args: Vec<String>,
    pub yolo: bool,
    pub server: Option<String>,
    pub pane_transport: Option<zygo_core::Transport>,
    pub pane_output_style: Option<String>,
    pub work_size: Option<String>,
    pub pane_role_effort: std::collections::BTreeMap<String, zygo_core::RoleEffort>,
    pub compact: Option<String>,
    pub handoff: Option<String>,
    /// The pane's `statusline_program` (status line design SL§6.6), copied.
    pub statusline_program: Option<String>,
    /// `[[loadout.<name>.window.pane]] learn_capture` / `[members.<name>] learn_capture` (D12).
    pub learn_capture: Option<bool>,
    pub config_dir: Option<String>,
    /// R§9.5: take the config directory from `[workspace] pool`.
    pub pool: bool,
    /// R§9.5, auth providers design A§5.8: set by `up` when this pane took a directory of the pool; its launch is a
    /// pool launch (`state::Launch::pool`). `false` from [`resolve`] and [`resolve_repository`].
    pub pool_member: bool,
    /// R§7.4: the pin of the approved read; `Some` on each pane of [`resolve_repository`], `None` from [`resolve`].
    pub definition: Option<Pin>,
}

/// One window of a [`Plan`], with its panes in loadout order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanWindow {
    pub name: Option<String>,
    pub layout: Option<String>,
    pub panes: Vec<PlanPane>,
}

/// A resolved loadout (W§11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The name of the loadout.
    pub loadout: String,
    pub windows: Vec<PlanWindow>,
    /// One line for each different `branch:` that no worktree has checked out.
    pub warnings: Vec<String>,
    /// Why the name was taken: [`resolve`] gives `Flag` for a name and `DefaultLoadout` for none;
    /// [`resolve_repository`] gives `WorkspaceFiles`. `zygo up` sets the final value of its choice.
    pub source: PlanSource,
    /// Workspace slice design WS§6.3: the `slice` of the loadout, as written; `up` checks it with
    /// `zygo_config::check::valid_slice` before use.
    pub slice: Option<String>,
}

/// Why a loadout does not resolve. `window` and `pane` are indexes in loadout order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadoutError {
    Unknown { name: String },
    NoWindow { name: String },
    NoPane { name: String, window: usize },
    Kind { name: String, window: usize, pane: usize },
}

impl fmt::Display for LoadoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadoutError::Unknown { name } => write!(f, "unknown loadout `{}`", esc(name)),
            LoadoutError::NoWindow { name } => write!(f, "loadout {}: must have at least one window", esc(name)),
            LoadoutError::NoPane { name, window } => {
                write!(f, "loadout {}: window[{window}] must have at least one pane", esc(name))
            }
            LoadoutError::Kind { name, window, pane } => {
                let kinds: Vec<String> = LOADOUT_KINDS.iter().map(|k| format!("\"{k}\"")).collect();
                write!(f, "loadout {}: window[{window}].pane[{pane}].kind must be {}", esc(name), or_list(&kinds))
            }
        }
    }
}

impl std::error::Error for LoadoutError {}

/// The built-in loadout `solo` (W§11, AU45): one window with one pane of the default client (`Agent::DEFAULT`) in the
/// main worktree.
pub fn builtin_solo() -> Loadout {
    let pane = LoadoutPane { kind: Agent::DEFAULT.spec().id.into(), ..LoadoutPane::default() };
    Loadout { slice: None, window: vec![LoadoutWindow { name: None, layout: None, pane: vec![pane] }] }
}

/// Each loadout name with its source, in name order. A user `[loadout.solo]` replaces the built-in one. The key
/// `repository` has [`Source::Repository`] only when `repository_from_files` says the workspace definition added it;
/// else it is a user key.
pub fn list(cfg: &Config, repository_from_files: bool) -> Vec<(String, Source)> {
    let source = |k: &str| if repository_from_files && k == REPOSITORY_LOADOUT { Source::Repository } else { Source::User };
    let mut all: Vec<(String, Source)> = cfg.loadout.keys().map(|k| (k.clone(), source(k))).collect();
    if !cfg.loadout.contains_key(BUILTIN_LOADOUT) {
        all.push((BUILTIN_LOADOUT.to_string(), Source::Builtin));
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

/// The folder of a pane whose `cwd` is `cwd` (W§11; FIX-27 D6): `None` gives `main_root`; `branch:<b>` gives the path of
/// the worktree that has `<b>` checked out, else `main_root` and `Some(<b>)`; an absolute text gives itself; a relative
/// text gives `main_root.join(text)`. `~` is not expanded and no folder is checked: the function does no I/O.
pub fn pane_cwd(cwd: Option<&str>, main_root: &Path, worktrees: &[Worktree]) -> (PathBuf, Option<String>) {
    match cwd {
        None => (main_root.to_path_buf(), None),
        Some(text) => match text.strip_prefix("branch:") {
            Some(branch) => match worktrees.iter().find(|t| t.branch.as_deref() == Some(branch)) {
                Some(tree) => (tree.path.clone(), None),
                None => (main_root.to_path_buf(), Some(branch.to_string())),
            },
            None if Path::new(text).is_absolute() => (PathBuf::from(text), None),
            None => (main_root.join(text), None),
        },
    }
}

/// The plan of loadout `name`, or of `workspace.default_loadout` when `name` is `None` (W§11, AU10).
///
/// `main_root` is the main worktree; `worktrees` is the repository's worktree list, for `cwd = "branch:<name>"`. A
/// branch that no worktree has checked out gives the main worktree and one warning. `~` is not expanded and no
/// directory is checked: the function does no I/O.
pub fn resolve(cfg: &Config, name: Option<&str>, main_root: &Path, worktrees: &[Worktree]) -> Result<Plan, LoadoutError> {
    let source = if name.is_some() { PlanSource::Flag } else { PlanSource::DefaultLoadout };
    let name = name.unwrap_or(&cfg.workspace.default_loadout);
    let builtin;
    let loadout = match cfg.loadout.get(name) {
        Some(l) => l,
        None if name == BUILTIN_LOADOUT => {
            builtin = builtin_solo();
            &builtin
        }
        None => return Err(LoadoutError::Unknown { name: name.to_string() }),
    };
    plan_of(name, loadout, None, source, main_root, worktrees)
}

/// The plan of the repository loadout `l` (R§9.1), each pane with `pin` (R§7.4). `cwd` and the errors are as
/// [`resolve`].
pub fn resolve_repository(l: &Loadout, pin: &Pin, main_root: &Path, worktrees: &[Worktree]) -> Result<Plan, LoadoutError> {
    plan_of(REPOSITORY_LOADOUT, l, Some(pin), PlanSource::WorkspaceFiles, main_root, worktrees)
}

/// The plan of `loadout` named `name`, with `source`; each pane gets `definition`.
fn plan_of(
    name: &str,
    loadout: &Loadout,
    definition: Option<&Pin>,
    source: PlanSource,
    main_root: &Path,
    worktrees: &[Worktree],
) -> Result<Plan, LoadoutError> {
    if loadout.window.is_empty() {
        return Err(LoadoutError::NoWindow { name: name.to_string() });
    }
    let mut warnings: Vec<String> = Vec::new();
    let mut windows = Vec::with_capacity(loadout.window.len());
    let mut names: Vec<String> = Vec::new();
    for (wi, w) in loadout.window.iter().enumerate() {
        if w.pane.is_empty() {
            return Err(LoadoutError::NoPane { name: name.to_string(), window: wi });
        }
        let mut panes = Vec::with_capacity(w.pane.len());
        for (pi, p) in w.pane.iter().enumerate() {
            let kind = match p.kind.as_str() {
                "shell" => PaneKind::Shell,
                other => match other.parse::<Agent>() {
                    Ok(agent) => PaneKind::Agent(agent),
                    Err(_) => return Err(LoadoutError::Kind { name: name.to_string(), window: wi, pane: pi }),
                },
            };
            let (cwd, missing) = pane_cwd(p.cwd.as_deref(), main_root, worktrees);
            if let Some(branch) = missing {
                let warning = format!("loadout {}: no worktree has branch `{}` checked out; using the main worktree", esc(name), esc(&branch));
                if !warnings.contains(&warning) {
                    warnings.push(warning);
                }
            }
            // M§6, AU53: only an agent pane has a name; a shell pane's name is dropped and takes no name from a later pane.
            let name = p.name.clone().filter(|n| matches!(kind, PaneKind::Agent(_)) && zygo_core::ids::valid_member_name(n) && !names.contains(n));
            names.extend(name.clone());
            let (pane_transport, transport_warning) = zygo_config::parse_pane_transport(p);
            if let Some(w) = transport_warning {
                let w = w.strip_prefix("zygo: ").unwrap_or(&w).to_string();
                if !warnings.contains(&w) {
                    warnings.push(w);
                }
            }
            let (learn_capture, lc_warning) = zygo_config::parse_pane_learn_capture(p);
            if let Some(w) = lc_warning {
                let w = w.strip_prefix("zygo: ").unwrap_or(&w).to_string();
                if !warnings.contains(&w) {
                    warnings.push(w);
                }
            }
            if p.output_style.as_ref().is_some_and(|v| !v.is_str()) {
                warnings.push("pane.output_style: expected a style name; ignoring value".into());
            }
            let work_size = match p.work_size.as_ref() {
                None => None,
                Some(v) => match v.as_str().filter(|s| zygo_config::work_size::valid_selector(s)) {
                    Some(s) => Some(s.to_string()),
                    None => {
                        warnings.push("pane.work_size ignored: must be none or a qualified work size id".into());
                        None
                    }
                },
            };
            let mut pane_role_effort = std::collections::BTreeMap::new();
            if let Some(val) = &p.role_effort {
                match val.as_table() {
                    Some(table) => {
                        for (role, entry) in table {
                            if !zygo_core::role_effort::is_builtin_role(role) {
                                warnings.push(format!(
                                    "pane.role_effort.{} ignored: {}",
                                    esc(role),
                                    zygo_config::role_effort::ROLE_EFFORT_UNKNOWN_ROLE_MESSAGE
                                ));
                            } else if let Some(effort) = zygo_config::role_effort::parse_effort(entry) {
                                pane_role_effort.insert(role.clone(), effort);
                            } else {
                                warnings.push(format!(
                                    "pane.role_effort.{} ignored: {}",
                                    esc(role),
                                    zygo_config::role_effort::ROLE_EFFORT_VALUE_MESSAGE
                                ));
                            }
                        }
                    }
                    None => {
                        warnings.push(format!("pane.role_effort ignored: {}", zygo_config::role_effort::ROLE_EFFORT_TABLE_MESSAGE));
                    }
                }
            }
            panes.push(PlanPane {
                kind,
                name,
                job: p.job.clone(),
                cwd,
                profile: p.profile.clone(),
                args: p.args.clone(),
                yolo: p.yolo,
                server: p.server.clone(),
                pane_transport,
                pane_output_style: p.output_style.as_ref().and_then(|v| v.as_str()).map(str::to_owned),
                work_size,
                pane_role_effort,
                compact: p.compact.clone(),
                handoff: p.handoff.clone(),
                statusline_program: p.statusline_program.clone(),
                learn_capture,
                config_dir: p.config_dir.clone(),
                pool: p.pool,
                pool_member: false,
                definition: definition.cloned(),
            });
        }
        windows.push(PlanWindow { name: w.name.clone(), layout: w.layout.clone(), panes });
    }
    Ok(Plan { loadout: name.to_string(), windows, warnings, source, slice: loadout.slice.clone() })
}
