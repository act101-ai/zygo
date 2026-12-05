//! `zygo ls` and `/zygo:ls` (W§12): one line per workspace. The verb is of the plugin `zygo-workspace` (PH-23); this
//! row keeps its command line, its help text and its slash command.

use super::verbs::VerbCtx;
use super::{op5, workspace_text};

/// The OP5 check, then the verb `ls` of the plugin (`plugins/zygo-workspace/src/verb.rs` `ls`).
pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    op5()?;
    workspace_text(ctx, "ls", args)
}

#[cfg(all(test, windows))]
mod op5_slash_ls {
    use super::verb;
    use crate::cmd::UsageError;

    #[test]
    fn op5_slash_ls() {
        let d = tempfile::TempDir::new().unwrap();
        let mut c = crate::cmd::compact::tests::ctx(d.path(), None);
        c.slash = true;
        let e = verb(&c, &[]).unwrap_err();
        assert!(e.downcast_ref::<UsageError>().is_some());
        assert_eq!(e.to_string(), "workspaces need tmux; run zygo in WSL");
    }
}
