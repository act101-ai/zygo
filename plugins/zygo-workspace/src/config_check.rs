//! The config checks `limits-members`, `mail` and `loadouts` (FM§6.9; the rules of `crates/zygo-config/src/check.rs`
//! before PH-23). Each violation keeps the core config path and text; the host frame gives it to `zygo config check`
//! as `\n<error|warning>\t<path>\t<message>` (`crates/zygo/src/cmd/plugin_verbs.rs` `violation`).

use std::collections::BTreeSet;

use crate::config::{client, Config, Loadout, BUILTIN_LOADOUT, CLIENTS, JOBS, LOADOUT_KINDS, REPOSITORY_LOADOUT};

const MAIL_HOST_FORM: &str = "must match ^[a-z0-9][a-z0-9-]{0,31}$";
const MAIL_SYNC_FORM: &str = "must match ^zygo/[a-z0-9][a-z0-9-]{0,31}$";
const MAIL_WORKSPACE_NAME_FORM: &str = "must match ^[a-z0-9-]{1,32}$";
const MAIL_SYNC_GAP_FORM: &str = "must be <n>s, <n>m or <n>h";
/// Mail sync design S§7.1.
const MAIL_NO_HOST: &str = "set [mail] host to turn on mail sync; zygo does not publish the system host name";

/// The `config check` and `up` message for a bad `slice` (WS§6.3). It does not hold the value: the value is user text.
pub const SLICE_RULE: &str = "must be a slice unit name, for example \"capped.slice\"";
/// WS§6.3: the longest `slice`, `.slice` included.
const SLICE_MAX: usize = 64;

/// The text of a loadout pane that sets the removed key `passthrough` (auth providers design A§5.8, D5).
pub const PASSTHROUGH_REMOVED: &str = "passthrough is removed; pin roles to the claude provider: [role.<name>] model = \"<model>@claude\", or a profile's overrides = { <role> = \"<model>@claude\" }";

/// The warning for `default_loadout = "repository"` when no workspace files were read (FX-29 author's call).
const REPOSITORY_NOT_READ: &str =
    "no workspace files were read here; zygo up uses \"repository\" only from approved files that hold .zygo/workspace.toml";

/// The names of the checks, in `order::CONFIG` order.
pub const NAMES: [&str; 3] = ["limits-members", "mail", "loadouts"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub severity: Severity,
    pub path: String,
    pub message: String,
}

impl Violation {
    /// The host frame of the violation: `\n<error|warning>\t<path>\t<message>`.
    pub fn frame(&self) -> String {
        let sev = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        format!("\n{sev}\t{}\t{}", self.path, self.message)
    }
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

/// What the read of the workspace files gave for their `repository` loadout (`core-config.workspace-files`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepositoryLoadout {
    Added,
    NotAdded,
    NotRead,
}

fn error(path: String, message: String) -> Violation {
    Violation { severity: Severity::Error, path, message }
}

/// The violations of the check `name`; none for a name of no check.
pub fn check(name: &str, cfg: &Config, repository: RepositoryLoadout) -> Vec<Violation> {
    match name {
        "limits-members" => limits_members(cfg),
        "mail" => mail(cfg),
        "loadouts" => loadout_violations(cfg, repository),
        _ => Vec::new(),
    }
}

/// A config path segment as the core writes it: bare when it is 1 or more of `[A-Za-z0-9_-]`, else quoted.
pub fn seg(s: &str) -> String {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn join(segs: &[&str]) -> String {
    segs.iter().map(|s| seg(s)).collect::<Vec<_>>().join(".")
}

/// `[limits] max_members`.
pub fn limits_members(cfg: &Config) -> Vec<Violation> {
    let mut v = Vec::new();
    if !(1..=32).contains(&cfg.limits.max_members) {
        v.push(error("limits.max_members".into(), "must be 1-32".into()));
    }
    v
}

/// A duration written as `<n>s`, `<n>m`, `<n>h` or `<n>d`: ASCII digits and one unit letter, in seconds; `None` for
/// any other text and for a value that does not fit in `u64` seconds.
pub fn parse_duration(s: &str) -> Option<u64> {
    let (unit, digits) = s.as_bytes().split_last()?;
    let scale: u64 = match unit {
        b's' => 1,
        b'm' => 60,
        b'h' => 3600,
        b'd' => 86400,
        _ => return None,
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n: u64 = std::str::from_utf8(digits).ok()?.parse().ok()?;
    n.checked_mul(scale)
}

/// `[mail] sync_gap`: [`parse_duration`] without the `d` unit.
fn parse_sync_gap(s: &str) -> Option<u64> {
    if s.ends_with('d') {
        return None;
    }
    parse_duration(s)
}

/// The mail host form (S§5, S§11): `^[a-z0-9][a-z0-9-]{0,31}$`.
pub fn valid_mail_host(s: &str) -> bool {
    let b = s.as_bytes();
    let lower_digit = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    matches!(b.first(), Some(c) if lower_digit(c)) && b.len() <= 32 && b[1..].iter().all(|c| lower_digit(c) || *c == b'-')
}

/// The mail sync branch form (S§11): `^zygo/[a-z0-9][a-z0-9-]{0,31}$`.
fn valid_sync_branch(s: &str) -> bool {
    s.strip_prefix("zygo/").is_some_and(valid_mail_host)
}

/// A workspace name: 1-32 characters of `[a-z0-9-]`.
pub fn valid_name(s: &str) -> bool {
    (1..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The `[mail]` table. It is not of the toggle `mail` (FM-D16): `[features] mail = false` does not stop it.
pub fn mail(cfg: &Config) -> Vec<Violation> {
    let mut v = Vec::new();
    let mut e = |path: String, message: String| v.push(error(path, message));
    for (key, text) in [("keep", &cfg.mail.keep), ("wake_gap", &cfg.mail.wake_gap)] {
        if parse_duration(text).is_none() {
            e(format!("mail.{key}"), "must be <n>s, <n>m, <n>h or <n>d".into());
        }
    }
    if cfg.mail.host.as_deref().is_some_and(|h| !valid_mail_host(h)) {
        e("mail.host".into(), MAIL_HOST_FORM.into());
    }
    if parse_sync_gap(&cfg.mail.sync_gap).is_none() {
        e("mail.sync_gap".into(), MAIL_SYNC_GAP_FORM.into());
    }
    let mut sync_without_host = false;
    for (name, ws) in &cfg.mail.workspace {
        let path = join(&["mail", "workspace", name.as_str()]);
        if !valid_name(name) {
            e(path.clone(), MAIL_WORKSPACE_NAME_FORM.into());
        }
        if ws.sync.as_deref().is_some_and(|b| !valid_sync_branch(b)) {
            e(format!("{path}.sync"), MAIL_SYNC_FORM.into());
        }
        if ws.host.as_deref().is_some_and(|h| !valid_mail_host(h)) {
            e(format!("{path}.host"), MAIL_HOST_FORM.into());
        }
        sync_without_host |= ws.sync.is_some() && ws.host.is_none();
    }
    if cfg.mail.host.is_none() && sync_without_host {
        e("mail.host".into(), MAIL_NO_HOST.into());
    }
    v
}

/// WS§6.3, WS§6.5 hostile input 1: one or more parts of `[A-Za-z0-9_]`, joined by one `-`, then `.slice`; 64
/// characters at most.
pub fn valid_slice(value: &str) -> bool {
    value.len() <= SLICE_MAX
        && value
            .strip_suffix(".slice")
            .is_some_and(|stem| stem.split('-').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')))
}

/// Member names no pane may take (M§6; S§7.2).
pub const RESERVED_MEMBER_NAMES: [&str; 3] = ["all", "cli", "zygo"];

/// A name no member may take (M§6): one of [`RESERVED_MEMBER_NAMES`], or of pane-key form `^k[a-z2-7]{8}$`.
pub fn reserved_member_name(s: &str) -> bool {
    let b = s.as_bytes();
    let pane_key = b.len() == 9 && b[0] == b'k' && b[1..].iter().all(|c| matches!(c, b'a'..=b'z' | b'2'..=b'7'));
    pane_key || RESERVED_MEMBER_NAMES.contains(&s)
}

/// A member name (M§6): `^[a-z][a-z0-9-]{0,31}$` and not [`reserved_member_name`].
pub fn valid_member_name(s: &str) -> bool {
    let b = s.as_bytes();
    matches!(b.first(), Some(b'a'..=b'z'))
        && b.len() <= 32
        && b[1..].iter().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && !reserved_member_name(s)
}

/// Joins `items` as the config texts do: `""` for none, the item for one, else `a, b or c`.
pub fn or_list<S: AsRef<str>>(items: &[S]) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().to_string(),
        [head @ .., last] => {
            let head: Vec<&str> = head.iter().map(AsRef::as_ref).collect();
            format!("{} or {}", head.join(", "), last.as_ref())
        }
    }
}

/// `[workspace] pool` is absolute once `~` and `~/` expand to the home directory. It reads the text only.
fn absolute_after_tilde(p: &str) -> bool {
    p == "~" || p.starts_with("~/") || std::path::Path::new(p).is_absolute()
}

/// The structural rules of `[workspace]` and `[loadout.<name>]` (workspaces design W§11).
pub fn loadout_violations(cfg: &Config, repository: RepositoryLoadout) -> Vec<Violation> {
    let quoted = |kinds: &[&str]| kinds.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>();
    let kinds_where = |f: fn(&crate::config::Client) -> bool| CLIENTS.iter().filter(|c| f(c)).map(|c| c.id).collect::<Vec<_>>();
    let only_with = |f: fn(&crate::config::Client) -> bool| format!("only with kind = {}", or_list(&quoted(&kinds_where(f))));
    let config_dir_only = only_with(|c| c.config_dir);
    let pool_only = only_with(|c| c.pool);
    let agent_only = only_with(|_| true);
    let mut v = Vec::new();
    let push = |v: &mut Vec<Violation>, severity: Severity, path: String, message: String| v.push(Violation { severity, path, message });
    let default = cfg.workspace.default_loadout.as_str();
    if default != BUILTIN_LOADOUT && !cfg.loadout.contains_key(default) {
        let path = "workspace.default_loadout".to_string();
        match repository {
            RepositoryLoadout::Added if default == REPOSITORY_LOADOUT => {}
            RepositoryLoadout::NotRead if default == REPOSITORY_LOADOUT => push(&mut v, Severity::Warning, path, REPOSITORY_NOT_READ.into()),
            _ => push(&mut v, Severity::Error, path, "unknown loadout".into()),
        }
    }
    if cfg.workspace.pool.as_deref().is_some_and(|p| !absolute_after_tilde(p)) {
        push(&mut v, Severity::Error, "workspace.pool".into(), "must be absolute after ~ expansion".into());
    }
    for (name, l) in &cfg.loadout {
        loadout(cfg, name, l, &mut v, &config_dir_only, &pool_only, &agent_only, &quoted(&LOADOUT_KINDS));
    }
    v
}

#[allow(clippy::too_many_arguments)]
fn loadout(
    cfg: &Config,
    name: &str,
    l: &Loadout,
    v: &mut Vec<Violation>,
    config_dir_only: &str,
    pool_only: &str,
    agent_only: &str,
    kinds: &[String],
) {
    let mut push = |severity: Severity, path: String, message: String| v.push(Violation { severity, path, message });
    let lp = join(&["loadout", name]);
    if l.slice.as_deref().is_some_and(|s| !valid_slice(s)) {
        push(Severity::Error, format!("{lp}.slice"), SLICE_RULE.into());
    }
    if l.window.is_empty() {
        push(Severity::Error, lp.clone(), "must have at least one window".into());
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut orchestrator = false;
    for (wi, w) in l.window.iter().enumerate() {
        let wp = format!("{lp}.window[{wi}]");
        if w.pane.is_empty() {
            push(Severity::Error, wp.clone(), "must have at least one pane".into());
        }
        for (pi, p) in w.pane.iter().enumerate() {
            let pp = format!("{wp}.pane[{pi}]");
            let spec = client(&p.kind);
            let agent = spec.is_some();
            if !LOADOUT_KINDS.contains(&p.kind.as_str()) {
                push(Severity::Error, format!("{pp}.kind"), format!("must be {}", or_list(kinds)));
            }
            if p.passthrough.is_some() {
                push(Severity::Error, format!("{pp}.passthrough"), PASSTHROUGH_REMOVED.into());
            }
            if p.config_dir.is_some() && !spec.is_some_and(|c| c.config_dir) {
                push(Severity::Error, format!("{pp}.config_dir"), config_dir_only.into());
            }
            if let Some(job) = p.job.as_deref() {
                if !agent {
                    push(Severity::Error, format!("{pp}.job"), agent_only.into());
                } else if !JOBS.contains(&job) {
                    let [orch, worker] = JOBS;
                    push(Severity::Error, format!("{pp}.job"), format!("must be \"{orch}\" or \"{worker}\""));
                } else if job == "orchestrator" {
                    if orchestrator {
                        push(Severity::Error, format!("{pp}.job"), "only one orchestrator per loadout".into());
                    }
                    orchestrator = true;
                }
            }
            if p.pool && !spec.is_some_and(|c| c.pool) {
                push(Severity::Error, format!("{pp}.pool"), pool_only.into());
            }
            if p.pool && p.config_dir.is_some() {
                push(Severity::Error, format!("{pp}.pool"), "not with config_dir".into());
            }
            if p.profile.as_ref().is_some_and(|name| !cfg.profiles.contains(name)) {
                push(Severity::Warning, format!("{pp}.profile"), "unknown profile".into());
            }
            // M§6; the message never echoes the name (it is user text)
            if let Some(n) = &p.name {
                // a shell pane has no member record (W AU53): its name has no effect
                let msg = if p.kind == "shell" {
                    Some(agent_only)
                } else if reserved_member_name(n) {
                    Some("is reserved")
                } else if !valid_member_name(n) {
                    Some("must be 1-32 of [a-z0-9-], starting with a letter")
                } else if !seen.insert(n) {
                    Some("is used by another pane in the loadout")
                } else {
                    None
                };
                if let Some(msg) = msg {
                    push(Severity::Error, format!("{pp}.name"), msg.into());
                }
            }
        }
    }
}
