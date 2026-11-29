pub mod claude_code;
pub mod opencode;

use std::path::{Path, PathBuf};

use zygo_core::Agent;

use crate::adapter::AgentAdapter;
use crate::env::Env;

/// Makes a client's adapter for one launch; the argument is the zygo binary that the hooks and the plugin run.
pub type MakeAdapter = fn(PathBuf) -> Box<dyn AgentAdapter>;

/// The behavior registry (K§6.1.1, upper layer): one row per client of `Agent::ALL`, keyed by client id.
pub const ADAPTERS: &[(&str, MakeAdapter)] = &[(claude_code::ID, claude_code::adapter), (opencode::ID, opencode::adapter)];

/// The adapter of `agent` for one launch, from its row of [`ADAPTERS`]; `zygo` is the zygo binary that the hooks and
/// the plugin run.
pub fn adapter_for(agent: Agent, zygo: PathBuf) -> Box<dyn AgentAdapter> {
    let id = agent.spec().id;
    match ADAPTERS.iter().find(|(row, _)| *row == id) {
        Some((_, make)) => make(zygo),
        None => panic!("client {id}: no row in the adapter table (test the_adapter_table_has_one_row_per_client)"),
    }
}

/// The faults of an adapter table with the row ids `rows` (K§6.1.1): for each client of `Agent::ALL`, in that order,
/// no row or more than one row; then, in row order, each row whose id is not the id of a client of `Agent::ALL`.
pub fn table_faults(rows: &[&str]) -> Vec<String> {
    let mut faults = Vec::new();
    for a in Agent::ALL {
        let id = a.spec().id;
        match rows.iter().filter(|r| **r == id).count() {
            0 => faults.push(format!("client {id}: no row in the adapter table")),
            1 => {}
            n => faults.push(format!("client {id}: {n} rows in the adapter table")),
        }
    }
    for row in rows {
        if !Agent::ALL.iter().any(|a| a.spec().id == *row) {
            faults.push(format!("adapter row {row}: no client of Agent::ALL has this id"));
        }
    }
    faults
}

/// AU61 (D8, at a resume): `None` when the launch `PATH` has `program`; else `saved` when it is an existing file.
pub fn saved_program(env: &Env, program: &str, saved: Option<&Path>, cwd: &Path) -> Option<PathBuf> {
    if which::which_in(program, env.get("PATH"), cwd).is_ok() {
        return None;
    }
    saved.filter(|p| p.is_file()).map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> Vec<&'static str> {
        Agent::ALL.iter().map(|a| a.spec().id).collect()
    }

    #[test] // K§6.1.1: one row per client of Agent::ALL
    fn the_adapter_table_has_one_row_per_client() {
        let rows: Vec<&str> = ADAPTERS.iter().map(|(id, _)| *id).collect();
        assert_eq!(table_faults(&rows), Vec::<String>::new());
        for a in Agent::ALL {
            let adapter = adapter_for(a, PathBuf::new());
            assert_eq!(adapter.agent(), a);
            assert_eq!(adapter.program(), a.spec().program);
            assert_eq!(adapter.install_hint(), a.spec().install_hint);
        }
    }

    #[test] // K§6.1.1: the table check fails on a table with a client of Agent::ALL missing
    fn a_table_with_a_client_missing_fails() {
        let ids = ids();
        let (last, head) = ids.split_last().unwrap();
        assert_eq!(table_faults(head), [format!("client {last}: no row in the adapter table")]);
    }

    #[test] // K§6.1.1: the table check fails on a client with two rows
    fn a_client_with_two_rows_fails() {
        let mut rows = ids();
        rows.push(rows[0]);
        assert_eq!(table_faults(&rows), [format!("client {}: 2 rows in the adapter table", rows[0])]);
    }

    #[test]
    fn a_row_that_names_no_client_fails() {
        let mut rows = ids();
        rows.push("no-such-client");
        assert_eq!(table_faults(&rows), ["adapter row no-such-client: no client of Agent::ALL has this id".to_string()]);
    }
}
