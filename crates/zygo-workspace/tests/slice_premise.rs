//! Premises PW18 and PW19 of the workspace slice design (WS§11; node WS-3). The test with `#[ignore]` measures a tmux
//! server that `systemd-run` starts in a slice, one time by hand, and writes `fixtures/tmux/pw18.txt`. The other test
//! reads files only: the record of the measurement is in `docs/premises.md`, or `docs/live-checks.md` says that it
//! was not run.

use std::path::PathBuf;

/// The evidence file of the measurement, from the repository root.
const FIXTURE: &str = "fixtures/tmux/pw18.txt";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The cells of the one table line that starts with `| <id> |`: Id, Item, Agent, Version, Date, Result, and the rest
/// (Evidence) as one cell.
fn row(doc: &str, id: &str) -> Option<Vec<String>> {
    let start = format!("| {id} |");
    let mut lines = doc.lines().filter(|l| l.starts_with(&start));
    let line = lines.next()?;
    assert!(lines.next().is_none(), "two lines start with `{start}`");
    let inner = line.trim();
    let inner = inner.strip_prefix('|').unwrap_or(inner);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let parts: Vec<&str> = inner.split('|').collect();
    let mut cells: Vec<String> = parts.iter().take(6).map(|c| c.trim().to_string()).collect();
    if parts.len() > 6 {
        cells.push(parts[6..].join("|").trim().to_string());
    }
    Some(cells)
}

/// The text after `form: ` of the first line that starts with it.
fn form_line(text: &str) -> Option<&str> {
    text.lines().find_map(|l| l.strip_prefix("form: "))
}

fn cell<'a>(cells: &'a [String], n: usize, file: &str, id: &str) -> &'a str {
    cells.get(n).unwrap_or_else(|| panic!("{file}: the row {id} has no cell {n}")).as_str()
}

#[test]
fn pw18_record_is_in_the_premises_document() {
    const P: &str = "docs/premises.md";
    const L: &str = "docs/live-checks.md";
    let premises = std::fs::read_to_string(repo().join("docs/premises.md")).expect("docs/premises.md");
    let live = std::fs::read_to_string(repo().join("docs/live-checks.md")).expect("docs/live-checks.md");
    let fixture = repo().join("fixtures/tmux/pw18.txt");

    let p18 = row(&premises, "PW18");
    let l18 = row(&live, "PW18");
    match (&p18, &l18) {
        (Some(cells), None) => {
            assert_eq!(cell(cells, 2, P, "PW18"), "tmux", "{P}: measured form: the Agent of row PW18 is not tmux");
            let result = cell(cells, 5, P, "PW18");
            assert!(result == "verified" || result == "failed", "{P}: measured form: the Result of row PW18 is `{result}`, not verified or failed");
            let evidence = cell(cells, 6, P, "PW18");
            assert!(evidence.contains(&format!("`{FIXTURE}`")), "{P}: measured form: the Evidence of row PW18 does not name `{FIXTURE}`");
            let systemd = evidence.match_indices("systemd ").any(|(i, m)| evidence[i + m.len()..].starts_with(|c: char| c.is_ascii_digit()));
            assert!(systemd, "{P}: measured form: the Evidence of row PW18 has no systemd version (`systemd <digit>`)");
            let text =
                std::fs::read_to_string(&fixture).unwrap_or_else(|e| panic!("{FIXTURE}: measured form: the file of row PW18 of {P} is missing: {e}"));
            let form = form_line(&text).unwrap_or_else(|| panic!("{FIXTURE}: measured form: no `form: ` line"));
            assert!(!form.is_empty(), "{FIXTURE}: measured form: the `form: ` line is empty");
            if result == "failed" {
                assert_eq!(form, "none", "{FIXTURE}: measured form: row PW18 of {P} is failed, but the form line is not `none`");
            } else {
                assert!(
                    form.starts_with("<systemd-run> --user --scope ") && form.ends_with(" --"),
                    "{FIXTURE}: measured form: row PW18 of {P} is verified, but the form line is `{form}`"
                );
            }
        }
        (None, Some(cells)) => {
            let result = cell(cells, 5, L, "PW18");
            let reason = result.strip_prefix("not run: ").unwrap_or_else(|| panic!("{L}: not run form: the Result of row PW18 is `{result}`"));
            assert!(!reason.trim().is_empty(), "{L}: not run form: the Result of row PW18 gives no reason");
            assert!(
                cell(cells, 6, L, "PW18").contains("default applied"),
                "{L}: not run form: the Evidence of row PW18 does not hold `default applied`"
            );
            assert!(!fixture.exists(), "{FIXTURE}: not run form: the file exists, but {P} has no row PW18");
        }
        (None, None) => panic!("PW18 has no record: {P} has no Results row PW18 (measured form) and {L} has no row PW18 (not run form)"),
        (Some(_), Some(_)) => panic!("PW18 has two records: a row in {P} (measured form) and a row in {L} (not run form)"),
    }

    let in_evidence = p18.as_ref().is_some_and(|cells| cells.get(6).is_some_and(|e| e.contains("PW19: panes measured on tmux 3.2")));
    let l19 = row(&live, "PW19");
    match (in_evidence, &l19) {
        (true, None) => {}
        (false, Some(cells)) => {
            let result = cell(cells, 5, L, "PW19");
            let versions = result
                .strip_prefix("not run: panes measured on tmux ")
                .unwrap_or_else(|| panic!("{L}: not run form: the Result of row PW19 is `{result}`"));
            assert!(!versions.trim().is_empty(), "{L}: not run form: the Result of row PW19 names no version (or `none`)");
            assert!(row(&premises, "PW19").is_none(), "{P}: not run form: a row PW19 is there, but {L} has the row PW19");
        }
        (false, None) => {
            panic!("PW19 has no record: the Evidence of row PW18 of {P} has no `PW19: panes measured on tmux 3.2` and {L} has no row PW19 (not run form)")
        }
        (true, Some(_)) => panic!("PW19 has two records: the Evidence of row PW18 of {P} names tmux 3.2 and {L} has a row PW19"),
    }
}

#[cfg(target_os = "linux")]
mod measure {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::time::{Duration, Instant};

    use zygo_workspace::mux::testing::{require_tmux, require_tmux_at};
    use zygo_workspace::mux::BOUND;

    const SESSION: &str = "zp18";
    const PROBE: &str = "${ZYGO_PW18_PROBE}";

    /// The first runnable file `name` in the absolute entries of `PATH`.
    fn on_path(name: &str) -> Option<PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            .filter(|d| d.is_absolute())
            .map(|d| d.join(name))
            .find(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
    }

    fn cannot_run(reason: &str) -> ! {
        panic!("pw18: cannot run: {reason}")
    }

    /// The second word of the first line of the stdout of `program <arg>`.
    fn second_word(program: &Path, arg: &str) -> String {
        let out = Command::new(program).arg(arg).output().unwrap_or_else(|e| cannot_run(&format!("{}: {e}", program.display())));
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let word = text.lines().next().and_then(|l| l.split_whitespace().nth(1)).map(str::to_string);
        word.unwrap_or_else(|| cannot_run(&format!("{} {arg} gave no version", program.display())))
    }

    /// A tmux command on a private socket, with no `TMUX` and no `TMUX_PANE`.
    fn tmux(program: &Path, socket: &Path) -> Command {
        let mut c = Command::new(program);
        c.arg("-S").arg(socket).env_remove("TMUX").env_remove("TMUX_PANE");
        c
    }

    /// Stops each tmux server of the test, then the slice of the test.
    struct Guard {
        servers: Vec<(PathBuf, PathBuf)>,
        systemctl: PathBuf,
        slice: String,
    }

    impl Guard {
        fn kill_servers(&self) {
            for (program, socket) in &self.servers {
                let _ = tmux(program, socket).arg("kill-server").output();
            }
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            self.kill_servers();
            let _ = Command::new(&self.systemctl).args(["--user", "stop", &self.slice]).output();
        }
    }

    struct Run<'a> {
        systemd_run: &'a Path,
        slice: &'a str,
        dir: &'a Path,
    }

    impl Run<'_> {
        /// The scrub rule of each written line: no slice name and no folder path.
        fn scrub(&self, text: &str) -> String {
            text.replace(self.slice, "SLICE").replace(&self.dir.display().to_string(), "DIR")
        }

        /// The scrub rule of a cgroup line: also each run of digits becomes `N`, and each `@` becomes `(at)`
        /// (`scripts/check-premises.sh` reads `user@N.service` as an e-mail address).
        fn scrub_cgroup(&self, line: &str) -> String {
            let mut out = String::new();
            let mut in_digits = false;
            for c in self.scrub(line).chars() {
                if c.is_ascii_digit() {
                    if !in_digits {
                        out.push('N');
                    }
                    in_digits = true;
                } else {
                    in_digits = false;
                    out.push(c);
                }
            }
            out.replace('@', "(at)")
        }

        /// `(in the slice, the cgroup line)` of a process (WS§6.3 item 7): a line `<n>:<controllers>:<path>` whose
        /// path has a part that equals the slice name. With no such line, the first line.
        fn in_slice(&self, pid: &str) -> Result<(bool, String), String> {
            let pid: u32 = pid.trim().parse().map_err(|_| format!("not a process id: {pid:?}"))?;
            let text = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).map_err(|e| format!("the cgroup file of the process: {e}"))?;
            let hit = text.lines().find(|l| l.splitn(3, ':').nth(2).is_some_and(|p| p.split('/').any(|part| part == self.slice)));
            match hit {
                Some(l) => Ok((true, l.to_string())),
                None => Ok((false, text.lines().next().unwrap_or("").to_string())),
            }
        }

        fn slice_line(&self, id: &str, what: &str, pid: Result<String, String>) -> (bool, String) {
            match pid.and_then(|p| self.in_slice(&p)) {
                Ok((yes, line)) => {
                    let line = format!("{id} {} {what} in the slice: {}; {}", mark(yes), yes_no(yes), self.scrub_cgroup(&line));
                    (yes, line)
                }
                Err(e) => (false, format!("{id} FAIL {what} in the slice: no; {}", self.scrub(&e))),
            }
        }

        /// The call and the six sub-checks of one candidate with one tmux. It gives "the candidate holds".
        fn candidate(&self, program: &Path, socket: &Path, c: usize, n: usize, shown: &str, args: &[String], lines: &mut Vec<String>) -> bool {
            let argv_file = self.dir.join(format!("argv{n}"));
            let mut call = Command::new(self.systemd_run);
            call.args(args).arg(program).arg("-S").arg(socket).args([
                "-f",
                "/dev/null",
                "new-session",
                "-d",
                "-P",
                "-F",
                "#{window_index}",
                "-s",
                SESSION,
            ]);
            call.args(["-x", "80", "-y", "24", "--", "sh", "-c", "echo \"$1\" >\"$2\"; exec sleep 600", "sh", PROBE]).arg(&argv_file);
            call.env_remove("TMUX").env_remove("TMUX_PANE").env("ZYGO_PW18_PROBE", "expanded");
            let start = Instant::now();
            let out = call.output();
            let took = start.elapsed();

            let one = match &out {
                Ok(o) => {
                    let stdout = String::from_utf8_lossy(&o.stdout);
                    let stderr = String::from_utf8_lossy(&o.stderr);
                    let ok = o.status.code() == Some(0) && stdout == "0\n";
                    let exit = o.status.code().map_or_else(|| "signal".to_string(), |code| code.to_string());
                    let mut line = format!(
                        "18.{c}.1 {} {shown}: exit {exit}; stdout \"{}\"; stderr lines: {}",
                        mark(ok),
                        self.scrub(&stdout).escape_debug(),
                        stderr.lines().count()
                    );
                    if !ok && !stderr.is_empty() {
                        line.push_str(&format!("; stderr \"{}\"", self.scrub(&stderr).escape_debug()));
                    }
                    lines.push(line);
                    ok
                }
                Err(e) => {
                    lines.push(format!("18.{c}.1 FAIL {shown}: {}", self.scrub(&e.to_string())));
                    false
                }
            };

            let server =
                stdout_of(tmux(program, socket).args(["list-sessions", "-F", "#{pid}"]).output()).map(|s| s.lines().next().unwrap_or("").to_string());
            let (two, line) = self.slice_line(&format!("18.{c}.2"), "server", server);
            lines.push(line);

            let pane = stdout_of(tmux(program, socket).args(["display-message", "-p", "-t", "=zp18:0.0", "#{pane_pid}"]).output());
            let (three, line) = self.slice_line(&format!("18.{c}.3"), "first pane", pane);
            lines.push(line);

            let later = tmux(program, socket)
                .args(["-f", "/dev/null", "new-window", "-d", "-P", "-F", "#{pane_pid}", "-t", "=zp18:", "--", "sleep", "600"])
                .output();
            let (_, line) = self.slice_line(&format!("18.{c}.4"), "pane of a later client", stdout_of(later));
            lines.push(line);

            let deadline = Instant::now() + Duration::from_secs(5);
            let unchanged = loop {
                let text = std::fs::read_to_string(&argv_file).unwrap_or_default();
                if text == format!("{PROBE}\n") {
                    break true;
                }
                if Instant::now() >= deadline {
                    break false;
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            lines.push(format!("18.{c}.5 {} the argument {PROBE} reached the pane unchanged: {}", mark(unchanged), yes_no(unchanged)));

            lines.push(format!("18.{c}.6 {} the call took {} ms; bound {} ms", mark(took < BOUND), took.as_millis(), BOUND.as_millis()));
            one && two && three
        }
    }

    fn mark(ok: bool) -> &'static str {
        if ok {
            "ok"
        } else {
            "FAIL"
        }
    }

    fn yes_no(yes: bool) -> &'static str {
        if yes {
            "yes"
        } else {
            "no"
        }
    }

    /// The stdout of a tmux call that gave exit 0; else its error text.
    fn stdout_of(out: std::io::Result<Output>) -> Result<String, String> {
        let out = out.map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
        } else {
            Err(format!("tmux: {}", String::from_utf8_lossy(&out.stderr).trim_end()))
        }
    }

    #[test]
    #[ignore = "measurement: needs a systemd user manager and tmux; run one time by hand"]
    fn pw18_a_server_started_through_systemd_run_is_in_the_slice() {
        // 1. Probes.
        let Some(tmux_program) = require_tmux() else { cannot_run("no tmux 3.2 or later on PATH") };
        let Some(systemd_run) = on_path("systemd-run") else { cannot_run("systemd-run is not found on PATH") };
        let Some(systemctl) = on_path("systemctl") else { cannot_run("systemctl is not found on PATH") };
        let state =
            Command::new(&systemctl).args(["--user", "is-system-running"]).output().unwrap_or_else(|e| cannot_run(&format!("systemctl: {e}")));
        let state = String::from_utf8_lossy(&state.stdout).trim().to_string();
        if state != "running" && state != "degraded" {
            cannot_run(&format!("no systemd user manager (systemctl --user is-system-running: {state:?})"));
        }
        let systemd_version = second_word(&systemd_run, "--version");
        let second = std::env::var_os("ZYGO_PW18_TMUX").map(PathBuf::from);
        let second = second.map(|p| require_tmux_at(&p).unwrap_or_else(|| cannot_run("ZYGO_PW18_TMUX is not tmux 3.2 or later")));

        // 2. Private names. The folder drops after the guard.
        let folder = tempfile::Builder::new().prefix("zygo-pw18-").tempdir_in("/tmp").expect("a private folder in /tmp");
        let dir = folder.path().to_path_buf();
        let slice = format!("zygopw18t{}.slice", std::process::id());
        let mut guard = Guard { servers: Vec::new(), systemctl: systemctl.clone(), slice: slice.clone() };
        let run = Run { systemd_run: &systemd_run, slice: &slice, dir: &dir };

        // 3. Candidates.
        let candidates: [&[&str]; 2] = [
            &["--user", "--scope", "--quiet", "--expand-environment=no", "--slice=<slice>", "--"],
            &["--user", "--scope", "--expand-environment=no", "--slice=<slice>", "--"],
        ];

        // 4, 5. The call and the sub-checks, to the first candidate that holds.
        let mut lines = vec![format!("tmux {}", second_word(&tmux_program, "-V"))];
        let mut chosen: Option<(usize, String, Vec<String>)> = None;
        for (i, candidate) in candidates.iter().enumerate() {
            let c = i + 1;
            let shown = candidate.join(" ");
            let args: Vec<String> = candidate.iter().map(|a| a.replace("<slice>", &slice)).collect();
            let socket = dir.join(format!("s{c}"));
            guard.servers.push((tmux_program.clone(), socket.clone()));
            let holds = run.candidate(&tmux_program, &socket, c, c, &shown, &args, &mut lines);
            guard.kill_servers();
            if holds {
                chosen = Some((c, shown, args));
                break;
            }
        }

        // 6. A second tmux (PW19).
        if let (Some(program), Some((c, shown, args))) = (&second, &chosen) {
            lines.push(format!("tmux {}", second_word(program, "-V")));
            let socket = dir.join("s3");
            guard.servers.push((program.clone(), socket.clone()));
            run.candidate(program, &socket, *c, 3, shown, args, &mut lines);
            guard.kill_servers();
        }

        // 7. Cleanup check.
        let servers = guard.servers.clone();
        drop(guard);
        let stopped = servers.iter().all(|(program, socket)| !tmux(program, socket).arg("list-sessions").output().is_ok_and(|o| o.status.success()));
        let active = Command::new(&systemctl).args(["--user", "is-active", &slice]).output().expect("systemctl --user is-active");
        let active = String::from_utf8_lossy(&active.stdout).trim() == "active";

        // 8. The file.
        let form = chosen.as_ref().map_or_else(|| "none".to_string(), |(_, shown, _)| format!("<systemd-run> {shown}"));
        let mut text = String::new();
        text.push_str("pw18: crates/zygo-workspace/tests/slice_premise.rs pw18_a_server_started_through_systemd_run_is_in_the_slice\n");
        text.push_str(&format!("systemd: {systemd_version}\n"));
        text.push_str(&format!("form: {form}\n"));
        for line in &lines {
            text.push_str(&run.scrub(line));
            text.push('\n');
        }
        text.push_str(&format!("cleanup: servers stopped: {}; slice active after the run: {}\n", yes_no(stopped), yes_no(active)));
        std::fs::write(super::repo().join(super::FIXTURE), &text).expect("write fixtures/tmux/pw18.txt");
        eprint!("{text}");

        // 9. The result: the file is written; `form: none` and a FAIL line are data.
        assert!(stopped, "pw18: a tmux server of the test is alive after the run");
        assert!(!active, "pw18: the slice {slice} is active after the run");
    }
}
