//! The shell words of a guarded `Bash` command and the message of a `git commit` in it: the code of the guard
//! `trailers` of `crates/zygo-work/src/guards.rs` (§13.4, G12, G14), moved with the guard (PH-24). The core keeps its
//! own copy for the guards `attribution` and `output` that stay in the core.

use std::path::{Path, PathBuf};

/// How a shell segment was joined to the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Join {
    /// The first segment.
    Start,
    /// `|` or `|&`.
    Pipe,
    /// `||`, `&&`, `&`, `;`, newline, `(`, `)`.
    Other,
}

/// One pipeline segment: how it joins the one before it and its words, quotes removed.
#[derive(Debug)]
pub(crate) struct Segment {
    // `join` and `heredocs` are read by the guards `output` and `attribution`, which stay in the core.
    #[allow(dead_code)]
    join: Join,
    words: Vec<String>,
    /// The subshells open where the segment starts: each `(` (a subshell or `$(`) before it, less each `)` (FIX-21 round 2
    /// F10).
    depth: usize,
    /// The body of each heredoc whose `<<` is in this segment, in order (FIX-21 round 2 F8).
    #[allow(dead_code)]
    heredocs: Vec<String>,
}

impl Segment {
    fn new(join: Join, depth: usize) -> Segment {
        Segment { join, words: Vec::new(), depth, heredocs: Vec::new() }
    }

    /// The words from the segment's command on: a `{` that opens a group is skipped (Round 3 fix 3).
    fn command(&self) -> &[String] {
        let skip = self.words.iter().take_while(|w| *w == "{").count();
        &self.words[skip..]
    }
}

/// G12: shell words and segments. Single quotes, double quotes (`\"`, `\\`), backslash escapes; the operators
/// split segments only outside quotes. `&` after `>` or `<`, or before `>`, is part of a redirection word.
/// Round 2 fix 7: a `#` that starts a word comments to the newline; heredoc bodies (`<<`, `<<-`, quoted delimiters)
/// are skipped to their terminator line; a newline right after `|` continues the pipeline. Round 3 fix 3: `$(( … ))`
/// and `(( … ))` are one word; backslash-newline is removed; a `(` that opens a segment is skipped. FIX-21 round 2: each
/// segment keeps its subshell depth and the bodies of its heredocs.
pub(crate) fn segments(cmd: &str) -> Vec<Segment> {
    let mut depth = 0;
    let mut out = vec![Segment::new(Join::Start, depth)];
    let mut word: Option<String> = None;
    let mut chars = cmd.chars().peekable();
    let mut prev: Option<char> = None;
    // Heredoc delimiters that wait for the next newline, whether `<<-` strips leading tabs, and the segment of the `<<`.
    let mut heredocs: Vec<(String, bool, usize)> = Vec::new();
    fn end_word(out: &mut [Segment], word: &mut Option<String>) {
        if let Some(w) = word.take() {
            out.last_mut().expect("one segment").words.push(w);
        }
    }
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                let w = word.get_or_insert_with(String::new);
                for q in chars.by_ref() {
                    if q == '\'' {
                        break;
                    }
                    w.push(q);
                }
            }
            '"' => {
                let w = word.get_or_insert_with(String::new);
                while let Some(q) = chars.next() {
                    match q {
                        '"' => break,
                        '\\' => match chars.peek() {
                            Some(&n @ ('"' | '\\')) => {
                                w.push(n);
                                chars.next();
                            }
                            _ => w.push('\\'),
                        },
                        q => w.push(q),
                    }
                }
            }
            // Backslash-newline continues the line (Round 3 fix 3).
            '\\' if chars.next_if_eq(&'\n').is_some() => continue,
            '\\' => {
                let w = word.get_or_insert_with(String::new);
                if let Some(n) = chars.next() {
                    w.push(n);
                }
            }
            // `$((` or a `((` command: arithmetic, one word to its closing `))`, so its `<<` is a shift (Round 3 fix 3).
            '(' if chars.peek() == Some(&'(') && word.as_deref().is_none_or(|w| w.ends_with('$')) => {
                let w = word.get_or_insert_with(String::new);
                w.push(c);
                let mut depth = 1;
                while depth > 0
                    && let Some(n) = chars.next()
                {
                    depth += match n {
                        '(' => 1,
                        ')' => -1,
                        _ => 0,
                    };
                    w.push(n);
                }
            }
            // A `(` that opens a segment opens no new one, so the segment's command is the word after it.
            '(' if out.last().is_some_and(|s| s.words.is_empty()) && word.is_none() => {
                depth += 1;
                out.last_mut().expect("one segment").depth = depth;
            }
            '&' if matches!(prev, Some('>' | '<')) || chars.peek() == Some(&'>') => word.get_or_insert_with(String::new).push(c),
            '#' if word.is_none() => while chars.next_if(|n| *n != '\n').is_some() {},
            '<' if chars.peek() == Some(&'<') => {
                chars.next();
                if chars.next_if_eq(&'<').is_some() {
                    word.get_or_insert_with(String::new).push_str("<<<"); // a here-string
                } else {
                    end_word(&mut out, &mut word);
                    let strip = chars.next_if_eq(&'-').is_some();
                    while chars.next_if(|n| *n == ' ' || *n == '\t').is_some() {}
                    heredocs.push((heredoc_delimiter(&mut chars), strip, out.len() - 1));
                }
            }
            '\n' => {
                end_word(&mut out, &mut word);
                for (d, strip, at) in heredocs.drain(..) {
                    let mut body = String::new();
                    loop {
                        let mut line = String::new();
                        while let Some(n) = chars.next_if(|n| *n != '\n') {
                            line.push(n);
                        }
                        let ended = chars.next().is_none();
                        let line = if strip { line.trim_start_matches('\t') } else { line.as_str() };
                        if line == d {
                            break;
                        }
                        body.push_str(line);
                        body.push('\n');
                        if ended {
                            break;
                        }
                    }
                    out[at].heredocs.push(body);
                }
                let last = out.last().expect("one segment");
                if !(last.join == Join::Pipe && last.words.is_empty()) {
                    out.push(Segment::new(Join::Other, depth));
                }
            }
            '|' | '&' | ';' | '(' | ')' => {
                end_word(&mut out, &mut word);
                match c {
                    '(' => depth += 1,
                    ')' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                let join = match (c, chars.peek()) {
                    ('|', Some('|')) | ('&', Some('&')) => {
                        chars.next();
                        Join::Other
                    }
                    ('|', Some('&')) => {
                        chars.next();
                        Join::Pipe
                    }
                    ('|', _) => Join::Pipe,
                    _ => Join::Other,
                };
                out.push(Segment::new(join, depth));
            }
            c if c.is_whitespace() => end_word(&mut out, &mut word),
            c => word.get_or_insert_with(String::new).push(c),
        }
        prev = Some(c);
    }
    end_word(&mut out, &mut word);
    out
}

/// A heredoc delimiter word, quotes removed: up to a blank or an operator character.
fn heredoc_delimiter(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut d = String::new();
    while let Some(c) = chars.next_if(|n| !n.is_whitespace() && !"|&;()<>".contains(*n)) {
        match c {
            '\'' | '"' => {
                while let Some(q) = chars.next_if(|n| *n != c) {
                    d.push(q);
                }
                chars.next();
            }
            '\\' => d.extend(chars.next()),
            c => d.push(c),
        }
    }
    d
}

/// Round 2 fix 5: a `VAR=value` word.
fn assignment(x: &str) -> bool {
    x.split_once('=').is_some_and(|(n, _)| {
        n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

/// The words of `s` from its program on: after a `{` that opens a group, leading `VAR=value` words and these wrappers
/// with their options (Round 3 fix 5; FIX-21 round 2 F6): `command` (`-p`; with `-v` or `-V` it runs nothing, so the
/// words stop there), `time`, `env` (then its `VAR=value` words), `exec`, `nohup`, `nice`, `stdbuf`, and `timeout` with
/// its duration.
fn program_words(s: &Segment) -> &[String] {
    let mut w: &[String] = s.command();
    loop {
        let Some(first) = w.first().map(String::as_str) else { return w };
        let rest = &w[1..];
        w = match first {
            x if assignment(x) => rest,
            "command" => match rest.first().map(String::as_str) {
                Some("-v" | "-V") => return w,
                _ => skip_options(rest, "", &[], 0),
            },
            "time" => skip_options(rest, "fo", &["format", "output"], 0),
            "env" => skip_options(rest, "uCS", &["unset", "chdir", "split-string"], 0),
            "exec" => skip_options(rest, "a", &[], 0),
            "nohup" => skip_options(rest, "", &[], 0),
            "nice" => skip_options(rest, "n", &["adjustment"], 0),
            "stdbuf" => skip_options(rest, "ioe", &["input", "output", "error"], 0),
            "timeout" => skip_options(rest, "sk", &["signal", "kill-after"], 1),
            _ => return w,
        };
    }
}

/// `w` after a wrapper's options, then `operands` more words. An option is a word that starts with `-` (a lone `-`
/// included); `--` ends them. A short option in `valued` takes the rest of its word or the next word; a long option
/// in `valued_long` takes the next word unless it has `=value` (FIX-21 round 2 F6).
fn skip_options<'a>(w: &'a [String], valued: &str, valued_long: &[&str], operands: usize) -> &'a [String] {
    let mut k = 0;
    while let Some(x) = w.get(k) {
        if x == "--" {
            k += 1;
            break;
        }
        if let Some(long) = x.strip_prefix("--") {
            k += if !long.contains('=') && valued_long.contains(&long) { 2 } else { 1 };
        } else if let Some(flags) = x.strip_prefix('-') {
            let at = flags.char_indices().find(|(_, c)| valued.contains(*c));
            k += match at {
                Some((i, c)) if i + c.len_utf8() == flags.len() => 2,
                _ => 1,
            };
        } else {
            break;
        }
    }
    w.get(k + operands..).unwrap_or_default()
}

/// Git global options that take the next word as their value (Round 2 fix 5).
const GIT_VALUED: [&str; 8] = ["-C", "-c", "--git-dir", "--work-tree", "--namespace", "--super-prefix", "--config-env", "--attr-source"];

/// For program words `w` that run `git` (which may be a path): the index of its subcommand and the directory its `-C`
/// options name, resolved from `cwd`; `None` for another program or no subcommand.
fn git_sub(w: &[String], cwd: &Path) -> Option<(usize, PathBuf)> {
    if !w.first().is_some_and(|x| x == "git" || x.ends_with("/git")) {
        return None;
    }
    let mut dir = cwd.to_path_buf();
    let mut j = 1;
    while let Some(x) = w.get(j)
        && x.starts_with('-')
    {
        if *x == "-C"
            && let Some(d) = w.get(j + 1)
        {
            dir = dir.join(d);
        }
        j += if GIT_VALUED.contains(&x.as_str()) { 2 } else { 1 };
    }
    w.get(j).map(|_| (j, dir))
}

/// G14: the text to search of a `git commit` with `-m`/`--message` (the whole command) or `-F`/`--file` (the file's last
/// `TAIL_BYTES`, through `read_last`); `None` for no such commit, or a file message that cannot be read here.
pub(crate) fn commit_text(cmd: &str, segs: &[Segment], cwd: &Path, read_last: &dyn Fn(&Path) -> Option<String>) -> Option<String> {
    for (i, s) in segs.iter().enumerate() {
        let w = program_words(s);
        let Some((j, dir)) = git_sub(w, cwd) else { continue };
        if w[j] != "commit" {
            continue;
        }
        let (inline, file) = commit_args(w, j + 1);
        if inline {
            return Some(cmd.to_string());
        }
        let Some(f) = file else { continue };
        if f == "-" || f == "/dev/stdin" || after_cd(segs, i) {
            return None;
        }
        return read_last(&dir.join(f));
    }
    None
}

/// A segment before index `i` starts with `cd`: a relative file is then not resolved here.
fn after_cd(segs: &[Segment], i: usize) -> bool {
    segs[..i].iter().any(|s| s.words.first().map(String::as_str) == Some("cd"))
}

/// The option grammar of a git subcommand (git 2.50 `builtin/`): the short options that take a value (attached or the
/// next word), the short options that take only an attached one, the long options with whether each takes the next word,
/// and the long name the guards use for each short option they read.
struct Grammar {
    valued: &'static str,
    optional: &'static str,
    long: &'static [(&'static str, bool)],
    names: &'static [(char, &'static str)],
}

/// `git commit`: `-m`, `-F`, `-c`, `-C`, `-t` take a value; `-S`, `-u` an attached one.
const COMMIT: Grammar = Grammar { valued: "mFcCt", optional: "Su", long: &COMMIT_LONG, names: &[('m', "message"), ('F', "file")] };

/// The options in `w` from index `from` by `g`, in order, each as its long name and its value; `--` ends them. A long
/// option is named as [`long_option`] resolves it (Round 3 fix 5: a unique abbreviation as git's parse-options takes it;
/// unknown or ambiguous: left out); a short option not in `g.names` is left out.
fn options(w: &[String], from: usize, g: &Grammar) -> Vec<(&'static str, Option<String>)> {
    let mut out = Vec::new();
    let mut k = from;
    while let Some(x) = w.get(k) {
        if x == "--" {
            break;
        }
        if let Some(long) = x.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            if let Some((opt, valued)) = long_option(g.long, name) {
                let value = match attached {
                    Some(v) => Some(v),
                    None if valued => {
                        k += 1;
                        w.get(k).cloned()
                    }
                    None => None,
                };
                out.push((opt, value));
            }
        } else if let Some(flags) = x.strip_prefix('-') {
            for (n, ch) in flags.char_indices() {
                let rest = &flags[n + ch.len_utf8()..];
                if g.optional.contains(ch) {
                    break;
                }
                if g.valued.contains(ch) {
                    let value = if rest.is_empty() {
                        k += 1;
                        w.get(k).cloned()
                    } else {
                        Some(rest.to_string())
                    };
                    if let Some((_, name)) = g.names.iter().find(|(c, _)| *c == ch) {
                        out.push((*name, value));
                    }
                    break;
                }
            }
        }
        k += 1;
    }
    out
}

/// The `git commit` options in `w` from index `from`: whether a `-m`/`--message` is given, and the last `-F`/`--file` value.
fn commit_args(w: &[String], from: usize) -> (bool, Option<String>) {
    let o = options(w, from, &COMMIT);
    let file = o.iter().rev().find(|(n, _)| *n == "file").and_then(|(_, v)| v.clone());
    (o.iter().any(|(n, _)| *n == "message"), file)
}

/// `git commit`'s long options (git 2.50 `builtin/commit.c`, hidden ones included) and whether each takes a value in
/// the next word. `--gpg-sign` and `--untracked-files` take one only after `=`.
const COMMIT_LONG: [(&str, bool); 40] = [
    ("quiet", false),
    ("verbose", false),
    ("file", true),
    ("author", true),
    ("date", true),
    ("message", true),
    ("reedit-message", true),
    ("reuse-message", true),
    ("fixup", true),
    ("squash", true),
    ("reset-author", false),
    ("trailer", true),
    ("signoff", false),
    ("template", true),
    ("edit", false),
    ("cleanup", true),
    ("status", false),
    ("gpg-sign", false),
    ("all", false),
    ("include", false),
    ("interactive", false),
    ("patch", false),
    ("only", false),
    ("no-verify", false),
    ("verify", false),
    ("dry-run", false),
    ("short", false),
    ("branch", false),
    ("ahead-behind", false),
    ("porcelain", false),
    ("long", false),
    ("null", false),
    ("amend", false),
    ("no-post-rewrite", false),
    ("post-rewrite", false),
    ("untracked-files", false),
    ("pathspec-from-file", true),
    ("pathspec-file-nul", false),
    ("allow-empty", false),
    ("allow-empty-message", false),
];

/// `git tag`'s long options (git 2.50 `builtin/tag.c`) and whether each takes a value in the next word (FIX-21).
/// `--column` and `--color` take one only after `=`; `--contains`, `--merged` and `--points-at` take the next word.

/// The long option of `table` that `name` names, exactly or as a unique abbreviation, with whether it takes the next word
/// as its value; `None` for a `no-` form or a name git would refuse (unknown or ambiguous).
fn long_option(table: &[(&'static str, bool)], name: &str) -> Option<(&'static str, bool)> {
    if let Some(o) = table.iter().find(|(o, _)| *o == name) {
        return Some(*o);
    }
    if name.is_empty() || name.starts_with("no-") {
        return None;
    }
    let mut hits = table.iter().filter(|(o, _)| o.starts_with(name));
    match (hits.next(), hits.next()) {
        (Some(o), None) => Some(*o),
        _ => None,
    }
}

/// §13.4: no `Zygo-Session:`, or a unit open and no `Zygo-Work:`.
pub(crate) fn lacks_trailers(text: &str, unit_open: bool) -> bool {
    !text.contains("Zygo-Session:") || (unit_open && !text.contains("Zygo-Work:"))
}
