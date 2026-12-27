//! Display and match a generated agent name without changing its stored address.

fn short<'a>(workspace: &str, full: &'a str, derived: bool) -> Option<&'a str> {
    if !derived || workspace.is_empty() {
        return None;
    }
    let mut slug = String::new();
    for c in workspace.chars() {
        let c = c.to_ascii_lowercase();
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { '-' };
        if c != '-' || !slug.ends_with('-') {
            slug.push(c);
        }
    }
    let slug = slug.trim_matches('-');
    let slug = match slug.chars().next() {
        None => "session".to_string(),
        Some(c) if c.is_ascii_lowercase() => slug.to_string(),
        Some(_) => format!("w-{slug}"),
    };
    let slug: String = slug.chars().take(32).collect();
    let slug = slug.trim_end_matches('-');
    for (i, _) in full.match_indices('-') {
        let suffix = &full[i..];
        if suffix.len() >= 32 {
            continue;
        }
        let prefix: String = slug.chars().take(32 - suffix.len()).collect();
        if full[..i] == *prefix.trim_end_matches('-') && suffix.len() > 1 {
            return Some(&suffix[1..]);
        }
    }
    None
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
