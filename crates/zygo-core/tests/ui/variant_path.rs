// K§11 item 25: a file outside `zygo_core::client` that names a client variant does not compile.
use zygo_core::Agent;

fn main() {
    let _ = Agent::OpenCode;
}
