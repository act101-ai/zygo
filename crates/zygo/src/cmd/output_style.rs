use anyhow::anyhow;
use zygo_config::style_name::StyleName;
use zygo_core::overrides::Overrides;
use zygo_hooks::workspace::read_session_file;

use super::verbs::{mirror, Mirror, VerbCtx, NOT_SAVED};
use super::UsageError;

pub fn run(ctx: &VerbCtx, value: &str) -> anyhow::Result<String> {
    if value != "none" && StyleName::parse(value).is_none() {
        return Err(UsageError("zygo output-style: expected none or a style name".into()).into());
    }
    let dir = ctx.session_dir.as_ref().ok_or_else(|| UsageError("zygo output-style: not in a zygo session".into()))?;
    let bytes = read_session_file(&dir.overrides_json()).map_err(|e| anyhow!("zygo output-style: cannot read {e:#}"))?;
    let mut overrides = Overrides::parse(bytes.as_deref());
    overrides.output_style = Some(value.to_string());
    overrides.save(dir)?;
    let restore_error = zygo_core::session_view::SessionView::load(dir).ok().is_some_and(|view| {
        zygo_core::restore_record::RestoreStore::at(&ctx.paths).set_style_override(&view.session, Some(value.to_string())).is_err()
    });
    let note = if mirror(ctx, dir, Mirror::Overrides).is_err() || restore_error { NOT_SAVED } else { "" };
    Ok(format!("output style {value} for the next session start{note}"))
}
