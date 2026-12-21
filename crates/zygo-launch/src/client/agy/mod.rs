//! Native Antigravity launch adapter.

use std::io::Write;
use std::path::PathBuf;

use crate::adapter::{AgentAdapter, ChildSpec, LaunchCtx, PluginDelivery, PluginRequest, PluginValue, Preflight};
use zygo_core::{Agent, Transport};

pub use zygo_hooks::agy_style::{clear_session_style, pre_invocation_style_reply, style_marker, write_session_style, ID};

pub fn adapter(zygo: PathBuf) -> Box<dyn AgentAdapter> {
    Box::new(Agy { zygo })
}

struct Agy {
    zygo: PathBuf,
}

impl AgentAdapter for Agy {
    fn agent(&self) -> Agent {
        ID.parse().expect("registered agy client")
    }

    fn program(&self) -> &str {
        "agy"
    }

    fn install_hint(&self) -> &str {
        self.agent().spec().install_hint
    }

    fn picked_model(&self, _args: &[String]) -> Option<String> {
        None
    }

    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        if ctx.transport != Transport::LocalOnly || ctx.proxy.is_some() {
            anyhow::bail!("agy supports local-only transport only");
        }
        let mut supplied = None;
        let mut forwarded = Vec::new();
        let mut args = ctx.args.iter();
        while let Some(arg) = args.next() {
            let value = if arg == "--settings" {
                Some(args.next().ok_or_else(|| anyhow::anyhow!("agy --settings requires a path"))?.as_str())
            } else {
                arg.strip_prefix("--settings=")
            };
            if let Some(value) = value {
                if value.is_empty() || supplied.replace(value).is_some() {
                    anyhow::bail!("agy requires one non-empty --settings path");
                }
            } else {
                forwarded.push(arg.clone());
            }
        }
        let mut merged = match supplied {
            Some(path) => serde_json::from_slice::<serde_json::Value>(&std::fs::read(ctx.cwd.join(path))?)?,
            None => serde_json::json!({}),
        };
        let object = merged.as_object_mut().ok_or_else(|| anyhow::anyhow!("agy settings must be a JSON object"))?;
        let z = crate::client::claude_code::shell_quote(&self.zygo);
        let session = crate::client::claude_code::shell_quote(&ctx.session_dir.root);
        let command = format!("env ZYGO_SESSION_DIR={session} ZYGO_AGENT=agy {z} hook statusline");
        object.insert("statusLine".into(), serde_json::json!({"type":"command","command":command,"enabled":true}));
        let settings = ctx.session_dir.settings_json();
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&settings)?;
        file.write_all(&serde_json::to_vec(&merged)?)?;
        match ctx.plugins.resolved_style() {
            Some(style) => write_session_style(&ctx.session_dir, &style.native_name, &style.body)?,
            None => clear_session_style(&ctx.session_dir)?,
        }
        let mut args = vec!["--settings".into(), settings.to_string_lossy().into_owned()];
        args.extend(forwarded);
        Ok(ChildSpec { args, env: vec![], lines: vec![], log: vec![] })
    }

    fn deliver_plugins(&self, req: &PluginRequest<'_>) -> PluginDelivery {
        let mut delivery = crate::adapter::converted_delivery(req);
        let style = delivery.value.resolved_style().cloned();
        delivery.value = PluginValue::with_style(style);
        delivery.navigation = false;
        delivery.navigation_plugin = None;
        delivery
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
