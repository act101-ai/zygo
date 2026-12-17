//! N12: the binary's panic hook (C3). The panic path is the `test-hooks` trigger: `ZYGO_TEST_PANIC` (set on the child
//! only) makes the binary panic right after the hook is installed, with the payload a stdout write failure would carry.
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Output, Stdio};

mod common;

/// A write end whose read end is already closed.
fn broken() -> Stdio {
    let (r, w) = std::io::pipe().unwrap();
    drop(r);
    w.into()
}

fn trigger(stderr: Stdio) -> Output {
    let h = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    common::scratch_home(&mut cmd, h.path());
    cmd.arg("status").env("ZYGO_TEST_PANIC", "1").stdin(Stdio::null()).stdout(Stdio::null()).stderr(stderr).output().unwrap()
}

#[test] // C3: the installed hook prints a location, never the payload
fn binary_panic_hook_prints_location_only() {
    let o = trigger(Stdio::piped());
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(101), "{err}");
    assert!(err.starts_with("zygo: internal error at "), "{err}");
    assert_eq!(err.lines().count(), 1, "{err}");
    for payload in ["failed printing", "Broken pipe", "panicked"] {
        assert!(!err.contains(payload), "{err}");
    }
}

#[test] // the hook's own write to a broken stderr must not panic again (a panic in the hook aborts the process)
fn binary_panic_hook_survives_broken_stderr() {
    let o = trigger(broken());
    #[cfg(unix)]
    assert_eq!(o.status.signal(), None);
    assert_eq!(o.status.code(), Some(101));
}

#[test] // TH-2 / D13: Linux musl builds activate mimalloc (no_thp) on the host binary; other targets do not
fn musl_allocator_active_matches_target() {
    assert_eq!(zygo::musl_allocator_active(), cfg!(all(target_os = "linux", target_env = "musl")));
}

#[test] // TH-2 / D13: installing the binary panic hook keeps std::panic::catch_unwind recovery intact
fn install_panic_hook_preserves_catch_unwind_recovery() {
    struct RestoreHook(Option<Box<dyn Fn(&std::panic::PanicHookInfo<'_>) + Send + Sync + 'static>>);
    impl Drop for RestoreHook {
        fn drop(&mut self) {
            if let Some(prev) = self.0.take() {
                std::panic::set_hook(prev);
            }
        }
    }

    let _restore = RestoreHook(Some(std::panic::take_hook()));
    zygo::install_panic_hook();

    let recovered = std::panic::catch_unwind(|| {
        let buf = vec![1_u8, 2, 3, 4];
        panic!("simulated filter panic ({} bytes)", buf.len());
    });
    assert!(recovered.is_err(), "catch_unwind must catch panics rather than aborting");

    // Heap allocations and subsequent catch_unwind calls keep working after unwind recovery.
    let post = std::panic::catch_unwind(|| vec![42_u8; 64]);
    assert_eq!(post.unwrap().len(), 64);
}

#[test] // TH-2 / D13: no release profile sets panic = "abort" on the host binary
fn no_release_profile_sets_panic_abort() {
    let crate_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for manifest in [crate_dir.join("../../Cargo.toml"), crate_dir.join("Cargo.toml")] {
        let text = std::fs::read_to_string(&manifest).unwrap_or_else(|e| panic!("read {}: {e}", manifest.display()));
        let doc: toml::Value = toml::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", manifest.display()));
        if let Some(profiles) = doc.get("profile").and_then(|v| v.as_table()) {
            for (name, table) in profiles {
                let is_release =
                    name == "release" || name.starts_with("release-") || table.get("inherits").and_then(|v| v.as_str()) == Some("release");
                if is_release {
                    let panic_mode = table.get("panic").and_then(|v| v.as_str());
                    assert_ne!(panic_mode, Some("abort"), "{}: [profile.{name}] must not set panic = \"abort\"", manifest.display());
                }
            }
        }
    }
}
