//! The CLI form of `zygo workspace approve [--verification] [--yes] [--digest <hex>]` (workspace definition design
//! R§7.1, R§7.2; verification gate design VG§6.4, VG§6.5): the reads of the default branch, the listings, the questions
//! and the stores. Only `workspace::approve` enters it, after the slash form has returned, so the slash verb files name
//! no definition read (R-C8, R§18 item 20; WD-15 plan call 10).

mod changes;

use std::io::{BufRead, Write};
use std::path::Path;

use anyhow::{anyhow, bail};
use zygo_config::repo_def::{
    approve_policy_in, approve_workspace_in, check_default, policy_in_force, read_default_policy, repository_loadout, short, DefaultPolicy,
    Definition, Files, InForce, Policy, Stored, SystemGit, Use, POLICY_PATH, REPOSITORY_LOADOUT,
};
use zygo_config::Config;
use zygo_core::esc;
use zygo_workspace::identity::workspace_id;
use zygo_workspace::pool;
use zygo_workspace::up::{self, find_checkout, GIT_BOUND};

use super::verbs::VerbCtx;
use super::workspace::{line, listing};
use super::{cwd_error, user_config, UsageError};

const USAGE: &str = "zygo workspace: usage: workspace approve [--verification] [--yes] [--digest <hex>]";
const HEX_USAGE: &str = "zygo workspace: --digest takes 64 hex characters";
const NOT_A_REPO: &str = "zygo: workspace approve needs a git repository";
const IN_SESSION: &str = "zygo: approval is not available inside an agent session; run it in your own shell: zygo workspace approve";
const NOT_APPROVED: &str = "not approved; run zygo workspace approve";
const QUESTION: &str = "approve these workspace files? [y/N] ";
const POLICY_NOT_APPROVED: &str = "not approved; run zygo workspace approve --verification";
const POLICY_QUESTION: &str = "approve this verification policy? [y/N] ";
const POLICY_WAITS: &str = "a verification policy waits for approval; run zygo workspace approve --verification";
const NEXT: &str = "to start it: zygo up (a workspace that exists already: zygo down, then zygo up --reset)";

struct Args {
    verification: bool,
    yes: bool,
    digest: Option<String>,
}

/// The arguments of plan call 3 and VG§6.4: `--verification`, `--yes` and `--digest <hex>`, each at most once; `--save`
/// or any other token, a repeat or a missing value is a usage error. The digest is checked for 64 ASCII hex characters
/// and kept as given.
fn parse_args(ctx: &VerbCtx, args: &[String]) -> Result<Args, UsageError> {
    let usage = || UsageError(USAGE.into());
    if ctx.save {
        return Err(usage());
    }
    let mut out = Args { verification: false, yes: false, digest: None };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--verification" if !out.verification => out.verification = true,
            "--yes" if !out.yes => out.yes = true,
            "--digest" if out.digest.is_none() => out.digest = Some(it.next().ok_or_else(usage)?.clone()),
            _ => return Err(usage()),
        }
    }
    if out.digest.as_deref().is_some_and(|d| d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(UsageError(HEX_USAGE.into()));
    }
    Ok(out)
}

/// A read that gave no files to approve: the reason, and the line that names it (no end).
struct Failed {
    why: String,
    line: String,
}

fn failed(what: &str, is: &str, full_ref: Option<&str>, why: String) -> Failed {
    let text = match full_ref {
        Some(r) => format!("zygo: this repository's {what} ({}) {is} invalid ({})", esc(r), esc(&why)),
        None => format!("zygo: this repository's {what} {is} unread ({})", esc(&why)),
    };
    Failed { why, line: text }
}

/// The default-branch read of one kind.
enum Kind<T> {
    Absent(String),
    Failed(Failed),
    Found(T),
}

/// Where the reads ran and where the approvals go.
struct At<'a> {
    top: &'a Path,
    id: String,
    file: &'a Path,
}

struct Workspace {
    digest: String,
    /// `None` when the files of the digest are approved already.
    read: Option<(String, Files, Definition)>,
}

/// R§7.1 steps 2-7 in the order of plan call 1: arguments; `ZYGO_SESSION_DIR`; the checkout; one read of the default
/// branch for each kind (workspace files, verification policy); then VG§6.4: the workspace step, then the policy step.
/// An invalid or unread file of one kind does not stop the other kind, and its line goes to `prompt`.
/// Each digest and commit stored is that of the read that was shown: the files are not read again.
pub(crate) fn run(ctx: &VerbCtx, args: &[String], input: &mut dyn BufRead, prompt: &mut dyn Write) -> anyhow::Result<String> {
    let args = parse_args(ctx, args)?;
    // Plan call 4: the rule of `zygo plugins approve` (an empty value counts as unset).
    if ctx.session_dir.is_some() {
        bail!(IN_SESSION);
    }
    // Plan call 5 (WD-15 review F3): the checkout lookup of `zygo up`, whose first value is the checkout of the current
    // folder (`zygo_work::repo::checkout`, the call of the launcher); the read runs at its top, the folder the launcher
    // reads (R§8), so the digest and the id are the ones the launcher checks.
    let cwd = std::env::current_dir().map_err(|e| anyhow!("zygo: {}", cwd_error(&e)))?;
    // WD-15 review F5: "not a repository" is exit 2 with this verb's line; any other lookup error (a bare repository with
    // no checkout, a git call that failed) keeps its reason, exit 1.
    let (co, _, _) = find_checkout(&cwd, GIT_BOUND, &ctx.paths.workspace_cache_dir()).map_err(|e| -> anyhow::Error {
        if e.message == up::NOT_A_REPO {
            UsageError(NOT_A_REPO.into()).into()
        } else {
            anyhow!("zygo: workspace approve: {}", esc(&e.message))
        }
    })?;
    let at = At { top: &co.top, id: workspace_id(&co.common_dir), file: &ctx.paths.approvals_file };
    let policy = match read_default_policy(at.top, &SystemGit) {
        DefaultPolicy::Absent { full_ref } => Kind::Absent(full_ref.unwrap_or_default()),
        DefaultPolicy::Unread { why } => Kind::Failed(failed("verification policy", "is", None, why)),
        DefaultPolicy::Invalid { full_ref, why, .. } => Kind::Failed(failed("verification policy", "is", Some(&full_ref.unwrap_or_default()), why)),
        DefaultPolicy::Found { full_ref, policy } => Kind::Found((full_ref, policy)),
    };
    if args.verification {
        return match policy {
            Kind::Absent(r) => bail!("zygo: this repository has no verification policy at {}", esc(&r)),
            Kind::Failed(f) => bail!("{}; nothing approved", f.line),
            Kind::Found((full_ref, policy)) => {
                let want = args.digest.as_deref();
                if let Some(hex) = want.filter(|h| h.to_ascii_lowercase() != policy.digest) {
                    bail!("zygo: the verification policy changed: its digest is {}, not {hex}; nothing approved", policy.digest);
                }
                let force = policy_in_force(at.top, &at.id, at.file, &SystemGit);
                if !due(&force, &policy) {
                    return Ok(already(&policy));
                }
                approve_policy(&at, &full_ref, &policy, &force, args.yes, input, prompt)
            }
        };
    }
    // Plan call 6: the lines of R§7.1 step 3, each value escaped.
    let workspace = match check_default(at.top, &at.id, at.file, &SystemGit) {
        Use::Absent { full_ref } => Kind::Absent(full_ref),
        Use::Unread { why } => Kind::Failed(failed("workspace files", "are", None, why)),
        Use::Invalid { full_ref, why, .. } => Kind::Failed(failed("workspace files", "are", Some(&full_ref.unwrap_or_default()), why)),
        Use::Approved { pin, .. } => Kind::Found(Workspace { digest: pin.digest, read: None }),
        Use::NotApproved { full_ref, files, digest, def } => Kind::Found(Workspace { digest, read: Some((full_ref, files, def)) }),
    };
    // VG§6.4: only the plain form asks for the policy; `--yes` and `--digest` are about the workspace files.
    let ask_policy = !args.yes && args.digest.is_none();
    // With no workspace files to approve, this form can still do something for the policy.
    let policy_can_run = matches!(policy, Kind::Found(_)) && ask_policy;
    let workspace = match workspace {
        Kind::Found(w) => {
            if let Kind::Failed(f) = &policy {
                let _ = writeln!(prompt, "{}; nothing approved from it", f.line);
            }
            Some(w)
        }
        Kind::Absent(r) => match &policy {
            // A repository with only a policy is not an error.
            Kind::Found(_) if args.digest.is_none() => None,
            Kind::Failed(f) => bail!("{}; nothing approved", f.line),
            _ => bail!("zygo: this repository has no workspace files at {}", esc(&r)),
        },
        Kind::Failed(f) if policy_can_run => {
            let _ = writeln!(prompt, "{}; nothing approved from it", f.line);
            None
        }
        Kind::Failed(f) => {
            // One failed read of the default branch gives one line.
            if let Kind::Failed(p) = &policy
                && p.why != f.why
            {
                let _ = writeln!(prompt, "{}; nothing approved", p.line);
            }
            bail!("{}; nothing approved", f.line);
        }
    };
    let mut out = Vec::new();
    let workspace_shown = workspace.is_some();
    if let Some(w) = workspace {
        out.push(approve_files(ctx, &at, w, &args, input, prompt)?);
    }
    if let Kind::Found((full_ref, policy)) = policy {
        let force = policy_in_force(at.top, &at.id, at.file, &SystemGit);
        if !due(&force, &policy) {
            if ask_policy || !workspace_shown {
                out.push(already(&policy));
            }
        } else if ask_policy {
            match approve_policy(&at, &full_ref, &policy, &force, false, input, prompt) {
                Ok(done) => out.push(done),
                Err(e) => {
                    // The workspace approval stands: say so.
                    let _ = writeln!(prompt, "{}", out.join("\n"));
                    return Err(e);
                }
            }
        } else {
            out.push(POLICY_WAITS.to_string());
        }
    }
    Ok(out.join("\n"))
}

/// The workspace step: `--digest` (in every state, WD-15 review F1); already approved; the user config (call 7); the
/// listing and the question; the store (R§7.2).
fn approve_files(ctx: &VerbCtx, at: &At, w: Workspace, args: &Args, input: &mut dyn BufRead, prompt: &mut dyn Write) -> anyhow::Result<String> {
    let Workspace { digest, read } = w;
    // R§7.1 step 4 (WD-15 review F1): in every state, before the already-approved check, so a script learns that the
    // files it read are not the files that apply. Upper-case hex is compared in lower case; the line shows the value as
    // given.
    if let Some(hex) = args.digest.as_deref().filter(|h| h.to_ascii_lowercase() != digest) {
        bail!("zygo: the workspace files changed: their digest is {digest}, not {hex}; nothing approved");
    }
    // R§7.1 step 5.
    let Some((full_ref, files, def)) = read else {
        return Ok(format!("workspace files already approved ({digest})"));
    };
    let cfg = user_config(&ctx.paths).map_err(|e| anyhow!("zygo: user config not read ({}); nothing approved", esc(&e.to_string())))?;
    let home = pool::home();
    let shown_files = show(at.top, &full_ref, &files, &digest, &def, &cfg, home.as_deref());
    // R§7.1 step 6: with `--yes` the listing is part of the result (stdout); else it and the question go to `prompt`.
    if !args.yes {
        let _ = write!(prompt, "{shown_files}\n{QUESTION}");
        let _ = prompt.flush();
        if !super::plugins::confirm(input) {
            return Ok(NOT_APPROVED.into());
        }
    }
    // R§7.1 step 7, plan call 8.
    let done = match approve_workspace_in(at.file, &at.id, &digest) {
        Ok(Stored::Added) => format!("approved {digest}\n{NEXT}"),
        Ok(Stored::AlreadyPresent) => format!("workspace files already approved ({digest})"),
        // WD-15 review round 2 finding 4: the whole chain, so the cause follows the path.
        Err(e) => bail!("zygo: cannot store the approval: {}; nothing approved", esc(&format!("{e:#}"))),
    };
    Ok(if args.yes { format!("{shown_files}\n{done}") } else { done })
}

/// VG§6.4 "Due": the digest of the default branch is not that of the last approved row, or the policy in force cannot
/// be read.
fn due(force: &InForce, policy: &Policy) -> bool {
    !matches!(force, InForce::Approved(p) if p.digest == policy.digest)
}

fn already(policy: &Policy) -> String {
    format!("verification policy already approved ({})", policy.digest)
}

/// The policy step, for a policy that is due: the listing (VG§6.5), the question unless `yes`, and the store of the
/// digest and the commit that were shown.
fn approve_policy(
    at: &At,
    full_ref: &str,
    policy: &Policy,
    force: &InForce,
    yes: bool,
    input: &mut dyn BufRead,
    prompt: &mut dyn Write,
) -> anyhow::Result<String> {
    let shown_policy = show_policy(at.top, full_ref, policy, force);
    if !yes {
        let _ = write!(prompt, "{shown_policy}\n{POLICY_QUESTION}");
        let _ = prompt.flush();
        if !super::plugins::confirm(input) {
            return Ok(POLICY_NOT_APPROVED.into());
        }
    }
    let done = match approve_policy_in(at.file, &at.id, &policy.digest, &policy.commit) {
        Ok(Stored::Added) => format!("approved verification policy {}", policy.digest),
        Ok(Stored::AlreadyPresent) => already(policy),
        Err(e) => bail!("zygo: cannot store the approval: {}; the verification policy is not approved", esc(&format!("{e:#}"))),
    };
    Ok(if yes { format!("{shown_policy}\n{done}") } else { done })
}

/// The listing of VG§6.5: the folder, the ref, the commit, the digest; with a policy in force the weaker changes and
/// the line difference; the whole file; the decision record of `[meta] adr`. Each line from the file goes through the
/// character rule of the listing.
fn show_policy(folder: &Path, full_ref: &str, policy: &Policy, force: &InForce) -> String {
    let mut out = vec![
        format!("folder: {}", esc(&folder.to_string_lossy())),
        format!("ref: {}", esc(full_ref)),
        format!("commit: {}", esc(&policy.commit)),
        format!("digest: {}", policy.digest),
    ];
    match force {
        InForce::None => {}
        InForce::Unreadable { why } => {
            out.push(format!("the approved policy cannot be read ({}); no list of changes and no difference; read the whole file", shown(why)))
        }
        InForce::Approved(old) => {
            out.extend(changes::weaker_list(&old.bytes, &policy.bytes));
            out.push(format!("difference from the approved policy ({}):", short(&old.digest)));
            out.extend(changes::difference(&old.bytes, &policy.bytes));
        }
    }
    out.push(format!("{POLICY_PATH} ({} bytes):", policy.bytes.len()));
    out.extend(listing(&policy.bytes).split('\n').map(|l| format!("    {l}")));
    let table = std::str::from_utf8(&policy.bytes).ok().and_then(|t| t.parse::<toml::Table>().ok());
    if let Some(adr) = table.as_ref().and_then(|t| t.get("meta")?.get("adr")?.as_str()) {
        out.push(format!("decision record: {}", shown(adr)));
    }
    out.join("\n")
}

/// One text in the character rule of the listing (R§7.1 step 6, R-C7): a newline is `\u{a}`.
fn shown(s: &str) -> String {
    line(s)
}

/// A free-text value of the summary (plan call 9, WD-15 review F2): `esc`, then `\` and `"` escaped with `\`, in double
/// quotes, so a `,` `;` `=` or space in it cannot fake the structure of the line.
fn quoted(s: &str) -> String {
    in_quotes(&esc(s))
}

/// `text` in double quotes with `\` and `"` escaped with `\`: the quoting of `quoted`, also used for each ignored entry
/// (WD-15 review round 2 finding 3), which then passes the character rule of the listing (`shown`), so an ESC or a
/// carriage return in its name is still shown as `\u{…}` (R§18 item 7).
fn in_quotes(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The summary of R§7.1 step 6 and R§9.5 "Shown to the operator" (plan call 9): each member of the repository loadout
/// with the defaults filled in, the agent count, each profile, and with a pool the members pinned to claude (A§5.8), or,
/// when `zygo up` refuses the pool (`up::pool_unexpanded`, WD-15 review round 2 finding 1; `up::pool_refused`, WD-15
/// review F6), its reason. Names the shape restricts to `[a-z0-9-]` (member, profile and role names) and the fixed values of `kind` and `job`
/// are bare; the free text of the files (`cwd`, each override's model) is `quoted`.
/// R§10 (WD-15 review round 2 finding 2): when the user config has `[loadout.repository]` (`up::loadout_shadowed`, the
/// decision of `zygo up`), the repository loadout is not used: the summary says so, names no repository member, and
/// counts the agents and the pool members of the user loadout, which `zygo up` starts.
fn summary(def: &Definition, cfg: &Config, home: Option<&Path>) -> Vec<String> {
    let shadowed = up::loadout_shadowed(cfg, def);
    let loadout = if shadowed { cfg.loadout.get(REPOSITORY_LOADOUT).cloned() } else { repository_loadout(def) };
    let panes: Vec<_> = loadout.map(|l| l.window.into_iter().flat_map(|w| w.pane).collect()).unwrap_or_default();
    let or_dash = |v: &Option<String>| v.as_deref().map_or_else(|| "-".to_string(), esc);
    let mut out = vec!["summary:".to_string()];
    if shadowed {
        out.push(format!("  repository loadout not used: the user config has [loadout.{REPOSITORY_LOADOUT}]"));
    }
    out.push(format!("  agents: {}", panes.iter().filter(|p| p.kind != "shell").count()));
    for p in panes.iter().filter(|_| !shadowed) {
        out.push(format!(
            "  member {}: kind {}, job {}, profile {}, pool {}, cwd {}",
            or_dash(&p.name),
            esc(&p.kind),
            or_dash(&p.job),
            or_dash(&p.profile),
            p.pool,
            p.cwd.as_deref().map_or_else(|| "-".to_string(), quoted)
        ));
    }
    for (name, prof) in &def.profiles {
        let overrides: Vec<String> = prof.overrides.iter().map(|(r, m)| format!("{} = {}", esc(r), quoted(m))).collect();
        let disabled: Vec<String> = prof.disabled.iter().map(|r| esc(r)).collect();
        let list = |v: Vec<String>| if v.is_empty() { "-".to_string() } else { v.join(", ") };
        out.push(format!("  profile {}: overrides {}; disabled {}", esc(name), list(overrides), list(disabled)));
    }
    if let Some(tbl) = &def.filters {
        let names: Vec<String> = zygo_config::filters_file::filter_names(tbl)
            .into_iter()
            .map(|(n, disabled)| if disabled { format!("{} (disabled)", esc(&n)) } else { esc(&n) })
            .collect();
        let shown = if names.is_empty() { "-".to_string() } else { names.join(", ") };
        out.push(format!("  filters: {shown}"));
    }
    // R§9.5: the pool members by the rule of `zygo up` (`up::pool_member`); named in `pool::order`, the text of `zygo up`.
    let members: Vec<(usize, _)> =
        panes.iter().enumerate().filter(|(_, p)| up::pool_member(p.pool, p.kind.parse::<zygo_core::Agent>().ok(), p.server.as_deref())).collect();
    if let Some(text) = cfg.workspace.pool.as_deref().filter(|_| !members.is_empty()) {
        // R§9.5: `zygo up` refuses a pool it cannot expand (`up::pool_unexpanded`), so no member is pinned to claude.
        let dir = match pool::expand(text, home) {
            Ok(d) => esc(&d.to_string_lossy()),
            Err(r) => {
                out.push(format!("  {}; zygo up starts nothing", up::pool_unexpanded(text, &r)));
                return out;
            }
        };
        // R§9.5 "Local mode only": `zygo up` refuses the pool, so no member is pinned to claude.
        if let Some(why) = up::pool_refused(cfg) {
            out.push(format!("  pool {dir}: {why}; zygo up starts nothing"));
            return out;
        }
        let names: Vec<Option<String>> = members.iter().map(|(_, p)| p.name.clone()).collect();
        let label = |i: usize| match &members[i].1.name {
            Some(n) => esc(n),
            None => format!("pane {}", members[i].0 + 1),
        };
        let order = pool::order(&names);
        let labels: Vec<String> = order.iter().map(|&i| label(i)).collect();
        let mut l = format!("  {} pinned to claude on pool {dir}", labels.join(", "));
        for &i in &order {
            if let Some(p) = &members[i].1.profile {
                l.push_str(&format!("; profile {} of {} does not apply to a pool member", esc(p), label(i)));
            }
        }
        out.push(l);
    }
    out
}

/// The listing of R§7.1 step 6 (plan call 9): the folder, the full ref, the read commit, the digest, each file with its
/// size and its lines through `listing` (4 spaces in), the ignored entries and the summary.
fn show(folder: &Path, full_ref: &str, files: &Files, digest: &str, def: &Definition, cfg: &Config, home: Option<&Path>) -> String {
    let mut out = vec![
        format!("folder: {}", esc(&folder.to_string_lossy())),
        format!("ref: {}", esc(full_ref)),
        format!("commit: {}", esc(&files.commit)),
        format!("digest: {digest}"),
    ];
    let mut file = |path: String, bytes: &[u8]| {
        out.push(format!("{path} ({} bytes):", bytes.len()));
        if !bytes.is_empty() {
            out.extend(listing(bytes).split('\n').map(|l| format!("    {l}")));
        }
    };
    if let Some(ws) = &files.workspace {
        file(".zygo/workspace.toml".into(), ws);
    }
    for (name, bytes) in &files.profiles {
        file(format!(".zygo/profiles/{}.toml", shown(name)), bytes);
    }
    if let Some(filters) = &files.filters {
        file(".zygo/filters.toml".into(), filters);
    }
    out.push(if files.ignored.is_empty() {
        "ignored: none".to_string()
    } else {
        format!("ignored: {}", files.ignored.iter().map(|e| shown(&in_quotes(e))).collect::<Vec<_>>().join(", "))
    });
    out.extend(summary(def, cfg, home));
    out.join("\n")
}
