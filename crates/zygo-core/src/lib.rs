pub mod agent_name;
pub mod client;
pub mod console;
pub mod exit;
pub mod file_lock;
pub mod handoff;
pub mod hook;
pub mod ids;
pub mod module;
pub mod overrides;
pub mod paths;
pub mod plugin_set;
pub mod registry;
pub mod restore_record;
pub mod resume_transport;
pub mod role_effort;
pub mod session_dir;
pub mod session_view;
pub mod statusline;
pub mod text;
pub mod tokens;
pub mod transport;
pub mod update_state;
pub mod verbs;

pub use client::{Agent, ClientSpec, Dialect};
pub use role_effort::RoleEffort;
pub use text::{esc, esc_lines};
pub use transport::Transport;

#[cfg(test)]
mod tests {
    use super::Agent;

    /// `Agent::index` is an exhaustive match on the private `Kind`, so a new client does not compile until it has an
    /// index, and this test fails until the client is in `Agent::ALL` at that index.
    #[test]
    fn agent_all_holds_each_variant_at_its_index() {
        for (i, a) in Agent::ALL.into_iter().enumerate() {
            assert_eq!(a.index(), i, "{a}");
            assert_eq!(a.as_str().parse::<Agent>().unwrap(), a);
        }
    }

    /// `Agent::COUNT` counts the clients of the one `agents!` list that declares the private `Kind` and `Agent::ALL`,
    /// so `ALL` holds each client once and cannot miss one.
    #[test]
    fn agent_all_len_is_the_variant_count() {
        assert_eq!(Agent::ALL.len(), Agent::COUNT);
        let mut seen = [false; Agent::COUNT];
        for a in Agent::ALL {
            assert!(!std::mem::replace(&mut seen[a.index()], true), "{a} is in ALL twice");
        }
        assert!(seen.iter().all(|&s| s));
    }
}
