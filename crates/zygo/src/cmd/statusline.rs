//! `zygo statusline` and `/zygo:statusline` (status line design SL§6.2): session, `--save`.
//!
//! The compact and verbose styles are removed: the status line has two lines. With no argument the verb prints
//! `statusline default`; any argument gives exit 2 and the line of SL§6.2 and writes nothing, until SL-7 adds the
//! settings forms of SL§6.5. The verb is the same in a Claude Code session and in an OpenCode session.

use super::verbs::VerbCtx;
use super::UsageError;

/// The line of SL§6.2 for an argument of the removed styles.
const REMOVED: &str = "zygo statusline: the compact and verbose styles are removed; type zygo statusline for the settings";

pub fn run(_ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    if args.is_empty() {
        Ok("statusline default".into())
    } else {
        Err(UsageError(REMOVED.into()).into())
    }
}

pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    run(ctx, args)
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::cmd::compact::tests::ctx;
    use crate::cmd::verbs::tests::{sd, usage_text, v};

    /// SL§6.2 row "zygo statusline compact and verbose", D59 (j), (x): every argument, in a session, outside one and
    /// with `--save`, gives the line and writes nothing.
    #[test]
    fn twoline_every_argument_exits_2_with_the_removed_line() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        let saved = |c: VerbCtx| VerbCtx { save: true, ..c };
        for c in [ctx(d.path(), Some(&dir)), ctx(d.path(), None), saved(ctx(d.path(), None)), saved(ctx(d.path(), Some(&dir)))] {
            // `compact --save` as one argument: the bare style name is also a registered tool name (HC§6.11).
            for a in [&["compact --save"][..], &["verbose"], &["wide"], &["verbose", "x"]] {
                assert_eq!(
                    usage_text(run(&c, &v(a))),
                    "zygo statusline: the compact and verbose styles are removed; type zygo statusline for the settings",
                    "{a:?}"
                );
            }
        }
        assert!(!dir.join("overrides.json").exists());
        assert!(!d.path().join("config.toml").exists());
    }

    /// SL§6.2, D59 (j): no argument prints `statusline default`, in a session, outside one and with `--save`.
    #[test]
    fn twoline_no_argument_prints_statusline_default() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        std::fs::write(d.path().join("config.toml"), "[statusline]\nstyle = \"verbose\"\n").unwrap();
        let saved = |c: VerbCtx| VerbCtx { save: true, ..c };
        for c in [ctx(d.path(), Some(&dir)), ctx(d.path(), None), saved(ctx(d.path(), None)), saved(ctx(d.path(), Some(&dir)))] {
            assert_eq!(run(&c, &[]).unwrap(), "statusline default");
        }
        assert!(!dir.join("overrides.json").exists());
    }
}
