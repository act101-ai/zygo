//! MS-8: the public check (mail sync design S§8.2, S§13 limit 7, S§18, S§19 #6). No test depends on wall-clock time.

mod common;
#[allow(unused_imports)]
use common::TempDir;
use zygo_mail::sync::env::Verdict;
use zygo_mail::sync::public::*;
use zygo_mail::sync::sys::Whole;

fn fail(err: &str) -> Whole {
    Whole { ok: false, out: vec![], err: err.as_bytes().to_vec() }
}

#[test]
fn map_url_table() {
    use Mapped::*;
    let h = |s: &str| Https(s.to_string());
    for (url, want) in [
        ("https://u:p@h/p", h("https://h/p")),
        ("https://h/p", h("https://h/p")),
        ("HTTPS://h/p", h("https://h/p")),
        ("https://h:8443/p", h("https://h:8443/p")),
        ("ssh://user@h:22/p", h("https://h/p")),
        ("ssh://h/p", h("https://h/p")),
        ("user@h:p", h("https://h/p")),
        ("h:p", h("https://h/p")),
        ("git@h:/srv/p.git", h("https://h/srv/p.git")),
        ("/srv/r.git", Local),
        ("./r", Local),
        ("../r", Local),
        ("r", Local),
        ("./a:b", Local),
        ("C:/r", Local),
        ("file:///srv/r.git", Local),
        ("http://h/p", Unknown),
        ("git://h/p", Unknown),
        ("ext::sh -c x", Unknown),
        ("https:///p", Unknown),
    ] {
        assert_eq!(map_url(url), want, "{url}");
    }
}

#[test]
fn classify_exit_0_is_public() {
    assert_eq!(classify(&Whole { ok: true, out: b"abc\trefs/heads/main\n".to_vec(), err: vec![] }), Verdict::Public);
}

#[test]
fn classify_other_failure_is_unknown_with_a_scrubbed_reason() {
    assert_eq!(
        classify(&fail("\nfatal: unable to access 'https://u:secret@h/p/': Could not resolve host: h\n")),
        Verdict::Unknown("git ls-remote failed: fatal: unable to access 'https://h/p/': Could not resolve host: h".into())
    );
    assert_eq!(classify(&fail("")), Verdict::Unknown("git ls-remote failed".into()));
    assert!(matches!(classify(&fail("fatal: unable to access 'https://h/p/': SSL certificate problem")), Verdict::Unknown(_)));
    assert!(matches!(classify(&fail("The requested URL returned error: 403")), Verdict::Unknown(_)));
}

#[test]
fn private_text_is_this_list() {
    assert_eq!(
        PRIVATE_TEXT,
        &[
            "could not read Username",
            "could not read Password",
            "Authentication failed",
            "Repository not found",
            "' not found",
            "returned error: 401",
            "returned error: 404",
            "HTTP Basic: Access denied",
            "could not be found or you don't have permission"
        ]
    );
}

/// `line` as git prints it, upper-cased and lower-cased, is `Private`.
fn assert_private(line: &str) {
    for l in [line.to_string(), line.to_uppercase(), line.to_lowercase()] {
        assert_eq!(classify(&fail(&l)), Verdict::Private, "{l}");
    }
}

#[test]
fn private_could_not_read_username() {
    assert_private("fatal: could not read Username for 'https://h': terminal prompts disabled");
}

#[test]
fn private_could_not_read_password() {
    assert_private("fatal: could not read Password for 'https://u@h': terminal prompts disabled");
}

#[test]
fn private_authentication_failed() {
    assert_private("fatal: Authentication failed for 'https://h/p/'");
}

#[test]
fn private_repository_not_found() {
    assert_private("remote: Repository not found.");
}

#[test]
fn private_quoted_not_found() {
    assert_private("fatal: repository 'https://h/p/' not found");
}

#[test]
fn private_error_401() {
    assert_private("fatal: unable to access 'https://h/p/': The requested URL returned error: 401");
}

#[test]
fn private_error_404() {
    assert_private("fatal: unable to access 'https://h/p/': The requested URL returned error: 404");
}

#[test]
fn private_http_basic_access_denied() {
    assert_private("remote: HTTP Basic: Access denied. If a password was provided for Git authentication, it was incorrect");
}

#[test]
fn private_gitlab_not_found_or_no_permission() {
    assert_private("remote: The project you were looking for could not be found or you don't have permission to view it.");
}

/// Review round 1, F5: a control byte in git's stderr reaches the reason escaped (`zygo_core::esc`).
#[test]
fn classify_reason_escapes_control_bytes() {
    assert_eq!(classify(&fail("fatal: \x1b[31mboom\x07")), Verdict::Unknown("git ls-remote failed: fatal: \\u{1b}[31mboom\\u{07}".into()));
}

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

#[test]
fn probe_command_is_anonymous() {
    // PH-22: the probe runs through `git-ext`, whose `set_env` sets only `GIT_*` and `HOME` and removes no variable:
    // an empty `GIT_ASKPASS` turns off every ask-pass of git (with `SSH_ASKPASS`, which git then does not read), so
    // the assertions that `GIT_ASKPASS` and `SSH_ASKPASS` are removed became an empty `GIT_ASKPASS` and no
    // `SSH_ASKPASS` entry. The folder of the run (the empty home) is given by `LsRemote::probe_until`, not here.
    common::install();
    let home = TempDir::new();
    let (args, env) = probe_command("https://h/p", home.path());
    let tail = ["-c", "credential.helper=", "-c", "core.askPass=", "ls-remote", "--heads", "https://h/p"];
    assert!(args.ends_with(&tail.map(String::from)), "{args:?}");
    for kv in ["gc.auto=0", "maintenance.auto=false", "fetch.writeCommitGraph=false"] {
        assert!(args.iter().any(|a| a == kv), "{kv}");
    }
    let envs: std::collections::BTreeMap<&str, &str> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let e = |k: &str| envs.get(k).copied();
    assert_eq!(e("GIT_CONFIG_GLOBAL"), Some(NULL));
    assert_eq!(e("GIT_CONFIG_SYSTEM"), Some(NULL));
    assert_eq!(e("GIT_CONFIG_NOSYSTEM"), Some("1"));
    assert_eq!(e("HOME"), Some(home.path().to_str().unwrap()));
    assert_eq!(e("GIT_TERMINAL_PROMPT"), Some("0"));
    assert_eq!(e("GIT_ASKPASS"), Some(""));
    assert_eq!(e("SSH_ASKPASS"), None);
    for k in ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy", "NO_PROXY", "no_proxy"] {
        assert_eq!(e(k), None, "{k} stays as the environment has it");
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::fs;

    fn far() -> std::time::Instant {
        std::time::Instant::now() + std::time::Duration::from_secs(3600)
    }

    /// Runs `git <args>` in `dir` and asserts it succeeds.
    fn git(dir: &std::path::Path, args: &[&str]) {
        common::host(); // the host calls of the code under test (PH-22)
        let mut c = std::process::Command::new("git");
        c.current_dir(dir).args(args);
        // the variables `zygo_plugins::sync::git_command` removes, so a git run that hosts this test does not leak in
        for k in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_COMMON_DIR",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_CONFIG",
            "GIT_CONFIG_GLOBAL",
            "GIT_CONFIG_SYSTEM",
            "GIT_CONFIG_NOSYSTEM",
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_PARAMETERS",
        ] {
            c.env_remove(k);
        }
        for (k, _) in std::env::vars_os() {
            if k.to_str().is_some_and(|k| k.to_ascii_uppercase().starts_with("GIT_CONFIG")) {
                c.env_remove(k);
            }
        }
        let s = c.status().unwrap();
        assert!(s.success(), "git {args:?}");
    }

    #[test]
    fn ls_remote_closed_port_is_unknown() {
        let (_h, t) = (common::install(), TempDir::new());
        assert!(matches!(LsRemote { home_root: t.path().to_path_buf() }.probe("https://127.0.0.1:1/p"), Verdict::Unknown(_)));
    }

    /// Review round 1, F2: the verdict of `LsRemote` is `classify` of a real git run (git refuses `http`, so no
    /// connection is made; a 401 needs TLS, which this crate's tests do not have).
    #[test]
    fn ls_remote_reason_comes_from_git_stderr() {
        let (_h, t) = (common::install(), TempDir::new());
        assert_eq!(
            LsRemote { home_root: t.path().to_path_buf() }.probe("http://127.0.0.1:1/r"),
            Verdict::Unknown("git ls-remote failed: fatal: transport 'http' not allowed".into())
        );
    }

    /// PH-22: the probe runs in the empty home that `probe_command` gives to git as `HOME` (the removed
    /// `probe_command_is_anonymous` asserted the run folder; `probe_command` does not make it, `LsRemote::probe_until`
    /// does): a new folder under `home_root`, empty at the run, gone after it.
    #[test]
    fn probe_runs_in_the_empty_home() {
        let (h, t) = (common::install(), TempDir::new());
        let v = LsRemote { home_root: t.path().to_path_buf() }.probe_until("http://127.0.0.1:1/r", far());
        assert!(matches!(v, Verdict::Unknown(_)), "{v:?}");
        let runs = h.git_runs.borrow();
        assert_eq!(runs.len(), 1, "{runs:?}");
        let dir = runs[0].dir.clone().expect("the probe has a run folder");
        assert_eq!(dir.parent(), Some(t.path()), "the empty home is a new folder of the home root");
        assert_eq!(runs[0].home.as_deref(), dir.to_str(), "HOME is the run folder");
        assert_eq!(runs[0].entries, Some(0), "the run folder is empty when git starts");
        assert!(!dir.exists(), "the empty home is removed after the probe");
    }

    /// Review round 1, F9: a remote name that starts with `-` is a name, never an option.
    #[test]
    fn remote_urls_reads_no_option_from_the_name() {
        let t = TempDir::new();
        let d = t.path();
        git(d, &["init", "-q"]);
        git(d, &["config", "remote.--push.url", "https://h/p"]);
        assert_eq!(remote_urls(d, "--push", far()), Ok(vec!["https://h/p".to_string()]));
    }

    #[test]
    fn remote_urls_gives_fetch_then_push() {
        let t = TempDir::new();
        let d = t.path();
        git(d, &["init", "-q"]);
        git(d, &["remote", "add", "origin", "https://u:p@h/p"]);
        git(d, &["remote", "set-url", "--push", "origin", "ssh://git@h/p"]);
        assert_eq!(remote_urls(d, "origin", far()), Ok(vec!["https://u:p@h/p".to_string(), "ssh://git@h/p".to_string()]));
    }

    /// FX-40 (S-F1), S§8.2 step 1: `git push` sends to every push URL, so the check reads each one.
    #[test]
    fn remote_urls_gives_every_push_url() {
        let t = TempDir::new();
        let d = t.path();
        git(d, &["init", "-q"]);
        git(d, &["remote", "add", "origin", "https://h/p"]);
        git(d, &["remote", "set-url", "--add", "--push", "origin", "ssh://git@h/a"]);
        git(d, &["remote", "set-url", "--add", "--push", "origin", "https://m/b"]);
        assert_eq!(remote_urls(d, "origin", far()), Ok(vec!["https://h/p".to_string(), "ssh://git@h/a".to_string(), "https://m/b".to_string()]));
    }

    /// FX-40, S§8.2 step 1: a push URL equal to the fetch URL is given once.
    #[test]
    fn remote_urls_gives_each_url_once() {
        let t = TempDir::new();
        let d = t.path();
        git(d, &["init", "-q"]);
        git(d, &["remote", "add", "origin", "https://h/p"]);
        git(d, &["remote", "set-url", "--add", "--push", "origin", "https://h/p"]);
        git(d, &["remote", "set-url", "--add", "--push", "origin", "https://m/b"]);
        assert_eq!(remote_urls(d, "origin", far()), Ok(vec!["https://h/p".to_string(), "https://m/b".to_string()]));
    }

    #[test]
    fn remote_urls_gives_one_url_when_push_is_fetch() {
        let t = TempDir::new();
        let d = t.path();
        git(d, &["init", "-q"]);
        git(d, &["remote", "add", "origin", "https://h/p"]);
        assert_eq!(remote_urls(d, "origin", far()), Ok(vec!["https://h/p".to_string()]));
    }

    #[test]
    fn remote_urls_missing_remote_fails() {
        let t = TempDir::new();
        let d = t.path();
        git(d, &["init", "-q"]);
        assert_eq!(remote_urls(d, "nope", far()), Err(zygo_mail::sync::sys::RunError::Failed));
    }

    use sha2::{Digest, Sha256};
    use std::sync::Mutex;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use zygo_mail::sync::core::Paths;
    use zygo_mail::sync::env::{Clock, Probe};
    use zygo_mail::sync::state::{load, save, State, SyncPaths};

    struct At(SystemTime);
    impl Clock for At {
        fn now(&self) -> SystemTime {
            self.0
        }
    }
    /// Minutes after T0 (negative: before).
    fn at(min: i64) -> At {
        let t0 = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        At(if min >= 0 { t0 + Duration::from_secs(min as u64 * 60) } else { t0 - Duration::from_secs((-min) as u64 * 60) })
    }
    /// Answers `Private` unless `by` names the URL; records each URL it is asked.
    struct Fake {
        by: Vec<(&'static str, Verdict)>,
        seen: Mutex<Vec<String>>,
    }
    impl Probe for Fake {
        fn probe(&self, u: &str) -> Verdict {
            self.seen.lock().unwrap().push(u.to_string());
            self.by.iter().find(|(k, _)| *k == u).map_or(Verdict::Private, |(_, v)| v.clone())
        }
    }
    fn fake(by: &[(&'static str, Verdict)]) -> Fake {
        Fake { by: by.to_vec(), seen: Mutex::new(vec![]) }
    }
    fn seen(f: &Fake) -> Vec<String> {
        f.seen.lock().unwrap().clone()
    }
    fn urls(u: &[&str]) -> Vec<String> {
        u.iter().map(|s| s.to_string()).collect()
    }
    fn sha(s: &str) -> String {
        hex::encode(Sha256::digest(s.as_bytes()))
    }
    fn setup() -> (TempDir, SyncPaths) {
        let t = TempDir::new();
        let p = t.path();
        let paths = Paths { workspaces: p.join("data/workspaces"), cache: p.join("cache/workspaces") };
        let sp = SyncPaths::new(&paths, "0123456789abcdef").unwrap();
        std::fs::create_dir_all(sp.mail.parent().unwrap()).unwrap(); // the workspace exists (MS-21 review R2-1)
        (t, sp)
    }

    /// FX-40 review F4, S§8.3 step 4: each probe ends at 10 s or at the pass deadline, whichever is first.
    #[test]
    fn probe_deadline_is_10_s_or_the_pass_deadline() {
        let now = std::time::Instant::now();
        assert_eq!(probe_deadline(now, now + Duration::from_secs(120)), now + Duration::from_secs(10));
        assert_eq!(probe_deadline(now, now + Duration::from_secs(3)), now + Duration::from_secs(3));
        assert_eq!(probe_deadline(now, now), now);
    }

    /// FX-40 review F4, S§8.3 step 4: past the pass deadline no URL is probed; the verdict is `unknown` and is not
    /// cached, so the next check probes.
    #[test]
    fn check_past_the_deadline_probes_nothing_and_caches_nothing() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        let past = std::time::Instant::now();
        assert_eq!(check(&sp, &urls(&["https://h/p", "https://m/q"]), &f, &at(0), past), Verdict::Unknown("the pass deadline passed".into()));
        assert!(seen(&f).is_empty());
        assert_eq!(check(&sp, &urls(&["https://h/p", "https://m/q"]), &f, &at(1), far()), Verdict::Private);
        assert_eq!(seen(&f), urls(&["https://h/p", "https://m/q"]));
    }

    /// FX-40 review F4: the probe gets the deadline of the check.
    #[test]
    fn check_gives_each_probe_the_deadline() {
        struct Until(Mutex<Vec<std::time::Instant>>);
        impl Probe for Until {
            fn probe(&self, _: &str) -> Verdict {
                panic!("check calls probe_until")
            }
            fn probe_until(&self, _: &str, deadline: std::time::Instant) -> Verdict {
                self.0.lock().unwrap().push(deadline);
                Verdict::Private
            }
        }
        let (_t, sp) = setup();
        let p = Until(Mutex::new(vec![]));
        let d = far();
        assert_eq!(check(&sp, &urls(&["https://h/p", "https://m/q"]), &p, &at(0), d), Verdict::Private);
        assert_eq!(*p.0.lock().unwrap(), vec![d, d]);
    }

    #[test]
    fn check_uses_the_cache_at_59_minutes() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &f, &at(0), far()), Verdict::Private);
        assert_eq!(seen(&f).len(), 1);
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &f, &at(59), far()), Verdict::Private);
        assert_eq!(seen(&f).len(), 1);
    }

    #[test]
    fn check_probes_again_at_61_minutes() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        check(&sp, &urls(&["https://h/p"]), &f, &at(0), far());
        check(&sp, &urls(&["https://h/p"]), &f, &at(61), far());
        assert_eq!(seen(&f).len(), 2);
    }

    #[test]
    fn check_probes_again_after_a_url_change() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        check(&sp, &urls(&["https://h/p"]), &f, &at(0), far());
        check(&sp, &urls(&["https://h/q"]), &f, &at(1), far());
        assert_eq!(seen(&f), urls(&["https://h/p", "https://h/q"]));
    }

    #[test]
    fn check_probes_again_when_the_clock_is_before_the_cache() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        check(&sp, &urls(&["https://h/p"]), &f, &at(0), far());
        check(&sp, &urls(&["https://h/p"]), &f, &at(-1), far());
        assert_eq!(seen(&f).len(), 2);
    }

    #[test]
    fn cache_holds_sha256_hex_only() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        check(&sp, &urls(&["https://u:secret@h/p", "ssh://git@h:22/p"]), &f, &at(0), far());
        let text = fs::read_to_string(&sp.state).unwrap();
        for bad in ["secret", "h/p", "https", "ssh"] {
            assert!(!text.contains(bad), "{bad} in {text}");
        }
        let p = load(&sp).unwrap().public.unwrap();
        assert_eq!(p.url_sha256, {
            let mut v = vec![sha("https://h/p"), sha("ssh://h:22/p")];
            v.sort();
            v
        });
        assert_eq!(p.verdict, "private");
        assert_eq!(p.at, 1_800_000_000);
    }

    #[test]
    fn check_probes_each_distinct_mapped_url_once() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        check(&sp, &urls(&["https://u@h/p", "ssh://git@h:22/p", "git@h:p"]), &f, &at(0), far());
        assert_eq!(seen(&f), urls(&["https://h/p"]));
    }

    #[test]
    fn public_for_any_url_wins() {
        let (_t, sp) = setup();
        let f = fake(&[("https://h/b", Verdict::Public)]);
        assert_eq!(check(&sp, &urls(&["https://h/a", "https://h/b"]), &f, &at(0), far()), Verdict::Public);
    }

    #[test]
    fn local_and_unknown_need_no_probe() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        assert_eq!(check(&sp, &urls(&["/srv/r.git", "file:///srv/r.git"]), &f, &at(0), far()), Verdict::Local);
        assert_eq!(check(&sp, &urls(&["git://h/p"]), &f, &at(0), far()), Verdict::Unknown("the remote URL has no https form".into()));
        assert_eq!(check(&sp, &[], &f, &at(0), far()), Verdict::Unknown("the remote has no URL".into()));
        assert!(seen(&f).is_empty());
    }

    #[test]
    fn cached_unknown_keeps_unknown() {
        let (_t, sp) = setup();
        let f = fake(&[("https://h/p", Verdict::Unknown("x".into()))]);
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &f, &at(0), far()), Verdict::Unknown("x".into()));
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &f, &at(30), far()), Verdict::Unknown("the last check, under 1 h ago, could not tell".into()));
        assert_eq!(seen(&f).len(), 1);
    }

    /// Review round 1, F1: each verdict is saved by its name and comes back from the cache within 1 h, though the
    /// probe would now answer otherwise.
    fn cached(first: Verdict, name: &str, again: Verdict) {
        let (_t, sp) = setup();
        let f = fake(&[("https://h/p", first.clone())]);
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &f, &at(0), far()), first);
        assert_eq!(load(&sp).unwrap().public.unwrap().verdict, name);
        let g = fake(&[("https://h/p", Verdict::Public)]);
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &g, &at(59), far()), again);
        assert!(seen(&g).is_empty());
    }

    #[test]
    fn cached_public_comes_back() {
        let (_t, sp) = setup();
        let f = fake(&[("https://h/p", Verdict::Public)]);
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &f, &at(0), far()), Verdict::Public);
        assert_eq!(load(&sp).unwrap().public.unwrap().verdict, "public");
        let g = fake(&[]); // would answer Private
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &g, &at(59), far()), Verdict::Public);
        assert!(seen(&g).is_empty());
    }

    #[test]
    fn cached_private_comes_back() {
        cached(Verdict::Private, "private", Verdict::Private);
    }

    #[test]
    fn cached_unknown_comes_back() {
        cached(Verdict::Unknown("x".into()), "unknown", Verdict::Unknown("the last check, under 1 h ago, could not tell".into()));
    }

    /// A local URL needs no probe, so the cached `local` is shown with a cache entry for an `https` URL: the probe
    /// would answer `Private`.
    #[test]
    fn cached_local_comes_back() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        assert_eq!(check(&sp, &urls(&["/srv/r.git"]), &f, &at(0), far()), Verdict::Local);
        assert_eq!(load(&sp).unwrap().public.unwrap().verdict, "local");
        let mut s = load(&sp).unwrap();
        s.public = Some(zygo_mail::sync::state::PublicCache { url_sha256: vec![sha("https://h/p")], verdict: "local".into(), at: 1_800_000_000 });
        save(&sp, &s).unwrap();
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &f, &at(59), far()), Verdict::Local);
        assert!(seen(&f).is_empty());
    }

    #[test]
    fn unreadable_state_runs_the_probe_and_writes_nothing() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        fs::create_dir_all(&sp.sync).unwrap();
        fs::write(&sp.state, b"not json").unwrap();
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &f, &at(0), far()), Verdict::Private);
        assert_eq!(seen(&f).len(), 1);
        assert_eq!(fs::read(&sp.state).unwrap(), b"not json");
    }

    /// MS-26: a fresh cache that matches the URL, in a file with one value `check_state` refuses, is not used: `load`
    /// refuses the file, so the probe runs and nothing is written (S§8.3).
    #[test]
    fn bad_value_beside_a_fresh_cache_runs_the_probe_and_writes_nothing() {
        let (_t, sp) = setup();
        let f = fake(&[]); // answers Private
        let mut s = State {
            public: Some(zygo_mail::sync::state::PublicCache { url_sha256: vec![sha("https://h/p")], verdict: "public".into(), at: 1_800_000_000 }),
            ..Default::default()
        };
        save(&sp, &s).unwrap();
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &f, &at(1), far()), Verdict::Public, "the valid cache is used");
        assert!(seen(&f).is_empty());
        s.pushed.insert("ack/A.json".into(), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391".into());
        let bytes = serde_json::to_vec_pretty(&s).unwrap();
        fs::write(&sp.state, &bytes).unwrap();
        assert_eq!(check(&sp, &urls(&["https://h/p"]), &f, &at(1), far()), Verdict::Private);
        assert_eq!(seen(&f), urls(&["https://h/p"]));
        assert_eq!(fs::read(&sp.state).unwrap(), bytes);
    }

    #[test]
    fn check_keeps_the_other_state_fields() {
        let (_t, sp) = setup();
        let f = fake(&[]);
        let blob = "0123456789abcdef0123456789abcdef01234567".to_string();
        let own = || [("registry/host1.json".to_string(), blob.clone())].into_iter().collect::<std::collections::BTreeMap<_, _>>();
        save(&sp, &State { last_ok: Some(5), ci_note_shown: true, pushed: own(), pending: own(), ..Default::default() }).unwrap();
        check(&sp, &urls(&["https://h/p"]), &f, &at(0), far());
        let s = load(&sp).unwrap();
        assert_eq!(s.last_ok, Some(5));
        assert!(s.ci_note_shown);
        assert_eq!(s.pushed, own());
        assert_eq!(s.pending, own());
        assert!(s.public.is_some());
    }
}
