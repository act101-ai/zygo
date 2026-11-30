//! Workspace mail in the session text (M§8a; owner: node ML-9) and the hook delivery texts (M§7.1, M§7.2; owner:
//! node ML-10).
use zygo_config::JOBS;
use zygo_core::esc;
use zygo_core::hook::HookReply;
use zygo_core::paths::Paths;
use zygo_core::{Agent, ClientSpec};
use zygo_mail_sync::registry::read_cache;
use zygo_mail_sync::state::SyncPaths;
use zygo_workspace::mail::names;
use zygo_workspace::state::{MemberRecord, Workspace};

const MAIL_TAIL: &str = "Send with mail_send (to a name, or `all`); read with mail_read; mail_list shows unread mail and the current members. zygo tells you when mail arrives: before your turn ends, at your next prompt, or with a wake line. Do not poll or wait for mail: end your turn, and you will be woken.";

/// The mail tail of a direct member (automatic enlistment E§5.7): it has no pane, so the wake promise of `MAIL_TAIL`
/// would be false; the tool sentence is that of `MAIL_TAIL`.
const MAIL_TAIL_DIRECT: &str = "Send with mail_send (to a name, or `all`); read with mail_read; mail_list shows unread mail and the current members. zygo cannot wake you; you get mail before your turn ends and at your next prompt.";

/// The job sentence of the orchestrator (workspace definition design R§9.3).
const ORCHESTRATOR_JOB: &str =
    "Your job: orchestrator. Give work to the workers with mail_send, collect their results with mail_read, and check each result against its brief.";

/// The `<orchestrator>` of the worker sentence when no member has the job `orchestrator` (R§9.3).
const NO_ORCHESTRATOR: &str = "the member that gave you the work";

/// The most addresses the "Other machines" clause of item 8 names (mail sync design S§10.4).
const OTHER_MACHINES_MAX: usize = 64;

/// The "Other machines" clause of item 8 (mail sync design S§10.4): each address of `addresses` once, first occurrence
/// kept, each passing `esc`, at most 64, then `and <n> more; mail_list lists all` for the `n` distinct addresses left
/// out. `None` for no address.
pub fn other_machines(addresses: &[String]) -> Option<String> {
    let mut distinct: Vec<&String> = Vec::new();
    for a in addresses {
        if !distinct.contains(&a) {
            distinct.push(a);
        }
    }
    if distinct.is_empty() {
        return None;
    }
    let mut list: Vec<String> = distinct.iter().take(OTHER_MACHINES_MAX).map(|a| esc(a)).collect();
    if distinct.len() > OTHER_MACHINES_MAX {
        list.push(format!("and {} more; mail_list lists all", distinct.len() - OTHER_MACHINES_MAX));
    }
    Some(format!("Other machines: {}; mail them by the full address.", list.join(", ")))
}

/// Item 8 of the session text (M§8a item 1) for the member `own_key` of `ws`, with no remote address:
/// `session_item_with(ws, own_key, &[])`.
pub fn session_item(ws: &Workspace, own_key: &str) -> Option<String> {
    session_item_with(ws, own_key, &[])
}

/// Item 8 of the session text (M§8a item 1) for the member `own_key` of `ws`: its name and the workspace name, or the
/// no-name clause with its pane key, then the valid names of the members in key order, each name once, each with its
/// first member's job in brackets (R§9.3), then the "Other machines" clause of `remote` (S§10.4) when `remote` is not
/// empty, then the mail tail and, last, the job sentence of `own_key` when it has the job `orchestrator` or `worker`.
/// Each name passes `esc`. `None` when `own_key` has no member record: no one can reach that pane by mail
/// (`names::resolve`).
pub fn session_item_with(ws: &Workspace, own_key: &str, remote: &[String]) -> Option<String> {
    let own = ws.members.get(own_key)?;
    let first = match own.valid_name() {
        Some(name) => format!("you are `{}` in workspace `{}`", esc(name), esc(&ws.name)),
        None => format!("you have no mail name; others reach you by pane {}", esc(own_key)),
    };
    let mut names: Vec<String> = Vec::new();
    let mut entries: Vec<String> = Vec::new();
    for t in names::members(ws) {
        let Some(n) = t.name else { continue };
        if names.contains(&n) {
            continue;
        }
        let entry = match ws.members.get(&t.key).and_then(job_of) {
            Some(job) => format!("{} ({job})", esc(&n)),
            None => esc(&n),
        };
        names.push(n);
        entries.push(entry);
    }
    let other = other_machines(remote).map_or(String::new(), |c| format!(" {c}"));
    let job = job_sentence(ws, own).map_or(String::new(), |s| format!(" {s}"));
    let tail = if own.direct { MAIL_TAIL_DIRECT } else { MAIL_TAIL };
    Some(format!("Workspace mail: {first}. Members: `{}`.{other} {tail}{job}", entries.join(", ")))
}

/// The job of `rec` (R§9.3): its `launch.job` when that is one of `JOBS`; any other value is no job.
fn job_of(rec: &MemberRecord) -> Option<&str> {
    rec.launch.job.as_deref().filter(|j| JOBS.contains(j))
}

/// The job sentence of `own` (R§9.3), or `None` with no job. The worker sentence names the first member in key order
/// with the job `orchestrator` by its mail address (`names::sender`), or `the member that gave you the work`.
fn job_sentence(ws: &Workspace, own: &MemberRecord) -> Option<String> {
    match job_of(own)? {
        "orchestrator" => Some(ORCHESTRATOR_JOB.to_string()),
        _ => {
            let o = ws
                .members
                .iter()
                .find(|(_, rec)| job_of(rec) == Some("orchestrator"))
                .map_or_else(|| NO_ORCHESTRATOR.to_string(), |(key, _)| esc(&names::sender(ws, Some(key))));
            Some(format!("Your job: worker. Take your work from {o} by mail, do it through your zygo-<role> subagents, and send the result to {o} with mail_send."))
        }
    }
}

/// The remote addresses of item 8 (S§10.4, S§7.3): from `mail/sync/members.json` when sync is on for `ws_name`; reads
/// config and the cache only, runs no git. A config that does not load, sync off or a bad id: none, and no line (S-C1).
pub(crate) fn remote_addresses(paths: &Paths, ws_id: &str, ws: &Workspace) -> Vec<String> {
    let Ok(m) = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }) else {
        return Vec::new();
    };
    if zygo_workspace::mail::sync_for_workspace(&m.config, ws).is_err() {
        return Vec::new();
    }
    SyncPaths::new(paths, ws_id).map_or_else(|_| Vec::new(), |sp| read_cache(&sp).addresses())
}

/// The delivery line of `n` unread messages (M§7.2): the prompt line, the SessionStart line and the Stop reason.
pub fn delivery_line(n: usize) -> String {
    format!("zygo: {n} new messages; read them with mail_read")
}

/// The Stop hook output that blocks the end of a turn once for `n` unread messages (M§7.1), rendered by the client's
/// `hook_output` (K§6.1.2 concern 3).
pub fn stop_block_for(spec: &ClientSpec, n: usize) -> String {
    let reason = delivery_line(n);
    (spec.hook_output)(&HookReply::Block { reason: &reason, suppress_prompt: false }).to_string()
}

/// `stop_block_for` of the client that a value with no client names (`Agent::DEFAULT`).
pub fn stop_block(n: usize) -> String {
    stop_block_for(Agent::DEFAULT.spec(), n)
}
