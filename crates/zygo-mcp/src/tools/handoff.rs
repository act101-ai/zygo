use serde_json::{json, Value};
use zygo_core::{session_dir::SessionDir, Agent};

use crate::tool::{McpCtx, Tool, ToolDef, ToolError};

pub fn defs(_: bool) -> Vec<ToolDef> {
    vec![ToolDef {
        name: "handoff".into(),
        description: "Prepare a published handoff for the current conversation.".into(),
        input_schema: json!({"type":"object", "properties":{"session_id":{"type":"string"},"nonce":{"type":"string"}}, "required":["session_id","nonce"], "additionalProperties":false}),
    }]
}

pub fn tools(ctx: &McpCtx) -> Vec<Box<dyn Tool>> {
    vec![Box::new(Handoff { dir: ctx.session_dir.clone(), supported: ctx.agent == Agent::DEFAULT })]
}

struct Handoff {
    dir: Option<SessionDir>,
    supported: bool,
}

impl Tool for Handoff {
    fn def(&self) -> ToolDef {
        defs(false).remove(0)
    }

    fn call(&self, args: Value) -> Result<Value, ToolError> {
        let object = args.as_object().ok_or_else(|| ToolError::InvalidParams("expected an object".into()))?;
        let id = object.get("session_id").and_then(Value::as_str).ok_or_else(|| ToolError::InvalidParams("missing session_id".into()))?;
        let nonce = object.get("nonce").and_then(Value::as_str).ok_or_else(|| ToolError::InvalidParams("missing nonce".into()))?;
        if object.len() != 2 {
            return Err(ToolError::InvalidParams("unexpected argument".into()));
        }
        let path = self.dir.as_ref().map(|d| d.root.join("handoff.md").to_string_lossy().into_owned()).unwrap_or_default();
        let state = if self.supported {
            self.dir.as_ref().and_then(|dir| zygo_core::handoff::request(dir, id, nonce).ok()).unwrap_or("manual")
        } else {
            "manual"
        };
        let action = if state == "pending" {
            "End the turn to complete the handoff.".to_owned()
        } else if path.is_empty() {
            "No session path is available. Find the handoff file, run /clear, read it, verify its contents, and continue.".to_owned()
        } else {
            format!("Run /clear, read {path}, verify its contents, and continue.")
        };
        Ok(json!({"state":state,"path":path,"action":action}))
    }
}
