//! Declarative O-C9 TOML filter engine (`D7`, `D10`).
//!
//! Each declarative filter uses positive-noise-only shaping:
//! - requires at least one whole-line `confirm_summary` match before hiding anything;
//! - gives `keep_sections` strict precedence over `hide_lines`;
//! - excludes lines ending in `\r` or ` [repeated <n> times]`;
//! - preserves every unmatched line verbatim and in order;
//! - replaces hidden lines with one `[zygo: <n> <note_label> lines hidden]` note only when strictly shorter.

use std::mem::take;

use regex::{Regex, RegexBuilder};
use serde::Deserialize;

use super::runner::COUNTED;

/// Maximum compiled NFA size (bytes) accepted for a declarative regex (`design.md` §4.1).
const MAX_REGEX_SIZE: usize = 1 << 20;

/// Maximum command bytes parsed for stage matching (matches `zygo-results` `MAX_COMMAND_BYTES`).
const MAX_COMMAND_BYTES: usize = 4096;

/// Maximum shell nesting depth while lexing commands.
const MAX_DEPTH: usize = 4;

/// Placed filter names that declarative TOML filters may never shadow (`design.md` §4.1, `D10`).
const PLACED_NAMES: [&str; 5] = ["cargo-test", "pytest", "go-test", "js-test", "dedup"];

/// One command-matching entry `(program, optional subcommands)` in a declarative filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRule {
    pub program: String,
    pub subcommands: Option<Vec<String>>,
}

/// End boundary for a `keep_sections` block.
#[derive(Debug, Clone)]
pub enum KeepEnd {
    BlankLine,
    Eof,
    Pattern(Regex),
}

/// One `keep_sections` block rule `{ start, end }`.
#[derive(Debug, Clone)]
pub struct KeepSection {
    pub start: Regex,
    pub end: KeepEnd,
}

/// A compiled declarative O-C9 filter (or a `disabled = true` tombstone from a higher layer).
#[derive(Debug, Clone)]
pub struct TomlFilter {
    name: String,
    description: String,
    disabled: bool,
    commands: Vec<CommandRule>,
    exclude_flags: Vec<String>,
    confirm_summary: Vec<Regex>,
    keep_sections: Vec<KeepSection>,
    hide_lines: Vec<Regex>,
    note_label: String,
}

impl TomlFilter {
    /// Filter identifier.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Human-readable description.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Whether a higher layer disabled this filter.
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Noun phrase used in `[zygo: <n> <note_label> lines hidden]`.
    pub fn note_label(&self) -> &str {
        &self.note_label
    }

    /// Whether `command` contains an eligible stage matching `self.commands` without `self.exclude_flags` or
    /// structured machine-output flags (`D8`).
    pub fn matches_command(&self, command: &str) -> bool {
        if self.disabled || is_placed_name(&self.name) {
            return false;
        }
        let Some(stages) = parse_stages(command) else {
            return false;
        };
        if stages.iter().any(|s| has_structured_output_flag(&s.unquoted_args)) {
            return false;
        }
        stages.iter().any(|s| self.stage_matches(s))
    }

    fn stage_matches(&self, stage: &ParsedStage) -> bool {
        if stage.has_dynamic {
            return false;
        }
        if stage.unquoted_args.iter().any(|w| !w.is_empty() && self.exclude_flags.iter().any(|p| w.starts_with(p))) {
            return false;
        }
        self.commands.iter().any(|rule| {
            if rule.program != stage.program {
                return false;
            }
            match &rule.subcommands {
                None => true,
                Some(subs) => match_subcommands(stage, subs),
            }
        })
    }

    /// Evaluates this declarative filter against `command` and `output`, enforcing `confirm_summary`, `keep_sections`
    /// precedence, CR and `[repeated <n> times]` guards, and the no-growth invariant.
    pub fn shape(&self, command: &str, output: &str) -> Option<String> {
        if !self.matches_command(command) {
            return None;
        }
        if !output.split_inclusive('\n').any(|line| {
            let bare = line.strip_suffix('\n').unwrap_or(line);
            self.confirm_summary.iter().any(|re| re.is_match(bare))
        }) {
            return None;
        }

        let lines: Vec<&str> = output.split_inclusive('\n').collect();
        let keep = self.keep_mask(&lines);

        enum Piece<'a> {
            Line(&'a str),
            Note(bool),
        }

        let mut pieces = Vec::with_capacity(lines.len());
        let mut hidden = 0usize;
        for (i, &line) in lines.iter().enumerate() {
            let bare = line.strip_suffix('\n').unwrap_or(line);
            let guarded = keep[i] || bare.ends_with('\r') || COUNTED.is_match(bare);
            if guarded || !self.hide_lines.iter().any(|re| re.is_match(bare)) {
                pieces.push(Piece::Line(line));
            } else {
                if hidden == 0 {
                    pieces.push(Piece::Note(line.ends_with('\n')));
                }
                hidden += 1;
            }
        }
        if hidden == 0 {
            return None;
        }

        let mut out = String::with_capacity(output.len());
        for piece in pieces {
            match piece {
                Piece::Line(l) => out.push_str(l),
                Piece::Note(nl) => {
                    out.push_str(&format!("[zygo: {hidden} {} lines hidden]", self.note_label));
                    if nl {
                        out.push('\n');
                    }
                }
            }
        }
        if out.len() >= output.len() {
            return None;
        }
        Some(out)
    }

    fn keep_mask(&self, lines: &[&str]) -> Vec<bool> {
        let mut keep = vec![false; lines.len()];
        if self.keep_sections.is_empty() {
            return keep;
        }
        let mut active = vec![false; self.keep_sections.len()];
        for (i, &line) in lines.iter().enumerate() {
            let bare = line.strip_suffix('\n').unwrap_or(line);
            for (r_idx, rule) in self.keep_sections.iter().enumerate() {
                if active[r_idx] {
                    keep[i] = true;
                    let closes = match &rule.end {
                        KeepEnd::BlankLine => bare.trim().is_empty(),
                        KeepEnd::Eof => false,
                        KeepEnd::Pattern(re) => re.is_match(bare),
                    };
                    if closes {
                        active[r_idx] = false;
                    }
                } else if rule.start.is_match(bare) {
                    keep[i] = true;
                    let closes_immediately = matches!(rule.end, KeepEnd::BlankLine) && bare.trim().is_empty();
                    if !closes_immediately {
                        active[r_idx] = true;
                    }
                }
            }
        }
        keep
    }
}

/// Ordered set of compiled declarative TOML filters supporting layered override and `disabled = true` merging.
#[derive(Debug, Clone, Default)]
pub struct FilterSet {
    filters: Vec<TomlFilter>,
}

impl FilterSet {
    /// Parses a TOML filter document (`schema_version = 1` optional or `1`, `[filters.<name>]` tables).
    pub fn parse_toml(text: &str) -> Result<FilterSet, String> {
        if text.trim().is_empty() {
            return Ok(FilterSet::default());
        }
        let root: toml::Table = toml::from_str(text).map_err(|e| format!("invalid filters TOML: {e}"))?;
        for key in root.keys() {
            if key != "schema_version" && key != "filters" {
                return Err(format!("unknown top-level key {key:?} in filters TOML"));
            }
        }
        if let Some(v) = root.get("schema_version") {
            match v.as_integer() {
                Some(1) => {}
                Some(other) => return Err(format!("unsupported schema_version {other} (expected 1)")),
                None => return Err("schema_version must be integer 1".to_string()),
            }
        }
        let Some(filters_val) = root.get("filters") else {
            return Ok(FilterSet::default());
        };
        let filters_table = filters_val.as_table().ok_or_else(|| "filters must be a TOML table".to_string())?;

        let mut filters = Vec::with_capacity(filters_table.len());
        for (name, val) in filters_table {
            filters.push(parse_filter_entry(name, val)?);
        }
        Ok(FilterSet { filters })
    }

    /// Merges a higher-precedence layer (`higher`) into `self` (`user > repo > built-in`).
    /// Entries matching placed runner/step names are ignored so placed steps can never be shadowed.
    pub fn merge(&mut self, higher: FilterSet) {
        for entry in higher.filters {
            if is_placed_name(&entry.name) {
                continue;
            }
            if let Some(existing) = self.filters.iter_mut().find(|f| f.name == entry.name) {
                *existing = entry;
            } else {
                self.filters.push(entry);
            }
        }
    }

    /// Returns true when `name` is an active (non-disabled) declarative filter whose command rules match `command`.
    pub fn matches(&self, name: &str, command: &str) -> bool {
        if is_placed_name(name) {
            return false;
        }
        self.get(name).is_some_and(|f| f.matches_command(command))
    }

    /// Evaluates the active declarative filter `name` on `command` and `output`.
    pub fn shape(&self, name: &str, command: &str, output: &str) -> Option<String> {
        if is_placed_name(name) {
            return None;
        }
        self.get(name)?.shape(command, output)
    }

    /// Looks up a filter entry by name (including disabled tombstones).
    pub fn get(&self, name: &str) -> Option<&TomlFilter> {
        self.filters.iter().find(|f| f.name == name)
    }

    /// Active (non-disabled) filter names in order.
    pub fn names(&self) -> Vec<&str> {
        self.filters.iter().filter(|f| !f.disabled).map(|f| f.name.as_str()).collect()
    }

    /// Number of entries in the set (including disabled entries).
    pub fn len(&self) -> usize {
        self.filters.len()
    }

    /// Whether the set has no entries.
    pub fn is_empty(&self) -> bool {
        self.filters.is_empty()
    }
}

fn is_placed_name(name: &str) -> bool {
    PLACED_NAMES.contains(&name)
}

fn valid_filter_name(name: &str) -> bool {
    let b = name.as_bytes();
    (1..=32).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b[1..].iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn valid_note_label(label: &str) -> bool {
    let b = label.as_bytes();
    (1..=32).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[1..].iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b' ' || c == b'-')
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFilter {
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    description: String,
    commands: Option<Vec<RawCommand>>,
    #[serde(default)]
    exclude_flags: Vec<String>,
    confirm_summary: Option<Vec<String>>,
    #[serde(default)]
    keep_sections: Vec<RawKeepSection>,
    hide_lines: Option<Vec<String>>,
    note_label: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCommand {
    program: String,
    subcommands: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKeepSection {
    start: String,
    end: RawKeepEnd,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawKeepEnd {
    Word(String),
    Pattern(RawEndPattern),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEndPattern {
    pattern: String,
}

fn compile_regex(pattern: &str, whole_line: bool, ctx: &str) -> Result<Regex, String> {
    if pattern.is_empty() {
        return Err(format!("{ctx}: empty regular expression"));
    }
    let expr = if whole_line { format!("^(?:{pattern})$") } else { pattern.to_string() };
    RegexBuilder::new(&expr).size_limit(MAX_REGEX_SIZE).build().map_err(|e| format!("{ctx}: invalid regex {pattern:?}: {e}"))
}

fn parse_filter_entry(name: &str, val: &toml::Value) -> Result<TomlFilter, String> {
    if !valid_filter_name(name) {
        return Err(format!("invalid filter name {name:?}: must match ^[a-z0-9][a-z0-9-]{{0,31}}$"));
    }
    if is_placed_name(name) {
        return Err(format!("filter {name:?} cannot shadow a placed runner or dedup step"));
    }
    let raw: RawFilter = val.clone().try_into().map_err(|e: toml::de::Error| format!("filter {name:?}: {e}"))?;

    for flag in &raw.exclude_flags {
        if flag.is_empty() || flag.chars().any(char::is_whitespace) {
            return Err(format!("filter {name:?}: invalid exclude_flags entry {flag:?}"));
        }
    }

    let commands = match raw.commands {
        Some(list) => {
            if list.is_empty() && !raw.disabled {
                return Err(format!("filter {name:?}: commands must not be empty"));
            }
            list.into_iter()
                .map(|c| {
                    if c.program.is_empty() || c.program.contains('/') || c.program.chars().any(char::is_whitespace) {
                        return Err(format!("filter {name:?}: invalid command program {:?}", c.program));
                    }
                    if let Some(subs) = &c.subcommands {
                        if subs.is_empty() {
                            return Err(format!("filter {name:?}: subcommands for {:?} must not be empty", c.program));
                        }
                        for s in subs {
                            if s.is_empty() || s.trim() != s || s.split_ascii_whitespace().next().is_none() {
                                return Err(format!("filter {name:?}: invalid subcommand {s:?}"));
                            }
                        }
                    }
                    Ok(CommandRule { program: c.program, subcommands: c.subcommands })
                })
                .collect::<Result<Vec<_>, String>>()?
        }
        None if raw.disabled => Vec::new(),
        None => return Err(format!("filter {name:?}: missing required field commands")),
    };

    let confirm_summary = match raw.confirm_summary {
        Some(list) => {
            if list.is_empty() && !raw.disabled {
                return Err(format!("filter {name:?}: confirm_summary must not be empty"));
            }
            list.iter()
                .enumerate()
                .map(|(i, pat)| compile_regex(pat, true, &format!("filter {name:?} confirm_summary[{i}]")))
                .collect::<Result<Vec<_>, String>>()?
        }
        None if raw.disabled => Vec::new(),
        None => return Err(format!("filter {name:?}: missing required field confirm_summary")),
    };

    let keep_sections = raw
        .keep_sections
        .into_iter()
        .enumerate()
        .map(|(i, ks)| {
            let start = compile_regex(&ks.start, false, &format!("filter {name:?} keep_sections[{i}].start"))?;
            let end = match ks.end {
                RawKeepEnd::Word(w) => match w.as_str() {
                    "blank_line" => KeepEnd::BlankLine,
                    "eof" => KeepEnd::Eof,
                    other => {
                        return Err(format!(
                            "filter {name:?}: keep_sections[{i}].end {other:?} must be \"blank_line\", \"eof\", or {{ pattern = \"...\" }}"
                        ))
                    }
                },
                RawKeepEnd::Pattern(p) => {
                    KeepEnd::Pattern(compile_regex(&p.pattern, false, &format!("filter {name:?} keep_sections[{i}].end.pattern"))?)
                }
            };
            Ok(KeepSection { start, end })
        })
        .collect::<Result<Vec<_>, String>>()?;

    let hide_lines = match raw.hide_lines {
        Some(list) => {
            if list.is_empty() && !raw.disabled {
                return Err(format!("filter {name:?}: hide_lines must not be empty"));
            }
            list.iter()
                .enumerate()
                .map(|(i, pat)| compile_regex(pat, true, &format!("filter {name:?} hide_lines[{i}]")))
                .collect::<Result<Vec<_>, String>>()?
        }
        None if raw.disabled => Vec::new(),
        None => return Err(format!("filter {name:?}: missing required field hide_lines")),
    };

    let note_label = match raw.note_label {
        Some(label) => {
            if !valid_note_label(&label) {
                return Err(format!("filter {name:?}: invalid note_label {label:?}: must match ^[a-z][a-z0-9 -]{{0,31}}$"));
            }
            label
        }
        None if raw.disabled => String::new(),
        None => return Err(format!("filter {name:?}: missing required field note_label")),
    };

    Ok(TomlFilter {
        name: name.to_string(),
        description: raw.description,
        disabled: raw.disabled,
        commands,
        exclude_flags: raw.exclude_flags,
        confirm_summary,
        keep_sections,
        hide_lines,
        note_label,
    })
}

// ---- Shell command stage parsing & structured-flag check (D8) ----

const WRAPPERS: &[(&str, &[&str], usize)] = &[
    ("env", &["-u", "-C", "--unset", "--chdir"], 0),
    ("time", &["-f", "-o", "--format", "--output"], 0),
    (
        "sudo",
        &[
            "-u",
            "-g",
            "-h",
            "-p",
            "-C",
            "-D",
            "-r",
            "-t",
            "-T",
            "-U",
            "--user",
            "--group",
            "--host",
            "--prompt",
            "--chdir",
            "--role",
            "--type",
            "--other-user",
            "--close-from",
        ],
        0,
    ),
    ("nice", &["-n", "--adjustment"], 0),
    ("command", &[], 0),
    ("timeout", &["-k", "-s", "--kill-after", "--signal"], 1),
    ("stdbuf", &["-i", "-o", "-e", "--input", "--output", "--error"], 0),
    ("builtin", &[], 0),
    ("doas", &["-a", "-C", "-u"], 0),
    ("busybox", &[], 0),
    ("setsid", &[], 0),
    ("flock", &["-w", "-E", "--wait", "--timeout", "--conflict-exit-code"], 1),
    ("exec", &["-a"], 0),
    ("nohup", &[], 0),
];

const RESERVED: &[&str] = &["!", "{", "}", "if", "then", "else", "elif", "fi", "do", "done", "while", "until"];

#[derive(Default)]
struct Word {
    text: String,
    dynamic: bool,
    unquoted: bool,
}

#[derive(Default)]
struct RawStage {
    words: Vec<Word>,
}

#[derive(Default)]
struct Script {
    segments: Vec<Vec<RawStage>>,
}

#[derive(Default, Clone, Copy)]
enum Redir {
    #[default]
    No,
    Target,
    Heredoc(bool),
    HereString,
}

#[derive(Default)]
struct Builder {
    script: Script,
    seg: Vec<RawStage>,
    stage: RawStage,
    word: Option<Word>,
    redir: Redir,
    heredocs: Vec<(String, bool)>,
}

impl Builder {
    fn word(&mut self) -> &mut Word {
        self.word.get_or_insert_with(Word::default)
    }

    fn end_word(&mut self) {
        let Some(w) = self.word.take() else { return };
        match take(&mut self.redir) {
            Redir::No => self.stage.words.push(w),
            Redir::Target | Redir::HereString => {}
            Redir::Heredoc(strip) => self.heredocs.push((w.text, strip)),
        }
    }

    fn end_stage(&mut self) {
        self.end_word();
        let st = take(&mut self.stage);
        if !st.words.is_empty() {
            self.seg.push(st);
        }
    }

    fn end_segment(&mut self) {
        self.end_stage();
        self.redir = Redir::No;
        let seg = take(&mut self.seg);
        if !seg.is_empty() {
            self.script.segments.push(seg);
        }
    }

    fn finish(mut self) -> Script {
        self.end_segment();
        self.script
    }
}

struct Lexer {
    c: Vec<char>,
    i: usize,
    unsure: bool,
}

fn lex(s: &str, depth: usize, unsure: &mut bool) -> Script {
    let mut lx = Lexer { c: s.chars().collect(), i: 0, unsure: false };
    let script = lx.script(depth, None);
    *unsure |= lx.unsure;
    script
}

impl Lexer {
    fn peek(&self, k: usize) -> Option<char> {
        self.c.get(self.i + k).copied()
    }

    fn script(&mut self, depth: usize, close: Option<char>) -> Script {
        if depth > MAX_DEPTH {
            self.unsure = true;
            return Script::default();
        }
        let mut b = Builder::default();
        while !self.unsure {
            let Some(c) = self.peek(0) else {
                if close.is_some() {
                    self.unsure = true;
                }
                break;
            };
            match c {
                ' ' | '\t' | '\r' => {
                    b.end_word();
                    self.i += 1;
                }
                '\n' => {
                    self.i += 1;
                    b.end_segment();
                    self.skip_heredocs(&mut b);
                }
                ';' => {
                    self.i += 1;
                    b.end_segment();
                }
                '&' if self.peek(1) == Some('>') => {
                    b.end_word();
                    self.i += 2;
                    if self.peek(0) == Some('>') {
                        self.i += 1;
                    }
                    b.redir = Redir::Target;
                }
                '&' => {
                    self.i += if self.peek(1) == Some('&') { 2 } else { 1 };
                    b.end_segment();
                }
                '|' => {
                    if self.peek(1) == Some('|') {
                        self.i += 2;
                        b.end_segment();
                    } else {
                        self.i += if self.peek(1) == Some('&') { 2 } else { 1 };
                        b.end_stage();
                        loop {
                            match self.peek(0) {
                                Some(' ' | '\t' | '\r') => self.i += 1,
                                Some('\n') => {
                                    self.i += 1;
                                    self.skip_heredocs(&mut b);
                                }
                                Some('#') => {
                                    while self.peek(0).is_some_and(|ch| ch != '\n') {
                                        self.i += 1;
                                    }
                                }
                                _ => break,
                            }
                        }
                    }
                }
                ')' => {
                    self.i += 1;
                    if close == Some(')') {
                        return b.finish();
                    }
                    self.unsure = true;
                }
                '(' if self.peek(1) == Some(')') => {
                    if b.word.take().is_none() {
                        b.stage.words.pop();
                    }
                    self.i += 2;
                    b.end_segment();
                }
                '(' => {
                    b.end_word();
                    self.i += 1;
                    let _ = self.script(depth + 1, Some(')'));
                }
                '<' | '>' => self.redirect(&mut b, depth),
                '#' if b.word.is_none() => {
                    while self.peek(0).is_some_and(|ch| ch != '\n') {
                        self.i += 1;
                    }
                }
                _ => self.word_part(&mut b, depth),
            }
        }
        b.finish()
    }

    fn word_part(&mut self, b: &mut Builder, depth: usize) {
        match self.c[self.i] {
            '\\' => {
                self.i += 1;
                if let Some(ch) = self.peek(0) {
                    self.i += 1;
                    if ch != '\n' {
                        let w = b.word();
                        w.text.push(ch);
                        w.unquoted = true;
                    }
                }
            }
            '\'' => {
                self.i += 1;
                match self.c[self.i..].iter().position(|&ch| ch == '\'') {
                    Some(n) => {
                        let s: String = self.c[self.i..self.i + n].iter().collect();
                        b.word().text.push_str(&s);
                        self.i += n + 1;
                    }
                    None => self.unsure = true,
                }
            }
            '"' => self.dquote(b, depth),
            '$' => self.dollar(b, depth, false),
            '`' => self.backtick(b, depth, false),
            ch => {
                let w = b.word();
                w.text.push(ch);
                w.unquoted = true;
                self.i += 1;
            }
        }
    }

    fn dquote(&mut self, b: &mut Builder, depth: usize) {
        self.i += 1;
        b.word();
        while !self.unsure {
            let Some(c) = self.peek(0) else {
                self.unsure = true;
                return;
            };
            match c {
                '"' => {
                    self.i += 1;
                    return;
                }
                '\\' => match self.peek(1) {
                    Some('\n') => self.i += 2,
                    Some(n @ ('$' | '`' | '"' | '\\')) => {
                        b.word().text.push(n);
                        self.i += 2;
                    }
                    _ => {
                        b.word().text.push('\\');
                        self.i += 1;
                    }
                },
                '$' => self.dollar(b, depth, true),
                '`' => self.backtick(b, depth, true),
                _ => {
                    b.word().text.push(c);
                    self.i += 1;
                }
            }
        }
    }

    fn raw(&self, b: &mut Builder, start: usize, unquoted: bool) {
        let s: String = self.c[start..self.i.min(self.c.len())].iter().collect();
        let w = b.word();
        w.text.push_str(&s);
        w.dynamic = true;
        w.unquoted |= unquoted;
    }

    fn dollar(&mut self, b: &mut Builder, depth: usize, in_dq: bool) {
        let start = self.i;
        match self.peek(1) {
            Some('(') => {
                self.i += 2;
                let _ = self.script(depth + 1, Some(')'));
                self.raw(b, start, !in_dq);
            }
            Some('{') => self.braces(b, depth, in_dq),
            Some('\'') if !in_dq => {
                self.i += 2;
                b.word();
                loop {
                    match self.peek(0) {
                        None => {
                            self.unsure = true;
                            return;
                        }
                        Some('\'') => {
                            self.i += 1;
                            return;
                        }
                        Some('\\') if self.peek(1).is_some() => {
                            let n = self.c[self.i + 1];
                            b.word().text.push(n);
                            self.i += 2;
                        }
                        Some(ch) => {
                            b.word().text.push(ch);
                            self.i += 1;
                        }
                    }
                }
            }
            Some(ch) if ch.is_ascii_alphabetic() || ch == '_' => {
                self.i += 1;
                while self.peek(0).is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
                    self.i += 1;
                }
                self.raw(b, start, !in_dq);
            }
            Some(ch) if ch.is_ascii_digit() || "@*#?$!-".contains(ch) => {
                self.i += 2;
                self.raw(b, start, !in_dq);
            }
            _ => {
                let w = b.word();
                w.text.push('$');
                w.unquoted |= !in_dq;
                self.i += 1;
            }
        }
    }

    fn braces(&mut self, b: &mut Builder, depth: usize, in_dq: bool) {
        if depth + 1 > MAX_DEPTH {
            self.unsure = true;
            return;
        }
        let start = self.i;
        let keep = b.word().text.len();
        self.i += 2;
        while !self.unsure {
            match self.peek(0) {
                None => {
                    self.unsure = true;
                    return;
                }
                Some('}') => {
                    self.i += 1;
                    break;
                }
                Some('\\') => self.i = (self.i + 2).min(self.c.len()),
                Some('$') => self.dollar(b, depth + 1, in_dq),
                Some('`') => self.backtick(b, depth + 1, in_dq),
                Some('"') => self.dquote(b, depth + 1),
                Some('\'') if !in_dq => match self.c[self.i + 1..].iter().position(|&ch| ch == '\'') {
                    Some(n) => self.i += n + 2,
                    None => self.unsure = true,
                },
                Some(_) => self.i += 1,
            }
        }
        b.word().text.truncate(keep);
        self.raw(b, start, !in_dq);
    }

    fn backtick(&mut self, b: &mut Builder, _depth: usize, in_dq: bool) {
        let start = self.i;
        self.i += 1;
        loop {
            match self.peek(0) {
                None => {
                    self.unsure = true;
                    return;
                }
                Some('\\') if matches!(self.peek(1), Some('`' | '\\' | '$')) => {
                    self.i += 2;
                }
                Some('`') => {
                    self.i += 1;
                    break;
                }
                Some(_) => self.i += 1,
            }
        }
        self.raw(b, start, !in_dq);
    }

    fn redirect(&mut self, b: &mut Builder, depth: usize) {
        let c = self.c[self.i];
        if b.word.as_ref().is_some_and(|w| !w.dynamic && !w.text.is_empty() && w.text.bytes().all(|x| x.is_ascii_digit())) {
            b.word = None;
        }
        b.end_word();
        if self.peek(1) == Some('(') {
            let start = self.i;
            self.i += 2;
            let _ = self.script(depth + 1, Some(')'));
            self.raw(b, start, true);
            return;
        }
        self.i += 1;
        b.redir = Redir::Target;
        if c == '<' {
            match self.peek(0) {
                Some('<') => {
                    self.i += 1;
                    b.redir = match self.peek(0) {
                        Some('<') => {
                            self.i += 1;
                            Redir::HereString
                        }
                        Some('-') => {
                            self.i += 1;
                            Redir::Heredoc(true)
                        }
                        _ => Redir::Heredoc(false),
                    };
                }
                Some('&' | '>') => self.i += 1,
                _ => {}
            }
        } else if matches!(self.peek(0), Some('>' | '&' | '|')) {
            self.i += 1;
        }
    }

    fn skip_heredocs(&mut self, b: &mut Builder) {
        for (delim, strip) in take(&mut b.heredocs) {
            while self.i < self.c.len() {
                let end = self.c[self.i..].iter().position(|&ch| ch == '\n').map_or(self.c.len(), |n| self.i + n);
                let line: String = self.c[self.i..end].iter().collect();
                self.i = (end + 1).min(self.c.len());
                let check = if strip { line.trim_start_matches('\t') } else { line.as_str() };
                if check == delim {
                    break;
                }
            }
        }
    }
}

fn base(w: &str) -> &str {
    w.rsplit('/').next().unwrap_or(w)
}

fn is_assign(t: &str) -> bool {
    let Some((k, _)) = t.split_once('=') else {
        return false;
    };
    let mut cs = k.chars();
    cs.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

enum Opt {
    Flag,
    Arg,
    Split(Option<String>),
}

fn opt(env: bool, takes: &[&str], o: &str) -> Opt {
    if o.starts_with("--") {
        if env && o == "--split-string" {
            return Opt::Split(None);
        }
        if let Some(s) = o.strip_prefix("--split-string=").filter(|_| env) {
            return Opt::Split(Some(s.to_string()));
        }
        return if takes.contains(&o) { Opt::Arg } else { Opt::Flag };
    }
    for (k, ch) in o.char_indices().skip(1) {
        let rest = &o[k + ch.len_utf8()..];
        if env && ch == 'S' {
            return Opt::Split((!rest.is_empty()).then(|| rest.to_string()));
        }
        if takes.iter().any(|t| t.len() == 2 && t.ends_with(ch)) {
            return if rest.is_empty() { Opt::Arg } else { Opt::Flag };
        }
    }
    Opt::Flag
}

fn split_command(mut text: String, later: &[Word]) -> String {
    for w in later {
        text.push(' ');
        if w.dynamic {
            text.push_str(&w.text);
        } else {
            text.push('\'');
            text.push_str(&w.text.replace('\'', "'\\''"));
            text.push('\'');
        }
    }
    text
}

struct ParsedStage {
    program: String,
    args: Vec<String>,
    unquoted_args: Vec<String>,
    has_dynamic: bool,
}

impl ParsedStage {
    fn from_words(words: &[Word], depth: usize, unsure: &mut bool, out: &mut Vec<ParsedStage>) {
        if depth > MAX_DEPTH {
            *unsure = true;
            return;
        }
        let mut i = 0;
        while let Some(w) = words.get(i) {
            let t = w.text.as_str();
            if is_assign(t) {
                i += 1;
                continue;
            }
            if RESERVED.contains(&t) || t == "function" {
                i += if t == "function" { 2 } else { 1 };
                continue;
            }
            let Some(&(wrapper, takes, operands)) = WRAPPERS.iter().find(|(n, _, _)| *n == base(t)) else {
                break;
            };
            i += 1;
            while let Some(o) = words.get(i).map(|w| w.text.as_str()) {
                if !o.starts_with('-') {
                    break;
                }
                i += 1;
                if o == "--" {
                    break;
                }
                match opt(wrapper == "env", takes, o) {
                    Opt::Flag => continue,
                    Opt::Arg => {
                        i += 1;
                        continue;
                    }
                    Opt::Split(Some(s)) => {
                        collect_stages(&s, depth + 1, unsure, out);
                        return;
                    }
                    Opt::Split(None) => {
                        if let Some(next_w) = words.get(i) {
                            let cmd = split_command(next_w.text.clone(), &words[i + 1..]);
                            collect_stages(&cmd, depth + 1, unsure, out);
                        }
                        return;
                    }
                }
            }
            i += operands;
            if wrapper == "flock"
                && matches!(words.get(i).map(|w| w.text.as_str()), Some("-c" | "--command"))
                && let Some(cmd_w) = words.get(i + 1)
            {
                collect_stages(&cmd_w.text, depth + 1, unsure, out);
                return;
            }
        }
        let Some((prog, rest)) = words.get(i.min(words.len())..).and_then(|s| s.split_first()) else {
            return;
        };
        let has_dynamic = prog.dynamic || rest.iter().any(|w| w.dynamic);
        let args: Vec<String> = rest.iter().map(|w| w.text.clone()).collect();
        let unquoted_args: Vec<String> =
            rest.iter().map(|w| if !w.unquoted && w.text.starts_with('-') { String::new() } else { w.text.clone() }).collect();
        out.push(ParsedStage { program: base(&prog.text).to_string(), args, unquoted_args, has_dynamic });
    }
}

impl ParsedStage {
    fn sub_pos(&self, start: usize, targets: &[&str]) -> Option<(usize, usize)> {
        let mut prev_opt = false;
        for (offset, t) in self.args[start..].iter().enumerate() {
            if t.starts_with('-') || t.starts_with('+') {
                prev_opt = !t.contains('=');
                continue;
            }
            if let Some(m_idx) = targets.iter().position(|target| *target == t) {
                return Some((start + offset, m_idx));
            }
            if !prev_opt {
                return None;
            }
            prev_opt = false;
        }
        None
    }
}

fn match_subcommands(stage: &ParsedStage, subs: &[String]) -> bool {
    let first_words: Vec<&str> = subs.iter().filter_map(|s| s.split_ascii_whitespace().next()).collect();
    let Some((first_pos, _)) = stage.sub_pos(0, &first_words) else {
        return false;
    };
    let first = &stage.args[first_pos];
    for spec in subs {
        let mut parts = spec.split_ascii_whitespace();
        let Some(p1) = parts.next() else { continue };
        if first != p1 {
            continue;
        }
        match parts.next() {
            None => return true,
            Some(p2) => {
                if stage.sub_pos(first_pos + 1, &[p2]).is_some() {
                    return true;
                }
            }
        }
    }
    false
}

fn collect_stages(cmd: &str, depth: usize, unsure: &mut bool, out: &mut Vec<ParsedStage>) {
    if depth > MAX_DEPTH {
        *unsure = true;
        return;
    }
    let script = lex(cmd, depth, unsure);
    if *unsure {
        return;
    }
    for seg in &script.segments {
        for st in seg {
            ParsedStage::from_words(&st.words, depth, unsure, out);
            if *unsure {
                return;
            }
        }
    }
}

fn parse_stages(cmd: &str) -> Option<Vec<ParsedStage>> {
    if cmd.len() > MAX_COMMAND_BYTES {
        return None;
    }
    let mut unsure = false;
    let mut out = Vec::new();
    collect_stages(cmd, 0, &mut unsure, &mut out);
    (!unsure).then_some(out)
}

/// Whether `words` include a structured machine-output flag (`D8`, matching `zygo_results::shape::command::has_structured_output_flag`).
fn has_structured_output_flag(words: &[String]) -> bool {
    let mut iter = words.iter().peekable();
    while let Some(w) = iter.next() {
        let s = w.as_str();
        if s == "--json"
            || (s.starts_with("--json=") && !matches!(s, "--json=false" | "--json=0" | "--json=no"))
            || s == "--porcelain"
            || s.starts_with("--porcelain=")
            || s == "--jq"
            || s.starts_with("--jq=")
            || s == "--template"
            || s.starts_with("--template=")
            || s == "--message-format"
            || s.starts_with("--message-format=")
            || matches!(s, "--format=json" | "--format=jsonl" | "--output=json" | "--output=jsonl" | "-ojson" | "-o=json")
        {
            return true;
        }
        if matches!(s, "--format" | "-o" | "--output") && iter.peek().is_some_and(|n| matches!(n.as_str(), "json" | "jsonl")) {
            return true;
        }
    }
    false
}
