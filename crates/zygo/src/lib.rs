pub mod cmd;

/// The panic line: a location, never the payload (C3: a payload can hold a secret).
pub fn panic_line(loc: Option<(&str, u32)>) -> String {
    match loc {
        Some((file, line)) => format!("zygo: internal error at {file}:{line}"),
        None => "zygo: internal error".to_string(),
    }
}

thread_local! {
    /// Set while [`silently`] runs on this thread: the panic hook prints nothing for a panic of this thread.
    static SILENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with the panic output of this thread silent. It swaps no hook: the process hook ([`silent_while_flagged`])
/// reads the flag, and a panic of another thread keeps its output.
pub(crate) fn silently<T>(f: impl FnOnce() -> T) -> T {
    let was = SILENT.with(|s| s.replace(true));
    let result = f();
    SILENT.with(|s| s.set(was));
    result
}

/// A panic hook that calls `print` unless the flag of the panicking thread is set by [`silently`].
pub(crate) fn silent_while_flagged(
    print: impl Fn(&std::panic::PanicHookInfo<'_>) + Send + Sync + 'static,
) -> Box<dyn Fn(&std::panic::PanicHookInfo<'_>) + Send + Sync + 'static> {
    Box::new(move |i| {
        if !SILENT.with(|s| s.get()) {
            print(i);
        }
    })
}

/// Replaces the default panic hook, which prints the payload. A failed stderr write is ignored: `eprintln!` would
/// panic inside the hook, and a panic in the hook aborts the process.
pub fn install_panic_hook() {
    std::panic::set_hook(silent_while_flagged(|i| {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "{}", panic_line(i.location().map(|l| (l.file(), l.line()))));
    }));
}

/// Test-only panic trigger: panics when `ZYGO_TEST_PANIC` is set. The code exists only under the `test-hooks` feature.
#[cfg(feature = "test-hooks")]
pub fn test_panic() {
    if std::env::var_os("ZYGO_TEST_PANIC").is_some() {
        panic!("failed printing to stdout: Broken pipe (panicked)");
    }
}

#[cfg(test)]
mod tests {
    #[test] // C3: the hook prints a location only; `panic_line` takes no payload, so none can reach stderr
    fn panic_line_has_location_and_no_payload() {
        assert_eq!(super::panic_line(Some(("src/a.rs", 7))), "zygo: internal error at src/a.rs:7");
        assert_eq!(super::panic_line(None), "zygo: internal error");
    }
}
