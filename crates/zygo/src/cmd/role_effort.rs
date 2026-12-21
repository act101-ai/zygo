use anyhow::anyhow;
use zygo_core::overrides::Overrides;
use zygo_core::role_effort::{is_builtin_role, RoleEffort};
use zygo_hooks::workspace::read_session_file;

use super::verbs::{mirror, Mirror, VerbCtx, NOT_SAVED};
use super::UsageError;

pub fn run(ctx: &VerbCtx, role: &str, level: &str) -> anyhow::Result<String> {
    if !is_builtin_role(role) {
        return Err(UsageError(format!("zygo role-effort: unknown built-in role `{}`", zygo_core::esc(role))).into());
    }
    let effort: RoleEffort = level.parse().map_err(|_| UsageError("zygo role-effort: expected low, medium or high".into()))?;
    let dir = ctx.session_dir.as_ref().ok_or_else(|| UsageError("zygo role-effort: not in a zygo session".into()))?;
    let bytes = read_session_file(&dir.overrides_json()).map_err(|e| anyhow!("zygo role-effort: cannot read {e:#}"))?;
    let mut overrides = Overrides::parse(bytes.as_deref());
    overrides.role_effort.insert(role.to_string(), effort.as_str().to_string());
    overrides.save(dir)?;
    let restore_error = zygo_core::session_view::SessionView::load(dir).ok().is_some_and(|view| {
        zygo_core::restore_record::RestoreStore::at(&ctx.paths).set_role_effort_override(&view.session, role.to_string(), effort).is_err()
    });
    let note = if mirror(ctx, dir, Mirror::Overrides).is_err() || restore_error { NOT_SAVED } else { "" };
    Ok(format!("role effort {role}={effort} for the next session start{note}"))
}
