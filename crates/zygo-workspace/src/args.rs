//! Argument filter, bypass detection and user-info check. Owner: node W4 (AU30, AU70, AU98).
//! A relative path is resolved against the current directory of the process, or against the base of `filter_from` and
//! `removed_labels`.
//! The functions write no log and no output (W-C7).
use std::path::{Path, PathBuf};

use zygo_core::client::{ArgClass, ArgFlag, Arity};
use zygo_core::Agent;

/// Whether `value` is inline JSON for [`ArgClass::PathOrInline`]: its first non-space character is `{`.
fn inline_json(value: &str) -> bool {
    value.trim_start().starts_with('{')
}

fn lookup(agent: Agent, name: &str) -> Option<&'static ArgFlag> {
    static RESUME: ArgFlag = ArgFlag { names: &["--resume"], arity: Arity::Required, class: ArgClass::Session };
    agent
        .spec()
        .arg_flags
        .iter()
        .find(|f| f.names.contains(&name))
        .or_else(|| (agent.spec().session_id_flags == ["--session"] && name == "--resume").then_some(&RESUME))
}

/// The launch arguments that AU30 lets the workspace save.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filtered {
    /// The arguments to save, in input order. File paths are absolute.
    pub kept: Vec<String>,
    /// The names of the content flags that lost an inline value, each one time (`member.dropped_flags`).
    pub dropped_flags: Vec<String>,
}

/// The result of one walk over the arguments. No `Debug`: `removed` can hold prompt text.
#[derive(Default)]
struct Walk {
    kept: Vec<String>,
    dropped_flags: Vec<String>,
    removed: Vec<String>,
    /// A session flag was met before `--`.
    session: bool,
    /// Each table flag met before `--`, in order.
    occurrences: Vec<Occurrence>,
    /// One label per removal, in token order (FIX-27 D8): a table flag name, `<positional>`, `--` or `<after -->`.
    labels: Vec<String>,
}

/// One table flag that the walk met before `--`. No `Debug`: `values` can hold prompt text.
#[derive(Clone, PartialEq, Eq)]
pub struct Occurrence {
    /// The long name of the flag.
    pub name: &'static str,
    /// Its values as typed: the attached value, or the value tokens after the flag token.
    pub values: Vec<String>,
    /// The tokens of `args` that the flag and its values take; a short-flag cluster shares its token.
    pub tokens: std::ops::Range<usize>,
}

/// What became of one flag of the table and its values.
struct Outcome {
    /// The flag stays in the saved arguments.
    flag_kept: bool,
    /// The attached value to save with a kept flag.
    attached: Option<String>,
    /// The value tokens after the flag token that are saved.
    kept: Vec<String>,
    /// The value tokens after the flag token that are removed, as typed.
    removed: Vec<String>,
    /// A content value was dropped.
    dropped: bool,
}

/// The path that `value` names: relative to `base` when one is given (W7 D32), else as typed (the process cwd).
fn resolved(value: &str, base: Option<&Path>) -> PathBuf {
    base.map_or_else(|| PathBuf::from(value), |b| b.join(value))
}

/// The absolute form of `value` (taken relative to `base` when one is given) as text, or `None` when there is none.
fn absolute(value: &str, base: Option<&Path>) -> Option<String> {
    std::path::absolute(resolved(value, base)).ok()?.into_os_string().into_string().ok()
}

/// The text to save for one value of a flag of `class`, or `None` when the value is removed.
fn saved_value(class: ArgClass, value: &str, base: Option<&Path>) -> Option<String> {
    match class {
        ArgClass::Remove | ArgClass::Session => None,
        ArgClass::Keep => Some(value.to_string()),
        ArgClass::Path => Some(absolute(value, base).unwrap_or_else(|| value.to_string())),
        ArgClass::Content => match std::path::absolute(resolved(value, base)) {
            Ok(path) if path.is_file() => Some(path.into_os_string().into_string().unwrap_or_else(|_| value.to_string())),
            _ => None,
        },
        ArgClass::PathOrInline => (!inline_json(value)).then(|| value.to_string()),
    }
}

/// Whether a removed value of a flag of `class` is a dropped inline value (`dropped_flags`).
fn drops(class: ArgClass) -> bool {
    matches!(class, ArgClass::Content | ArgClass::PathOrInline)
}

/// Takes the values of `flag`: the attached value when there is one, else the next tokens by arity (`next` moves
/// past them). Then applies the class of the flag.
fn settle(flag: &ArgFlag, attached: Option<&str>, args: &[String], next: &mut usize, base: Option<&Path>) -> Outcome {
    if let Some(value) = attached {
        let saved = saved_value(flag.class, value, base);
        return Outcome { flag_kept: saved.is_some(), dropped: drops(flag.class) && saved.is_none(), attached: saved, kept: vec![], removed: vec![] };
    }
    let start = *next;
    match flag.arity {
        Arity::None => {}
        Arity::Required => *next = args.len().min(start + 1),
        Arity::Optional => {
            if args.get(start).is_some_and(|t| !t.starts_with('-')) {
                *next = start + 1;
            }
        }
        Arity::Variadic => {
            while args.get(*next).is_some_and(|t| !t.starts_with('-')) {
                *next += 1;
            }
        }
    }
    let (mut kept, mut removed) = (vec![], vec![]);
    for value in &args[start..*next] {
        match saved_value(flag.class, value, base) {
            Some(saved) => kept.push(saved),
            None => removed.push(value.clone()),
        }
    }
    let flag_kept = match flag.class {
        ArgClass::Remove | ArgClass::Session => false,
        ArgClass::Keep | ArgClass::Path => true,
        ArgClass::Content => !kept.is_empty(),
        ArgClass::PathOrInline => removed.is_empty(),
    };
    Outcome { flag_kept, attached: None, dropped: drops(flag.class) && !removed.is_empty(), kept, removed }
}

fn occurrence(flag: &ArgFlag, attached: Option<&str>, after: &[String], tokens: std::ops::Range<usize>) -> Occurrence {
    let values = match attached {
        Some(v) => vec![v.to_string()],
        None => after.to_vec(),
    };
    Occurrence { name: flag.names[flag.names.len() - 1], values, tokens }
}

/// The value that the letter `letter` of a short cluster takes from `rest`, the text after it in the same token, with
/// the separator that a kept token writes before the saved value; `None` when the letter takes no value from the
/// token and the walk goes on to the next letter (FIX-32 B1). The last letter (`rest` empty) never has one here; it
/// takes the next tokens. Else the rule is the one of the client's parser (`ClientSpec::cluster_value`).
fn attached_value<'a>(agent: Agent, flag: Option<&ArgFlag>, letter: char, rest: &'a str) -> Option<(&'static str, &'a str)> {
    if rest.is_empty() {
        return None;
    }
    (agent.spec().cluster_value)(flag.map(|f| f.arity), letter, rest)
}

/// Whether the client's walk (`ClientSpec::subcommand`) reads `after` as its subcommand and not as the value of the
/// flag `token` (OC-12 review L1; OpenCode 2.4.3, oc-parse P7: a name of `SUBCOMMANDS` after a flag that is not in
/// `ROOT_VALUE_FLAGS`). The filter then gives `after` to no flag; it is the removed positional. A client without
/// subcommands gives `false`.
fn yields_to_subcommand(agent: Agent, token: &str, after: Option<&str>) -> bool {
    after.is_some_and(|w| (agent.spec().subcommand)(&[token.to_string(), w.to_string()]).is_some_and(|(at, _)| at == 1))
}

fn walk(agent: Agent, args: &[String], base: Option<&Path>) -> Walk {
    let mut out = Walk::default();
    let mut next = 0;
    while next < args.len() {
        let token = &args[next];
        next += 1;
        if token == "--" {
            // `--` ends the flags: it and every later token are positionals
            out.removed.extend(args[next - 1..].iter().cloned());
            out.labels.push("--".to_string());
            out.labels.extend(args[next..].iter().map(|_| "<after -->".to_string()));
            break;
        }
        if token == "-" || !token.starts_with('-') {
            out.removed.push(token.clone());
            out.labels.push("<positional>".to_string());
            continue;
        }
        let token_at = next - 1;
        let mut outcomes: Vec<(&ArgFlag, Outcome)> = vec![];
        if token.starts_with("--") {
            let (name, attached) = match token.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (token.as_str(), None),
            };
            let Some(flag) = lookup(agent, name) else {
                out.kept.push(token.clone());
                let after = args.get(next).map(String::as_str);
                if (agent.spec().unlisted_takes_value)(token, after) && !yields_to_subcommand(agent, token, after) {
                    out.kept.push(args[next].clone());
                    next += 1;
                }
                continue;
            };
            let start = next;
            // D61 (z): a table flag with no value takes the next token when the client's value rule gives it one (an
            // OpenCode boolean takes `true` or `false`), so the filter and the client's walk read one value.
            let bool_value =
                flag.arity == Arity::None && attached.is_none() && (agent.spec().unlisted_takes_value)(token, args.get(next).map(String::as_str));
            // OC-12 review L1: a subcommand word is not the value of a flag that is not a root value flag
            let wrapper_resume = agent.spec().session_id_flags == ["--session"] && name == "--resume";
            let yields = attached.is_none()
                && ((!wrapper_resume && yields_to_subcommand(agent, token, args.get(next).map(String::as_str)))
                    || (wrapper_resume && args.get(next).is_some_and(|value| value == "--")));
            let read = if bool_value {
                ArgFlag { arity: Arity::Required, ..*flag }
            } else if yields || (agent.spec().session_id_flags == ["--conversation"] && args.get(next).is_some_and(|value| value == "--")) {
                ArgFlag { arity: Arity::None, ..*flag }
            } else {
                *flag
            };
            let outcome = settle(&read, attached, args, &mut next, base);
            out.occurrences.push(occurrence(flag, attached, &args[start..next], token_at..next));
            match (outcome.flag_kept, &outcome.attached) {
                (true, Some(value)) => out.kept.push(format!("{name}={value}")),
                (true, None) => out.kept.push(token.clone()),
                (false, _) => out.removed.push(token.clone()),
            }
            if !outcome.flag_kept || !outcome.removed.is_empty() {
                out.labels.push(name.to_string());
            }
            outcomes.push((flag, outcome));
        } else {
            // `-x` or a cluster `-xyz` (FIX-31 B1): every letter is looked up. Whether a letter that is not the last
            // takes the rest of the token as its value, and so ends the cluster, is the rule of the agent's parser
            // ([`attached_value`], FIX-32 B1). The next token belongs to the last letter only: a table letter takes it by
            // its arity, an unlisted one by the rule of that letter; a cluster that a letter ended gives it to nobody.
            // When any table letter is not kept, the whole cluster and its value are removed.
            let body = &token[1..];
            let mut shape = String::new();
            let mut letters: Vec<char> = vec![];
            let mut last_unlisted: Option<char> = None;
            let mut ended = false;
            for (at, letter) in body.char_indices() {
                let rest = &body[at + letter.len_utf8()..];
                let flag = lookup(agent, &format!("-{letter}"));
                let attached = attached_value(agent, flag, letter, rest);
                let Some(flag) = flag else {
                    if attached.is_some() {
                        // the letter and its value, as typed
                        shape.push_str(&body[at..]);
                        last_unlisted = None;
                        ended = true;
                        break;
                    }
                    shape.push(letter);
                    last_unlisted = Some(letter);
                    continue;
                };
                last_unlisted = None;
                let value = attached.map(|(_, v)| v);
                let start = next;
                // only the last letter takes the next tokens
                // (OC-12 review L1: and not a subcommand word, unless the letter is a root value flag)
                let outcome = if !rest.is_empty() {
                    settle(flag, value, &[], &mut 0, base)
                } else if yields_to_subcommand(agent, token, args.get(next).map(String::as_str))
                    || (agent.spec().session_id_flags == ["--conversation"] && args.get(next).is_some_and(|value| value == "--"))
                {
                    settle(&ArgFlag { arity: Arity::None, ..*flag }, value, args, &mut next, base)
                } else {
                    settle(flag, value, args, &mut next, base)
                };
                out.occurrences.push(occurrence(flag, value, &args[start..next], token_at..next));
                if outcome.flag_kept {
                    shape.push(letter);
                    if let Some(saved) = &outcome.attached {
                        shape.push_str(attached.map_or("", |(sep, _)| sep));
                        shape.push_str(saved);
                    }
                }
                letters.push(letter);
                outcomes.push((flag, outcome));
                if attached.is_some() {
                    ended = true;
                    break;
                }
            }
            let mut taken: Vec<String> = vec![];
            if let Some(letter) = last_unlisted.filter(|_| !ended)
                && (agent.spec().unlisted_takes_value)(&format!("-{letter}"), args.get(next).map(String::as_str))
                && !yields_to_subcommand(agent, token, args.get(next).map(String::as_str))
            {
                taken.push(args[next].clone());
                next += 1;
            }
            let all_kept = outcomes.iter().all(|(_, o)| o.flag_kept);
            for (letter, (_, outcome)) in letters.iter().zip(outcomes.iter_mut()) {
                if !all_kept {
                    let kept = std::mem::take(&mut outcome.kept);
                    outcome.removed.extend(kept);
                }
                if !all_kept || !outcome.removed.is_empty() {
                    out.labels.push(format!("-{letter}"));
                }
            }
            if all_kept {
                out.kept.push(format!("-{shape}"));
                out.kept.extend(taken);
            } else {
                out.removed.push(token.clone());
                out.removed.extend(taken);
            }
        }
        for (flag, outcome) in outcomes {
            out.kept.extend(outcome.kept);
            out.removed.extend(outcome.removed);
            let name = flag.names[flag.names.len() - 1];
            out.session |= flag.class == ArgClass::Session;
            if outcome.dropped && !out.dropped_flags.iter().any(|d| d == name) {
                out.dropped_flags.push(name.to_string());
            }
        }
    }
    out
}

/// Filters the launch arguments of `agent` by AU30. Removed: session arguments, `-p`/`--print`, prompt-text flags
/// with their values, every positional token, and `--` with all tokens after it. A content flag keeps a value only
/// when it names an existing file; its name goes to `dropped_flags` when a value was dropped. Claude Code `--settings`
/// keeps a file path as typed and loses an inline JSON value the same way ([`ArgClass::PathOrInline`], FIX-32 B2). File
/// paths become absolute. All other tokens are kept as typed; a flag that the table does not hold keeps the next token
/// as its value when the client's `ClientSpec::unlisted_takes_value` says so, and a short cluster gives the next
/// token to its last letter only (FIX-31), by the cluster rule of the agent's parser ([`attached_value`], FIX-32 B1).
pub fn filter(agent: Agent, args: &[String]) -> Filtered {
    let walk = walk(agent, args, None);
    Filtered { kept: walk.kept, dropped_flags: walk.dropped_flags }
}

/// [`filter`], with each relative path value (a file path or a content file) taken relative to `base` before it is
/// made absolute and before the file check (W7 D32, AU30: a loadout pane's `args` are relative to that pane's folder).
pub fn filter_from(agent: Agent, args: &[String], base: &Path) -> Filtered {
    let walk = walk(agent, args, Some(base));
    Filtered { kept: walk.kept, dropped_flags: walk.dropped_flags }
}

/// The tokens of `args` that [`filter`] does not keep, as typed, in input order. A short-flag cluster that loses a
/// letter is given one time as typed.
pub fn removable(agent: Agent, args: &[String]) -> Vec<String> {
    walk(agent, args, None).removed
}

/// One label for each removal that [`filter_from`] makes with `base`, in token order, by the same walk (FIX-27 D8): a
/// table flag whose token or any value is removed gives its typed name (before `=`; `-<letter>` for each letter of a
/// short-flag token); a removed positional (also `-`) gives `<positional>`; the `--` that ends the flags gives `--`,
/// then `<after -->` for each later token. A flag value is never labelled, so no label holds a value. The list is
/// empty only when the walk removes nothing.
pub fn removed_labels(agent: Agent, args: &[String], base: &Path) -> Vec<String> {
    walk(agent, args, Some(base)).labels
}

/// Whether `args` hold a session argument of `agent` (W§8.3, AU30), by the same walk as [`filter`]: short clusters,
/// flag values and `--` count as they do there.
pub fn has_session_arg(agent: Agent, args: &[String]) -> bool {
    walk(agent, args, None).session
}

/// W§7.2 member.launch.events_off (FIX-24, AU26): the agent of a start with `args` sends no member events, by the
/// client's "bare" rule (`ClientSpec::events_off`) with the table flags of `args` by the walk of [`filter`] (a flag
/// value and a token after `--` count as nothing). The walk runs only when the client's rule reads it.
pub fn events_off(agent: Agent, args: &[String]) -> bool {
    (agent.spec().events_off)(args, &|| flags(agent, args))
}

/// The subcommand in `args` and its index, by the client's subcommand rule (`ClientSpec::subcommand`); `None` when
/// there is none or zygo reads no subcommand of the client.
pub fn subcommand(agent: Agent, args: &[String]) -> Option<(usize, &str)> {
    (agent.spec().subcommand)(args)
}

/// The index in `args` at which the session arguments go (W§8.3, AU3): right after the subcommand of `args`
/// ([`subcommand`]) when it is a name of the client's `ClientSpec::session_args_after`, else `0`.
pub fn session_args_at(agent: Agent, args: &[String]) -> usize {
    match subcommand(agent, args) {
        Some((at, name)) if agent.spec().session_args_after.contains(&name) => at + 1,
        _ => 0,
    }
}

/// Whether `token` (its text before any `=`) is a flag of the table of `agent` (FIX-27 review round 3: the flag after a
/// secret-named flag is shown as a flag when it is a known one).
pub fn is_flag(agent: Agent, token: &str) -> bool {
    lookup(agent, token.split('=').next().unwrap_or(token)).is_some()
}

/// Every name of the session flags of `agent`, in table order.
pub fn session_flags(agent: Agent) -> Vec<&'static str> {
    agent.spec().arg_flags.iter().filter(|f| f.class == ArgClass::Session).flat_map(|f| f.names.iter().copied()).collect()
}

/// The long name of each table flag in `args` before `--`, in order; values and positionals are not flags.
pub fn flags(agent: Agent, args: &[String]) -> Vec<&'static str> {
    walk(agent, args, None).occurrences.into_iter().map(|o| o.name).collect()
}

/// Each table flag in `args` before `--`, in order, with its values as typed and its tokens, by the same walk as
/// [`filter`]: a flag value or a token after `--` is never a flag.
pub fn occurrences(agent: Agent, args: &[String]) -> Vec<Occurrence> {
    walk(agent, args, None).occurrences
}

const SKIP_PERMISSIONS: &str = "--dangerously-skip-permissions";
const ALLOW_SKIP_PERMISSIONS: &str = "--allow-dangerously-skip-permissions";
const PERMISSION_MODE: &str = "--permission-mode";
const BYPASS_MODE: &str = "bypassPermissions";
const PERMISSION_MODE_BYPASS: &str = "--permission-mode bypassPermissions";
const PERMISSION_MODE_BYPASS_ATTACHED: &str = "--permission-mode=bypassPermissions";

/// The AU70 bypass forms in `args` (the tokens before the first `--`), each one time, in the order of first use:
/// `--dangerously-skip-permissions`, `--allow-dangerously-skip-permissions` and `--permission-mode bypassPermissions`
/// (also typed with `=`). `yolo` adds `yolo = true` at the end. The comparison is exact. The result holds only
/// these fixed texts, so `up` can print it.
pub fn bypass_flags(args: &[String], yolo: bool) -> Vec<String> {
    let flags = args.iter().position(|t| t == "--").map_or(args, |end| &args[..end]);
    let mut found: Vec<&'static str> = vec![];
    for (at, token) in flags.iter().enumerate() {
        let form = match token.as_str() {
            SKIP_PERMISSIONS => SKIP_PERMISSIONS,
            ALLOW_SKIP_PERMISSIONS => ALLOW_SKIP_PERMISSIONS,
            PERMISSION_MODE_BYPASS_ATTACHED => PERMISSION_MODE_BYPASS,
            PERMISSION_MODE if flags.get(at + 1).is_some_and(|v| v == BYPASS_MODE) => PERMISSION_MODE_BYPASS,
            _ => continue,
        };
        if !found.contains(&form) {
            found.push(form);
        }
    }
    if yolo {
        found.push("yolo = true");
    }
    found.into_iter().map(str::to_string).collect()
}

fn is_scheme(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// True when the authority of `url` holds an `@` (AU98), also with an empty user. No URL crate: the rule is wider
/// than a URL parser, and a false `true` only keeps the launch a v1 launch. The function writes no log.
pub fn has_user_info(url: &str) -> bool {
    // a URL parser removes each tab, LF and CR, and the C0 controls and spaces at the two ends
    let text: String = url.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let text = text.trim_matches(|c: char| c <= ' ');
    // a scheme counts only with a `/` or `\` after its `:`, so `host:port` and `user:pass@host` are not read as one
    let rest = match text.split_once(':') {
        Some((scheme, rest)) if is_scheme(scheme) && rest.starts_with(['/', '\\']) => rest,
        _ => text,
    };
    // a URL parser skips each `/` and `\` before the authority of a special URL (`https:/u@h`, `https:\\u@h`)
    let rest = rest.trim_start_matches(['/', '\\']);
    // a `\` does not end the authority here: `https://h\@evil` is reported
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    authority.contains('@')
}
