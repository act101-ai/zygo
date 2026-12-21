//! Native Antigravity launch adapter.

use std::io::Write;
use std::path::PathBuf;

use crate::adapter::{AgentAdapter, ChildSpec, LaunchCtx, Preflight};
use zygo_core::{Agent, Transport};

pub const ID: &str = "agy";

pub fn adapter(_zygo: PathBuf) -> Box<dyn AgentAdapter> {
    Box::new(Agy)
}

struct Agy;

impl AgentAdapter for Agy {
    fn agent(&self) -> Agent {
        ID.parse().expect("registered agy client")
    }

    fn program(&self) -> &str {
        "agy"
    }

    fn install_hint(&self) -> &str {
        "Install Antigravity CLI and make agy available on PATH."
    }

    fn picked_model(&self, _args: &[String]) -> Option<String> {
        None
    }

    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        if ctx.transport != Transport::LocalOnly || ctx.proxy.is_some() {
            anyhow::bail!("agy supports local-only transport only");
        }
        if ctx.args.iter().any(|a| a == "--settings" || a.starts_with("--settings=")) {
            anyhow::bail!("agy cannot use a separate --settings argument");
        }
        let settings = ctx.session_dir.settings_json();
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&settings)?;
        // Disable the inherited command until callbacks have session identity binding.
        file.write_all(br#"{"statusLine":{"type":"command","command":"true","enabled":false}}"#)?;
        let mut args = vec!["--settings".into(), settings.to_string_lossy().into_owned()];
        args.extend(ctx.args.clone());
        Ok(ChildSpec { args, env: vec![], lines: vec![], log: vec![] })
    }

    fn preflight(&self, _ctx: &LaunchCtx) -> Result<(), Preflight> {
        Ok(())
    }

    fn refusal(&self, ctx: &LaunchCtx) -> Option<String> {
        (ctx.transport != Transport::LocalOnly || ctx.proxy.is_some()).then(|| "agy supports local-only transport only".into())
    }

    fn has_session_arg(&self, args: &[String]) -> bool {
        args.iter().any(|a| a == "--conversation" || a.starts_with("--conversation="))
    }

    fn resume_args(&self, id: &str) -> Vec<String> {
        vec!["--conversation".into(), id.into()]
    }
}
