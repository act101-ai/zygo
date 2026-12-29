//! Runtime handoff threshold.

use anyhow::{anyhow, bail};
use zygo_core::{handoff, Agent};
use zygo_hooks::workspace::{record_of, verb_member};
use zygo_workspace::{snapshot, state::Store};

use super::verbs::VerbCtx;

pub fn run_scheduled(dir: &std::path::Path, id: &str, nonce: &str) -> i32 {
    let session = zygo_core::session_dir::SessionDir::new(dir.to_path_buf());
    if zygo_hooks::handoff::run_scheduled(&session, id, nonce).is_ok() {
        0
    } else {
        for step in [zygo_workspace::handoff::Step::Clear, zygo_workspace::handoff::Step::Resume] {
            let _ = zygo_workspace::handoff::manual(&session, id, nonce, step);
        }
        let _ = zygo_workspace::handoff::notice_manual(&session, id, nonce);
        1
    }
}

pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    if ctx.save || args.len() != 1 {
        bail!("use: zygo handoff <count|off>");
    }
    let value = &args[0];
    let (count, warnings) = zygo_config::handoff::resolve_handoff(&[("handoff", value)]);
    if !warnings.is_empty() {
        bail!("invalid handoff threshold: use a positive count or off");
    }
    let dir = ctx.session_dir.as_ref().ok_or_else(|| anyhow!("handoff requires a session"))?;
    let env = |key: &str| std::env::var_os(key);
    let gate = ctx.slash.then_some(&env as &dyn Fn(&str) -> Option<std::ffi::OsString>);
    if let Some(member) = verb_member(dir, &ctx.paths, gate) {
        let store = Store::open(&ctx.paths, &member.ws_id);
        let result = store.update_existing(snapshot::HOOK_WAIT, &mut |workspace| {
            let rec = workspace.members.get_mut(&member.pane).ok_or_else(|| anyhow!("missing workspace member"))?;
            if !record_of(rec, &member.session) {
                bail!("workspace member belongs to another session");
            }
            let managed = !rec.direct && rec.launch.kind == "claude-code".parse::<Agent>().unwrap();
            handoff::publish(dir, count, managed && count.is_some())?;
            rec.handoff = Some(value.clone());
            Ok(())
        });
        match result {
            Ok(Some(_)) => {}
            Ok(None) => bail!("workspace no longer exists"),
            Err(err) => return Err(anyhow!("handoff update failed; live state may have changed: {err}")),
        }
    } else {
        handoff::set_threshold(dir, count)?;
    }
    Ok(format!("handoff: {value}"))
}
