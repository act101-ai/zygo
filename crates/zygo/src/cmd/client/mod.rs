#[cfg(test)]
mod tests {
    use super::*;

    #[test] // K§6.1.1: one shim row per client of Agent::ALL, as the adapter table has
    fn the_shim_table_has_one_row_per_client() {
        let rows: Vec<&str> = SHIMS.iter().map(|s| s.id).collect();
        for a in Agent::ALL {
            assert_eq!(rows.iter().filter(|r| **r == a.spec().id).count(), 1, "{a}");
            assert_eq!(shim_for(a).id, a.spec().id, "{a}");
        }
        assert_eq!(rows.len(), Agent::COUNT);
    }
}
