//! The refresh of a ChatGPT login (auth providers design A§5.6 item 3, A§6 `refresh(account)`, A§9 item 2; A-D25;
//! premise PA2 of `fixtures/codex-login/result.json`): a token inside the margin of PA2 is renewed under the lock of
//! the account before the request goes out, one time per account, and written back in the vendor's form. The fake
//! Codex backend is reached as `chatgpt.com` and the fake token endpoint as `auth.openai.com` through
//! `upstream_test`; the direct calls of `refresh` get the fake endpoint's 127.0.0.1 URL. Each account directory is
//! under a temporary directory; each token is built at run time. The clock is injected: a `ManualClock` for the
//! proxy, a `now` argument for `refresh`.

#[path = "support/codex.rs"]
mod support;

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use http::HeaderMap;
use serde_json::{json, Value};
use support::{Backend, Login, TokenEndpoint};
use tempfile::TempDir;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use zygo_config::keys::Secret;
use zygo_config::{load, KeyRef, LoadContext};
use zygo_core::file_lock::{FileLock, Mode};
use zygo_core::{paths::Paths, Agent};
use zygo_proxy::kind::codex::{self, account_dir, read_login};
use zygo_proxy::kind::LoginDirs;
use zygo_proxy::provider::KeyResolver;
use zygo_proxy::redact_stage::RedactLimits;
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{LaunchMode, ManualClock, SessionGrant, SessionRequest};
use zygo_proxy::{Proxy, ProxyHandle, Url};
use zygo_redact::DeadlinePolicy;

const M: &str = "anthropic/v1/messages";
const BEARER: &str = "Bearer sk-ant-oat-x";

struct TestKeys {
    logins: LoginDirs,
}

impl KeyResolver for TestKeys {
    fn resolve(&self, _: &KeyRef) -> Option<Secret> {
        None
    }
    fn logins(&self) -> LoginDirs {
        self.logins.clone()
    }
}

struct T {
    d: TempDir,
    cx: Backend,
    tok: TokenEndpoint,
    h: ProxyHandle,
}

fn paths(p: &Path) -> Paths {
    Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    }
}

const FACTS: &str = "[model.facts]\nreasoning = \"always\"\neffort_levels = [\"low\", \"medium\", \"high\"]\nmax_output_tokens = 128000\n\
                     context_window = 200000\nsampling = false\nvision = true\nstructured_output = \"native\"\nforced_tool_choice = false\n";

/// Roles: `code` pinned to `gpt-test@codex` (the default account), `work` pinned to `gpt-test@codex-work`.
fn config() -> String {
    let mut t = String::from("[role.code]\nmodel = \"gpt-test@codex\"\n[role.work]\nmodel = \"gpt-test@codex-work\"\n\n");
    t += "[provider.codex-work]\nkind = \"codex\"\naccount = \"work\"\n\n";
    t += &format!(
        "[[model]]\nid = \"gpt-test\"\n{FACTS}[[model.route]]\nprovider = \"codex\"\nupstream_model = \"gpt-6.2-sol\"\n\
         [[model.route]]\nprovider = \"codex-work\"\nupstream_model = \"gpt-6.2-sol\"\n"
    );
    t
}

/// The proxy with the default account's login `login` (written and accepted by the token endpoint).
fn setup(login: &Login) -> T {
    let d = TempDir::new().unwrap();
    let p = d.path();
    let (cx, tok) = (Backend::start(), TokenEndpoint::start());
    std::fs::write(p.join("config.toml"), config()).unwrap();
    let cfg = load(&LoadContext { paths: paths(p), repo: None, team: None }).unwrap();
    let home = p.join("home");
    support::write_auth(&home.join(".codex"), login);
    tok.accept(&home.join(".codex"));
    let keys = Arc::new(TestKeys { logins: LoginDirs { paths: paths(p), home: Some(home) } });
    let o = StartOpts {
        clock: ManualClock::new(),
        keys,
        usage_db: Some(p.join("data/usage.db")),
        upstream_test: Some(vec![(support::HOST.into(), cx.addr), (support::TOKEN_HOST.into(), tok.addr)]),
        redact_limits: Some(RedactLimits {
            secret: DeadlinePolicy { base: Duration::from_secs(60), per_mib: Duration::ZERO, expire_after_scans: None },
            content_budget: Duration::from_secs(60),
            ..Default::default()
        }),
        ..Default::default()
    };
    let h = Proxy::start_local_with(Arc::new(cfg), o).unwrap();
    T { d, cx, tok, h }
}

impl T {
    fn home(&self) -> PathBuf {
        self.d.path().join("home")
    }
    fn dir(&self, account: Option<&str>) -> PathBuf {
        account_dir(&paths(self.d.path()), &self.home(), account)
    }
}

fn grant(t: &T) -> SessionGrant {
    t.h.create_session(SessionRequest {
        agent: "claude-code".parse::<Agent>().unwrap(),
        agent_version: "2.1.328".into(),
        profile: None,
        mode: LaunchMode::Login,
        repo: None,
        work: None,
        pane_learn_capture: None,
        learn_capture: None,
        stored_values: vec![],
        known_plugins: Default::default(),
        plugin_set: None,
    })
    .unwrap()
}

type Reply = (u16, HeaderMap, Vec<u8>);

/// POST a Messages request for role `role` as session `g`.
fn post(t: &T, g: &SessionGrant, role: &str) -> Reply {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let body = json!({"model": role, "max_tokens": 8, "stream": false, "messages": [{"role":"user","content":"hi"}]});
        let r = c
            .post(t.h.url().join(M).unwrap())
            .header("content-type", "application/json")
            .header("x-zygo-token", g.token.as_str())
            .header("x-zygo-session", g.session.as_str())
            .header("authorization", BEARER)
            .body(serde_json::to_vec(&body).unwrap())
            .send()
            .await
            .unwrap();
        let s = r.status().as_u16();
        let hd = r.headers().clone();
        (s, hd, r.bytes().await.unwrap().to_vec())
    })
}

fn has(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// The access token of the first answer of the token endpoint.
fn issued_token(tok: &TokenEndpoint, i: usize) -> String {
    tok.issued()[i]["access_token"].as_str().unwrap().to_string()
}

/// An account directory under `d` with a login whose token expires `s` seconds from now; the endpoint accepts it.
fn account(d: &Path, name: &str, s: i64, tok: &TokenEndpoint) -> (PathBuf, Login) {
    let dir = d.join(name);
    let l = Login::expiring_in(s);
    support::write_auth(&dir, &l);
    tok.accept(&dir);
    (dir, l)
}

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(support::now_s())
}

/// The PA2 checks of one refresh request: path, method form, body keys and values.
fn assert_pa2_request(q: &support::Got, refresh_token: &str) {
    let pa2 = &support::record()["pa2"];
    assert_eq!(pa2["refresh_url"], format!("https://{}{}", support::TOKEN_HOST, support::TOKEN_PATH));
    assert_eq!(q.path, support::TOKEN_PATH);
    assert!(q.header("content-type").starts_with(pa2["refresh_content_type"].as_str().unwrap()), "{}", q.header("content-type"));
    let b = q.json();
    let keys: Vec<&str> = b.as_object().unwrap().keys().map(String::as_str).collect();
    let mut want: Vec<&str> = pa2["refresh_body_keys"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
    let mut got = keys.clone();
    got.sort();
    want.sort();
    assert_eq!(got, want);
    for (k, v) in pa2["refresh_body_values"].as_object().unwrap() {
        assert_eq!(&b[k], v, "{k}");
    }
    assert_eq!(b["refresh_token"], refresh_token);
}

// ---- Acceptance ----

#[test] // A§5.6 item 3, PA2 `margin_s`: a token inside the margin is renewed before the request; the request holds the new token
fn a_token_inside_the_margin_is_renewed_before_the_request_and_the_request_holds_the_new_token() {
    assert_eq!(support::record()["pa2"]["margin_s"], 300);
    assert_eq!(codex::MARGIN, Duration::from_secs(300));
    let old = Login::expiring_in(200);
    let t = setup(&old);
    let dir = t.dir(None);
    let rt = support::refresh_token_of(&dir);
    let g = grant(&t);
    let r = post(&t, &g, "code");
    assert_eq!(r.0, 200, "{}", String::from_utf8_lossy(&r.2));
    let calls = t.tok.got();
    assert_eq!(calls.len(), 1);
    assert_pa2_request(&calls[0], &rt);
    let new = issued_token(&t.tok, 0);
    let got = t.cx.got();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].header("authorization"), format!("Bearer {new}"));
    assert_eq!(got[0].header("chatgpt-account-id"), old.account);
    assert_eq!(read_login(&dir).unwrap().access_token().expose(), new);
    // The next request finds the new token outside the margin: no second refresh.
    assert_eq!(post(&t, &g, "code").0, 200);
    assert_eq!(t.tok.got().len(), 1);
    assert_eq!(t.cx.got()[1].header("authorization"), format!("Bearer {new}"));
}

#[test] // PA2 probe `outside`: a token 310 s before its expiry is not renewed
fn a_token_outside_the_margin_is_not_renewed() {
    let old = Login::expiring_in(400);
    let t = setup(&old);
    let g = grant(&t);
    assert_eq!(post(&t, &g, "code").0, 200);
    assert!(t.tok.got().is_empty());
    assert_eq!(t.cx.got()[0].header("authorization"), format!("Bearer {}", old.token));
    // The direct call takes the same decision.
    let l = codex::refresh(&t.dir(None), &Url::parse(&t.tok.url()).unwrap(), now()).unwrap();
    assert_eq!(l.access_token().expose(), old.token);
    assert!(t.tok.got().is_empty());
}

#[test] // A§9 item 2: two concurrent requests on one account make one call to the token endpoint; both go out with the new token
fn two_concurrent_requests_on_one_account_make_one_refresh_and_both_hold_the_new_token() {
    let t = Arc::new(setup(&Login::expiring_in(100)));
    let g = Arc::new(grant(&t));
    let threads: Vec<_> = (0..2)
        .map(|_| {
            let (t, g) = (t.clone(), g.clone());
            std::thread::spawn(move || post(&t, &g, "code").0)
        })
        .collect();
    let codes: Vec<u16> = threads.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(codes, [200, 200]);
    assert_eq!(t.tok.got().len(), 1, "exactly one call to the token endpoint");
    let new = issued_token(&t.tok, 0);
    let got = t.cx.got();
    assert_eq!(got.len(), 2);
    for q in &got {
        assert_eq!(q.header("authorization"), format!("Bearer {new}"));
    }
}

#[test] // A§5.6 item 3: a file that another process renewed while this one waited for the lock is not renewed again
fn a_file_renewed_by_another_process_during_the_wait_is_not_renewed_again() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _old) = account(d.path(), "acct", 100, &tok);
    // The other process holds the lock of the account.
    let lock_file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join(codex::LOCK_FILE)).unwrap();
    let held = FileLock::lock(lock_file, Mode::Exclusive).unwrap();
    let (dir2, url, at) = (dir.clone(), Url::parse(&tok.url()).unwrap(), now());
    let waiter = std::thread::spawn(move || codex::refresh(&dir2, &url, at));
    // It renews the file, then lets the lock go.
    let renewed = Login::expiring_in(864_000);
    support::write_auth(&dir, &renewed);
    drop(held);
    let l = waiter.join().unwrap().unwrap();
    assert_eq!(l.access_token().expose(), renewed.token);
    assert!(tok.got().is_empty(), "no call to the token endpoint");
    assert_eq!(read_login(&dir).unwrap().access_token().expose(), renewed.token);
}

#[test] // A§5.6 item 3, PA2 `auth_json_keys`, `refresh_token_rotates`: the written file keeps each unknown key, has the PA2 form, holds the new refresh token
fn the_written_auth_json_keeps_unknown_keys_has_the_pa2_form_and_holds_the_rotated_refresh_token() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, old) = account(d.path(), "acct", 100, &tok);
    let mut v = support::auth_json(&dir);
    v["zz_unknown"] = json!({"kept": [1, 2]});
    v["tokens"]["zz_tok"] = json!("kept too");
    std::fs::write(dir.join("auth.json"), serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("auth.json"), std::fs::Permissions::from_mode(0o640)).unwrap();
    }
    let old_rt = support::refresh_token_of(&dir);
    // The injected time is a day ahead, so the token is due; `last_refresh` still holds the wall clock.
    let at = now() + Duration::from_secs(86_400);
    let l = codex::refresh(&dir, &Url::parse(&tok.url()).unwrap(), at).unwrap();
    assert_eq!(tok.got().len(), 1);
    assert_pa2_request(&tok.got()[0], &old_rt);
    let issued = &tok.issued()[0];
    assert_eq!(l.access_token().expose(), issued["access_token"].as_str().unwrap());
    let w = support::auth_json(&dir);
    // PA2 form: the same top-level keys and token keys, in the same order, with the unknown ones.
    assert_eq!(w.as_object().unwrap().keys().collect::<Vec<_>>(), v.as_object().unwrap().keys().collect::<Vec<_>>());
    assert_eq!(w["tokens"].as_object().unwrap().keys().collect::<Vec<_>>(), v["tokens"].as_object().unwrap().keys().collect::<Vec<_>>());
    let pa2 = &support::record()["pa2"]["auth_json_keys"];
    for k in pa2.as_object().unwrap().keys() {
        assert!(w.get(k).is_some(), "{k}");
    }
    for k in pa2["tokens"].as_object().unwrap().keys() {
        assert!(w["tokens"][k].is_string(), "tokens.{k}");
    }
    assert_eq!(w["zz_unknown"], v["zz_unknown"]);
    assert_eq!(w["tokens"]["zz_tok"], "kept too");
    assert_eq!((w["auth_mode"].clone(), w["OPENAI_API_KEY"].clone()), (v["auth_mode"].clone(), Value::Null));
    assert_eq!(w["tokens"]["account_id"], old.account);
    assert_eq!(w["tokens"]["access_token"], issued["access_token"]);
    assert_eq!(w["tokens"]["id_token"], issued["id_token"]);
    // The rotated refresh token is in the file; the old one is spent.
    assert_eq!(w["tokens"]["refresh_token"], issued["refresh_token"]);
    assert_ne!(w["tokens"]["refresh_token"], old_rt.as_str());
    // `last_refresh`: RFC 3339 UTC, the wall clock (not the injected time).
    let lr = w["last_refresh"].as_str().unwrap();
    assert!(lr.ends_with('Z'), "{lr}");
    let stamped = SystemTime::from(OffsetDateTime::parse(lr, &Rfc3339).unwrap());
    let off = SystemTime::now().duration_since(stamped).unwrap_or_else(|e| e.duration());
    assert!(off < Duration::from_secs(60), "{lr}: {off:?} from the wall clock");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(dir.join("auth.json")).unwrap().permissions().mode() & 0o777, 0o640, "the original mode is kept");
    }
    // No temporary file stays beside it.
    let names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    let mut names = names;
    names.sort();
    assert_eq!(names, ["auth.json", codex::LOCK_FILE, codex::VENDOR_LOCK_FILE]);
}

#[test] // A6: a blocking refresh inside a runtime is an error, not a panic
fn refresh_inside_a_tokio_runtime_returns_an_error() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    let url = Url::parse(&tok.url()).unwrap();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let e = rt.block_on(async { codex::refresh(&dir, &url, now()) }).unwrap_err();
    assert_eq!(e.code(), "in_runtime");
    assert!(tok.got().is_empty());
}

#[test] // A§5.6 item 3 "atomically": a crash point between the temporary file and the rename leaves the old file whole
fn a_crash_between_the_temporary_file_and_the_rename_leaves_the_old_file_whole() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, old) = account(d.path(), "acct", 100, &tok);
    let before = std::fs::read(dir.join("auth.json")).unwrap();
    let e = codex::refresh_crash_before_rename(&dir, &Url::parse(&tok.url()).unwrap(), now()).unwrap_err();
    assert!(e.code().starts_with("write_failed"), "{}", e.code());
    assert_eq!(tok.got().len(), 1, "the crash came after the token endpoint answered");
    assert_eq!(std::fs::read(dir.join("auth.json")).unwrap(), before, "the old file is whole");
    assert_eq!(read_login(&dir).unwrap().access_token().expose(), old.token);
    // The temporary file of the crash does not stop a later write; the next refresh promotes the recovery file (D6):
    // the login that the first refresh issued, and no second call to the token endpoint.
    let l = codex::refresh(&dir, &Url::parse(&tok.url()).unwrap(), now()).unwrap();
    assert_eq!(l.access_token().expose(), issued_token(&tok, 0));
    assert_eq!(tok.got().len(), 1);
    assert_eq!(read_login(&dir).unwrap().access_token().expose(), issued_token(&tok, 0));
    assert!(!dir.join(codex::RECOVERY_FILE).exists());
}

#[test] // A§5.6 item 3: a write of `auth.json` that fails after a successful refresh never loses the new login
fn a_failed_write_after_a_refresh_keeps_the_new_login_in_the_recovery_file() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, old) = account(d.path(), "acct", 100, &tok);
    let old_rt = support::refresh_token_of(&dir);
    let before = std::fs::read(dir.join("auth.json")).unwrap();
    // The rename of the write-back fails (the crash point of the test before).
    let e = codex::refresh_crash_before_rename(&dir, &Url::parse(&tok.url()).unwrap(), now()).unwrap_err();
    assert_eq!(tok.got().len(), 1, "the old refresh token was spent at the token endpoint");
    let issued = &tok.issued()[0];
    let (new_at, new_rt) = (issued["access_token"].as_str().unwrap(), issued["refresh_token"].as_str().unwrap());
    // The new login is on disk beside `auth.json`, in the vendor's form, readable by the owner only.
    let rec = dir.join("auth.json.zygo-recovery");
    let v: Value = serde_json::from_slice(&std::fs::read(&rec).expect("the recovery file")).unwrap();
    assert_eq!((v["tokens"]["access_token"].as_str(), v["tokens"]["refresh_token"].as_str()), (Some(new_at), Some(new_rt)));
    let old_v: Value = serde_json::from_slice(&before).unwrap();
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&v), keys(&old_v), "the vendor's form");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&rec).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(std::fs::read(dir.join("auth.json")).unwrap(), before, "the old file is whole");
    // The code names the recovery file; the new access token serves the current request; no message holds a token.
    assert_eq!(e.code(), format!("write_failed_kept_in_{}", codex::RECOVERY_FILE));
    assert_eq!(codex::RECOVERY_FILE, "auth.json.zygo-recovery");
    assert_eq!(e.renewed().map(|l| l.access_token().expose()), Some(new_at));
    for m in [format!("{e}"), format!("{e:?}"), e.code().to_string()] {
        for t in [new_at, new_rt, old.token.as_str(), old_rt.as_str()] {
            assert!(!m.contains(t), "a message holds a token: {m}");
        }
    }
}

#[cfg(unix)]
#[test] // design §3.3: a refresh through a symbolic link at `auth.json` writes the link target and keeps the link
fn symlink_auth_json_is_written_through_and_stays_a_link() {
    use std::os::unix::fs::PermissionsExt;
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _old) = account(d.path(), "acct", 100, &tok);
    let store = d.path().join("store");
    std::fs::create_dir(&store).unwrap();
    let target = store.join("real-auth.json");
    std::fs::rename(dir.join("auth.json"), &target).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o640)).unwrap();
    std::os::unix::fs::symlink(&target, dir.join("auth.json")).unwrap();
    let l = codex::refresh(&dir, &Url::parse(&tok.url()).unwrap(), now()).unwrap();
    assert_eq!(l.access_token().expose(), issued_token(&tok, 0));
    assert!(std::fs::symlink_metadata(dir.join("auth.json")).unwrap().file_type().is_symlink(), "still a link");
    assert_eq!(std::fs::read_link(dir.join("auth.json")).unwrap(), target);
    let v: Value = serde_json::from_slice(&std::fs::read(&target).unwrap()).unwrap();
    assert_eq!(v["tokens"]["access_token"].as_str(), Some(issued_token(&tok, 0).as_str()), "the target holds the new token");
    assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o640, "the target keeps its mode");
    assert_eq!(read_login(&dir).unwrap().access_token().expose(), issued_token(&tok, 0));
    let names = |p: &Path| std::fs::read_dir(p).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
    let mut left = names(&store);
    left.sort();
    assert_eq!(left, ["auth.json.lock", "auth.lock", "real-auth.json"], "only the locks are left beside the target, no temporary file");
}

#[cfg(unix)]
#[test] // design §3.3: a crash before the rename of a linked `auth.json` leaves the link and the target whole
fn symlink_auth_json_crash_before_the_rename_leaves_link_and_target_whole() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _old) = account(d.path(), "acct", 100, &tok);
    let target = d.path().join("real-auth.json");
    std::fs::rename(dir.join("auth.json"), &target).unwrap();
    std::os::unix::fs::symlink(&target, dir.join("auth.json")).unwrap();
    let before = std::fs::read(&target).unwrap();
    let e = codex::refresh_crash_before_rename(&dir, &Url::parse(&tok.url()).unwrap(), now()).unwrap_err();
    assert!(e.code().starts_with("write_failed"), "{}", e.code());
    assert!(std::fs::symlink_metadata(dir.join("auth.json")).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read(&target).unwrap(), before);
}

#[cfg(unix)]
#[test] // two accounts whose `auth.json` links name one target share the locks beside the target; no lock is made beside a link
fn symlink_accounts_with_one_target_share_the_locks_of_the_target_folder() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (a, _) = account(d.path(), "a", 100, &tok);
    let (b, _) = account(d.path(), "b", 100, &tok);
    let store = d.path().join("store");
    std::fs::create_dir(&store).unwrap();
    let target = store.join("real-auth.json");
    std::fs::rename(a.join("auth.json"), &target).unwrap();
    std::fs::remove_file(b.join("auth.json")).unwrap();
    std::os::unix::fs::symlink(&target, a.join("auth.json")).unwrap();
    std::os::unix::fs::symlink(&target, b.join("auth.json")).unwrap();
    let url = Url::parse(&tok.url()).unwrap();
    for lock in [codex::VENDOR_LOCK_FILE, codex::LOCK_FILE] {
        let _held = hold(store.join(lock));
        for dir in [&a, &b] {
            let e = codex::refresh_with_lock_wait(dir, &url, now(), Duration::from_millis(200)).unwrap_err();
            assert_eq!(e.code(), "lock_failed", "{lock} held beside the target, account {dir:?}");
        }
    }
    assert!(tok.got().is_empty(), "no POST");
    for dir in [&a, &b] {
        for lock in [codex::VENDOR_LOCK_FILE, codex::LOCK_FILE] {
            assert!(!dir.join(lock).exists(), "{lock} made beside the link in {dir:?}");
        }
    }
}

#[test] // A§5.6 item 3: a failed refresh gives 503 zygo_auth_refresh_failed with the vendor's error code, no token, and an unchanged file
fn a_failed_refresh_is_503_auth_refresh_failed_with_the_vendor_code_no_token_and_an_unchanged_file() {
    let old = Login::expiring_in(100);
    let t = setup(&old);
    let dir = t.dir(None);
    let rt = support::refresh_token_of(&dir);
    let before = std::fs::read(dir.join("auth.json")).unwrap();
    let g = grant(&t);
    // Each vendor form of an error code: an OAuth `error` string, an `error.code` object.
    let cases = [
        (400, json!({"error": "invalid_grant", "error_description": format!("bad {rt}")}), "invalid_grant"),
        (401, json!({"error": {"code": "refresh_token_reused", "message": format!("used {rt}")}}), "refresh_token_reused"),
    ];
    for (status, body, code) in cases {
        t.tok.fail(status, body.to_string());
        let r = post(&t, &g, "code");
        let v: Value = serde_json::from_slice(&r.2).unwrap();
        assert_eq!((r.0, v["error"]["type"].as_str().unwrap()), (503, "zygo_auth_refresh_failed"), "{v}");
        let m = v["error"]["message"].as_str().unwrap();
        assert!(m.contains(code), "{m}");
        for secret in [old.token.as_str(), rt.as_str(), old.account.as_str()] {
            assert!(!has(&r.2, secret.as_bytes()) && r.1.values().all(|h| !has(h.as_bytes(), secret.as_bytes())), "{m}");
        }
        assert_eq!(std::fs::read(dir.join("auth.json")).unwrap(), before, "the file is unchanged");
        // The direct call: the vendor's code and status, no token in its text or debug form.
        let e = codex::refresh(&dir, &Url::parse(&format!("http://127.0.0.1:{}/oauth/token", t.tok.addr.port())).unwrap(), now()).unwrap_err();
        assert_eq!((e.code(), e.status()), (code, Some(status)));
        let text = format!("{e} {e:?}");
        assert!(!text.contains(&rt) && !text.contains(&old.token), "{text}");
        assert_eq!(std::fs::read(dir.join("auth.json")).unwrap(), before);
    }
    assert!(t.cx.got().is_empty(), "no request goes out without a renewed token");
}

#[test] // A§5.6 item 3, A§9 item 2: two accounts refresh independently, each with its own refresh token and file
fn two_accounts_refresh_independently() {
    let t = setup(&Login::expiring_in(100));
    let (code_dir, work_dir) = (t.dir(None), t.dir(Some("work")));
    let work = Login::expiring_in(50);
    support::write_auth(&work_dir, &work);
    t.tok.accept(&work_dir);
    let (rt_code, rt_work) = (support::refresh_token_of(&code_dir), support::refresh_token_of(&work_dir));
    // The lock of one account does not hold the other.
    let lock_file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(code_dir.join(codex::LOCK_FILE)).unwrap();
    let held = FileLock::lock(lock_file, Mode::Exclusive).unwrap();
    let g = grant(&t);
    assert_eq!(post(&t, &g, "work").0, 200);
    drop(held);
    assert_eq!(post(&t, &g, "code").0, 200);
    let calls = t.tok.got();
    assert_eq!(calls.len(), 2);
    assert_pa2_request(&calls[0], &rt_work);
    assert_pa2_request(&calls[1], &rt_code);
    let (new_work, new_code) = (issued_token(&t.tok, 0), issued_token(&t.tok, 1));
    assert_eq!(read_login(&work_dir).unwrap().access_token().expose(), new_work);
    assert_eq!(read_login(&code_dir).unwrap().access_token().expose(), new_code);
    let got = t.cx.got();
    assert_eq!(
        got.iter().map(|q| (q.header("authorization").to_string(), q.header("chatgpt-account-id").to_string())).collect::<Vec<_>>(),
        [
            (format!("Bearer {new_work}"), work.account.clone()),
            (format!("Bearer {new_code}"), support::auth_json(&code_dir)["tokens"]["account_id"].as_str().unwrap().to_string())
        ]
    );
    assert_eq!(support::refresh_token_of(&work_dir), t.tok.issued()[0]["refresh_token"].as_str().unwrap());
    assert_eq!(support::refresh_token_of(&code_dir), t.tok.issued()[1]["refresh_token"].as_str().unwrap());
}

// ---- Probes ----

#[test] // A lock file left by a dead process holds no lock (the OS frees a lock with its process)
fn a_lock_file_left_by_a_dead_process_does_not_stop_the_refresh() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    std::fs::write(dir.join(codex::LOCK_FILE), b"left").unwrap();
    let l = codex::refresh(&dir, &Url::parse(&tok.url()).unwrap(), now()).unwrap();
    assert_eq!(l.access_token().expose(), issued_token(&tok, 0));
}

#[test] // A malformed answer of the token endpoint is a refresh failure; the file stays unchanged
fn a_malformed_token_endpoint_answer_fails_and_leaves_the_file_unchanged() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    let before = std::fs::read(dir.join("auth.json")).unwrap();
    let url = Url::parse(&tok.url()).unwrap();
    for body in ["not json", "[]", r#"{"access_token":"not-a-jwt"}"#, r#"{"id_token":"x"}"#, r#"{"access_token":"a.e30.c"}"#] {
        tok.fail(200, body);
        let e = codex::refresh(&dir, &url, now()).unwrap_err();
        assert_eq!((e.code(), e.status()), ("bad_answer", Some(200)), "{body}");
        assert_eq!(std::fs::read(dir.join("auth.json")).unwrap(), before, "{body}");
    }
    // An error answer with no code it can read: the status only.
    tok.fail(500, "oops");
    let e = codex::refresh(&dir, &url, now()).unwrap_err();
    assert_eq!((e.code(), e.status()), ("unknown", Some(500)));
    // A missing login is a failure too.
    let e = codex::refresh(&d.path().join("none"), &url, now()).unwrap_err();
    assert_eq!((e.code(), e.status()), ("no_login", None));
}

// ---- Locks and the recovery file (D5, D6; A§5.6 "Refresh"; PA7) ----

/// Writes `<dir>/RECOVERY_FILE` as the login `l` in the vendor's form.
fn put_recovery(dir: &Path, l: &Login) {
    let scratch = TempDir::new().unwrap();
    let p = support::write_auth(scratch.path(), l);
    std::fs::copy(p, dir.join(codex::RECOVERY_FILE)).unwrap();
}

fn hold(path: PathBuf) -> FileLock {
    let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).unwrap();
    FileLock::lock(f, Mode::Exclusive).unwrap()
}

#[test] // D5: LOCK_WAIT is above the refresh POST's worst case (30 s connect + 60 s read) by 10 s
fn the_lock_wait_is_the_post_timeouts_plus_a_margin() {
    assert_eq!(codex::LOCK_WAIT, Duration::from_secs(100));
}

#[test] // D5: auth.lock held by another holder: lock_failed after the bounded wait, no POST
fn a_held_auth_lock_ends_in_lock_failed_after_the_bounded_wait_and_makes_no_post() {
    assert_eq!(codex::VENDOR_LOCK_FILE, "auth.lock");
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    let _held = hold(dir.join(codex::VENDOR_LOCK_FILE));
    let wait = Duration::from_millis(600);
    let start = std::time::Instant::now();
    let e = codex::refresh_with_lock_wait(&dir, &Url::parse(&tok.url()).unwrap(), now(), wait).unwrap_err();
    let waited = start.elapsed();
    assert_eq!((e.code(), e.status()), ("lock_failed", None));
    assert!(waited >= wait && waited < wait + Duration::from_secs(3), "{waited:?}");
    assert!(tok.got().is_empty(), "no POST");
}

#[test] // D5: a waiter behind a lock released within the bound succeeds
fn a_waiter_behind_a_lock_released_within_the_bound_succeeds() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    let held = hold(dir.join(codex::VENDOR_LOCK_FILE));
    let (dir2, url, at) = (dir.clone(), Url::parse(&tok.url()).unwrap(), now());
    let waiter = std::thread::spawn(move || codex::refresh_with_lock_wait(&dir2, &url, at, Duration::from_secs(5)));
    std::thread::sleep(Duration::from_millis(300));
    drop(held);
    let l = waiter.join().unwrap().unwrap();
    assert_eq!(l.access_token().expose(), issued_token(&tok, 0));
    assert_eq!(tok.got().len(), 1);
}

#[test] // D5: auth.json.lock held by another holder: lock_failed too
fn a_held_auth_json_lock_ends_in_lock_failed_and_makes_no_post() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    let _held = hold(dir.join(codex::LOCK_FILE));
    let e = codex::refresh_with_lock_wait(&dir, &Url::parse(&tok.url()).unwrap(), now(), Duration::from_millis(300)).unwrap_err();
    assert_eq!(e.code(), "lock_failed");
    assert!(tok.got().is_empty());
}

#[cfg(unix)]
#[test] // D5: a missing auth.lock is created with mode 0600
fn a_missing_auth_lock_is_created_with_mode_0600() {
    use std::os::unix::fs::PermissionsExt;
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    assert!(!dir.join(codex::VENDOR_LOCK_FILE).exists());
    codex::refresh(&dir, &Url::parse(&tok.url()).unwrap(), now()).unwrap();
    let m = std::fs::metadata(dir.join(codex::VENDOR_LOCK_FILE)).unwrap().permissions().mode();
    assert_eq!(m & 0o777, 0o600);
}

#[test] // D6: a newer recovery file is promoted and removed; its token is not due: no POST
fn a_newer_recovery_file_is_promoted_and_removed_and_a_token_not_due_makes_no_post() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    let newer = Login::expiring_in(864_000);
    put_recovery(&dir, &newer);
    let rec_rt = support::auth_json(&dir)["tokens"]["refresh_token"].clone();
    let rec: Value = serde_json::from_slice(&std::fs::read(dir.join(codex::RECOVERY_FILE)).unwrap()).unwrap();
    let l = codex::refresh(&dir, &Url::parse(&tok.url()).unwrap(), now()).unwrap();
    assert_eq!(l.access_token().expose(), newer.token);
    assert!(tok.got().is_empty(), "no POST");
    assert!(!dir.join(codex::RECOVERY_FILE).exists());
    assert_eq!(support::auth_json(&dir)["tokens"]["access_token"], newer.token);
    assert_eq!(support::auth_json(&dir)["tokens"]["refresh_token"], rec["tokens"]["refresh_token"]);
    assert_ne!(support::auth_json(&dir)["tokens"]["refresh_token"], rec_rt);
}

#[test] // D6: an older or unparsable recovery file is removed; auth.json stays
fn an_older_or_unparsable_recovery_file_is_removed_and_auth_json_stays() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, keep) = account(d.path(), "acct", 864_000, &tok);
    let url = Url::parse(&tok.url()).unwrap();
    put_recovery(&dir, &Login::expiring_in(100));
    assert_eq!(codex::refresh(&dir, &url, now()).unwrap().access_token().expose(), keep.token);
    assert!(!dir.join(codex::RECOVERY_FILE).exists());
    for junk in [&b"not json"[..], b"{}", br#"{"tokens":{"access_token":"x"}}"#, b""] {
        std::fs::write(dir.join(codex::RECOVERY_FILE), junk).unwrap();
        assert_eq!(codex::refresh(&dir, &url, now()).unwrap().access_token().expose(), keep.token);
        assert!(!dir.join(codex::RECOVERY_FILE).exists(), "{junk:?}");
    }
    assert_eq!(support::auth_json(&dir)["tokens"]["access_token"], keep.token);
    assert!(tok.got().is_empty());
}

#[test] // D6: a good refresh leaves no stale recovery file
fn a_good_refresh_removes_a_stale_recovery_file() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    put_recovery(&dir, &Login::expiring_in(50));
    let l = codex::refresh(&dir, &Url::parse(&tok.url()).unwrap(), now()).unwrap();
    assert_eq!(l.access_token().expose(), issued_token(&tok, 0));
    assert!(!dir.join(codex::RECOVERY_FILE).exists());
}

#[test] // D6: `current` with a recovery file present takes the locked path, also when the token is not due
fn a_request_with_a_recovery_file_present_takes_the_locked_path() {
    let t = setup(&Login::expiring_in(400));
    let dir = t.dir(None);
    let newer = Login::expiring_in(864_000);
    put_recovery(&dir, &newer);
    let g = grant(&t);
    assert_eq!(post(&t, &g, "code").0, 200);
    assert!(t.tok.got().is_empty());
    assert_eq!(t.cx.got()[0].header("authorization"), format!("Bearer {}", newer.token));
    assert!(!dir.join(codex::RECOVERY_FILE).exists());
    assert!(dir.join(codex::VENDOR_LOCK_FILE).exists(), "the locked path ran");
}

#[test] // D6 (review 1): a write-back that fails again under the lock never POSTs the spent token; the recovery login serves
fn a_recovery_file_whose_write_back_fails_serves_its_login_and_makes_no_post_of_the_spent_token() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    let newer = Login::expiring_in(864_000);
    put_recovery(&dir, &newer);
    let rec = std::fs::read(dir.join(codex::RECOVERY_FILE)).unwrap();
    // The temporary file of the write-back cannot be made: a folder stands in its place.
    std::fs::create_dir(dir.join(".auth.json.zygo-tmp")).unwrap();
    let l = codex::refresh(&dir, &Url::parse(&tok.url()).unwrap(), now()).unwrap();
    assert_eq!(l.access_token().expose(), newer.token, "the recovered login serves");
    assert!(tok.got().is_empty(), "the spent refresh token is not posted");
    assert_eq!(std::fs::read(dir.join(codex::RECOVERY_FILE)).unwrap(), rec, "the recovery file stays");
}

#[test] // D6 (review 2): a login that is not due needs no endpoint, with or without a recovery file
fn a_login_not_due_is_returned_without_an_endpoint_and_only_a_due_login_is_refused() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, keep) = account(d.path(), "acct", 864_000, &tok);
    assert_eq!(codex::current_without_endpoint(&dir, now()).unwrap().unwrap().access_token().expose(), keep.token);
    let newer = Login::expiring_in(1_728_000);
    put_recovery(&dir, &newer);
    let l = codex::current_without_endpoint(&dir, now()).unwrap().unwrap();
    assert_eq!(l.access_token().expose(), newer.token);
    assert!(!dir.join(codex::RECOVERY_FILE).exists());
    let (dir2, _) = account(d.path(), "due", 100, &tok);
    assert_eq!(codex::current_without_endpoint(&dir2, now()).unwrap_err().code(), "endpoint_refused");
}

#[cfg(unix)]
#[test] // D6 (review HB-1): a recovery file that cannot be read is not removed: it may hold the only valid refresh token
fn an_unreadable_recovery_file_is_not_removed() {
    use std::os::unix::fs::PermissionsExt;
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 100, &tok);
    put_recovery(&dir, &Login::expiring_in(864_000));
    let rec = dir.join(codex::RECOVERY_FILE);
    std::fs::set_permissions(&rec, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&rec).is_ok() {
        return; // root reads any file: the case cannot be made
    }
    let r = codex::refresh(&dir, &Url::parse(&tok.url()).unwrap(), now());
    assert!(rec.exists(), "the recovery file stays");
    assert!(r.is_err(), "no renewal runs with the spent token");
    assert!(tok.got().is_empty(), "no POST");
}

#[test] // D6 (review HB-2): a request with no login in auth.json and a valid recovery file promotes the recovery file
fn a_request_with_no_login_in_auth_json_promotes_the_recovery_file() {
    let d = TempDir::new().unwrap();
    let tok = TokenEndpoint::start();
    let (dir, _) = account(d.path(), "acct", 864_000, &tok);
    let newer = Login::expiring_in(1_728_000);
    put_recovery(&dir, &newer);
    std::fs::write(dir.join("auth.json"), b"not json").unwrap();
    let l = codex::current_without_endpoint(&dir, now()).unwrap().expect("the recovery login");
    assert_eq!(l.access_token().expose(), newer.token);
    assert!(!dir.join(codex::RECOVERY_FILE).exists());
    assert_eq!(support::auth_json(&dir)["tokens"]["access_token"], newer.token);
}
