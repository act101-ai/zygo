//! Premises PW18 and PW19 of the workspace slice design (WS§11; node WS-3). The test with `#[ignore]` measures a tmux
//! server that `systemd-run` starts in a slice, by hand, and writes `fixtures/tmux/pw18.txt`. The other tests read
//! files or sample text only: the record of the measurement is in `docs/premises.md` and agrees with the evidence
//! file, or `docs/live-checks.md` says that it was not run.

use std::path::PathBuf;

/// The evidence file of the measurement, from the repository root.
const FIXTURE: &str = "fixtures/tmux/pw18.txt";
const P: &str = "docs/premises.md";
const L: &str = "docs/live-checks.md";
/// The `cleanup:` line of a run that left nothing behind.
const CLEAN: &str = "cleanup: servers stopped: yes; slice active after the run: no";
/// The text of the Evidence cell of row PW18 that comes before the tmux versions of the panes.
const PW19_MARK: &str = "PW19: panes measured on tmux ";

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

fn cell<'a>(cells: &'a [String], n: usize) -> &'a str {
    cells.get(n).map_or("", String::as_str)
}

/// tmux 3.2, also with one letter at its end (3.2a). Not 3.20 to 3.29.
fn is_tmux_3_2(version: &str) -> bool {
    version.strip_suffix(|c: char| c.is_ascii_lowercase()).unwrap_or(version) == "3.2"
}

/// The tmux versions that the Evidence cell of row PW18 names after [`PW19_MARK`]: the text to the first `;` or to the
/// end, split at `, `.
fn pw19_versions(evidence: &str) -> Vec<&str> {
    let Some((_, rest)) = evidence.split_once(PW19_MARK) else { return Vec::new() };
    let rest = rest.split(';').next().unwrap_or("").trim();
    rest.trim_end_matches('.').split(", ").map(str::trim).filter(|v| !v.is_empty()).collect()
}

/// The lines of the first `tmux <version>` block of the evidence file, with the version: from the first line that
/// starts with `tmux ` to the line before the next such line or before the `cleanup:` line.
fn first_block(fixture: &str) -> Option<(&str, Vec<&str>)> {
    let mut lines = fixture.lines().skip_while(|l| !l.starts_with("tmux "));
    let version = lines.next()?.split_whitespace().nth(1)?;
    Some((version, lines.take_while(|l| !l.starts_with("tmux ") && !l.starts_with("cleanup:")).collect()))
}

/// Each defect of the record of PW18 and PW19. `premises` is `docs/premises.md`, `live` is `docs/live-checks.md`,
/// `fixture` is the text of the evidence file, or `None` when there is no such file. An empty list: the record is in
/// one of the forms of node WS-3, and a `verified` row agrees with the evidence file.
fn record_problems(premises: &str, live: &str, fixture: Option<&str>) -> Vec<String> {
    let mut bad = Vec::new();
    let p18 = row(premises, "PW18");
    let l18 = row(live, "PW18");
    match (&p18, &l18) {
        (Some(cells), None) => measured_problems(cells, fixture, &mut bad),
        (None, Some(cells)) => {
            let result = cell(cells, 5);
            if result.strip_prefix("not run: ").is_none_or(|reason| reason.trim().is_empty()) {
                bad.push(format!("{L}: not run form: the Result of row PW18 is `{result}`, not `not run: <reason>`"));
            }
            if !cell(cells, 6).contains("default applied") {
                bad.push(format!("{L}: not run form: the Evidence of row PW18 does not hold `default applied`"));
            }
            if fixture.is_some() {
                bad.push(format!("{FIXTURE}: not run form: the file exists, but {P} has no row PW18"));
            }
        }
        (None, None) => bad.push(format!("PW18 has no record: {P} has no Results row PW18 (measured form) and {L} has no row PW18 (not run form)")),
        (Some(_), Some(_)) => bad.push(format!("PW18 has two records: a row in {P} (measured form) and a row in {L} (not run form)")),
    }

    let on_3_2 = p18.as_ref().is_some_and(|cells| pw19_versions(cell(cells, 6)).iter().any(|v| is_tmux_3_2(v)));
    match (on_3_2, row(live, "PW19")) {
        (true, None) => {}
        (false, Some(cells)) => {
            let result = cell(&cells, 5);
            if result.strip_prefix("not run: ").is_none_or(|reason| reason.trim().is_empty()) {
                bad.push(format!("{L}: not run form: the Result of row PW19 is `{result}`, not `not run: <reason>`"));
            }
            if !cell(&cells, 6).contains("default applied") {
                bad.push(format!("{L}: not run form: the Evidence of row PW19 does not hold `default applied`"));
            }
            if row(premises, "PW19").is_some() {
                bad.push(format!("{P}: not run form: a row PW19 is there, but {L} has the row PW19"));
            }
        }
        (false, None) => {
            bad.push(format!("PW19 has no record: the Evidence of row PW18 of {P} has no `{PW19_MARK}3.2` and {L} has no row PW19 (not run form)"));
        }
        (true, Some(_)) => bad.push(format!("PW19 has two records: the Evidence of row PW18 of {P} names tmux 3.2 and {L} has a row PW19")),
    }
    bad
}

/// The defects of a Results row PW18 of `docs/premises.md` against the evidence file.
fn measured_problems(cells: &[String], fixture: Option<&str>, bad: &mut Vec<String>) {
    if cell(cells, 2) != "tmux" {
        bad.push(format!("{P}: measured form: the Agent of row PW18 is not tmux"));
    }
    let result = cell(cells, 5);
    if result != "verified" && result != "failed" {
        bad.push(format!("{P}: measured form: the Result of row PW18 is `{result}`, not verified or failed"));
    }
    let evidence = cell(cells, 6);
    if !evidence.contains(&format!("`{FIXTURE}`")) {
        bad.push(format!("{P}: measured form: the Evidence of row PW18 does not name `{FIXTURE}`"));
    }
    if !evidence.match_indices("systemd ").any(|(i, m)| evidence[i + m.len()..].starts_with(|c: char| c.is_ascii_digit())) {
        bad.push(format!("{P}: measured form: the Evidence of row PW18 has no systemd version (`systemd <digit>`)"));
    }
    let Some(text) = fixture else {
        bad.push(format!("{FIXTURE}: measured form: the file of row PW18 of {P} is missing"));
        return;
    };
    let Some(form) = form_line(text).filter(|f| !f.is_empty()) else {
        bad.push(format!("{FIXTURE}: measured form: no `form: ` line with text"));
        return;
    };
    match first_block(text) {
        Some((version, _)) if version == cell(cells, 3) => {}
        Some((version, _)) => bad.push(format!(
            "{P}: measured form: the Version of row PW18 is `{}`, but the first tmux line of {FIXTURE} is `tmux {version}`",
            cell(cells, 3)
        )),
        None => bad.push(format!("{FIXTURE}: measured form: no `tmux <version>` line")),
    }
    let cleanup: Vec<&str> = text.lines().filter(|l| l.starts_with("cleanup:")).collect();
    if cleanup != [CLEAN] {
        bad.push(format!("{FIXTURE}: measured form: the lines that start with `cleanup:` are not the one line `{CLEAN}`"));
    }
    if result == "failed" {
        if form != "none" {
            bad.push(format!("{FIXTURE}: measured form: row PW18 of {P} is failed, but the form line is not `none`"));
        }
        return;
    }
    let args = form.strip_prefix("<systemd-run> ").unwrap_or("");
    if !(args.starts_with("--user --scope ") && args.contains(" --slice=") && args.ends_with(" --")) {
        bad.push(format!("{FIXTURE}: measured form: row PW18 of {P} is verified, but the form line is `{form}`"));
        return;
    }
    if !evidence.contains(&format!("Form: {form}. ")) {
        bad.push(format!("{P}: measured form: the Evidence of row PW18 does not hold `Form: ` with the form line of {FIXTURE} (`{form}`)"));
    }
    // The sub-check lines of the candidate that has the form, in the block of the first tmux. A second block is the
    // record of PW19; a FAIL line there is data that the Evidence text names.
    let block = first_block(text).map(|(_, lines)| lines).unwrap_or_default();
    let candidate = block.iter().find_map(|l| {
        let (id, rest) = l.split_once(' ')?;
        let c = id.strip_prefix("18.")?.strip_suffix(".1")?;
        let rest = rest.strip_prefix("ok ").or_else(|| rest.strip_prefix("FAIL "))?;
        rest.starts_with(&format!("{args}: ")).then_some(c)
    });
    let Some(c) = candidate else {
        bad.push(format!("{FIXTURE}: measured form: no line `18.<c>.1` has the arguments of the form line"));
        return;
    };
    for n in 1..=6 {
        if !block.iter().any(|l| l.starts_with(&format!("18.{c}.{n} ok "))) {
            bad.push(format!("{FIXTURE}: measured form: row PW18 of {P} is verified, but the line `18.{c}.{n}` is not `ok`"));
        }
    }
    for l in block.iter().filter(|l| l.starts_with(&format!("18.{c}.")) && l.split(' ').nth(1) == Some("FAIL")) {
        bad.push(format!("{FIXTURE}: measured form: row PW18 of {P} is verified, but the file has the line `{l}`"));
    }
}

#[test]
fn pw18_record_is_in_the_premises_document() {
    let premises = std::fs::read_to_string(repo().join("docs/premises.md")).expect("docs/premises.md");
    let live = std::fs::read_to_string(repo().join("docs/live-checks.md")).expect("docs/live-checks.md");
    let fixture = std::fs::read_to_string(repo().join("fixtures/tmux/pw18.txt")).ok();
    let bad = record_problems(&premises, &live, fixture.as_deref());
    assert!(bad.is_empty(), "the record of PW18 and PW19:\n{}", bad.join("\n"));
}

/// Sample text for the tests of [`record_problems`]: a record that is true.
mod sample {
    pub const FORM: &str = "<systemd-run> --user --scope --quiet --expand-environment=no --slice=<slice> --";

    pub fn fixture() -> String {
        [
            "pw18: the test",
            "systemd: 262",
            "form: <systemd-run> --user --scope --quiet --expand-environment=no --slice=<slice> --",
            "tmux 3.8",
            "18.1.1 ok --user --scope --quiet --expand-environment=no --slice=<slice> --: exit 0; stdout \"0\\n\"; stderr lines: 0",
            "18.1.2 ok server in the slice: yes; N::/SLICE/SCOPE-A(run)",
            "18.1.3 ok first pane in the slice: yes; N::/SLICE/SCOPE-B(tmux-spawn)",
            "18.1.4 ok pane of a later client in the slice: yes; N::/SLICE/SCOPE-C(tmux-spawn)",
            "18.1.5 ok the argument reached the pane unchanged: yes",
            "18.1.6 ok the call took 28 ms; bound 2000 ms",
            "18.1.7 info control call",
            "cleanup: servers stopped: yes; slice active after the run: no",
            "",
        ]
        .join("\n")
    }

    pub fn premises(version: &str, result: &str, form: &str, panes: &str) -> String {
        format!(
            "| Id | Item | Agent | Version | Date | Result | Evidence |\n|---|---|---|---|---|---|---|\n| PW18 | item | tmux | {version} | 2026-12-01 | {result} | `fixtures/tmux/pw18.txt`: Linux, systemd 262. Form: {form}. Server: yes. PW19: panes measured on tmux {panes} |\n"
        )
    }

    pub fn good_premises() -> String {
        premises("3.8", "verified", FORM, "3.8")
    }

    pub fn live() -> String {
        "| PW19 | check | tmux | — | — | not run: no tmux 3.2 program | default applied: text |\n".to_string()
    }
}

/// The problems of the true sample with another evidence file.
fn with_fixture(fixture: &str) -> String {
    record_problems(&sample::good_premises(), &sample::live(), Some(fixture)).join("\n")
}

#[test]
fn record_problems_accepts_a_true_record() {
    assert_eq!(record_problems(&sample::good_premises(), &sample::live(), Some(&sample::fixture())), Vec::<String>::new());
    // The not run form of the two premises.
    let live = format!("| PW18 | check | tmux | — | — | not run: no systemd user manager | default applied: text |\n{}", sample::live());
    assert_eq!(record_problems("", &live, None), Vec::<String>::new());
    // A failed row with `form: none`; the FAIL lines are its evidence.
    let failed = sample::fixture().replace(&format!("form: {}", sample::FORM), "form: none").replace("18.1.2 ok", "18.1.2 FAIL");
    assert_eq!(record_problems(&sample::premises("3.8", "failed", "none", "3.8"), &sample::live(), Some(&failed)), Vec::<String>::new());
}

#[test]
fn record_problems_names_a_missing_record() {
    assert!(record_problems("", "", None).join("\n").contains("PW18 has no record"));
    assert!(record_problems("", "", None).join("\n").contains("PW19 has no record"));
    assert!(record_problems(&sample::good_premises(), &sample::live(), None).join("\n").contains("is missing"));
    let live = format!("| PW18 | check | tmux | — | — | not run: reason | default applied |\n{}", sample::live());
    assert!(record_problems(&sample::good_premises(), &live, Some(&sample::fixture())).join("\n").contains("PW18 has two records"));
    assert!(record_problems("", &live, Some(&sample::fixture())).join("\n").contains("the file exists"));
}

#[test]
fn record_problems_refuses_a_verified_row_with_a_line_that_is_not_ok() {
    for n in 1..=6 {
        let fixture = sample::fixture().replace(&format!("18.1.{n} ok"), &format!("18.1.{n} FAIL"));
        let bad = with_fixture(&fixture);
        assert!(bad.contains(&format!("the line `18.1.{n}` is not `ok`")), "{n}: {bad}");
        assert!(bad.contains(&format!("the file has the line `18.1.{n} FAIL")), "{n}: {bad}");
    }
    // A line that is absent is not `ok`.
    let fixture: String = sample::fixture().lines().filter(|l| !l.starts_with("18.1.4 ")).map(|l| format!("{l}\n")).collect();
    assert!(with_fixture(&fixture).contains("the line `18.1.4` is not `ok`"));
    // The lines of another candidate do not stand in for the lines of the form.
    let fixture = sample::fixture().replace("18.1.", "18.2.").replace("18.2.1 ok --user --scope --quiet", "18.2.1 ok --user --scope");
    assert!(with_fixture(&fixture).contains("no line `18.<c>.1` has the arguments of the form line"));
}

#[test]
fn record_problems_refuses_a_run_that_left_a_server_or_a_slice() {
    for line in ["cleanup: servers stopped: no; slice active after the run: no", "cleanup: servers stopped: yes; slice active after the run: yes"] {
        let bad = with_fixture(&sample::fixture().replace(CLEAN, line));
        assert!(bad.contains("are not the one line `cleanup: servers stopped: yes; slice active after the run: no`"), "{line}: {bad}");
        // The clean line and a second line: one of two runs left a server or a slice.
        let bad = with_fixture(&format!("{}{line}\n", sample::fixture()));
        assert!(bad.contains("the lines that start with `cleanup:` are not the one line"), "two lines, {line}: {bad}");
    }
    // No line.
    let none: String = sample::fixture().lines().filter(|l| !l.starts_with("cleanup:")).map(|l| format!("{l}\n")).collect();
    assert!(with_fixture(&none).contains("the lines that start with `cleanup:` are not the one line"));
    // The clean line two times is not one line.
    assert!(with_fixture(&format!("{}{CLEAN}\n", sample::fixture())).contains("the lines that start with `cleanup:` are not the one line"));
}

#[test]
fn record_problems_refuses_a_form_that_is_not_the_wrapper() {
    // The start and the end of the wrapper overlap: no `--slice=`.
    for form in ["<systemd-run> --user --scope --", "<systemd-run> --user --scope --quiet --", "--user --scope --slice=<slice> --", "none"] {
        let fixture = sample::fixture().replace(&format!("form: {}", sample::FORM), &format!("form: {form}"));
        let bad = record_problems(&sample::premises("3.8", "verified", form, "3.8"), &sample::live(), Some(&fixture)).join("\n");
        assert!(bad.contains("is verified, but the form line is"), "{form}: {bad}");
    }
    let fixture = sample::fixture().replace(&format!("form: {}", sample::FORM), "form: ");
    assert!(with_fixture(&fixture).contains("no `form: ` line with text"));
    // A failed row needs `form: none`.
    let bad = record_problems(&sample::premises("3.8", "failed", "none", "3.8"), &sample::live(), Some(&sample::fixture())).join("\n");
    assert!(bad.contains("is failed, but the form line is not `none`"), "{bad}");
}

#[test]
fn record_problems_refuses_a_row_that_differs_from_the_file() {
    // The form of the Evidence cell is not the form line.
    let other = "<systemd-run> --user --scope --expand-environment=no --slice=<slice> --";
    let bad = record_problems(&sample::premises("3.8", "verified", other, "3.8"), &sample::live(), Some(&sample::fixture())).join("\n");
    assert!(bad.contains("does not hold `Form: ` with the form line"), "{bad}");
    // The Version cell is not the tmux line.
    let bad = record_problems(&sample::premises("3.7c", "verified", sample::FORM, "3.8"), &sample::live(), Some(&sample::fixture())).join("\n");
    assert!(bad.contains("the Version of row PW18 is `3.7c`, but the first tmux line of fixtures/tmux/pw18.txt is `tmux 3.8`"), "{bad}");
    let fixture = sample::fixture().replace("tmux 3.8\n", "");
    assert!(with_fixture(&fixture).contains("no `tmux <version>` line"));
    // The other cells.
    let premises = sample::good_premises().replace("| tmux |", "| Claude Code |");
    assert!(record_problems(&premises, &sample::live(), Some(&sample::fixture())).join("\n").contains("the Agent of row PW18 is not tmux"));
    let premises = sample::good_premises().replace("| verified |", "| pass |");
    assert!(record_problems(&premises, &sample::live(), Some(&sample::fixture())).join("\n").contains("not verified or failed"));
    let premises = sample::good_premises().replace("`fixtures/tmux/pw18.txt`", "the file");
    assert!(record_problems(&premises, &sample::live(), Some(&sample::fixture())).join("\n").contains("does not name `fixtures/tmux/pw18.txt`"));
    let premises = sample::good_premises().replace("systemd 262", "systemd");
    assert!(record_problems(&premises, &sample::live(), Some(&sample::fixture())).join("\n").contains("has no systemd version"));
}

#[test]
fn record_problems_reads_the_tmux_3_2_marker_exactly() {
    for (version, yes) in [("3.2", true), ("3.2a", true), ("3.20", false), ("3.29", false), ("3.2ab", false), ("3.8", false), ("13.2", false)] {
        assert_eq!(is_tmux_3_2(version), yes, "{version}");
    }
    assert_eq!(pw19_versions("text. PW19: panes measured on tmux 3.2a, 3.8; on tmux 3.2a the pane was outside"), ["3.2a", "3.8"]);
    assert_eq!(pw19_versions("text. PW19: panes measured on tmux 3.8."), ["3.8"]);
    assert_eq!(pw19_versions("text"), Vec::<&str>::new());
    let fixture = sample::fixture();
    // Panes measured on tmux 3.2: no row PW19 in the live checks.
    let on_3_2 = sample::premises("3.8", "verified", sample::FORM, "3.2a, 3.8");
    assert_eq!(record_problems(&on_3_2, "", Some(&fixture)), Vec::<String>::new());
    assert!(record_problems(&on_3_2, &sample::live(), Some(&fixture)).join("\n").contains("PW19 has two records"));
    // tmux 3.20 is not tmux 3.2: the row PW19 is necessary.
    let on_3_20 = sample::premises("3.8", "verified", sample::FORM, "3.20, 3.8");
    assert!(record_problems(&on_3_20, "", Some(&fixture)).join("\n").contains("PW19 has no record"));
    assert_eq!(record_problems(&on_3_20, &sample::live(), Some(&fixture)), Vec::<String>::new());
    // The row PW19 of the live checks.
    let live = sample::live().replace("not run: no tmux 3.2 program", "not run:");
    assert!(record_problems(&sample::good_premises(), &live, Some(&fixture)).join("\n").contains("the Result of row PW19 is"));
    let live = sample::live().replace("default applied", "text");
    assert!(record_problems(&sample::good_premises(), &live, Some(&fixture))
        .join("\n")
        .contains("the Evidence of row PW19 does not hold `default applied`"));
    let premises = format!("{}| PW19 | item | tmux | 3.8 | 2026-12-01 | verified | text |\n", sample::good_premises());
    assert!(record_problems(&premises, &sample::live(), Some(&fixture)).join("\n").contains("a row PW19 is there"));
}

#[cfg(target_os = "linux")]
mod measure {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::time::{Duration, Instant};

    use zygo_workspace::mux::testing::{require_tmux, require_tmux_at};
    use zygo_workspace::mux::BOUND;

    const SESSION: &str = "zp18";
    const PROBE: &str = "${ZYGO_PW18_PROBE}";
    /// The value of the variable `ZYGO_PW18_PROBE` in the environment of each measured call.
    const EXPANDED: &str = "expanded";
    /// The reads of the cgroup of a pane: tmux with systemd support moves a pane to a scope of its own after the fork.
    const READS: usize = 40;
    const READ_PAUSE: Duration = Duration::from_millis(50);
    /// How the measured tmux call differs from the call of `Tmux::new_session`.
    const DIFFERENCES: &str = "differences from the call of zygo (crates/zygo-workspace/src/mux/tmux.rs, new_session): -f /dev/null is added; no -u; \
                               no -c <dir>; no -e ZYGO_WORKSPACE=<id>; no chained set-option commands after the pane command; the environment is that of \
                               the test with ZYGO_PW18_PROBE, not a cleared one";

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

    /// One read of the cgroup of a process.
    struct Cgroup {
        in_slice: bool,
        /// The line with the slice part; with no such line, the first line.
        line: String,
    }

    impl Cgroup {
        /// The last part of the path: the unit that holds the process.
        fn unit(&self) -> &str {
            self.line.rsplit('/').next().unwrap_or("")
        }
    }

    struct Run<'a> {
        systemd_run: &'a Path,
        slice: &'a str,
        dir: &'a Path,
        /// The scope units of the cgroup lines, in the order of their first line in the file.
        scopes: RefCell<Vec<String>>,
        /// The private names of the machine and the word that replaces each one in a recorded error text.
        private: Vec<(String, &'static str)>,
    }

    /// The home folder (`HOME`), the host name (`/proc/sys/kernel/hostname`, else `HOSTNAME`) and the user name
    /// (`USER`), each when the test can read it. A home folder of one character and a name of less than three
    /// characters are not in the list: such a text is a part of other words.
    fn private_names() -> Vec<(String, &'static str)> {
        let var = |name: &str| std::env::var(name).ok().map(|v| v.trim().to_string());
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname").ok().map(|h| h.trim().to_string()).filter(|h| !h.is_empty());
        let mut names = Vec::new();
        names.extend(var("HOME").filter(|h| h.len() > 1).map(|h| (h, "HOME")));
        names.extend(host.or_else(|| var("HOSTNAME")).filter(|h| h.len() > 2).map(|h| (h, "HOST")));
        names.extend(var("USER").filter(|u| u.len() > 2).map(|u| (u, "USER")));
        names
    }

    /// Each run of digits becomes one `N`.
    fn digits_to_n(text: &str) -> String {
        let mut out = String::new();
        let mut in_digits = false;
        for c in text.chars() {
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
        out
    }

    impl Run<'_> {
        /// The scrub rule of each written line: no slice name and no folder path.
        fn scrub(&self, text: &str) -> String {
            text.replace(self.slice, "SLICE").replace(&self.dir.display().to_string(), "DIR")
        }

        /// The scrub rule of a recorded output or error text of a program: also no home folder, no host name and
        /// no user name of the machine.
        fn scrub_err(&self, text: &str) -> String {
            self.private.iter().fold(self.scrub(text), |out, (name, word)| out.replace(name.as_str(), word))
        }

        /// The scrub rule of a cgroup line: also a last part `<name>.scope` becomes `SCOPE-<letter>(<kind>)` (one
        /// letter for each scope, in the order of the first line that names it; the kind is the name to its first
        /// digit), each run of digits in each other part becomes `N` (also in a last part that is not a scope), and
        /// each `@` becomes `(at)` (`scripts/check-premises.sh` reads `user@N.service` as an e-mail address).
        fn scrub_cgroup(&self, line: &str) -> String {
            let Some((head, unit)) = line.rsplit_once('/') else { return digits_to_n(&self.scrub(line)).replace('@', "(at)") };
            let out = digits_to_n(&self.scrub(head));
            let unit = match unit.strip_suffix(".scope") {
                Some(name) => {
                    let mut scopes = self.scopes.borrow_mut();
                    let at = scopes.iter().position(|s| s == unit).unwrap_or_else(|| {
                        scopes.push(unit.to_string());
                        scopes.len() - 1
                    });
                    let kind = name.split(|c: char| c.is_ascii_digit()).next().unwrap_or("").trim_end_matches('-');
                    format!("SCOPE-{}({kind})", char::from(b'A' + u8::try_from(at % 26).unwrap_or(0)))
                }
                None => digits_to_n(&self.scrub(unit)),
            };
            format!("{out}/{unit}").replace('@', "(at)")
        }

        /// The cgroup of a process (WS§6.3 item 7): it is in the slice when a line `<n>:<controllers>:<path>` has a
        /// path with a part that equals the slice name.
        fn cgroup(&self, pid: &str) -> Result<Cgroup, String> {
            let pid: u32 = pid.trim().parse().map_err(|_| format!("not a process id: {pid:?}"))?;
            let text = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).map_err(|e| format!("the cgroup file of the process: {e}"))?;
            let hit = text.lines().find(|l| l.splitn(3, ':').nth(2).is_some_and(|p| p.split('/').any(|part| part == self.slice)));
            Ok(match hit {
                Some(l) => Cgroup { in_slice: true, line: l.to_string() },
                None => Cgroup { in_slice: false, line: text.lines().next().unwrap_or("").to_string() },
            })
        }

        /// The line of the server: one read.
        fn server_line(&self, id: &str, pid: Result<String, String>) -> (bool, Option<Cgroup>, String) {
            match pid.and_then(|p| self.cgroup(&p)) {
                Ok(g) => {
                    let line = format!("{id} {} server in the slice: {}; {}", mark(g.in_slice), yes_no(g.in_slice), self.scrub_cgroup(&g.line));
                    (g.in_slice, Some(g), line)
                }
                Err(e) => (false, None, format!("{id} FAIL server in the slice: no; {}", self.scrub_err(&e))),
            }
        }

        /// The line of a pane: reads of its cgroup until its unit is not the unit of the server, [`READS`] at most.
        /// The last read decides `ok` or `FAIL` by the slice alone; the line also gives the number of reads and
        /// says if the pane left the scope of the server.
        fn pane_line(&self, id: &str, what: &str, pid: Result<String, String>, server: Option<&Cgroup>) -> (bool, String) {
            let read = pid.and_then(|p| {
                let mut reads = 1;
                let mut g = self.cgroup(&p)?;
                while server.is_some_and(|s| s.unit() == g.unit()) && reads < READS {
                    std::thread::sleep(READ_PAUSE);
                    g = self.cgroup(&p)?;
                    reads += 1;
                }
                Ok((g, reads))
            });
            match read {
                Ok((g, reads)) => {
                    let own = match server {
                        Some(s) if s.unit() == g.unit() => {
                            format!("in the scope of the server after {reads} reads, {} ms apart", READ_PAUSE.as_millis())
                        }
                        Some(_) => format!("not in the scope of the server at read {reads}"),
                        None => "the scope of the server is not known".to_string(),
                    };
                    let line =
                        format!("{id} {} {what} in the slice: {}; {}; {own}", mark(g.in_slice), yes_no(g.in_slice), self.scrub_cgroup(&g.line));
                    (g.in_slice, line)
                }
                Err(e) => (false, format!("{id} FAIL {what} in the slice: no; {}", self.scrub_err(&e))),
            }
        }

        /// The tmux arguments of the measured call: the first pane writes its argument `$1` to the file `$2`.
        fn tmux_args(&self, socket: &Path, argv_file: &Path) -> Vec<String> {
            let mut args: Vec<String> = vec!["-S".into(), socket.display().to_string()];
            args.extend(
                ["-f", "/dev/null", "new-session", "-d", "-P", "-F", "#{window_index}", "-s", SESSION, "-x", "80", "-y", "24", "--"]
                    .map(String::from),
            );
            args.extend(["sh", "-c", "echo \"$1\" >\"$2\"; exec sleep 600", "sh", PROBE].map(String::from));
            args.push(argv_file.display().to_string());
            args
        }

        /// The measured call: `systemd-run`, the wrapper arguments, the tmux program and its arguments. No shell
        /// joins them.
        fn call(&self, wrapper: &[String], program: &Path, tmux_args: &[String]) -> (std::io::Result<Output>, Duration) {
            let mut call = Command::new(self.systemd_run);
            call.args(wrapper).arg(program).args(tmux_args);
            call.env_remove("TMUX").env_remove("TMUX_PANE").env("ZYGO_PW18_PROBE", EXPANDED);
            let start = Instant::now();
            let out = call.output();
            (out, start.elapsed())
        }

        /// The text that the first pane wrote to its file: polls each 50 ms, 5 s at most, until `done` accepts it.
        fn pane_text(argv_file: &Path, done: impl Fn(&str) -> bool) -> String {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let text = std::fs::read_to_string(argv_file).unwrap_or_default();
                if done(&text) || Instant::now() >= deadline {
                    return text;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }

        /// The call and the six sub-checks of one candidate with one tmux. It gives "the candidate holds".
        fn candidate(&self, program: &Path, socket: &Path, c: usize, n: usize, shown: &str, args: &[String], lines: &mut Vec<String>) -> bool {
            let argv_file = self.dir.join(format!("argv{n}"));
            let tmux_args = self.tmux_args(socket, &argv_file);
            lines.push(format!("18.{c}.0 call: <systemd-run> {shown} <tmux> {}", shown_args(&tmux_args)));
            let (out, took) = self.call(args, program, &tmux_args);

            let one = match &out {
                Ok(o) => {
                    let stdout = String::from_utf8_lossy(&o.stdout);
                    let stderr = String::from_utf8_lossy(&o.stderr);
                    let ok = o.status.code() == Some(0) && stdout == "0\n";
                    let exit = o.status.code().map_or_else(|| "signal".to_string(), |code| code.to_string());
                    let mut line = format!(
                        "18.{c}.1 {} {shown}: exit {exit}; stdout \"{}\"; stderr lines: {}",
                        mark(ok),
                        self.scrub_err(&stdout).escape_debug(),
                        stderr.lines().count()
                    );
                    if !ok && !stderr.is_empty() {
                        line.push_str(&format!("; stderr \"{}\"", self.scrub_err(&stderr).escape_debug()));
                    }
                    lines.push(line);
                    ok
                }
                Err(e) => {
                    lines.push(format!("18.{c}.1 FAIL {shown}: {}", self.scrub_err(&e.to_string())));
                    false
                }
            };

            let server =
                stdout_of(tmux(program, socket).args(["list-sessions", "-F", "#{pid}"]).output()).map(|s| s.lines().next().unwrap_or("").to_string());
            let (two, server, line) = self.server_line(&format!("18.{c}.2"), server);
            lines.push(line);

            let pane = stdout_of(tmux(program, socket).args(["display-message", "-p", "-t", "=zp18:0.0", "#{pane_pid}"]).output());
            let (three, line) = self.pane_line(&format!("18.{c}.3"), "first pane", pane, server.as_ref());
            lines.push(line);

            let later = tmux(program, socket)
                .args(["-f", "/dev/null", "new-window", "-d", "-P", "-F", "#{pane_pid}", "-t", "=zp18:", "--", "sleep", "600"])
                .output();
            let (_, line) = self.pane_line(&format!("18.{c}.4"), "pane of a later client", stdout_of(later), server.as_ref());
            lines.push(line);

            let unchanged = Self::pane_text(&argv_file, |t| t == format!("{PROBE}\n")) == format!("{PROBE}\n");
            lines.push(format!("18.{c}.5 {} the argument {PROBE} reached the pane unchanged: {}", mark(unchanged), yes_no(unchanged)));

            let (ms, bound) = (took.as_millis(), BOUND.as_millis());
            lines.push(format!("18.{c}.6 {} the call took {ms} ms; bound {bound} ms; this is the time of the call of line 18.{c}.0, which is smaller than the call of zygo", mark(took < BOUND)));
            one && two && three
        }

        /// The control call: the candidate with no `--expand-environment=no`. Its line is a record and has no part
        /// in "the candidate holds".
        fn control(&self, program: &Path, socket: &Path, c: usize, n: usize, candidate: &[&str], lines: &mut Vec<String>) {
            let kept: Vec<&str> = candidate.iter().copied().filter(|a| *a != "--expand-environment=no").collect();
            let shown = kept.join(" ");
            let args: Vec<String> = kept.iter().map(|a| a.replace("<slice>", self.slice)).collect();
            let argv_file = self.dir.join(format!("argv{n}"));
            let (out, _) = self.call(&args, program, &self.tmux_args(socket, &argv_file));
            let exit = match &out {
                Ok(o) => o.status.code().map_or_else(|| "exit signal".to_string(), |code| format!("exit {code}")),
                Err(e) => self.scrub_err(&e.to_string()),
            };
            let text = Self::pane_text(&argv_file, |t| t.ends_with('\n'));
            let got = if text.is_empty() {
                "the pane wrote no file".to_string()
            } else {
                format!("the pane got \"{}\"", self.scrub_err(&text).escape_debug())
            };
            let expanded = match text.as_str() {
                t if t == format!("{EXPANDED}\n") => "yes (the variable had the value \"expanded\")",
                t if t == format!("{PROBE}\n") => "no",
                _ => "not known",
            };
            lines.push(format!("18.{c}.7 info control call with no --expand-environment=no ({shown}): {exit}; {got}; systemd-run expanded the argument {PROBE}: {expanded}"));
        }
    }

    /// An argument list as one line: an argument with a space or with no character is in single quotes.
    fn shown_args(args: &[String]) -> String {
        let quoted: Vec<String> = args.iter().map(|a| if a.is_empty() || a.contains(' ') { format!("'{a}'") } else { a.clone() }).collect();
        quoted.join(" ")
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

    /// The scrub rules on sample text. It starts no process.
    #[test]
    fn scrub_removes_the_names_of_the_run_and_of_the_machine() {
        let private = vec![("/srv/ann".to_string(), "HOME"), ("box7".to_string(), "HOST"), ("ann".to_string(), "USER")];
        let run = Run {
            systemd_run: Path::new("/bin/systemd-run"),
            slice: "zygopw18t4242.slice",
            dir: Path::new("/tmp/zygo-pw18-ab12"),
            scopes: RefCell::new(Vec::new()),
            private,
        };
        assert_eq!(run.scrub("-S /tmp/zygo-pw18-ab12/s1 --slice=zygopw18t4242.slice"), "-S DIR/s1 --slice=SLICE");
        // A recorded error text: also the home folder, the host name and the user name.
        let err = "Failed to start zygopw18t4242.slice for ann on box7: /srv/ann/.config/systemd, /tmp/zygo-pw18-ab12/s1";
        assert_eq!(run.scrub_err(err), "Failed to start SLICE for USER on HOST: HOME/.config/systemd, DIR/s1");
        assert_eq!(run.scrub(err), "Failed to start SLICE for ann on box7: /srv/ann/.config/systemd, DIR/s1");
        // A cgroup line: one letter for each scope, and no digit in another part.
        let base = "0::/user.slice/user-1000.slice/user@1000.service/zygopw18t4242.slice";
        let scrubbed = "N::/user.slice/user-N.slice/user(at)N.service/SLICE";
        assert_eq!(run.scrub_cgroup(&format!("{base}/run-p12-i34.scope")), format!("{scrubbed}/SCOPE-A(run-p)"));
        assert_eq!(run.scrub_cgroup(&format!("{base}/tmux-spawn-0a1b-22.scope")), format!("{scrubbed}/SCOPE-B(tmux-spawn)"));
        assert_eq!(run.scrub_cgroup(&format!("{base}/run-p12-i34.scope")), format!("{scrubbed}/SCOPE-A(run-p)"));
        // A last part that is not a scope: the path of a process outside the slice.
        assert_eq!(run.scrub_cgroup("0::/user.slice/user-1000.slice/user@1000.service"), "N::/user.slice/user-N.slice/user(at)N.service");
        assert_eq!(run.scrub_cgroup("0::/user.slice/user-1000.slice/session-27.scope"), "N::/user.slice/user-N.slice/SCOPE-C(session)");
        assert_eq!(run.scrub_cgroup("12:pids:"), "N:pids:");
        assert_eq!(run.scrub_cgroup(""), "");
        assert_eq!(digits_to_n("a1b22c333"), "aNbNcN");
    }

    #[test]
    #[ignore = "measurement: needs a systemd user manager and tmux; run by hand"]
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
        let run = Run { systemd_run: &systemd_run, slice: &slice, dir: &dir, scopes: RefCell::new(Vec::new()), private: private_names() };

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
                // The control call, with the first tmux only.
                let socket = dir.join("s4");
                guard.servers.push((tmux_program.clone(), socket.clone()));
                run.control(&tmux_program, &socket, c, 4, candidate, &mut lines);
                guard.kill_servers();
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
        text.push_str(&format!("{DIFFERENCES}\n"));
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
