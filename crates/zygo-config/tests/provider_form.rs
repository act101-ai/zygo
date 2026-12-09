//! The provider form of the config (auth providers design A§4, A§5.1, A§5.2; A-D17, A-D19, A-D28).

use std::path::Path;

use zygo_config::check::OLD_PROVIDER_FORM;
use zygo_config::*;
use zygo_core::paths::Paths;

#[must_use = "the directory is removed when this value drops; bind it"]
struct Cx {
    _d: tempfile::TempDir,
    c: LoadContext,
}

fn ctx(user: &str) -> Cx {
    let d = tempfile::Builder::new().prefix("zygo-ap3-").tempdir().unwrap();
    let p: &Path = d.path();
    let config_file = p.join("config.toml");
    std::fs::write(&config_file, user).unwrap();
    let paths = Paths {
        config_file,
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    };
    Cx { c: LoadContext { paths, repo: None, team: None }, _d: d }
}

/// `user` over the built-in layer `builtin` (TOML text).
fn load_over(builtin: &str, user: &str) -> Result<Merged, ConfigError> {
    load_with_builtin(&ctx(user).c, builtin.parse().unwrap())
}

fn loaded(user: &str) -> Merged {
    load_over("", user).unwrap()
}

/// The error lines of `check` on `user` over an empty built-in layer.
fn errors(user: &str) -> Vec<String> {
    check(&loaded(user).config).into_iter().filter(|v| v.severity == Severity::Error).map(|v| v.to_string()).collect()
}

/// The form of A§5.2.
const FORM: &str = r#"
[provider.anthropic]
kind = "api-key"
base_url = "https://api.anthropic.com"
dialects = ["anthropic"]
key = "env:ANTHROPIC_API_KEY"

[provider.claude]
kind = "claude"

[provider.codex]
kind = "codex"

[provider.codex-work]
kind = "codex"
account = "work"

[[model]]
id = "claude-opus-5-5"
  [model.facts]
  reasoning = "always"
  effort_levels = ["low", "high"]
  context_window = 200000
  max_output_tokens = 64000
  [[model.route]]
  provider = "anthropic"
  upstream_model = "claude-opus-5-5"
  price_usd_per_mtok = { input = 4.0, output = 20.0, cache_read = 0.20, cache_write = 8.0, cache_write_5m = 5.0 }
  [[model.route]]
  provider = "claude"
  upstream_model = "claude-opus-5-5"
"#;

/// An `api-key` provider `name` on `dialect`.
fn api(name: &str, dialect: &str) -> String {
    format!("[provider.{name}]\nkind = \"api-key\"\nbase_url = \"https://{name}.example.invalid\"\ndialects = [\"{dialect}\"]\n")
}

/// A model `id` with one route to each of `providers`.
fn model(id: &str, providers: &[&str]) -> String {
    let mut s = format!("[[model]]\nid = \"{id}\"\n");
    for p in providers {
        s += &format!("[[model.route]]\nprovider = \"{p}\"\nupstream_model = \"{id}\"\n");
    }
    s
}

#[test]
fn kind_api() {
    assert_eq!(ProviderKind::default(), ProviderKind::ApiKey);
    assert!(!ProviderKind::ApiKey.is_subscription());
    assert!(ProviderKind::Claude.is_subscription() && ProviderKind::Codex.is_subscription());
    assert_eq!(ProviderKind::Claude.fixed(), Some(Fixed { base_url: "https://api.anthropic.com", dialects: &[Dialect::Anthropic] }));
    assert_eq!(ProviderKind::Codex.fixed(), Some(Fixed { base_url: "https://chatgpt.com/backend-api/codex", dialects: &[Dialect::Openai] }));
    assert_eq!(ProviderKind::ApiKey.fixed(), None);
    assert_eq!([ProviderKind::ApiKey, ProviderKind::Claude, ProviderKind::Codex].map(|k| k.to_string()), ["api-key", "claude", "codex"]);
}

#[test]
fn form_loads() {
    let m = loaded(FORM);
    let c = &m.config;
    let kinds: Vec<(&str, ProviderKind)> = c.provider.iter().map(|(n, p)| (n.as_str(), p.kind)).collect();
    assert_eq!(
        kinds,
        [("anthropic", ProviderKind::ApiKey), ("claude", ProviderKind::Claude), ("codex", ProviderKind::Codex), ("codex-work", ProviderKind::Codex)]
    );
    assert_eq!(c.provider["codex-work"].account.as_deref(), Some("work"));
    assert_eq!(c.provider["anthropic"].key, Some(KeyRef::Env("ANTHROPIC_API_KEY".into())));
    let row = c.catalog.get("claude-opus-5-5").unwrap();
    let routes: Vec<(&str, bool)> = row.route.iter().map(|r| (r.provider.as_str(), r.price_usd_per_mtok.is_some())).collect();
    assert_eq!(routes, [("anthropic", true), ("claude", false)]);
    // The joined view: one provider for each route, in route order.
    let joined: Vec<(&str, ProviderKind, &str, &[Dialect], bool)> =
        row.provider.iter().map(|p| (p.name.as_str(), p.kind, p.base_url.as_str(), p.dialects.as_slice(), p.key.is_some())).collect();
    assert_eq!(
        joined,
        [
            ("anthropic", ProviderKind::ApiKey, "https://api.anthropic.com", &[Dialect::Anthropic][..], true),
            ("claude", ProviderKind::Claude, "https://api.anthropic.com", &[Dialect::Anthropic][..], false),
        ]
    );
    assert_eq!(row.provider[0].price_usd_per_mtok.as_ref().map(|p| p.input), Some(4.0));
    assert_eq!(row.provider[0].upstream_model, "claude-opus-5-5");
    assert_eq!(errors(FORM), Vec::<String>::new());
}

#[test]
fn provider_merges_by_name() {
    let builtin = api("a", "anthropic") + "key = \"env:A_KEY\"\n" + &api("b", "openai") + &model("m", &["a", "b"]);
    // A user entry replaces the built-in entry of its name whole; the other entry stays.
    let user = "[provider.a]\nkind = \"api-key\"\nbase_url = \"https://proxy.example.invalid\"\ndialects = [\"anthropic\"]\n";
    let m = load_over(&builtin, user).unwrap();
    let a = &m.config.provider["a"];
    assert_eq!((a.base_url.as_deref(), a.key.as_ref()), (Some("https://proxy.example.invalid"), None));
    assert_eq!(m.config.provider["b"].base_url.as_deref(), Some("https://b.example.invalid"));
    assert_eq!((m.source_of("provider.a.base_url"), m.source_of("provider.b.base_url")), (Layer::User, Layer::Builtin));
    // The routes of the built-in model join the user entry.
    let row = m.config.catalog.get("m").unwrap();
    assert_eq!(row.provider.iter().map(|p| p.base_url.as_str()).collect::<Vec<_>>(), ["https://proxy.example.invalid", "https://b.example.invalid"]);
}

#[test]
fn route_merges_by_model_and_provider() {
    let builtin = api("a", "anthropic") + &api("b", "anthropic") + &model("m", &["a", "b"]);
    let user = api("c", "anthropic")
        + "[[model]]\nid = \"m\"\n[[model.route]]\nprovider = \"b\"\nupstream_model = \"u2\"\n[[model.route]]\nprovider = \"c\"\nupstream_model = \"u3\"\n";
    let m = load_over(&builtin, &user).unwrap();
    let row = m.config.catalog.get("m").unwrap();
    let routes: Vec<(&str, &str)> = row.route.iter().map(|r| (r.provider.as_str(), r.upstream_model.as_str())).collect();
    assert_eq!(routes, [("a", "m"), ("b", "u2"), ("c", "u3")]);
    assert_eq!(row.provider.len(), 3);
    assert_eq!(
        (m.source_of("model.m.route.a.upstream_model"), m.source_of("model.m.route.b.upstream_model"), m.source_of("model.m.route.c")),
        (Layer::Builtin, Layer::User, Layer::User)
    );
    // A user model with no route keeps the routes of the lower layer.
    let m = load_over(&builtin, "[[model]]\nid = \"m\"\nsoft_context_window = 1000\n").unwrap();
    assert_eq!(m.config.catalog.get("m").unwrap().route.len(), 2);
}

#[test]
fn refuses_base_url_on_claude() {
    let e = errors(&("[provider.claude]\nkind = \"claude\"\nbase_url = \"https://x.example.invalid\"\n".to_string() + &model("m", &["claude"])));
    assert_eq!(e, ["provider.claude.base_url: not taken by kind \"claude\""]);
    let e = errors(&("[provider.claude]\nkind = \"claude\"\ndialects = [\"anthropic\"]\n".to_string() + &model("m", &["claude"])));
    assert_eq!(e, ["provider.claude.dialects: not taken by kind \"claude\""]);
}

#[test]
fn refuses_key_on_codex() {
    let e = errors(&("[provider.codex]\nkind = \"codex\"\nkey = \"env:K\"\n".to_string() + &model("m", &["codex"])));
    assert_eq!(e, ["provider.codex.key: not taken by kind \"codex\""]);
}

#[test]
fn refuses_account_on_api_key() {
    let e = errors(&(api("p", "anthropic") + "account = \"work\"\n" + &model("m", &["p"])));
    assert_eq!(e, ["provider.p.account: not taken by kind \"api-key\""]);
}

#[test]
fn refuses_api_key_without_base_url_or_dialects() {
    let e = errors(&("[provider.p]\nkind = \"api-key\"\n".to_string() + &model("m", &["p"])));
    assert_eq!(e, ["provider.p.base_url: must be set for kind \"api-key\"", "provider.p.dialects: must be set for kind \"api-key\""]);
    // The kind is `api-key` when the entry does not name one.
    let e = errors(&("[provider.p]\nbase_url = \"https://p.example.invalid\"\n".to_string() + &model("m", &["p"])));
    assert_eq!(e, ["provider.p.dialects: must be set for kind \"api-key\""]);
}

#[test]
fn refuses_route_to_unknown_provider() {
    let e = errors(&(api("p", "anthropic") + &model("m", &["p", "q"])));
    assert_eq!(e, ["model[0].route[1].provider: unknown provider; define it as [provider.<name>]"]);
}

#[test]
fn refuses_route_on_other_fixed_dialects() {
    let text = api("openai", "openai") + "[provider.claude]\nkind = \"claude\"\n" + &model("gpt", &["openai", "claude"]);
    assert_eq!(errors(&text), ["model[0].route[1].provider: kind \"claude\" serves only anthropic; the model is used on another dialect"]);
    // A matching dialect passes.
    let text = api("anthropic", "anthropic") + "[provider.claude]\nkind = \"claude\"\n" + &model("opus", &["anthropic", "claude"]);
    assert_eq!(errors(&text), Vec::<String>::new());
}

#[test]
fn refuses_price_on_subscription_route() {
    let text = "[provider.claude]\nkind = \"claude\"\n[[model]]\nid = \"m\"\n[[model.route]]\nprovider = \"claude\"\nupstream_model = \"m\"\nprice_usd_per_mtok = { input = 1.0 }\n";
    assert_eq!(errors(text), ["model[0].route[0].price_usd_per_mtok: a route of kind \"claude\" has no price; its cost is 0"]);
}

#[test]
fn refuses_two_routes_to_one_provider() {
    let text = api("p", "anthropic") + &model("m", &["p", "p"]);
    let e = load_over("", &text).unwrap_err().to_string();
    assert!(e.ends_with("model[0].route[0] and model[0].route[1] have the same provider"), "{e}");
    // A config built in code: `check` refuses it.
    let mut c = loaded(&(api("p", "anthropic") + &model("m", &["p"]))).config;
    let r = c.catalog.0[0].route[0].clone();
    c.catalog.0[0].route.push(r);
    let e: Vec<String> = check(&c).into_iter().map(|v| v.to_string()).collect();
    assert_eq!(e, ["model[0].route[1].provider: same provider as model[0].route[0]"]);
}

#[test]
fn old_form_is_a_check_error_with_the_new_form() {
    let text = "[[model]]\nid = \"m\"\n[[model.provider]]\nname = \"p\"\nbase_url = \"https://p.example.invalid\"\ndialects = [\"anthropic\"]\nupstream_model = \"m\"\nkey = \"env:K\"\n";
    let e = errors(text);
    assert_eq!(e, [format!("model[0].provider: {OLD_PROVIDER_FORM}")]);
    for part in ["[[model.provider]]", "[provider.<name>]", "kind = \"api-key\"", "[[model.route]]", "provider = \"<name>\"", "upstream_model"] {
        assert!(OLD_PROVIDER_FORM.contains(part), "{part}");
    }
    // The old form joins to nothing: no request reaches it.
    assert!(loaded(text).config.catalog.get("m").unwrap().provider.is_empty());
}

#[test]
fn builtin_catalog_passes_check() {
    let c = builtin::defaults();
    let e: Vec<String> = check(&c).into_iter().filter(|v| v.severity == Severity::Error).map(|v| v.to_string()).collect();
    assert_eq!(e, Vec::<String>::new());
    let names: Vec<(&str, ProviderKind)> = c.provider.iter().map(|(n, p)| (n.as_str(), p.kind)).collect();
    assert_eq!(
        names,
        [("anthropic", ProviderKind::ApiKey), ("claude", ProviderKind::Claude), ("codex", ProviderKind::Codex), ("openai", ProviderKind::ApiKey)]
    );
    assert!(c.catalog.0.iter().all(|m| !m.route.is_empty() && m.provider.len() == m.route.len()));
    // The full load gives the same providers and joined view.
    let m = load(&ctx("").c).unwrap();
    assert_eq!(m.config.provider, c.provider);
    assert_eq!(m.config.catalog, c.catalog);
}

#[test]
fn show_marks_the_provider_key() {
    let m = load(&ctx("").c).unwrap();
    let out = m.show(None, &|r| *r == KeyRef::Env("OPENAI_API_KEY".into()));
    assert!(out.contains("provider.anthropic.key = \"env:ANTHROPIC_API_KEY\" <unset>  # builtin\n"), "{out}");
    assert!(out.contains("provider.openai.key = \"env:OPENAI_API_KEY\" <set>  # builtin\n"), "{out}");
    assert!(out.contains("model.claude-opus-5-5.route.anthropic.upstream_model = \"claude-opus-5-5\"  # builtin\n"), "{out}");
    assert!(!out.contains(".provider.anthropic."), "{out}");
}

#[test]
fn malformed_input_is_a_load_error() {
    let cases = [
        ("[provider.p]\nkind = \"bogus\"\n", "provider.p.kind"),
        ("provider = 3\n", "provider"),
        ("[provider]\np = 3\n", "provider.p"),
        ("[[model]]\nid = \"m\"\nroute = \"p\"\n", "model[0].route"),
        ("[[model]]\nid = \"m\"\n[[model.route]]\nprovider = 1\n", "model[0].route[0].provider"),
        ("[provider.p]\ndialects = [\"klingon\"]\n", "provider.p.dialects[0]"),
        ("[provider.p]\nkey = \"plain\"\n", "provider.p.key"),
    ];
    for (text, path) in cases {
        let e = load_over("", text).unwrap_err().to_string();
        assert!(e.contains(&format!(": {path}")), "{text}: {e}");
        // No value from the file in the message (C3).
        assert!(!e.contains("bogus") && !e.contains("klingon") && !e.contains("plain"), "{e}");
    }
}

/// A `[serve]` token: the config is a server's (A§5.9, D2).
const SERVE: &str = "[serve]\ntokens = [{ label = \"alice\", sha256 = \"00\" }]\n";

/// The error lines of `check` on `user` over the real built-in layer.
fn errors_over_builtin(user: &str) -> Vec<String> {
    check(&load(&ctx(user).c).unwrap().config).into_iter().filter(|v| v.severity == Severity::Error).map(|v| v.to_string()).collect()
}

#[test] // D2: config check with a [serve] token refuses each subscription provider, route and pin that a file names
fn serve_token_refuses_subscription_providers_routes_and_pins() {
    let m = |s: &str| format!("{s}: {}", check::SUBSCRIPTION_LOCAL_ONLY);
    assert_eq!(check::SUBSCRIPTION_LOCAL_ONLY, "subscription providers are local only");
    // Over an empty built-in layer: an entry that the built-in layer does not hold, and each route to it.
    let text = format!("{SERVE}{}[provider.mine]\nkind = \"claude\"\n{}", api("a", "anthropic"), model("m", &["a", "mine"]));
    assert_eq!(errors(&text), [m("provider.mine"), m("model[0].route[1].provider")]);
    // Without a [serve] token, the same file is not refused.
    assert_eq!(errors(&text[SERVE.len()..]), Vec::<String>::new());
    // Over the real built-in layer: the built-in entries and routes are no error; a file entry, a changed built-in
    // entry and each pin are.
    assert_eq!(errors_over_builtin(SERVE), Vec::<String>::new());
    assert_eq!(errors_over_builtin(&format!("{SERVE}[provider.mine]\nkind = \"codex\"\n")), [m("provider.mine")]);
    assert_eq!(errors_over_builtin(&format!("{SERVE}[provider.codex]\nkind = \"codex\"\naccount = \"work\"\n")), [m("provider.codex")]);
    let route = format!("{SERVE}{}{}", api("a", "anthropic"), model("m", &["a", "claude"]));
    let c = load(&ctx(&route).c).unwrap().config;
    let mi = c.catalog.0.iter().position(|r| r.id == "m").unwrap();
    assert_eq!(errors_over_builtin(&route), [m(&format!("model[{mi}].route[1].provider"))]);
    let pins = format!(
        "{SERVE}[role.lead]\nmodel = \"claude-opus-5-5@claude\"\n[profile.p.overrides]\nplan = \"gpt-6.2-astra@codex\"\n[profile.p.roles.mine]\nmodel = \"claude-opus-5-5@claude\"\n"
    );
    assert_eq!(errors_over_builtin(&pins), [m("role.lead.model"), m("profile.p.overrides.plan"), m("profile.p.roles.mine.model")]);
    // A pin to an api-key route is not refused.
    assert_eq!(errors_over_builtin(&format!("{SERVE}[role.lead]\nmodel = \"claude-opus-5-5@anthropic\"\n")), Vec::<String>::new());
}

#[test] // D2: serve_faults is the rule; it does not look at the [serve] token
fn serve_faults_ignores_the_serve_token() {
    let c = load(&ctx("[provider.mine]\nkind = \"claude\"\n").c).unwrap().config;
    let f: Vec<String> = check::serve_faults(&c).into_iter().map(|v| v.to_string()).collect();
    assert_eq!(f, [format!("provider.mine: {}", check::SUBSCRIPTION_LOCAL_ONLY)]);
    assert!(check::serve_faults(&builtin::defaults()).is_empty());
}

/// `user` over `builtin`, with `team` as the team layer.
fn load_team(builtin: &str, team: &str, user: &str) -> Merged {
    let mut cx = ctx(user);
    cx.c.team = Some(team.parse().unwrap());
    load_with_builtin(&cx.c, builtin.parse().unwrap()).unwrap()
}

#[test]
fn inherited_kind_keeps_the_origin_of_the_layer_that_set_it() {
    // A team `kind` under a kind-less user table: the kind stays a team key with the team origin.
    let m = load_team("", "[provider.x]\nkind = \"codex\"\n", "[provider.x]\naccount = \"me\"\n");
    assert_eq!(m.config.provider["x"].kind, ProviderKind::Codex);
    assert_eq!((m.source_of("provider.x.kind"), m.source_of("provider.x.account")), (Layer::Team, Layer::User));
    assert!(m.team_keys.contains("provider.x.kind") && !m.team_keys.contains("provider.x.account"));
    let out = m.show(None, &|_| false);
    assert!(out.contains("provider.x.kind = \"codex\"  # team\n"), "{out}");
    assert!(out.contains("provider.x.account = \"me\"  # user\n"), "{out}");
    // A built-in `kind` under a kind-less team table does not become a team key.
    let b = "[provider.y]\nkind = \"codex\"\n";
    let m = load_team(b, "[provider.y]\naccount = \"t\"\n", "");
    assert_eq!(m.source_of("provider.y.kind"), Layer::Builtin);
    assert!(!m.team_keys.contains("provider.y.kind") && m.team_keys.contains("provider.y.account"));
    // A user `kind` stays a user key.
    let m = load_team("", "", "[provider.z]\nkind = \"codex\"\n");
    assert_eq!(m.source_of("provider.z.kind"), Layer::User);
}

/// The `serve_faults_in` lines on `user` over the real built-in layer.
fn file_faults(user: &str) -> Vec<String> {
    check::serve_faults_in(&load(&ctx(user).c).unwrap()).into_iter().map(|v| v.to_string()).collect()
}

#[test] // D9: a config file that repeats a built-in subscription entry or route is a serve fault
fn repeated_builtin_subscription_entry_or_route_is_a_serve_fault() {
    let m = |s: &str| format!("{s}: {}", check::SUBSCRIPTION_LOCAL_ONLY);
    // The built-in config alone gives none.
    assert_eq!(file_faults(""), Vec::<String>::new());
    // An entry equal to the built-in one is a fault when a file sets it; `serve_faults` on the merged config is not.
    assert_eq!(file_faults("[provider.claude]\nkind = \"claude\"\n"), [m("provider.claude")]);
    assert_eq!(file_faults("[provider.codex]\nkind = \"codex\"\n"), [m("provider.codex")]);
    let c = load(&ctx("[provider.claude]\nkind = \"claude\"\n").c).unwrap().config;
    assert!(check::serve_faults(&c).is_empty());
    // A route equal to the built-in one is a fault when a file sets it, and only that route.
    let b = builtin::defaults();
    let row = b.catalog.0.iter().find(|r| r.route.iter().any(|r| r.provider == "claude")).unwrap();
    let text = format!("[[model]]\nid = \"{}\"\n[[model.route]]\nprovider = \"claude\"\n", row.id);
    let m0 = load(&ctx(&text).c).unwrap();
    let mi = m0.config.catalog.0.iter().position(|r| r.id == row.id).unwrap();
    let ri = m0.config.catalog.0[mi].route.iter().position(|r| r.provider == "claude").unwrap();
    assert_eq!(file_faults(&text), [m(&format!("model[{mi}].route[{ri}].provider"))]);
    // A file that sets an api-key entry only gives none.
    assert_eq!(file_faults(&api("a", "anthropic")), Vec::<String>::new());
}
