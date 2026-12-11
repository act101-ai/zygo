//! `zygo models [--json] [--profile <name>]`: inspect catalog models, providers, context windows, prices, and role mappings.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use zygo_config::{load, profile, LoadContext};
use zygo_core::esc;
use zygo_core::exit::ExitCode;
use zygo_core::paths::Paths;
use zygo_hooks::statusline::short;

#[derive(clap::Args, Clone, Debug, Default)]
pub struct ModelsArgs {
    /// Output as JSON
    #[arg(long)]
    pub json: bool,
    /// Preview role mappings under a specific profile
    #[arg(long, value_name = "NAME")]
    pub profile: Option<String>,
}

pub fn run(args: &ModelsArgs) -> i32 {
    let paths = Paths::from_env();
    let repo = super::status::repo_top();
    let merged = match load(&LoadContext { paths: paths.clone(), repo, team: None }) {
        Ok(m) => m,
        Err(e) => {
            super::print_err(&format!("zygo models: {}\n", esc(&e.to_string())));
            return ExitCode::ConfigInvalid as i32;
        }
    };
    let active_profile = args.profile.as_deref().or(merged.config.user.default_profile.as_deref());
    let prof = if let Some(name) = active_profile {
        match profile::select(&merged, Some(name)) {
            Some(p) => Some((name.to_string(), p)),
            None if args.profile.is_some() => {
                super::print_err(&format!("zygo models: unknown profile `{}`\n", esc(name)));
                return ExitCode::Usage as i32;
            }
            None => None,
        }
    } else {
        None
    };

    let mut roles: BTreeMap<String, String> = BTreeMap::new();
    for (r, rc) in &merged.config.role {
        roles.insert(r.clone(), rc.model.clone());
    }
    if let Some((_, ref p)) = prof {
        for (r, m) in &p.overrides {
            roles.insert(r.clone(), m.clone());
        }
        for r in &p.disabled {
            roles.remove(r);
        }
    }

    if args.json {
        let models: Vec<serde_json::Value> = merged
            .config
            .catalog
            .0
            .iter()
            .map(|row| {
                let providers: Vec<serde_json::Value> = row
                    .provider
                    .iter()
                    .map(|p| {
                        let price = p.price_usd_per_mtok.as_ref().map(|pr| {
                            serde_json::json!({
                                "input": pr.input,
                                "output": pr.output,
                                "cache_read": pr.cache_read,
                                "cache_write": pr.cache_write,
                            })
                        });
                        serde_json::json!({
                            "name": p.name,
                            "upstream_model": p.upstream_model,
                            "price_usd_per_mtok": price,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "id": row.id,
                    "context_window": row.facts.as_ref().map(|f| f.context_window),
                    "max_output_tokens": row.facts.as_ref().map(|f| f.max_output_tokens),
                    "soft_context_window": row.soft_context_window,
                    "providers": providers,
                })
            })
            .collect();
        let body = serde_json::json!({
            "profile": prof.as_ref().map(|(n, _)| n),
            "roles": roles,
            "models": models,
        });
        super::print_out(&(serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{}".into()) + "\n"));
        return 0;
    }

    let mut out = String::new();
    match &prof {
        Some((name, _)) => {
            let _ = writeln!(out, "Roles (profile {}):", esc(name));
        }
        None => {
            let _ = writeln!(out, "Roles:");
        }
    }
    for (r, m) in &roles {
        let _ = writeln!(out, "  {:<12} {}", esc(r), esc(m));
    }
    let _ = writeln!(out, "\nCatalog models:");
    for row in &merged.config.catalog.0 {
        let win = row.facts.as_ref().map(|f| short(f.context_window)).unwrap_or_else(|| "-".into());
        let soft = row.soft_context_window.map(|w| format!(" (soft {})", short(w))).unwrap_or_default();
        let provs: Vec<String> = row
            .provider
            .iter()
            .map(|p| match &p.price_usd_per_mtok {
                Some(pr) => format!("{} (${:.2}/${:.2}/MTok)", esc(&p.name), pr.input, pr.output),
                None => esc(&p.name),
            })
            .collect();
        let prov_str = if provs.is_empty() { "-".to_string() } else { provs.join(", ") };
        let _ = writeln!(out, "  {:<28} ctx {}{}  [{}]", esc(&row.id), win, soft, prov_str);
    }
    super::print_out(&out);
    0
}
