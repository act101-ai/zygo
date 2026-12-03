use serde_json::{json, Value};

use crate::tool::{McpCtx, Tool, ToolDef, ToolError};

pub const DESCRIPTION: &str = "Compact this conversation now. Call it at a boundary of your work, when what came before is no longer needed, for example before starting the next unit of a plan.";

/// The `compact` tool. It applies no gate: `build_from` lists it through the gate of the registry (`gate_of`, `listed`).
pub fn tools(_ctx: &McpCtx) -> Vec<Box<dyn Tool>> {
    vec![Box::new(Compact)]
}

/// The definitions of the row, with no session (FM§6.15). The member kind does not change them.
pub fn defs(_direct: bool) -> Vec<ToolDef> {
    vec![compact_def()]
}

fn compact_def() -> ToolDef {
    ToolDef { name: "compact".into(), description: DESCRIPTION.into(), input_schema: json!({"type":"object","additionalProperties":false}) }
}

pub struct Compact;

impl Tool for Compact {
    fn def(&self) -> ToolDef {
        compact_def()
    }
    // No side effect: the proxy sees the tool call (§10.2.3 trigger 2).
    fn call(&self, args: Value) -> Result<Value, ToolError> {
        if args.as_object().is_none_or(|o| !o.is_empty()) {
            return Err(ToolError::InvalidParams("Invalid params: compact takes no arguments".into()));
        }
        Ok(Value::String("compaction requested".into()))
    }
}
