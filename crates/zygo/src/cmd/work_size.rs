use anyhow::anyhow;
use zygo_config::work_size::valid_selector;
use zygo_core::overrides::Overrides;
use zygo_hooks::workspace::read_session_file;
use zygo_plugins::work_size::WorkSize;

use super::verbs::{mirror, Mirror, VerbCtx, NOT_SAVED};
use super::UsageError;

/// `zygo work-size <id|none|--json>` and `/zygo:work-size`.
pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    if args.len() == 1 && args[0] == "--json" {
        return read_active_json(ctx);
    }
    let [value] = args else {
        return Err(UsageError("zygo work-size: usage: work-size <id|none|--json>".into()).into());
    };
    if ctx.save {
        return Err(UsageError("zygo work-size: --save is not supported".into()).into());
    }
    if !valid_selector(value) {
        return Err(UsageError("zygo work-size: expected none or a qualified work size id".into()).into());
    }
    let dir = ctx.session_dir.as_ref().ok_or_else(|| UsageError("zygo work-size: not in a zygo session".into()))?;
    let bytes = read_session_file(&dir.overrides_json()).map_err(|e| anyhow!("zygo work-size: cannot read {e:#}"))?;
    let mut overrides = Overrides::parse(bytes.as_deref());
    overrides.work_size = Some(value.to_string());
    overrides.save(dir)?;
    let restore_error = zygo_core::session_view::SessionView::load(dir).ok().is_some_and(|view| {
        zygo_core::restore_record::RestoreStore::at(&ctx.paths).set_work_size_override(&view.session, Some(value.to_string())).is_err()
    });
    let note = if mirror(ctx, dir, Mirror::Overrides).is_err() || restore_error { NOT_SAVED } else { "" };
    Ok(format!("work size {value} for the next session start{note}"))
}

/// Reads `<session>/work-size.json` locally only (no proxy, store, or config access).
fn read_active_json(ctx: &VerbCtx) -> anyhow::Result<String> {
    let Some(dir) = ctx.session_dir.as_ref() else {
        return Ok("null".into());
    };
    let Ok(Some(bytes)) = read_session_file(&dir.work_size_json()) else {
        return Ok("null".into());
    };
    let Ok(ws) = serde_json::from_slice::<WorkSize>(&bytes) else {
        return Ok("null".into());
    };
    if !valid_selector(&ws.id) || ws.id == "none" || ws.name.trim().is_empty() || ws.symbol.trim().is_empty() || ws.scale.is_empty() {
        return Ok("null".into());
    }
    Ok(serde_json::to_string(&ws)?)
}
