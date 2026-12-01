//! The shape that the registries share (HC§6.7): the one check of a behavior table.

/// The three words of the messages of [`table_faults`] (HC§6.7 rule 3).
pub struct Words {
    /// The word for one declared entry (for the adapter table: `client`).
    pub entry: &'static str,
    /// The word for the table (for the adapter table: `adapter`).
    pub table: &'static str,
    /// The name of the set of the declared entries (for the adapter table: `Agent::ALL`).
    pub set: &'static str,
}

/// The faults of a behavior table with the row names `rows` against the declared names `declared` (HC§6.7 rule 3):
/// for each declared name, in order, no row or more than one row; then, in row order, each row that names nothing
/// declared.
pub fn table_faults(words: &Words, declared: &[&str], rows: &[&str]) -> Vec<String> {
    let Words { entry, table, set } = words;
    let mut faults = Vec::new();
    for name in declared {
        match rows.iter().filter(|r| *r == name).count() {
            0 => faults.push(format!("{entry} {name}: no row in the {table} table")),
            1 => {}
            n => faults.push(format!("{entry} {name}: {n} rows in the {table} table")),
        }
    }
    for row in rows {
        if !declared.contains(row) {
            faults.push(format!("{table} row {row}: no {entry} of {set} has this id"));
        }
    }
    faults
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: Words = Words { entry: "tool", table: "handler", set: "order::TOOLS" };

    #[test] // HC§6.7 rule 3, text 1
    fn table_faults_reports_a_declared_name_with_no_row() {
        assert_eq!(table_faults(&WORDS, &["a", "b"], &["a"]), ["tool b: no row in the handler table"]);
    }

    #[test] // HC§6.7 rule 3, text 2
    fn table_faults_reports_a_declared_name_with_more_than_one_row() {
        assert_eq!(table_faults(&WORDS, &["a", "b"], &["b", "a", "b", "b"]), ["tool b: 3 rows in the handler table"]);
    }

    #[test] // HC§6.7 rule 3, text 3
    fn table_faults_reports_a_row_that_names_nothing_declared() {
        assert_eq!(table_faults(&WORDS, &["a"], &["a", "x"]), ["handler row x: no tool of order::TOOLS has this id"]);
    }

    #[test] // HC§6.7 rule 3: the declared names first, in their order; then the rows, in their order
    fn table_faults_gives_the_declared_names_first_in_order_then_the_rows() {
        assert_eq!(
            table_faults(&WORDS, &["c", "a", "b"], &["y", "b", "x", "b"]),
            [
                "tool c: no row in the handler table",
                "tool a: no row in the handler table",
                "tool b: 2 rows in the handler table",
                "handler row y: no tool of order::TOOLS has this id",
                "handler row x: no tool of order::TOOLS has this id",
            ]
        );
        assert_eq!(table_faults(&WORDS, &["c", "a", "b"], &["b", "c", "a"]), Vec::<String>::new());
    }
}
