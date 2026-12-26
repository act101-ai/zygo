//! Display and match a generated agent name without changing its stored address.

fn short<'a>(workspace: &str, full: &'a str, derived: bool) -> Option<&'a str> {
    if !derived || workspace.is_empty() {
        return None;
    }
    let word = full.strip_prefix(workspace)?.strip_prefix('-')?;
    (!word.is_empty()).then_some(word)
}

/// The name shown to the agent; explicit names keep their spelling.
pub fn display(workspace: &str, full: &str, derived: bool) -> String {
    match short(workspace, full, derived) {
        Some(word) => {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => full.to_string(),
            }
        }
        None => full.to_string(),
    }
}

/// True for the full address and, only for a generated name, its two short forms.
pub fn matches(workspace: &str, full: &str, derived: bool, query: &str) -> bool {
    full == query || short(workspace, full, derived).is_some_and(|word| word == query || display(workspace, full, derived) == query)
}
