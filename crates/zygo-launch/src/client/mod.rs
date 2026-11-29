pub mod claude_code;
pub mod opencode;

use std::path::{Path, PathBuf};

use zygo_core::Agent;

use crate::adapter::AgentAdapter;
use crate::env::Env;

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
