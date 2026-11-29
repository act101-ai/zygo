// K§6.1.1: another crate cannot match on the kind of a client.
use zygo_core::Agent;

fn is_claude_code(a: Agent) -> bool {
    match a {
        Agent::ClaudeCode => true,
        _ => false,
    }
}

fn main() {
    let _ = is_claude_code(Agent::DEFAULT);
}
