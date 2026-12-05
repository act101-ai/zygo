//! `zygo down [--now] [--timeout <dur>] [--wait] [--all] [--] [<name>]` and `/zygo:down [--now]` (W§12, W§9.3). The
//! verb is of the plugin `zygo-workspace` (PH-23; `plugins/zygo-workspace/src/verb.rs` `down_cli`, `down_slash`); this
//! row keeps its command line, its help text and its slash command.

use super::verbs::VerbCtx;
use super::{cli_ctx, op5, op5_exit, print_err, print_out, workspace_text, workspace_verb};

#[derive(clap::Args)]
pub struct DownArgs {
    /// Stop at once: no drain
    #[arg(long)]
    pub now: bool,
    /// The drain timeout: <n>s, <n>m, <n>h or <n>d
    #[arg(long, value_name = "DUR")]
    pub timeout: Option<String>,
    /// Wait in the foreground until the down ends
    #[arg(long)]
    pub wait: bool,
    /// Stop every workspace that is up
    #[arg(long, conflicts_with = "name")]
    pub all: bool,
    /// Workspace name; default: the workspace of this folder
    pub name: Option<String>,
}

impl DownArgs {
    /// The tokens of the plugin call, in the plugin's order: `--now`, `--timeout <v>`, `--wait`, `--all`, `-- <name>`.
    fn tokens(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.now {
            v.push("--now".to_string());
        }
        if let Some(t) = &self.timeout {
            v.extend(["--timeout".to_string(), t.clone()]);
        }
        if self.wait {
            v.push("--wait".to_string());
        }
        if self.all {
            v.push("--all".to_string());
        }
        if let Some(n) = &self.name {
            v.extend(["--".to_string(), n.clone()]);
        }
        v
    }
}

/// The CLI form: the OP5 check, then the verb `down` of the plugin in CLI mode, which writes its own lines as it goes
/// and gives the exit code. A plugin that is not loaded or faults: its line on stderr and exit 1.
pub fn run(a: &DownArgs) -> i32 {
    if let Some(code) = op5_exit() {
        return code;
    }
    match workspace_verb(&cli_ctx(), "down", &a.tokens()) {
        Ok(o) => {
            print_out(&o.stdout);
            print_err(&o.stderr);
            o.code
        }
        Err(line) => {
            print_err(&format!("{line}\n"));
            1
        }
    }
}

/// `/zygo:down [--now]` (D5, OP11, AU18): the OP5 check, then the verb `down` of the plugin in the slash form.
pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    op5()?;
    workspace_text(ctx, "down", args)
}

#[cfg(all(test, windows))]
mod op5_slash_down {
    use super::verb;
    use crate::cmd::UsageError;

    #[test]
    fn op5_slash_down() {
        let d = tempfile::TempDir::new().unwrap();
        let mut c = crate::cmd::compact::tests::ctx(d.path(), None);
        c.slash = true;
        let e = verb(&c, &[]).unwrap_err();
        assert!(e.downcast_ref::<UsageError>().is_some());
        assert_eq!(e.to_string(), "workspaces need tmux; run zygo in WSL");
    }
}
