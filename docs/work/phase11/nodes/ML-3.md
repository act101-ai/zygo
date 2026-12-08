# ML-3 — `zygo up` reads cgroups through the host and tells a tmux error from a server outside its slice

**Spec:** design.md §3.9, §3.11; workspace slice design WS§6.3 items 7 and 8, D65 c, D65 e, D65 k (`docs/specs/2026-12-01-workspace-slice-design.md`); host interface `probe.cgroup` (`crates/zygo-plugin-host/wit/host.wit:226-228`)
**Files:** `plugins/zygo-workspace/src/up.rs`, `plugins/zygo-workspace/src/sys.rs`, `plugins/zygo-workspace/tests/up.rs`
**Consumes:** —
**Produces:** —
**Seams:** `zygo up` of the plugin `zygo-workspace` through its test host (`plugins/zygo-workspace/tests/up.rs`), with a `proc` folder of the test and a `tmux` stub
**Acceptance:** `cargo test --manifest-path plugins/Cargo.toml -p zygo-workspace --test up` → all tests pass

`[plugin-host:143]`. `in_slice` opens `<proc>/<pid>/cgroup` with `fs::File::open` (`plugins/zygo-workspace/src/up.rs:1406-1422`). A WASI guest cannot open `/proc`, so in the plugin each cgroup check fails. The host gives `probe.cgroup(proc, pid)` (`host.wit:226-228`), and the plugin does not call it. Required: the cgroup checks of WS§6.3 items 7 and 8 read the cgroup text through `probe.cgroup`. A pid of the slice passes, and a pid outside it fails, with the same rules as today (1 to 10 digits, at most 64 KiB, UTF-8, a path part equal to the slice).

`[phase5:110]` (moved here from §3.11: it is the same function and the same test target). `cgroup_ok` (`up.rs:1425-1433`) gives `false` for a tmux error and for a stale stored pane. `up` then reports "not in slice" and tells the user to run `zygo down` (`up.rs:1635-1638`), also for a healthy session after a tmux timeout. Required: a tmux error and a stale stored pane each give a fault of their own kind. Neither one tells the user that the server is outside its slice. A server or pane outside the slice still gives the not-in-slice refusal. In each case `up` kills nothing and writes nothing (D65 e). The exit code of each case is a fact of the test.
