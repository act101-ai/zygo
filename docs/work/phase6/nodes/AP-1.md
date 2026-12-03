# AP-1 — The record of premise PA5 exists: the role names that Claude Code sends in login mode

**Size:** 2 🥟. Risk: a fail of PA5 changes AP-8 (vendor model ids and a session table, by a new ledger row).
**Spec:** auth providers design A§7 (PA5), A§5.4 (last item), A§9 (last item); D4
**Files:** `scripts/premises/live-login-roles.sh`, `scripts/premises/scrub.py`, `scripts/premises/scrub_test.py`, `scripts/check-premises.sh`, `fixtures/claude-code/live/pa5/`, `crates/zygo-launch/tests/login_premise.rs`, `docs/premises.md`, `docs/live-checks.md`
**Consumes:** —
**Produces:** `fixtures/claude-code/live/pa5/result.json` (keys `premise`, `claude_code_version`, `date`, `result` = pass or fail, and for each of the cases `flag_model`, `slash_model`, `subagent_model` the `model` value that the request held), `PA5` (the row in `docs/premises.md`)
**Seams:** the script runs Claude Code with its own login and `ANTHROPIC_BASE_URL` set to a local recorder (the method of `scripts/premises/live-passthrough.sh`: real `HOME`, no key); the test reads the record only.
**Acceptance:** `cargo test --locked -p zygo-launch --test login_premise` → zero failures; the tests fail when the record is absent, when a case has no `model` value, when `result` does not follow from the three values, or when the record holds a string of the token form `sk-ant-`
**Premises:** PA5 passes (`lead`, `lead` and `code` arrive unchanged) → `result` is pass and AP-8 is built as written; PA5 fails → `result` is fail, the node is still done, and the controller adds the ledger row of A§7 before AP-8 starts; no Claude Code login on the machine, or the executor cannot run `claude` → the node is BLOCKED with that reason (D4); the recorder answers with a local reply, so the run spends no subscription quota beyond what Claude Code sends at start.
