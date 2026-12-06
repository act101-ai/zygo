//! `/zygo:lead-edit reset` (lead quick-edit design L§6.11): the verb `lead-edit` of the plugin `zygo-work` (PH-24;
//! `plugins/zygo-work/src/verb.rs`), ungated (D56). The present count of the checkout that holds the `cwd` of the
//! prompt hook input becomes its base until the next commit. Only the slash form resets; the shell form `zygo
//! lead-edit` is refused (L§6.11 "Who can reset"; the exception to the one rule of base spec §17.1).

use zygo_core::session_view::SessionView;

use super::verbs::VerbCtx;
use super::UsageError;

/// The line of the refused shell form (L§6.11 "Who can reset"), without the final newline: the plugin's
/// `SHELL_REFUSED`.
pub const SHELL_REFUSED: &str = "zygo lead-edit: type /zygo:lead-edit reset in the session";

/// The handler of the `VERBS` row. The core's verb seam gives the facts: the session fact, quick edit on for the
/// session (a session directory with a readable view whose `lead_quick_edit` holds, L§6.8), the `cwd` of the prompt
/// hook input and the time left of the hook bound (none in the CLI form). The plugin refuses the shell form first,
/// then gives the usage, off and no-cwd replies in that order, then resets with a deadline 500 ms before the end of
/// the hook bound, and at most 5 s. The core refuses the shell form before it loads a plugin, so the refusal writes
/// no file (L§6.11 acceptance item 5: the plugin load writes the precompiled cache and, outside a session, a scratch
/// folder).
pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    if !ctx.slash {
        return Err(UsageError(SHELL_REFUSED.to_string()).into());
    }
    let lead_on = ctx.session_dir.as_ref().is_some_and(|d| SessionView::load(d).is_ok_and(|v| v.lead_quick_edit()));
    let cwd = zygo_hooks::prompt::verb_cwd().map(|c| c.to_string_lossy().into_owned());
    let left_ms = zygo_hooks::prompt::verb_time_left().map(|t| u64::try_from(t.as_millis()).unwrap_or(u64::MAX));
    let facts = serde_json::json!({ "session": ctx.session_dir.is_some(), "lead_on": lead_on, "cwd": cwd, "left_ms": left_ms });
    super::work_text(ctx, "lead-edit", args, facts)
}
