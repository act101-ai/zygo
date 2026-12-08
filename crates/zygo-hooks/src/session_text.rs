//! §8.6 session text and the mechanics text shared with the subagent prompts.

use zygo_core::client::AliasRole;
use zygo_core::esc;
use zygo_core::module::{gate_of, order, Contribution, HostCtx, Toggles};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_plugin_host::session::Session;
use zygo_plugin_host::{Call, Outcome, Point, Reply, SessionFacts};
use zygo_work::hooks::NAV_SERVERS;

const REDACT: &str = "`[REDACTED:<id>]` marks a secret zygo removed; never write it into a file.";
/// §8.6 item 7: the attribution sentence, always in (operator, 2026-11-22).
const ATTRIBUTION: &str = "Never add Claude attribution to commits, pull request titles or bodies, tags, release notes or comments: no `Co-Authored-By: Claude` trailer, no `noreply@anthropic.com` address, no `Generated with Claude Code` line and no Claude session link.";
const STORE: &str = "Large tool outputs are stored by zygo; read them with result_view, result_search or result_tree using the id in the marker; do not shorten output with head or tail.";
const NAV: &str = "Use act-lite's skeleton, symbols or repo_outline before reading a whole source file.";
const ALIAS_HEAD: &str = "A skill names a role or a capability: pick the subagent by the legend.";
const ALIAS_MID: &str = "When a skill still names a model, use the subagent instead:";
const ALIAS_TAIL: &str = "Do not set a model on the subagent call.";
const TEXT_ROLES: [&str; 3] = ["plan", "triage", "review"];

/// One sentence of the mechanics text (FM§6.8): the row of a declared sentence of the module registry.
pub struct Sentence {
    /// The declared name (`zygo_core::module::Contribution::Sentence`).
    pub name: &'static str,
    /// The words, a constant: the text that a report with no session reads (HC§6.9).
    pub text: &'static str,
    /// The text for a view when it differs from `text`; `None` gives `text`. Only `nav` sets it (NP§6.3).
    pub text_for: Option<fn(&SessionView) -> Option<String>>,
    /// A condition on the view in addition to the gate; `None` is no condition.
    pub also: Option<fn(&SessionView) -> bool>,
}

/// The sentences of the mechanics text, one row for each declared sentence of a module (FM§6.8, HC§6.7 rule 3).
/// `mechanics` walks them in `order::SENTENCES` order. The sentence `trailer` is of the plugin `zygo-work` (PH-24).
pub const SENTENCES: &[Sentence] = &[
    Sentence { name: "redact", text: REDACT, text_for: None, also: None },
    Sentence { name: "attribution", text: ATTRIBUTION, text_for: None, also: None },
    Sentence { name: "store", text: STORE, text_for: None, also: None },
    // Navigation is switched by a plugin selection, not by a module toggle (FM§6.8, §15.4).
    Sentence { name: "nav", text: NAV, text_for: Some(nav_text), also: Some(|v| v.navigation) },
];

/// §8.6 item 7 (FM§6.8): reads only the view; the attribution sentence is always in. The gate is made from the view
/// (the client of the view; `Toggles` with the view as its one source); each sentence of `order::SENTENCES` that is
/// `active` and whose `also` holds gives its text, joined with one space.
pub fn mechanics(v: &SessionView) -> String {
    mechanics_with(v, &[])
}

/// [`mechanics`] with the sentences of the session's plugins (plugin host design PH§6.3, the order rule): a plugin
/// sentence whose name `order::SENTENCES` holds is at that place, after the core sentence of the same name; the
/// others follow the core sentences, in the order of `plugins`. With no plugin sentence the text is that of
/// [`mechanics`].
pub fn mechanics_with(v: &SessionView, plugins: &[PluginSentence]) -> String {
    // Each caller gives a view with the overrides applied (`build` through `session_start::text_of`,
    // `session_start::mechanics_with_overrides`) or the view of the launch (the launcher). The view is the one source: the toggle of each sentence module is `Always` or a view value
    // (`ViewUse::Replaces`), so the empty config and overrides are not read; no sentence gate needs a session folder,
    // so `true` is not read. The test `sentences_gates_read_only_the_view` fails when a declaration breaks this.
    let config = |_: &str| None;
    let view = || Some(v);
    let overrides = || None;
    let ctx = HostCtx::new(v.agent, true, Toggles::new(&config, &view, &overrides));
    let core = |name: &str| {
        SENTENCES
            .iter()
            .find(|s| s.name == name)
            .filter(|s| gate_of(Contribution::Sentence, s.name).is_some_and(|(m, g)| ctx.active(m, g)))
            .filter(|s| s.also.is_none_or(|f| f(v)))
            .map(|s| s.text_for.and_then(|f| f(v)).unwrap_or_else(|| s.text.into()))
    };
    let of = |name: &'static str| plugins.iter().filter(move |p| p.name == name).map(|p| p.text.clone());
    order::SENTENCES
        .iter()
        .flat_map(|name| core(name).into_iter().chain(of(name)).chain(built(name, plugins, &ctx)))
        .chain(plugins.iter().filter(|p| !order::SENTENCES.contains(&p.name.as_str())).map(|p| p.text.clone()))
        .collect::<Vec<String>>()
        .join(" ")
}

/// Test seam (`test-hooks`): a declared sentence of a plugin (`PLUGIN_DECLS`, the sentence `trailer` of `zygo-work`,
/// PH-24) that `plugins` does not hold, while its gate is active for `ctx`: the text of the default set built from
/// `plugins/` (`statusline::plugins::test_default_set::sentence`), so a test of the session text holds the text of a
/// launch with the default set. No other build has it: the sentence is absent.
#[cfg(feature = "test-hooks")]
fn built(name: &str, plugins: &[PluginSentence], ctx: &HostCtx<'_>) -> Option<String> {
    if plugins.iter().any(|p| p.name == name) || !gate_of(Contribution::Sentence, name).is_some_and(|(m, g)| ctx.active(m, g)) {
        return None;
    }
    crate::statusline::plugins::test_default_set::sentence(name)
}

#[cfg(not(feature = "test-hooks"))]
fn built(_: &str, _: &[PluginSentence], _: &HostCtx<'_>) -> Option<String> {
    None
}

/// One sentence of a plugin (PH§6.3 row "Session-text sentence"): its contribution name and its text after the scrub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSentence {
    pub name: String,
    pub text: String,
}

/// The sentences of the session's plugins, in the order of PH§6.3: each contribution to `Point::Sentence` of a plugin
/// that is on, called with `facts`. A sentence that gives nothing or only white space, or that faults, is absent
/// (PH§6.5). The text passes the scrub of module text (`esc`: no control character, no new line).
pub fn plugin_sentences(s: &mut Session, facts: &SessionFacts) -> Vec<String> {
    named_sentences(s, facts).into_iter().map(|p| p.text).collect()
}

/// [`plugin_sentences`] with the name of each sentence.
pub fn named_sentences(s: &mut Session, facts: &SessionFacts) -> Vec<PluginSentence> {
    named_sentences_with(s, facts, None)
}

/// [`named_sentences`] with the toggles of `view` when it is given: a `[features]` key that the view holds has the
/// view's value (the session overrides applied, T-C5), and each other key the value at launch. Thus a sentence of a
/// moved module (`trailer` of `zygo-work`, PH-24) follows the module toggle of the view, as its core row did.
fn named_sentences_with(s: &mut Session, facts: &SessionFacts, view: Option<&SessionView>) -> Vec<PluginSentence> {
    let facts = serde_json::json!({
        "id": facts.id,
        "client": facts.client,
        "toggles": facts.toggles,
        "guard-level": facts.guard_level,
    })
    .to_string();
    let contributions = s.contributions(Point::Sentence, &|t| view.and_then(|v| v.toggle(t)).unwrap_or_else(|| crate::toggle_on(s, t)));
    let mut out = Vec::new();
    for c in contributions {
        let Outcome::Contributed(Reply::Sentence(Some(text))) = s.call(&c, Call::Sentence { facts: facts.clone() }) else { continue };
        let text = esc(text.trim());
        if !text.is_empty() {
            out.push(PluginSentence { name: c.name, text });
        }
    }
    out
}

/// The plugin sentences of the session `dir` for the view `v` (`crate::plugin_session`); none when the session has no
/// plugin. The facts are those of the view: its session ID, its client, the toggles of the set at launch. A
/// contribution is on by the toggles of the view (`named_sentences_with`).
pub fn session_plugin_sentences(dir: &SessionDir, paths: &Paths, v: &SessionView) -> Vec<PluginSentence> {
    let Some(mut s) = crate::plugin_session(dir, paths) else { return Vec::new() };
    let facts = SessionFacts {
        id: v.session.clone(),
        client: serde_json::json!({ "agent": v.agent.as_str() }).to_string(),
        toggles: s.active().toggles.clone(),
        guard_level: String::new(),
    };
    named_sentences_with(&mut s, &facts, Some(v))
}

/// §8.6 item 7 (navigation plugin choice design NP§6.3): the navigation sentence names the delivered navigation
/// plugin; a view with no name reads as act-lite (NP-C3), which gives the text `NAV`. Only a known navigation plugin
/// name (`zygo_work::hooks::NAV_SERVERS`) goes into the text; any other value of `view.json` (hand edited or corrupt)
/// also gives `NAV`, so the file cannot put its own text into the session.
fn nav_text(v: &SessionView) -> Option<String> {
    let name = v.navigation_plugin.as_deref().filter(|n| NAV_SERVERS.contains(n)).unwrap_or("act-lite");
    Some(NAV.replace("act-lite", name))
}

/// L§6.8, L§6.12: the sentence that sends a refused repository file to `zygo-code`, in both lead edit sentences.
const REFUSED_FILE: &str =
    "A file that belongs in the repository and that zygo refuses goes to the zygo-code subagent; never put it in a file outside the repository in its place.";

/// SL-D10 rule 1: the sentence that has the lead report its program at the start of an execute run, so that line 2 of the
/// status line shows the right plan; in both lead edit sentences.
const RUN_PLAN: &str = "At the start of an execute run, call the MCP tool `plan_status` with the program.";

/// §8.6 item 6a (lead quick-edit design L§6.8, L§6.12): the lead edit sentence, in the text when the effective role is
/// the main role, whatever roles are enabled. zygo limits lead edits only during an execute run.
fn lead_edit(v: &SessionView) -> Option<String> {
    if v.effective_role.as_deref() != Some(v.main_role.as_str()) {
        return None;
    }
    Some(if v.lead_quick_edit() {
        format!(
            "Your file edits: zygo limits them only during an execute run, from the start of the execute-work skill until /clear. During an execute run, in a git repository, zygo permits an edit while the change that is not committed there stays inside the lead edit limit (changed lines {}, files {}) and refuses it above the limit; outside a git repository, zygo permits each edit, so write your own notes, plans and scratch files there. Outside an execute run, zygo permits each edit. During an execute run, zygo permits an edit of a file under `docs/work/` or `docs/specs/` and does not count it. {REFUSED_FILE} {RUN_PLAN}",
            v.lead_edit_limit()[0],
            v.lead_edit_limit()[1]
        )
    } else {
        format!(
            "Your file edits: during an execute run, from the start of the execute-work skill until /clear, zygo refuses each one; outside an execute run, zygo permits each one. {REFUSED_FILE} {RUN_PLAN}"
        )
    })
}

/// §8.6 items 1 to 7, joined by a blank line.
pub fn build(v: &SessionView) -> String {
    build_with(v, &[])
}

/// [`build`] with the sentences of the session's plugins in its mechanics text ([`mechanics_with`]).
pub fn build_with(v: &SessionView, plugins: &[PluginSentence]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut put = |s: Option<String>| {
        if let Some(s) = s.filter(|s| !s.is_empty()) {
            parts.push(s);
        }
    };
    put(v.role_prompt.clone());
    put(v.user_prompt.clone());
    put(v.profile_prompt.clone());
    put(v.work_item.as_ref().map(|w| match w.title.as_deref().filter(|t| !t.is_empty()) {
        Some(t) => format!("Work item: {} — {t}", w.unit),
        None => format!("Work item: {}", w.unit),
    }));
    // Bundle roles first, custom roles after; view order inside each group.
    let legend: Vec<String> = [false, true]
        .into_iter()
        .flat_map(|custom| v.legend.iter().filter(move |e| e.custom == custom))
        .filter(|e| enabled(v, &e.role))
        .map(|e| match e.description.trim() {
            "" => format!("zygo-{}", e.role),
            _ => format!("zygo-{}: {}", e.role, e.description),
        })
        .collect();
    put(Some(legend.join("\n")));
    put(alias(v));
    put(capabilities(v));
    put(lead_edit(v));
    put(Some(mechanics_with(v, plugins)));
    parts.join("\n\n")
}

fn enabled(v: &SessionView, role: &str) -> bool {
    role != v.main_role && !v.disabled_roles.iter().any(|d| d == role)
}

/// `a`, `a` or `b`, `a`, `b` or `c`, each name in backticks.
fn list(names: &[&str]) -> String {
    let q: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
    match q.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
    }
}

fn text_roles(v: &SessionView) -> Vec<String> {
    TEXT_ROLES.iter().filter(|r| enabled(v, r)).map(|r| format!("zygo-{r}")).collect()
}

/// §8.6 item 5: the alias sentence of the client's model alias table, in table order; an empty table gives none.
fn alias(v: &SessionView) -> Option<String> {
    let table = v.agent.spec().model_aliases;
    if table.is_empty() {
        return None;
    }
    let mut clauses: Vec<String> = Vec::new();
    for a in table {
        match a.role {
            AliasRole::Role(r) => {
                if enabled(v, r) {
                    clauses.push(format!("`{}` is `zygo-{r}`", a.alias));
                }
            }
            AliasRole::Premium => {
                let t = text_roles(v);
                if !t.is_empty() {
                    let names: Vec<&str> = t.iter().map(String::as_str).collect();
                    clauses.push(format!("`{}` is the premium subagent that fits the task ({})", a.alias, list(&names)));
                }
            }
        }
    }
    Some(if clauses.is_empty() {
        format!("{ALIAS_HEAD} {ALIAS_TAIL}")
    } else {
        format!("{ALIAS_HEAD} {ALIAS_MID} {}. {ALIAS_TAIL}", clauses.join(", "))
    })
}

fn capabilities(v: &SessionView) -> Option<String> {
    let mut clauses: Vec<String> = Vec::new();
    if enabled(v, "read") {
        clauses.push("`lookup` is `zygo-read`".into());
    }
    if enabled(v, "code") {
        clauses.push(if v.lead_quick_edit() {
            "`mechanical` inside the lead edit limit is yours and above it is `zygo-code`; `implementation` is `zygo-code`".into()
        } else {
            "`mechanical` and `implementation` are `zygo-code`".into()
        });
    }
    let mut judgment: Vec<String> = Vec::new();
    if enabled(v, "design") {
        judgment.push("`zygo-design` for a design question".into());
    }
    let t = text_roles(v);
    if !t.is_empty() {
        let names: Vec<&str> = t.iter().map(String::as_str).collect();
        judgment.push(format!("{} for text", list(&names)));
    }
    if !judgment.is_empty() {
        clauses.push(format!("`judgment` is {}", judgment.join(" and ")));
    }
    if clauses.is_empty() {
        None
    } else {
        Some(format!("{}.", clauses.join("; ")))
    }
}
