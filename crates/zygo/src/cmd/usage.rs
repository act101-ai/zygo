use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use anyhow::anyhow;
use zygo_core::module::{order, owner, tool_row_module, Contribution, Module, Unit, PLUGIN_TOOLS};
use zygo_core::tokens::BYTES_PER_TOKEN;
use zygo_hooks::session_text::SENTENCES;
use zygo_hooks::statusline::pct;
use zygo_mcp::tools::TOOLS;
use zygo_plugin_host::{Call, Count, Outcome, Point, Reply};
use zygo_plugins::check::esc;
use zygo_usage::module_metrics::{MetricValue, ModuleReport, NO_METRIC_ROWS};
use zygo_usage::{plugin_set_id, query, DailyRow, Filter, PluginSetUsage, Rates, Savings, Store, Summary};
use zygo_work::report::parse_since;

use zygo_config::keys::default_store;
use zygo_config::{Catalog, Merged};
use zygo_launch::serve_client::{from_config, sync_pending, Unreachable};

use super::verbs::{base, VerbCtx};
use super::UsageError;

const USAGE: &str = "zygo usage: usage [--session <id> | --since <date>] [--daily] [--sync] [--modules] [--plugins] [--json]";

#[derive(Debug, Default, PartialEq)]
pub struct Args {
    pub session: Option<String>,
    pub since: Option<String>,
    pub daily: bool,
    pub sync: bool,
    pub modules: bool,
    pub plugins: bool,
    pub json: bool,
}

pub fn parse(args: &[String]) -> Result<Args, UsageError> {
    let bad = || UsageError(USAGE.into());
    let mut out = Args::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) => (f, Some(v.to_string())),
            None => (a.as_str(), None),
        };
        match flag {
            "--daily" if inline.is_none() => out.daily = true,
            "--sync" if inline.is_none() => out.sync = true,
            "--modules" if inline.is_none() => out.modules = true,
            "--plugins" if inline.is_none() => out.plugins = true,
            "--json" if inline.is_none() => out.json = true,
            "--session" | "--since" => {
                let value = inline.or_else(|| it.next().cloned()).ok_or_else(bad)?;
                let slot = if flag == "--session" { &mut out.session } else { &mut out.since };
                if slot.replace(value).is_some() {
                    return Err(bad());
                }
            }
            _ => return Err(bad()),
        }
    }
    // HC§6.9, PH-8, D11: `--sync`, `--modules`, `--plugins`, and `--daily` are mutually exclusive.
    if u8::from(out.sync) + u8::from(out.modules) + u8::from(out.plugins) + u8::from(out.daily) > 1 {
        return Err(bad());
    }
    Ok(out)
}

/// `zygo usage --sync` (§14, B2, R5): the pending serve sessions' rows from the server; exit 12 when any session was
/// unreachable.
fn sync(ctx: &VerbCtx) -> anyhow::Result<String> {
    let m = base(ctx, "usage", None, None)?;
    let env = |n: &str| std::env::var_os(n);
    let client = from_config(None, &m.config, &default_store(&ctx.paths), &env).map_err(|r| anyhow!("zygo usage --sync: {r}"))?;
    let Some(c) = client else { anyhow::bail!("zygo usage --sync: no server configured ([server] url)") };
    let fail = |e: anyhow::Error| anyhow!("zygo usage --sync: {}", esc(&e.to_string()));
    let r = Store::open(&ctx.paths.usage_db).and_then(|s| sync_pending(&c, &s, &ctx.paths.sessions_dir)).map_err(fail)?;
    let mut o = String::new();
    for l in &r.lines {
        let _ = writeln!(o, "zygo usage --sync: {}", esc(l));
    }
    let _ = write!(o, "synced {} of {} sessions", r.synced, r.tried);
    if r.live > 0 {
        let _ = write!(o, "; {} live, skipped", r.live);
    }
    if r.unreachable {
        return Err(Unreachable(o).into());
    }
    Ok(o)
}

/// O§6.3 step 3 and rule "Prices": the served provider's price, else the model row's first price (a team row has
/// no provider; a passthrough provider has no price); the `long_context` tier when the prompt is over its `above`.
fn rates(catalog: &Catalog, model: &str, provider: &str, prompt: u64) -> Option<Rates> {
    let row = catalog.get(model)?;
    let p = row
        .provider
        .iter()
        .find(|p| p.name == provider)
        .and_then(|p| p.price_usd_per_mtok.as_ref())
        .or_else(|| row.provider.iter().find_map(|p| p.price_usd_per_mtok.as_ref()))?;
    Some(match &p.long_context {
        Some(l) if prompt > l.above => Rates { input: l.input, cache_read: l.cache_read, write: l.cache_write_5m.unwrap_or(l.cache_write) },
        _ => Rates { input: p.input, cache_read: p.cache_read, write: p.cache_write_5m.unwrap_or(p.cache_write) },
    })
}

/// O§6.6: `≈$` and four decimals; a negative amount puts the sign before `$`, only when it is below zero at four
/// decimals (`-0.00004` prints `≈$0.0000`).
fn usd(v: f64) -> String {
    let a = format!("{:.4}", v.abs());
    if v < 0.0 && a != "0.0000" {
        format!("≈-${a}")
    } else {
        format!("≈${a}")
    }
}

/// The three forms of a spend amount (O§6.6, O§10): `unknown` when the config does not load, the count of requests
/// with no price when it is over 0, else the amount. `zygo usage` and `zygo usage --modules` both print it.
fn spend_text(usd_v: f64, unpriced: u64, priced: bool) -> String {
    if !priced {
        "unknown (config does not load)".to_string()
    } else if unpriced > 0 {
        format!("{} ({unpriced} requests had no price)", usd(usd_v))
    } else {
        usd(usd_v)
    }
}

/// O§6.6: the net figures, the ratio and the breakdown; `priced` is false when the config does not load, and every
/// amount (the total and each key's) is then `unknown` (O§10).
fn savings_lines(o: &mut String, v: &Savings, priced: bool) {
    let n = |k: u64, one: &str| if k == 1 { format!("1 {one}") } else { format!("{k} {one}s") };
    let _ = writeln!(o, "bytes read back: {}\ntokens kept out of context (estimate): {}", v.bytes_read_back, v.kept_out_tokens);
    let _ = writeln!(o, "estimated spend avoided: {}", spend_text(v.spend_usd, v.unpriced, priced));
    let ratio = if v.readbacks == 0 { "-".to_string() } else { format!("{:.2}", v.views as f64 / v.readbacks as f64) };
    let _ = writeln!(o, "views: {}, read-backs: {}, view to read-back ratio: {ratio}", v.views, v.readbacks);
    if v.by_key.is_empty() {
        o.push_str("by tool and command: none\n");
    } else {
        o.push_str("by tool and command:\n");
        for k in &v.by_key {
            let amount = if priced { usd(k.spend_usd) } else { "unknown".to_string() };
            let _ = writeln!(
                o,
                "  {} {} {}: {}, {}, {} bytes kept out, {}",
                esc(&k.tool),
                esc(&k.command),
                esc(&k.shaper),
                n(k.views, "view"),
                n(k.readbacks, "read-back"),
                k.kept_out_bytes,
                amount
            );
        }
    }
    if !v.missed_by_key.is_empty() {
        o.push_str("unshaped context volume:\n");
        for k in &v.missed_by_key {
            let amount = if priced { usd(k.spend_usd) } else { "unknown".to_string() };
            let _ = writeln!(o, "  {} {}: {}, {} bytes, {amount}", esc(&k.tool), esc(&k.command), n(k.calls, "call"), k.bytes);
        }
    }
}

fn daily_text(scope: &str, days: &[DailyRow], priced: bool) -> String {
    let mut o = format!("scope: {scope}");
    if days.is_empty() {
        o.push_str("\ndaily (UTC): none");
        return o;
    }
    o.push_str("\ndaily (UTC):");
    for d in days {
        let avoided = if priced { usd(d.spend_avoided_usd) } else { "unknown".to_string() };
        let _ = write!(
            o,
            "\n  {}: {} requests, ${:.4}, {} bytes trimmed, {} bytes read back, {} net tokens kept out, {avoided} avoided, {} unshaped bytes",
            esc(&d.day),
            d.requests,
            d.estimated_usd,
            d.bytes_trimmed,
            d.bytes_read_back,
            d.kept_out_tokens,
            d.untrimmed_bytes
        );
    }
    o
}

pub fn run(ctx: &VerbCtx, args: &[String], env_session: Option<&str>) -> anyhow::Result<String> {
    let a = parse(args)?;
    let since = match &a.since {
        Some(s) => Some(parse_since(s).map_err(|_| UsageError(format!("zygo usage: --since takes a date YYYY-MM-DD, not `{}`", esc(s))))?),
        None => None,
    };
    if a.sync {
        return sync(ctx);
    }
    let session = a.session.clone().or_else(|| if a.since.is_none() { env_session.map(str::to_owned) } else { None });
    let scope = match (&session, &a.since) {
        (None, None) => "all sessions".to_string(),
        (Some(s), None) => format!("session {}", esc(s)),
        (None, Some(d)) => format!("since {}", esc(d)),
        (Some(s), Some(d)) => format!("session {} since {}", esc(s), esc(d)),
    };
    let merged = base(ctx, "usage", None, None).ok();
    let catalog = merged.as_ref().map(|m| &m.config.catalog);
    let price = |m: &str, pv: &str, n: u64| catalog.and_then(|c| rates(c, m, pv, n));
    let fail = |e: anyhow::Error| anyhow!("zygo usage: {}", esc(&e.to_string()));
    let f = Filter { session, since };
    if a.plugins {
        // As `--modules`: no database gives no group and makes no file.
        let groups = if ctx.paths.usage_db.exists() {
            Store::open_read_only(&ctx.paths.usage_db).and_then(|st| plugin_groups(&st, &f)).map_err(fail)?
        } else {
            vec![]
        };
        if a.json {
            let items: Vec<serde_json::Value> = groups
                .iter()
                .map(|g| {
                    serde_json::json!({
                        "plugin_set": g.plugin_set,
                        "plugins": g.plugins.iter().map(|p| serde_json::json!({"plugin": p.plugin, "version": p.version})).collect::<Vec<_>>(),
                        "requests": g.requests,
                        "input_tokens": g.input_tokens,
                        "output_tokens": g.output_tokens,
                        "cache_read_tokens": g.cache_read_tokens,
                        "cache_write_tokens": g.cache_write_tokens,
                        "estimated_usd": g.estimated_usd,
                        "latency_ms": g.latency_ms,
                    })
                })
                .collect();
            return Ok(serde_json::to_string_pretty(&serde_json::json!({ "scope": scope, "plugin_sets": items }))?);
        }
        return Ok(plugins_text(&scope, &groups));
    }
    if a.modules {
        // HC§6.9: no database gives zero values and makes no file (`open_read_only` only when the file exists).
        let (r, rows) = if ctx.paths.usage_db.exists() {
            Store::open_read_only(&ctx.paths.usage_db).and_then(|st| Ok((st.module_report(&f, &price)?, st.metric_rows(&f)?))).map_err(fail)?
        } else {
            (ModuleReport::default(), NO_METRIC_ROWS.to_string())
        };
        let plugins = plugin_metrics(ctx, &rows, &|| merged.clone());
        let text = modules_text_with(&scope, &r, &context_tokens, catalog.is_some(), &plugins);
        if a.json {
            return Ok(serde_json::to_string_pretty(&serde_json::json!({ "scope": scope, "report": text }))?);
        }
        return Ok(text);
    }
    if a.daily {
        let days = if ctx.paths.usage_db.exists() {
            Store::open_read_only(&ctx.paths.usage_db).and_then(|st| st.daily_report(&f, &price)).map_err(fail)?
        } else {
            vec![]
        };
        if a.json {
            return Ok(serde_json::to_string_pretty(&serde_json::json!({ "scope": scope, "days": days }))?);
        }
        return Ok(daily_text(&scope, &days, catalog.is_some()));
    }
    let (s, v) = if ctx.paths.usage_db.exists() {
        Store::open_read_only(&ctx.paths.usage_db).and_then(|st| st.report(&f, &price)).map_err(fail)?
    } else {
        (Summary::default(), Savings::default())
    };
    if a.json {
        let by_role_model: Vec<serde_json::Value> = s
            .by_role_model
            .iter()
            .map(|r| {
                serde_json::json!({
                    "role": r.role,
                    "model": r.model,
                    "requests": r.requests,
                    "input_tokens": r.input_tokens,
                    "output_tokens": r.output_tokens,
                    "cache_read_tokens": r.cache_read_tokens,
                    "cache_write_tokens": r.cache_write_tokens,
                    "estimated_usd": r.estimated_usd,
                })
            })
            .collect();
        let unshaped_context: Vec<serde_json::Value> = v
            .missed_by_key
            .iter()
            .map(|k| {
                serde_json::json!({
                    "tool": k.tool,
                    "command": k.command,
                    "calls": k.calls,
                    "bytes": k.bytes,
                    "estimated_usd": k.spend_usd,
                })
            })
            .collect();
        return Ok(serde_json::to_string_pretty(&serde_json::json!({
            "scope": scope,
            "requests": s.requests,
            "input_tokens": s.input_tokens,
            "output_tokens": s.output_tokens,
            "cache_read_tokens": s.cache_read_tokens,
            "cache_write_tokens": s.cache_write_tokens,
            "cache_read_share": s.cache_read_share,
            "estimated_usd": s.estimated_usd,
            "bytes_trimmed": s.bytes_trimmed,
            "tokens_trimmed_estimate": s.bytes_trimmed.div_ceil(BYTES_PER_TOKEN),
            "compaction_signals": s.compaction_signals,
            "compactions_observed": s.compactions_observed,
            "guard_events": s.guard_events,
            "by_role_model": by_role_model,
            "unshaped_context": unshaped_context,
        }))?);
    }
    let mut o = String::new();
    let share = if s.input_tokens + s.cache_read_tokens + s.cache_write_tokens > 0 { Some(s.cache_read_share) } else { None };
    let events: Vec<String> = s.guard_events.iter().flat_map(|(g, ls)| ls.iter().map(move |(l, n)| format!("{} {} {n}", esc(g), esc(l)))).collect();
    let _ = writeln!(o, "scope: {scope}\nrequests: {}", s.requests);
    let _ = writeln!(
        o,
        "tokens: {} in, {} out, {} cache read, {} cache write",
        s.input_tokens, s.output_tokens, s.cache_read_tokens, s.cache_write_tokens
    );
    let _ = writeln!(o, "cache read share: {}\nestimated cost: ${:.4}", pct(share), s.estimated_usd);
    // AU26: the exact byte count stays; the estimate is `ceil(bytes ÷ BYTES_PER_TOKEN)` (H§6.6), as the status line shows it.
    let _ = writeln!(o, "bytes trimmed: {}\ntokens trimmed (estimate): {}", s.bytes_trimmed, s.bytes_trimmed.div_ceil(BYTES_PER_TOKEN));
    savings_lines(&mut o, &v, catalog.is_some());
    let _ = writeln!(o, "compaction signals: {}\ncompactions observed: {}", s.compaction_signals, s.compactions_observed);
    let _ = writeln!(o, "guard events: {}", if events.is_empty() { "none".into() } else { events.join(", ") });
    if s.by_role_model.is_empty() {
        o.push_str("by role and model: none");
    } else {
        o.push_str("by role and model:");
        for r in &s.by_role_model {
            let role = if r.role.is_empty() { "-".to_string() } else { esc(&r.role) };
            let _ = write!(
                o,
                "\n  {role} {}: {} requests, {} in, {} out, {} cache read, {} cache write, ${:.4}",
                esc(&r.model),
                r.requests,
                r.input_tokens,
                r.output_tokens,
                r.cache_read_tokens,
                r.cache_write_tokens,
                r.estimated_usd
            );
        }
    }
    Ok(o)
}

/// HC§6.9 figure 2 for `module`: the bytes of the JSON of each declared tool definition (`defs(false)`, FM§6.2) and of
/// each declared sentence text (FM§6.8), divided by `BYTES_PER_TOKEN`, rounded up. No gate, no client, no session. A
/// declared name with no row adds 0.
pub fn context_tokens(module: Module) -> u64 {
    let spec = module.spec();
    let mut bytes = 0usize;
    for d in spec.tools {
        let def = TOOLS.iter().flat_map(|g| (g.defs)(false)).find(|t| t.name == d.name);
        bytes += def.and_then(|t| serde_json::to_vec(&t).ok()).map_or(0, |b| b.len());
    }
    for d in spec.sentences {
        bytes += SENTENCES.iter().find(|s| s.name == d.name).map_or(0, |s| s.text.len());
    }
    (bytes as u64).div_ceil(BYTES_PER_TOKEN)
}

/// The text of `zygo usage --modules` (HC§6.9, FM-D17): the scope line; for each module of `Module::ALL` that declares
/// a tool, a sentence or a metric, its id, its tools in `order::TOOLS` order, the context line when `context` is over
/// 0, and its metrics in declaration order (a missing value is the zero of its unit); then a block for each module id
/// of `PLUGIN_TOOLS` with its tool lines and no context line, in the former module order (PH-16, D38); then `other:`
/// with the count of the calls whose stored pair the registry and `PLUGIN_TOOLS` do not hold, when it is over 0. No
/// stored name is printed. No final newline.
pub fn modules_text(scope: &str, report: &ModuleReport, context: &dyn Fn(Module) -> u64, priced: bool) -> String {
    modules_text_with(scope, report, context, priced, &[])
}

/// The metric counts of one plugin (PH§6.3 row "Metric"): its `<marketplace>:<name>` and the counts of each of its
/// metric contributions, in contribution order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginMetrics {
    pub label: String,
    /// The plugin name when the host verified its first-party identity, else `None` (`Session::is_first_party`).
    pub first_party: Option<String>,
    pub counts: Vec<Count>,
}

/// The metrics of the plugins of this process (PH§6.3 row "Metric"): in a session its active set, outside a session the
/// selection of `merged`, the config of the report (`plugin_verbs::open`). Each metric contribution gets `rows`, the usage rows of the report's
/// filter (`Store::metric_rows`); a plugin whose toggle was off at launch is not called (D21). A metric that faults
/// gives no count (PH§6.5); a plugin with no metric that answered gives no block. In contribution order, one entry for
/// each plugin.
pub fn plugin_metrics(ctx: &VerbCtx, rows: &str, merged: &dyn Fn() -> Option<Merged>) -> Vec<PluginMetrics> {
    let Some(mut plugins) = super::plugin_verbs::open(&ctx.paths, ctx.session_dir.as_ref(), merged) else {
        return Vec::new();
    };
    let mut out: Vec<PluginMetrics> = Vec::new();
    for c in plugins.contributions(Point::Metric) {
        let Outcome::Contributed(Reply::Metric(counts)) = plugins.call(&c, Call::Metric { rows: rows.to_string() }) else { continue };
        let label = plugins.label(&c);
        match out.iter_mut().find(|p| p.label == label) {
            Some(p) => p.counts.extend(counts),
            None => {
                let first_party = plugins.is_first_party(&c.plugin).then(|| c.plugin.clone());
                out.push(PluginMetrics { label, first_party, counts });
            }
        }
    }
    out
}

/// [`modules_text`] with a block for each plugin of `plugins` after the module blocks and before `other:`:
/// `<marketplace>:<name>:`, then `  <count name>: <value>` for each count. The plugin text passes the scrub (PH§6.16).
pub fn modules_text_with(scope: &str, report: &ModuleReport, context: &dyn Fn(Module) -> u64, priced: bool, plugins: &[PluginMetrics]) -> String {
    let mut o = format!("scope: {scope}");
    for m in Module::ALL {
        let s = m.spec();
        if s.tools.is_empty() && s.sentences.is_empty() && s.metrics.is_empty() {
            continue;
        }
        let _ = write!(o, "\n{}:", s.id);
        for name in order::TOOLS.iter().filter(|n| owner(Contribution::Tool, n) == Some(m)) {
            tool_line(&mut o, report, s.id, name);
        }
        let c = context(m);
        if c > 0 {
            let _ = write!(o, "\n  context in each request (estimate): {c} tokens");
        }
        for d in s.metrics {
            let value = report.metrics.iter().find(|r| r.module == m && r.name == d.name).map(|r| r.value).unwrap_or(match d.unit {
                Unit::Count => MetricValue::Count(0),
                Unit::Tokens => MetricValue::Tokens(0),
                Unit::Usd => MetricValue::Usd { usd: 0.0, unpriced: 0 },
            });
            let text = match value {
                MetricValue::Count(n) => n.to_string(),
                MetricValue::Tokens(n) => n.to_string(),
                MetricValue::Usd { usd, unpriced } => spend_text(usd, unpriced, priced),
            };
            let _ = write!(o, "\n  {}: {text}", d.label);
        }
    }
    // PH-16: each tool that moved out of a module into a plugin of the default set keeps a block with the id of that
    // module and its call line (`PLUGIN_TOOLS`); the plugin tool has no context line.
    // D7: the counts `work units` and `guard events` of the verified first-party `zygo-work` print in the block
    // `work_units`, after its tool lines. The other counts of that plugin keep its own block.
    let moved = |p: &PluginMetrics, c: &Count| p.first_party.as_deref() == Some(WORK_PLUGIN) && WORK_COUNTS.contains(&c.name.as_str());
    for (id, tools) in plugin_tool_blocks() {
        let _ = write!(o, "\n{id}:");
        for name in tools {
            tool_line(&mut o, report, id, name);
        }
        if id == WORK_BLOCK {
            for p in plugins {
                for c in p.counts.iter().filter(|c| moved(p, c)) {
                    let _ = write!(o, "\n  {}: {}", esc(&c.name), c.value);
                }
            }
        }
    }
    for p in plugins {
        let rest: Vec<&Count> = p.counts.iter().filter(|c| !moved(p, c)).collect();
        // D7: a block is dropped only when some counts moved into `work_units` and none remain.
        if rest.is_empty() && !p.counts.is_empty() {
            continue;
        }
        let _ = write!(o, "\n{}:", esc(&p.label));
        for c in rest {
            let _ = write!(o, "\n  {}: {}", esc(&c.name), c.value);
        }
    }
    let other: u64 = report.tools.iter().filter(|t| tool_row_module(&t.tool) != Some(t.module.as_str())).map(|t| t.calls).sum();
    if other > 0 {
        let _ = write!(o, "\nother:\n  {other} calls of names that this zygo does not know");
    }
    o
}

/// The line of the tool `name` of the block `module`: its calls, failures, median and maximum latency, or `0 calls`.
fn tool_line(o: &mut String, report: &ModuleReport, module: &str, name: &str) {
    match report.tools.iter().find(|t| t.module == module && t.tool == name) {
        Some(t) => {
            let _ = write!(o, "\n  {name}: {} calls, {} failed, median {} ms, max {} ms", t.calls, t.failed, t.median_ms, t.max_ms);
        }
        None => {
            let _ = write!(o, "\n  {name}: 0 calls");
        }
    }
}

/// The first-party plugin whose counts `WORK_COUNTS` print in the block `work_units` (D7).
const WORK_PLUGIN: &str = "zygo-work";

/// The id of the block that holds them.
const WORK_BLOCK: &str = "work_units";

/// The counts of [`WORK_PLUGIN`] that the block `work_units` holds (the labels of its metrics `units` and `guard_events`).
const WORK_COUNTS: [&str; 2] = ["work units", "guard events"];

/// The order of the blocks of the modules that moved into plugins: their former order in `Module::ALL`, with
/// `compact_tool` after `plan` (D38). A module id of `PLUGIN_TOOLS` that is not here follows them.
const MOVED_BLOCK_ORDER: [&str; 5] = ["work_units", "workspace_tool", "mail", "plan", "compact_tool"];

/// The module ids of `PLUGIN_TOOLS`, each once in `MOVED_BLOCK_ORDER`, with their tools in `PLUGIN_TOOLS` order.
fn plugin_tool_blocks() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut blocks: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    for (tool, module) in PLUGIN_TOOLS {
        match blocks.iter_mut().find(|(m, _)| *m == module) {
            Some((_, tools)) => tools.push(tool),
            None => blocks.push((module, vec![tool])),
        }
    }
    blocks.sort_by_key(|(m, _)| MOVED_BLOCK_ORDER.iter().position(|o| o == m).unwrap_or(MOVED_BLOCK_ORDER.len()));
    blocks
}

/// The groups of `zygo usage --plugins` for `f` (PH§6.8, D20). With no session this is `query::plugin_sets`; with a
/// session, the session's request rows with `ts >= since` are grouped here the same way (sorted by set id, `None`
/// first), and each set's plugins come from `query::plugin_sets`.
fn plugin_groups(store: &Store, f: &Filter) -> anyhow::Result<Vec<PluginSetUsage>> {
    let Some(session) = &f.session else { return query::plugin_sets(store, f.since) };
    let mut by_set: BTreeMap<Option<String>, PluginSetUsage> = BTreeMap::new();
    for r in store.requests_for_session(session)?.into_iter().filter(|r| f.since.is_none_or(|s| r.ts >= s)) {
        let g = by_set.entry(r.plugin_set.clone()).or_insert_with(|| PluginSetUsage { plugin_set: r.plugin_set.clone(), ..Default::default() });
        g.requests += 1;
        g.input_tokens += r.input_tokens;
        g.output_tokens += r.output_tokens;
        g.cache_read_tokens += r.cache_read_tokens;
        g.cache_write_tokens += r.cache_write_tokens;
        g.estimated_usd += r.estimated_usd;
        g.latency_ms += r.latency_ms;
    }
    if by_set.keys().any(Option::is_some) {
        for all in query::plugin_sets(store, None)? {
            if let Some(g) = by_set.get_mut(&all.plugin_set) {
                g.plugins = all.plugins;
            }
        }
    }
    Ok(by_set.into_values().collect())
}

/// The figures of one group: `requests, in, out, cache read, cache write, $cost, ms`.
fn plugin_figures(g: &PluginSetUsage) -> String {
    format!(
        "{} requests, {} in, {} out, {} cache read, {} cache write, ${:.4}, {} ms",
        g.requests, g.input_tokens, g.output_tokens, g.cache_read_tokens, g.cache_write_tokens, g.estimated_usd, g.latency_ms
    )
}

/// Adds the figures of `g` to `sum`.
fn add_figures(sum: &mut PluginSetUsage, g: &PluginSetUsage) {
    sum.requests += g.requests;
    sum.input_tokens += g.input_tokens;
    sum.output_tokens += g.output_tokens;
    sum.cache_read_tokens += g.cache_read_tokens;
    sum.cache_write_tokens += g.cache_write_tokens;
    sum.estimated_usd += g.estimated_usd;
    sum.latency_ms += g.latency_ms;
}

/// The text of `zygo usage --plugins` (PH§6.8, D20): the scope line; one group for each plugin set in `groups` order
/// (the first 12 characters of its id, its plugins as `name version`; `no plugins` for the empty set, `plugins not
/// stored` for an id with no stored rows; `no set` for the requests with no set), with its figures; then each plugin
/// of a known set, by name, with the figures of the known sets that hold it (`with`) and of those that do not
/// (`without`). A known set is the empty set or a set with stored rows; the `no set` group and a set whose rows are
/// not stored are in neither figure. No final newline.
pub fn plugins_text(scope: &str, groups: &[PluginSetUsage]) -> String {
    let empty = plugin_set_id(&[]);
    let known = |g: &PluginSetUsage| g.plugin_set.as_ref().is_some_and(|id| !g.plugins.is_empty() || *id == empty);
    let mut o = format!("scope: {scope}");
    if groups.is_empty() {
        o.push_str("\nby plugin set: none");
    } else {
        o.push_str("\nby plugin set:");
    }
    for g in groups {
        let head = match &g.plugin_set {
            None => "no set:".to_string(),
            Some(id) => {
                let names = if !g.plugins.is_empty() {
                    g.plugins.iter().map(|p| format!("{} {}", esc(&p.plugin), esc(&p.version))).collect::<Vec<_>>().join(", ")
                } else if *id == empty {
                    "no plugins".to_string()
                } else {
                    "plugins not stored".to_string()
                };
                format!("set {}: {names}", esc(&id.chars().take(12).collect::<String>()))
            }
        };
        let _ = write!(o, "\n  {head}\n    {}", plugin_figures(g));
    }
    let names: BTreeSet<&str> = groups.iter().filter(|g| known(g)).flat_map(|g| g.plugins.iter().map(|p| p.plugin.as_str())).collect();
    if names.is_empty() {
        o.push_str("\nby plugin, with and without: none");
        return o;
    }
    o.push_str("\nby plugin, with and without:");
    for name in names {
        let (mut with, mut without) = (PluginSetUsage::default(), PluginSetUsage::default());
        for g in groups.iter().filter(|g| known(g)) {
            add_figures(if g.plugins.iter().any(|p| p.plugin == name) { &mut with } else { &mut without }, g);
        }
        let _ = write!(o, "\n  {}:\n    with: {}\n    without: {}", esc(name), plugin_figures(&with), plugin_figures(&without));
    }
    o
}

pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    run(ctx, args, std::env::var("ZYGO_SESSION").ok().filter(|s| !s.is_empty()).as_deref())
}
