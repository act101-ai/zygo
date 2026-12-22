use anyhow::anyhow;
use zygo_core::overrides::Overrides;
use zygo_hooks::workspace::read_session_file;

use super::verbs::{mirror, Mirror, VerbCtx, NOT_SAVED};
use super::UsageError;

pub fn run(ctx: &VerbCtx, value: &str) -> anyhow::Result<String> {
    let dir = ctx.session_dir.as_ref().ok_or_else(|| UsageError("zygo transport: not in a zygo session".into()))?;
    if zygo_core::session_view::SessionView::load(dir).ok().is_some_and(|view| view.agent.spec().explicit_profile_proxy) {
        return Err(UsageError("zygo transport: an agy conversation keeps its mode".into()).into());
    }
    let transport = value.parse().map_err(|_| UsageError("zygo transport: expected proxy or local-only".into()))?;
    let bytes = read_session_file(&dir.overrides_json()).map_err(|e| anyhow!("zygo transport: cannot read {e:#}"))?;
    let mut overrides = Overrides::parse(bytes.as_deref());
    overrides.transport = Some(transport);
    overrides.save(dir)?;
    let restore_error = zygo_core::session_view::SessionView::load(dir)
        .ok()
        .is_some_and(|view| zygo_core::restore_record::RestoreStore::at(&ctx.paths).set_transport_override(&view.session, transport).is_err());
    let note = if mirror(ctx, dir, Mirror::Overrides).is_err() || restore_error { NOT_SAVED } else { "" };
    Ok(format!("transport {transport} for the next session start{note}"))
}
