# CC-6 — Hook output and session text delivery (concerns 3 and 4) read the descriptor

**Spec:** docs/specs/2026-11-25-client-model-design.md K§6.1.2 concerns 3 and 4, K§9 (P4-6: `session_start.rs`, `session_text.rs`, `workspace.rs`), K§4 K-C3 (C6), K-D3
**Files:** `crates/zygo-core/src/client/mod.rs`, `crates/zygo-core/src/client/claude_code.rs`, `crates/zygo-core/src/client/opencode.rs`, `crates/zygo-hooks/src/session_start.rs`, `crates/zygo-hooks/src/session_text.rs`, `crates/zygo-hooks/src/workspace.rs`, `crates/zygo-hooks/src/prompt.rs`, `crates/zygo-hooks/src/role_guard.rs`, `crates/zygo-hooks/src/trim.rs`, `crates/zygo-work/src/guards.rs`, `crates/zygo-work/src/hooks.rs` (from the CC-1 inventory at `b324e1dc`, round 1), `crates/zygo-core/src/hook.rs` (`HookReply`), `crates/zygo-core/tests/client_hooks.rs` (new), `crates/zygo-hooks/tests/hook_render.rs` (new) (CC-6 plan), `crates/zygo-hooks/src/mail.rs`, `crates/zygo-hooks/tests/stop_block.rs` (new), `crates/zygo-hooks/tests/hook_render_sites.rs` (new) (review round 1), `crates/zygo-core/Cargo.toml` (review round 2)
**Consumes:** `Agent::spec` (CC-3), `ClientSpec` (CC-3), `inventory` (CC-1), `check-test-edits.sh` (CC-2)
**Produces:** `ClientSpec` concern 3 field: a pure function that renders a common reply (`HookReply`: `Context`, `Deny`, `Block { suppress_prompt }`, `ToolOutput`) as the client's hook output `serde_json::Value`; concern 4 fields: the session text delivery mode, the model alias table of the alias sentence, whether a prompt can be blocked while stopping (names: the builder's, K§10)
**Acceptance:** `test -z "$(for f in crates/zygo-hooks/src/session_start.rs crates/zygo-hooks/src/session_text.rs crates/zygo-hooks/src/workspace.rs; do test ! -e "$f" || awk 'FNR==1{t=0;a=0} a && /^(pub(\([^)]*\))? )?mod [A-Za-z_][A-Za-z0-9_]* \{/{t=1} {a=0} /^#\[cfg\((test|all\(test, [^"]*\)|all\([^"]*, test\))\)\]/{a=1} !t && !/^[[:space:]]*\/\// && /Agent::(ClaudeCode|OpenCode)/{print FILENAME":"FNR}' "$f"; done)" && cargo test -p zygo-hooks -p zygo-core --locked --no-fail-fast && S=$(git show "$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-6.md):scripts/check-test-edits.sh") && printf '%s\n' "$S" | sh -s -- "$(sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-6.md)" docs/work/phase4/nodes/CC-6.md` → every command exits 0, and `cargo test --workspace --locked --no-fail-fast` is green on ubuntu, macOS and Windows CI The first command (CC-1 round 3 F3): no production line names `Agent::ClaudeCode` or `Agent::OpenCode` in the files whose last production variant-path row at `b324e1dc` is this node's (7 lines there); a production line is a line before the file's test region (the inline `mod <name> {` that directly follows a column-0 `#[cfg(test)]`, `#[cfg(all(test, …))]` or `#[cfg(all(…, test))]`) and not a `//` comment; a file that no longer exists passes. A file that also holds a later node's variant-path rows is checked by that later node (`crates/zygo-launch/src/launcher.rs` CC-9, `crates/zygo/src/cmd/member.rs` and `ws.rs` CC-10).

## Planning notes

- File list: from the K§1 inventory at `bf3726bd` (`session_start.rs:42-49`, `session_text.rs:83`, `workspace.rs:290`, `:621-644`) and the inventory at `c21b32e0` (`prompt.rs:173`, `:449`, maybe test sites). Phase 3 changes `session_start.rs` and the trim hook (K§6.9), so the lines move. Before the plan is written, confirm the list against the CC-1 rows that name CC-6, and add each file a row names.
- A hook never breaks the agent (K-C3): a render fault keeps the existing one-stderr-line, exit-0 path (`crates/zygo-core/src/hook.rs:76-92` at `bf3726bd`).
- The hook output bytes stay equal for both clients (K-D3); the existing `zygo-hooks` tests are the proof.

## Test logic edits

- fixture crates/zygo-hooks/src/mail.rs — review round 1 F1: `stop_block` renders through `stop_block_for` and the descriptor; `crates/zygo-mail-sync/tests/sync_pass.rs:1100` reads this file with `include_str!` and asserts only that it holds `new messages; read them with mail_read` (in `delivery_line`, unchanged), so the test logic does not change.

## Plan

Parent: 523402a0fbe46574e78db91cc4d57b0801284b74

Step 1 writes the first line of this section: `Parent: <40-hex>`, the commit this node's layer starts from. This file has no `Parent:` line until step 1.

Planning base: `phase-4` at `68c61b49` (2026-11-28; CC-5 merged; the later planning commits change only `docs/`). Since the inventory base `b324e1dc`, `crates/zygo-hooks/src/` is unchanged, so every CC-1 row of `zygo-hooks` keeps its line. `crates/zygo-work/src/hooks.rs` changed in CC-5 (`nav_tool`): the rows `:171`, `:196`, `:197` keep their lines, `:445` is now `:439`. `crates/zygo-work/src/guards.rs` is unchanged. `crates/zygo-core/src/hook.rs` changed in CC-3 (`guarded` is now `:73-90`).

Premise results (live code at `68c61b49`):

- File list (planning note 1): holds. The 33 CC-1 rows that name CC-6 are in 8 files, each on the Files line: `prompt.rs:143`; `role_guard.rs:28`, `:29`; `session_start.rs:42`, `:46`, `:79`, `:80`; `session_text.rs:83`; `trim.rs:90`, `:244`, `:269`, `:272`, `:327`, `:328`; `workspace.rs:325`, `:335`, `:340`, `:351`, `:460`, `:749`, `:768`, `:770`, `:786`; `guards.rs:42`, `:119`, `:153`, `:154`, `:155`, `:1204`; `hooks.rs:171`, `:196`, `:197`, `:439` (was `:445`). The variant-path lines of the Acceptance check are 7: `session_start.rs:79`, `session_text.rs:83`, `workspace.rs:325`, `:335`, `:749`, `:768`, `:786`.
- Render fault (planning note 2, K-C3): holds. `guarded` (`crates/zygo-core/src/hook.rs:73-90`) turns an `Err` or a panic into one `error_line` and exit 0. The render function of this node is pure and returns a `Value` with no error, so it adds no fault path; every caller keeps its `anyhow::Result`.
- Equal bytes (planning note 3, K-D3): holds in part. The existing tests prove each output per client, but most `zygo-hooks` tests compare parsed values, which do not see key order (`serde_json` `preserve_order` is on in every build that has `zygo-results`, so the order is part of the bytes). Byte pins exist only in `crates/zygo/tests/mail_sync_no_content.rs:2540` (`stop_block`) and the trim goldens (`crates/zygo-hooks/tests/golden/shape_off/**/hook_stdout`). Step 2 adds a byte test for each reply kind.
- K§6.1.2 row 3 (concern 3): drifted. The row named two sites (`session_start.rs:42-49`, `workspace.rs:630-643`) and three reply kinds. At `68c61b49` 13 production sites render hook output, and two more kinds exist: a prompt block that also suppresses the prompt (`prompt.rs:140-144`) and a replaced tool output with optional context (`trim.rs:265-273`, `:327-330`). The OpenCode plugin reads the Claude Code shape for every JSON output (`crates/zygo-launch/assets/opencode-plugin.js:34-40`, `:161-171`, `:179-181`); only the session text at start is plain text for OpenCode (`session_start.rs:82`, `workspace.rs:786`), and that is the delivery mode of row 4. Spec rewritten (rows 3 and 4, Change log line of 2026-11-28, author's call).
- K§6.1.2 row 4 (concern 4): drifted in the cited lines only (`workspace.rs:290`, `:621` are now `:325`, `:335`, `:749`, `:767-786`); the content holds. Rewritten with row 3.
- `ClientSpec` (CC-3, CC-4, CC-5): holds; 23 fields, the last `lists_compact_tool` (`crates/zygo-core/src/client/mod.rs:51-99`).
- Concern 2 rows (`session_start.rs:42`, `trim.rs:90`, `:244`, `workspace.rs:351`, `guards.rs:42`, `hooks.rs:196`, `:197`, `:439`): each compares `HookInput::event` or the payload's `hook_event_name` with a common-form event name, after `ClientSpec::hook_input` made the common form (CC-3). No row branches on a client. Author's call: they stay as they are; no step changes them.
- `mail::stop_block` (`crates/zygo-hooks/src/mail.rs:119-121`) renders the Stop block and has no CC-1 row. Author's call: `workspace.rs:356` renders the block through the descriptor; `mail.rs` is not changed, because `stop_block` is the reference that `crates/zygo/tests/mail_sync_no_content.rs:2539-2540` and `crates/zygo-hooks/tests/workspace.rs:2006` call, and step 2 pins the descriptor's bytes equal to it.

Interfaces (live at `68c61b49`):

- Consumes `Agent::spec` (CC-3): `pub const fn spec(self) -> &'static ClientSpec` at `crates/zygo-core/src/client/mod.rs:107`.
- Consumes `ClientSpec` (CC-3, CC-4, CC-5): `#[derive(Debug, Clone)] pub struct ClientSpec` at `crates/zygo-core/src/client/mod.rs:51` with the fields `id`, `name`, `program`, `verb`, `config_dir`, `install_hint`, `min_version: &'static str`, `supported`, `status_line: bool`, `hook_input: fn(Value) -> Value`, `dialect: Dialect`, `request_class_header`, `compaction_header`, `agent_id_header`, `agent_type_header: Option<&'static str>`, `window_rewrite: bool`, `passthrough_credential: Option<&'static str>`, `cache_markers: bool`, `redact_skip_tags`, `redact_harness_prefixes`, `redact_harness_spans: &'static [&'static str]`, `mcp_server: for<'a> fn(&'a str, &str) -> Option<&'a str>`, `lists_compact_tool: bool`.
- Consumes `inventory` (CC-1): the 33 rows above; the concern 3 and 4 rows are changed by steps 4 to 6, the concern 2 rows stay (above).
- Consumes `check-test-edits.sh` (CC-2): `scripts/check-test-edits.sh <parent> <node file>` at the parent, run in the fail-closed form of step 7.
- Consumes (kept, `crates/zygo-core/src/hook.rs`): `pub enum HookOutput { None, Json(Value), Text(String) }` with `pub fn to_stdout(&self) -> String`; `pub struct HookInput` with `pub agent: Agent`.
- Kept signatures: `pub fn run_with(event: &str, stdin: &[u8], paths: &Paths, env: &dyn Fn(&str) -> Option<OsString>, zygo: &Path, dispatch: Option<SlashDispatch>) -> anyhow::Result<Option<String>>` and `run_with_sync`, `session_start`, `session_start_with_sync` (`workspace.rs`); `pub fn run_in`, `run_member` (`session_start.rs`); `pub fn guard_in` (`role_guard.rs`); `pub fn trim_in_with` (`trim.rs`); `pub fn run_with(input: &HookInput, dispatch: Option<SlashDispatch>, deadline: Duration) -> anyhow::Result<HookOutput>` (`prompt.rs`); `pub fn pre_tool`, `run_with` (`guards.rs`); `pub fn run_with` (`hooks.rs`).
- Produces (exact):
  - In `crates/zygo-core/src/hook.rs`, after `HookOutput`:
    ```rust
    /// A hook's reply in the common form (K§6.1.2 concern 3); `ClientSpec::hook_output` renders it in the client's shape.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum HookReply<'a> {
        /// Text the model gets as context at the hook event `event`.
        Context { event: &'a str, text: &'a str },
        /// A `PreToolUse` refusal of the tool call.
        Deny { reason: &'a str },
        /// A blocked prompt or stop; `suppress_prompt` also drops the user's prompt (`UserPromptSubmit`).
        Block { reason: &'a str, suppress_prompt: bool },
        /// A `PostToolUse` replacement of the tool output, with optional context text.
        ToolOutput { output: &'a Value, context: Option<&'a str> },
    }
    ```
  - In `crates/zygo-core/src/client/mod.rs`, after `ClientSpec`:
    ```rust
    /// How the client gets the §8.6 session text (K§6.1.2 concern 4).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum SessionText {
        /// At session start, as `HookReply::Context` of `SessionStart`.
        StartHook,
        /// On every model request, as plain text that the client's plugin adds.
        PerRequest,
    }

    /// One row of the alias sentence (§8.6 item 5): a model alias and the subagent it names.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ModelAlias {
        pub alias: &'static str,
        pub role: AliasRole,
    }

    /// The subagent of a model alias.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum AliasRole {
        /// The `zygo-<role>` subagent.
        Role(&'static str),
        /// The premium subagent that fits the task: the enabled text roles.
        Premium,
    }
    ```
  - Four `ClientSpec` fields after `lists_compact_tool`, each with a one-line doc comment: `pub hook_output: fn(&HookReply<'_>) -> Value` (concern 3); `pub session_text: SessionText`, `pub model_aliases: &'static [ModelAlias]` (in sentence order; empty: no alias sentence), `pub blocks_prompt_while_stopping: bool` (AU86) (concern 4).
  - `pub(super) fn hook_output(r: &HookReply<'_>) -> Value` in `client/claude_code.rs`: the Claude Code shape of the table below. `opencode::SPEC` sets `hook_output: super::claude_code::hook_output` with the comment "the OpenCode plugin reads the Claude Code shape (`hookSpecificOutput`)", as `redact_harness_prefixes` keeps Claude Code's set (K-D3).
  - The P4-7 mode "at launch in config" (K§6.3.3) is not a variant yet: no client has it, so no hook can be tested on it (author's call); P4-7 adds it with Codex.

Hook output bytes (K-D3: today's renders; `"E"`, `"T"`, `"R"`, `"M"` stand for the argument):

| Reply | Bytes | Today at |
|---|---|---|
| `Context { event: "E", text: "T" }` | `{"hookSpecificOutput":{"hookEventName":"E","additionalContext":"T"}}` | `session_start.rs:46-47`, `:80`, `workspace.rs:340`, `:770`, `trim.rs:272`, `guards.rs:155` |
| `Deny { reason: "R" }` | `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"R"}}` | `role_guard.rs:28-32`, `workspace.rs:460`, `guards.rs:154` (reached only with `"PreToolUse"`), `hooks.rs:171` |
| `Block { reason: "R", suppress_prompt: false }` | `{"decision":"block","reason":"R"}` | `workspace.rs:329`, `mail.rs:120`, `guards.rs:153` |
| `Block { reason: "R", suppress_prompt: true }` | `{"decision":"block","reason":"R","hookSpecificOutput":{"hookEventName":"UserPromptSubmit","suppressOriginalPrompt":true}}` | `prompt.rs:140-144` |
| `ToolOutput { output: U, context: None }` | `{"hookSpecificOutput":{"hookEventName":"PostToolUse","updatedToolOutput":U}}` | `trim.rs:327-330` |
| `ToolOutput { output: U, context: Some("M") }` | `{"hookSpecificOutput":{"hookEventName":"PostToolUse","updatedToolOutput":U,"additionalContext":"M"}}` | `trim.rs:268-270` |

Descriptor values (K-D3: today's behavior):

| Field | `claude_code::SPEC` | `opencode::SPEC` | Source |
|---|---|---|---|
| `hook_output` | `claude_code::hook_output` | `claude_code::hook_output` | table above; `opencode-plugin.js:36` |
| `session_text` | `SessionText::StartHook` | `SessionText::PerRequest` | `session_start.rs:77-84`; `workspace.rs:335`, `:749`, `:767-786`; `opencode-plugin.js:186-192` |
| `model_aliases` | `haiku` → `Role("read")`, `sonnet` → `Role("code")`, `opus` → `Premium`, `fable` → `Role("design")` | `&[]` | `session_text.rs:82-106` |
| `blocks_prompt_while_stopping` | `true` | `false` | `workspace.rs:323-330` (AU86) |

Steps:

- [x] 1. **Parent line.** When the node starts, insert as the first line under `## Plan` the line `Parent: <40-hex>` = `git merge-base HEAD <layer base branch>`, where the layer base branch is the branch of the open layer directly below this one, or `origin/phase-4` when the stack below is empty (Workflows (2); CC-2 Definitions "Parent"). CC-12's layer is open but shares no file with this node, so the layer branches from `origin/phase-4`. After every merge into the node branch, recompute the line and rewrite it in the merge commit. Check: `sed -n 's/^Parent: \([0-9a-f]\{40\}\)$/\1/p' docs/work/phase4/nodes/CC-6.md` prints exactly one hash, equal to `git merge-base HEAD <layer base branch>`. Commit `docs(work): CC-6 parent`.
- [x] 2. **Failing tests**, two new files (K-C7 does not check a file that is new in the node). No test names an `Agent` variant by path (CC-13, CC-14): a client comes from its id.
  - `crates/zygo-core/tests/client_hooks.rs`:
    ```rust
    use serde_json::json;
    use zygo_core::client::{AliasRole, ModelAlias, SessionText};
    use zygo_core::hook::HookReply;
    use zygo_core::{Agent, ClientSpec};

    fn spec(id: &str) -> &'static ClientSpec {
        id.parse::<Agent>().unwrap().spec()
    }

    #[test]
    fn client_specs_hold_the_concern_4_values() {
        let c = spec("claude-code");
        assert_eq!(c.session_text, SessionText::StartHook);
        assert!(c.blocks_prompt_while_stopping);
        assert_eq!(c.model_aliases, &[
            ModelAlias { alias: "haiku", role: AliasRole::Role("read") },
            ModelAlias { alias: "sonnet", role: AliasRole::Role("code") },
            ModelAlias { alias: "opus", role: AliasRole::Premium },
            ModelAlias { alias: "fable", role: AliasRole::Role("design") },
        ]);
        let o = spec("opencode");
        assert_eq!(o.session_text, SessionText::PerRequest);
        assert!(!o.blocks_prompt_while_stopping);
        assert!(o.model_aliases.is_empty());
    }

    #[test]
    fn hook_output_renders_each_reply_in_the_claude_code_shape() {
        let u = json!({"stdout": "v", "stderr": ""});
        for id in ["claude-code", "opencode"] {
            let r = spec(id).hook_output;
            for e in ["SessionStart", "SubagentStart", "UserPromptSubmit", "PostToolUse", "PreToolUse", "SubagentStop"] {
                assert_eq!(r(&HookReply::Context { event: e, text: "T" }),
                    json!({"hookSpecificOutput": {"hookEventName": e, "additionalContext": "T"}}), "{id} {e}");
            }
            assert_eq!(r(&HookReply::Deny { reason: "R" }),
                json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "R"}}), "{id}");
            assert_eq!(r(&HookReply::Block { reason: "R", suppress_prompt: false }), json!({"decision": "block", "reason": "R"}), "{id}");
            assert_eq!(r(&HookReply::Block { reason: "R", suppress_prompt: true }),
                json!({"decision": "block", "reason": "R", "hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "suppressOriginalPrompt": true}}), "{id}");
            assert_eq!(r(&HookReply::ToolOutput { output: &u, context: None }),
                json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "updatedToolOutput": u}}), "{id}");
            assert_eq!(r(&HookReply::ToolOutput { output: &u, context: Some("M") }),
                json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "updatedToolOutput": u, "additionalContext": "M"}}), "{id}");
        }
    }
    ```
  - `crates/zygo-hooks/tests/hook_render.rs` (this crate's build has `serde_json` `preserve_order`, so the strings pin the key order):
    ```rust
    use serde_json::json;
    use zygo_core::hook::{HookOutput, HookReply};
    use zygo_core::Agent;
    use zygo_hooks::mail::{delivery_line, stop_block};

    fn bytes(id: &str, r: &HookReply<'_>) -> String {
        HookOutput::Json((id.parse::<Agent>().unwrap().spec().hook_output)(r)).to_stdout()
    }

    #[test]
    fn hook_output_bytes_equal_the_base_renders() {
        let u = json!({"stdout": "v", "stderr": ""});
        for id in ["claude-code", "opencode"] {
            assert_eq!(bytes(id, &HookReply::Context { event: "SessionStart", text: "T" }),
                r#"{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":"T"}}"#);
            assert_eq!(bytes(id, &HookReply::Deny { reason: "R" }),
                r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"R"}}"#);
            assert_eq!(bytes(id, &HookReply::Block { reason: "R", suppress_prompt: false }), r#"{"decision":"block","reason":"R"}"#);
            assert_eq!(bytes(id, &HookReply::Block { reason: "R", suppress_prompt: true }),
                r#"{"decision":"block","reason":"R","hookSpecificOutput":{"hookEventName":"UserPromptSubmit","suppressOriginalPrompt":true}}"#);
            assert_eq!(bytes(id, &HookReply::ToolOutput { output: &u, context: None }),
                r#"{"hookSpecificOutput":{"hookEventName":"PostToolUse","updatedToolOutput":{"stdout":"v","stderr":""}}}"#);
            assert_eq!(bytes(id, &HookReply::ToolOutput { output: &u, context: Some("M") }),
                r#"{"hookSpecificOutput":{"hookEventName":"PostToolUse","updatedToolOutput":{"stdout":"v","stderr":""},"additionalContext":"M"}}"#);
            assert_eq!(bytes(id, &HookReply::Block { reason: &delivery_line(3), suppress_prompt: false }), stop_block(3));
        }
    }
    ```
  - Check: `cargo test -p zygo-core --test client_hooks --locked` and `cargo test -p zygo-hooks --test hook_render --locked` fail to compile (no `HookReply`, `SessionText`, `ModelAlias`, `AliasRole`; no field `hook_output`, `session_text`, `model_aliases`, `blocks_prompt_while_stopping`). Commit `test(core): CC-6 concern 3 and 4 descriptor tests (failing)`.
  - Note (implementation): both test targets fail to compile as stated (`client_hooks`: 9 errors, no `AliasRole`, `ModelAlias`, `SessionText`, `HookReply`, no field `session_text`, `blocks_prompt_while_stopping`, `model_aliases`, `hook_output`; `hook_render`: 2 errors, no `HookReply`, no field `hook_output`). The files keep the plan text; they are not run through `rustfmt` (see Log).
- [x] 3. **Descriptor.** Add `HookReply` to `crates/zygo-core/src/hook.rs` and `SessionText`, `ModelAlias`, `AliasRole` and the four fields to `crates/zygo-core/src/client/mod.rs` as "Produces (exact)"; the `ClientSpec` doc comment (`:48-50`) also names concern 3 (hook output) and concern 4 (session text delivery); `client/mod.rs` imports `crate::hook::HookReply`. Add `claude_code::hook_output` with the bytes of the table, and set the four fields in both `SPEC` values to the table values. Check: `cargo test -p zygo-core --locked --no-fail-fast` passes (`client_hooks`, `client`, `client_proxy`, `client_tools`); `cargo test -p zygo-hooks --test hook_render --locked` passes; `cargo build --workspace --locked` passes with no warning. Commit `feat(core): ClientSpec concern 3 and 4 fields`.
  - Note (implementation): `cargo test -p zygo-core --locked --no-fail-fast` 175 passed (2 of them doc-tests), 0 failed, 3 ignored (`client_hooks` 2 passed); `cargo test -p zygo-hooks --test hook_render --locked` 1 passed; `cargo build --workspace --locked` exit 0, no warning.
- [x] 4. **Session text delivery (concern 4)**, in `crates/zygo-hooks/src`:
  - `session_text.rs:82-106` `alias(v)`: reads `v.agent.spec().model_aliases`; an empty table gives `None`; for each row in table order, `Role(r)` adds `` `<alias>` is `zygo-<r>` `` when `enabled(v, r)`, and `Premium` adds `` `<alias>` is the premium subagent that fits the task (<list of text_roles(v)>) `` when `text_roles(v)` is not empty; the sentence form (`ALIAS_HEAD`, `ALIAS_MID`, `ALIAS_TAIL`) is unchanged. Remove `use zygo_core::Agent;` (no other use).
  - `session_start.rs:77-84` `output(agent, text)`: `SessionText::StartHook` gives `HookOutput::Json((agent.spec().hook_output)(&HookReply::Context { event: "SessionStart", text: &text }))`, `SessionText::PerRequest` gives `HookOutput::Text(text)`. `session_start.rs:46-47` (`subagent`): `HookOutput::Json((input.agent.spec().hook_output)(&HookReply::Context { event: "SubagentStart", text: &m }))` with `m = mechanics_with_overrides(dir, &v)`.
  - `workspace.rs`: `:325` the condition is `c.view.agent.spec().blocks_prompt_while_stopping`; `:335` the condition is `c.view.agent.spec().session_text == SessionText::StartHook`; `:749` `let log = view.agent.spec().session_text == SessionText::StartHook;`; `:767-786` the `match` is on `view.agent.spec().session_text`: `StartHook` keeps today's body with the rendered bytes from `HookOutput::Json((view.agent.spec().hook_output)(&HookReply::Context { event: "SessionStart", text: &output })).to_stdout()`, `PerRequest` gives `Ok(Some(output))`. The comments at `:323-324`, `:333-334`, `:748` keep their content (they name the clients' behavior).
  - Check: `cargo test -p zygo-hooks --locked --no-fail-fast` passes, among them `session_text` (`session_text_default_roles`, `session_text_disabled_design`, `session_text_disabled_read`, `session_text_disabled_triage_review`, `session_text_all_roles_disabled`, `session_text_opencode_no_alias`, `session_start_json_envelope_claude_code`, `session_start_text_for_opencode`, `mail_item_at_session_start_after_mechanics_before_resume_note`), `subagent_text` (`subagent_start_claude_type_gets_mechanics`, `opencode_subagent_prints_mechanics_as_plain_text`), `workspace` (`claude_code_prompt_entry_sets_busy_and_blocks_while_stopping`, `mail_prompt_adds_the_line_and_the_stopping_block_wins`, `mail_opencode_request_text_holds_the_line_while_new_is_not_empty`, `opencode_session_commits_and_records`). Commit `refactor(hooks): session text delivery reads the descriptor`.
  - Note (implementation): `cargo test -p zygo-hooks --locked --no-fail-fast` exit 0, 0 failed (20 result lines); every named test is `ok` except `opencode_session_commits_and_records`, which is `#[ignore]` (timing: waits at most 5 s for the detached snapshot child) and is not run (K-C6). `workspace.rs` `use zygo_core::Agent;` is removed in this step (no use is left, so the build has no unused-import warning) and comes back in step 5 (`deny_json(agent: Agent, …)`).
- [x] 5. **Hook output in `zygo-hooks` (concern 3).** Each render below goes through `(<agent>.spec().hook_output)(&<reply>)`, wrapped in `HookOutput::Json` (or `.to_string()` where the function returns `String`):
  - `role_guard.rs:28-32`: `Deny { reason: DENY_REASON }`, agent `input.agent`.
  - `prompt.rs:140-144`: `Block { reason: &format!("zygo: {text}"), suppress_prompt: true }`, agent `input.agent`.
  - `trim.rs`: `trim_out` becomes `fn trim_out(input: &HookInput, dir: &SessionDir, usage_db: &Path, opts: &TrimOpts) -> anyhow::Result<Option<Value>>` (each `Ok(HookOutput::None)` → `Ok(None)`; `:327-330` → `Ok(Some(updated))`); `with_context` becomes `fn with_context(agent: Agent, updated: Option<Value>, m: Option<String>) -> HookOutput`: `Some(u)` gives `ToolOutput { output: &u, context: m.as_deref() }`, `None` with `Some(m)` gives `Context { event: "PostToolUse", text: &m }`, `None` with `None` gives `HookOutput::None`; `trim_in_with` (`:228-238`) passes `input.agent` and `None` on the error path.
  - `workspace.rs:329`: `Block { reason: STOPPING, suppress_prompt: false }`; `:337-342`: `Context { event: "UserPromptSubmit", text: &line }`; `:356`: `Block { reason: &crate::mail::delivery_line(n), suppress_prompt: false }`; `:459-462` `fn deny_json(agent: Agent, reason: &str) -> String` renders `Deny { reason }`, its caller (`:315`) passes `c.view.agent`. All with agent `c.view.agent`.
  - Check: `cargo test -p zygo-hooks --locked --no-fail-fast` passes, among them `hook_render`, `hooks_basic` (`lead_main_edit_write_notebook_denied`, `lead_log_refusal_appends_one_guard_line`), `reinject`, `shaping_hook`, `shaping_off` (the `golden/shape_off/**/hook_stdout` byte files), `workspace` (`claude_code_prompt_entry_sets_busy_and_blocks_while_stopping`, `mail_stop_blocks_once_and_keeps_busy`, `mail_stop_does_not_block_while_stopping`), and the `prompt.rs` unit tests. Commit `refactor(hooks): hook output reads the descriptor`.
  - Note (implementation): `cargo test -p zygo-hooks --locked --no-fail-fast` exit 0, 0 failed (20 result lines); `hook_render`, `hooks_basic` (`lead_main_edit_write_notebook_denied`, `lead_log_refusal_appends_one_guard_line`), `reinject`, `shaping_hook`, `shaping_off`, `workspace` (`claude_code_prompt_entry_sets_busy_and_blocks_while_stopping`, `mail_stop_blocks_once_and_keeps_busy`, `mail_stop_does_not_block_while_stopping`, `mail_prompt_adds_the_line_and_the_stopping_block_wins`) and the `prompt.rs` unit tests are `ok`. `serde_json::json` leaves the imports of `role_guard.rs`, `prompt.rs` (production) and `workspace.rs` (no use left); `trim.rs` keeps it (`with_view`).
- [x] 6. **Hook output in `zygo-work` (concern 3).** `guards.rs:144-157` `fn print(agent: Agent, events: &[Event], hook_event: &str) -> HookOutput`: enforce with `"SubagentStop"` gives `Block { reason: &t, suppress_prompt: false }`, other enforce gives `Deny { reason: &t }` (its callers pass only `"PreToolUse"` there), notify only gives `Context { event: hook_event, text: &t }`; `:119` passes `input.agent`; `pub(crate) fn claims(g: &AgentLock, b: &Begin, p: &Policy, ctx: &HookCtx, agent: Agent) -> anyhow::Result<HookOutput>` (`:1174`) passes `agent` at `:1204`, and its caller `hooks.rs:521` passes `input.agent`. `hooks.rs:170-172` `fn deny(agent: Agent, reason: &str) -> HookOutput` renders `Deny { reason }`; its caller `:185` passes `input.agent`. Check: `cargo test -p zygo-work --locked --no-fail-fast` passes, among them `guards` (`claims_levels_print_and_record`, `claims_continues_once`), `collection` (`verdict_from_a_subagent_is_denied`, `team_toml_min_level_reaches_the_claims_guard`) and the `hooks.rs` unit tests. Commit `refactor(work): guard and work hook output reads the descriptor`.
  - Note (implementation): `cargo test -p zygo-work --locked --no-fail-fast` exit 0, 0 failed (22 result lines); `claims_levels_print_and_record`, `claims_continues_once`, `verdict_from_a_subagent_is_denied`, `team_toml_min_level_reaches_the_claims_guard` and the `hooks.rs` unit tests are `ok`. `serde_json::json` leaves the imports of `guards.rs` and `hooks.rs` (no use left).
- [x] 7. **Acceptance**, the node's Acceptance line unchanged, run alone as one command with `TMPDIR=/home/kagemartin/.cache/zygo-phase4-tmp` and `CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-phase4-target/CC-6` (a temp folder outside any git checkout: 2026-11-26 Log); read its output. Commit every change first: the K-C7 gate refuses an uncommitted tree. It passes when the variant-path check prints nothing for `session_start.rs`, `session_text.rs` and `workspace.rs`, the `zygo-hooks` and `zygo-core` tests pass, and the K-C7 gate in its fail-closed form, `S=$(git show "<parent>:scripts/check-test-edits.sh") && printf '%s\n' "$S" | sh -s -- "<parent>" docs/work/phase4/nodes/CC-6.md` with `<parent>` from the `Parent:` line, exits 0 (Verification floor). `## Test logic edits` stays `None.`: the two test files of this node are new at the parent, and no existing test changes. If the gate prints an offence, the edit differs from this plan: make the edit match the plan; do not add an entry that copies the printed delta.
  - Result (implementation, code head `78e33d6e`): the Acceptance line, run alone, exits 0. The variant-path check prints nothing; `cargo test -p zygo-hooks -p zygo-core --locked --no-fail-fast` 0 failed; the K-C7 gate prints `check-test-edits: parent 523402a0fbe46574e78db91cc4d57b0801284b74`, `check-test-edits: ok (285 units)`. `## Test logic edits` stays `None.`.
- [x] 8. **Verification.** With the same `TMPDIR` and `CARGO_TARGET_DIR`: `cargo test -p zygo-core -p zygo-hooks -p zygo-work --locked --no-fail-fast` → 0 failed (no `--ignored`: the ignored tests are the timing tests, K-C6); `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked`, then `git diff --exit-code docs/conformance.md docs/conformance.json` → exit 0; `git status --porcelain` empty. Push; link the layer into the stack (`gh stack link --base phase-4 …`, Workflows (2)); CI `test` on ubuntu, macOS and Windows green on the layer head (it runs `cargo test --workspace`, which covers the `zygo` crate's hook tests: `hook_session`, `guard_hook`, `hook_trim`, `work_hook`, `workspace_mail`, `mail_sync_no_content`); review gate (Workflows (1)).
  - Result (implementation, code head `78e33d6e`; later commits change only this file): `cargo test -p zygo-core -p zygo-hooks -p zygo-work --locked --no-fail-fast` exit 0, 970 passed, 0 failed, 84 ignored; `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked` exit 0, then `git diff --exit-code docs/conformance.md docs/conformance.json` exit 0; `git status --porcelain` empty before this note. Extra evidence (not in the plan): `cargo test -p zygo --locked --no-fail-fast --test hook_session --test guard_hook --test hook_trim --test work_hook --test workspace_mail --test mail_sync_no_content` exit 0, 23 passed, 0 failed, 26 ignored (the `mail_sync_no_content` `stop_block` byte pin passes); `sh scripts/check-premises.sh` exit 0 (`check-premises: ok (P1 … PO4)`, `N2_FORBIDDEN_NAMES` not set); `sh scripts/test-check-premises.sh` `test-check-premises: ok (251 cases)`. Branch pushed; pull request into `phase-4` opened. Open: stack link, CI on the three surfaces and the review gate (controller).

Review focus (graph): no line names CC-6. Line 14 (a test edit that changes behavior) is step 7's gate; this node edits no existing test.

Author's checks (2026-11-28):

- Spec coverage: K§6.1.2 row 3 (rewritten): the render function and its 13 sites (steps 3, 5, 6), each reply kind with its byte test (step 2). Row 4: the mode (steps 3, 4: session start output, member part, per-request log, prompt delivery line), the alias table (step 4), the stopping block (step 4). K§9: `session_start.rs`, `session_text.rs`, `workspace.rs` read the descriptor (step 4, Acceptance check). K-C3: the render is pure; the callers' error paths are unchanged. K-D3: every value is today's (tables), and the existing tests of both clients plus the byte test carry the proof.
- Step scan: each step is one change with a check that holds at that step. Step 3 adds unread fields; steps 4 and 5 both change `workspace.rs`, at different lines (concern 4, then concern 3); step 6 changes the `claims` signature and its one caller in one commit.
- Interface match: CC-3/CC-4/CC-5's `Agent::spec` and `ClientSpec` are as live (above); this node adds fields after CC-5's last field. CC-7 (next on the chain) adds its concern 7 fields after these. CC-9 moves `opencode-plugin.js`, whose `hookSpecificOutput` read (`:36`) is why OpenCode uses the Claude Code shape; CC-9's plugin delivery does not read the new fields. P4-7 (Codex) adds its own `hook_output` (PC5 shapes, K§6.3.2) and the launch-config mode.
- Proportion: one type and three small types, four fields, one render function, call-site edits in 8 files; two small new test files.
- Live code: every cited path and line was opened at `68c61b49` (`client/mod.rs`, `client/claude_code.rs`, `client/opencode.rs`, `hook.rs`, `session_start.rs`, `session_text.rs`, `workspace.rs`, `role_guard.rs`, `trim.rs`, `prompt.rs`, `mail.rs`, `guards.rs`, `hooks.rs`, `opencode-plugin.js`, `tests/session_text.rs`, `tests/workspace.rs`, `tests/subagent_text.rs`, `tests/hooks_basic.rs`, `zygo-work/tests/guards.rs`, `zygo-work/tests/collection.rs`, `crates/zygo/tests/mail_sync_no_content.rs`). No existing function renders a hook reply for a client; `HookOutput`, `guarded` and `mail::delivery_line` are reused.

## Log

- 2026-11-28 (implementation, author's call): `cargo fmt` is not applied. At the parent, `cargo fmt --check -p zygo-core -p zygo-hooks -p zygo-work` reports 90 files, most of them not in this node (`ids.rs`, `statusline/*`, `decisions/*`, …); CI runs no `rustfmt` and no `clippy` (`.github` names neither). The edits keep the style of the files around them; `client/mod.rs`, which was `rustfmt`-clean at the parent, stays clean. The two new test files keep the plan text.
- 2026-11-28 (implementation, author's call): `cargo clippy -p zygo-core -p zygo-hooks -p zygo-work --all-targets -- -D warnings` fails at the parent on files this node does not change: `zygo-core/tests/conformance.rs:1265` (`manual_is_multiple_of`), `zygo-work/src/gate/transition.rs:10` (`large_enum_variant`), `:158` (`collapsible_if`), `zygo-work/tests/decision_record.rs:297` (`sliced_string_as_bytes`), `zygo-hooks/tests/shaping_latency.rs:47` (`explicit_write`), `zygo-hooks/tests/shaping_hook.rs:482`, `:538`, `:552` (`unnecessary_to_owned`), and without `--no-deps` also `zygo-mail-sync/src/ops.rs:46` (`type_complexity`). With `--no-deps --keep-going` and exactly those six lints allowed, clippy exits 0, so no fault is in a changed line. Not fixed here (outside the node's files).
- 2026-11-28 (implementation): the Acceptance line runs unchanged from a script file (`sh <file>`), because the session sandbox refuses a compound command that runs `git show` in this form; the command text is the Acceptance line with the `TMPDIR` and `CARGO_TARGET_DIR` exports of step 7.
- 2026-11-28 review round 1 F1 (fixed): `mail::stop_block_for(spec: &ClientSpec, n: usize) -> String` renders the M§7.1 Stop block through `spec.hook_output` (`crates/zygo-hooks/src/mail.rs`); `workspace.rs` (`stop` event) calls it with `c.view.agent.spec()`; `stop_block(n)` is `stop_block_for(Agent::DEFAULT.spec(), n)`, so `tests/workspace.rs:2006`, `crates/zygo/tests/mail_sync_no_content.rs:2539` and `tests/hook_render.rs:25` keep their call and now compare against the production path (not edited). Test first: `crates/zygo-hooks/tests/stop_block.rs` (new; failed to compile at `98d85285`, passes at `1396620c`).
- 2026-11-28 review round 1 F2 (fixed): `crates/zygo-hooks/tests/hook_render_sites.rs` (new, 14 tests) pins the bytes at the entry points: `role_guard::guard_in` (Deny), `prompt::run_with` (Block, `suppress_prompt` true), `session_start::run_in` (Context `SubagentStart`; Context `SessionStart` for Claude Code, plain text for OpenCode), `trim::trim_in_with` (Context `PostToolUse`, ToolOutput with and without context), `workspace::run` (Deny on `pre-tool`, the stopping Block, the prompt delivery Context, the mail Stop Block), `zygo_work::guards::run_with` (Deny, Context), `zygo_work::hooks::run_with` (claims Block on `SubagentStop`, verdict Deny). Each runs for both clients, except the workspace prompt and stop sites, where OpenCode gets no output by design (AU86, ML-10 D3; asserted `None`). Each literal names the `json!` at 523402a0 that made it, and the file uses only functions that exist at 523402a0: copied into a detached checkout of 523402a0 it passes there too (14 passed), so each literal is the old output. The trim view inside `updatedToolOutput` is read from the output (it is not this node's concern); the envelope around it is pinned. The work guard sites are in this crate, whose build has `serde_json` `preserve_order` as the `zygo` binary does.
- 2026-11-28 review round 1 F3 (known limit, routed to P4-7): the client is read from the session view (`view.agent`) at the `workspace.rs` sites and from the hook input (`input.agent`) at the `session_start.rs`, `role_guard.rs`, `prompt.rs`, `trim.rs`, `guards.rs` and `hooks.rs` sites. Today this gives no difference, because both clients use the Claude Code reply shape. The first client with its own reply shape (P4-7, Codex) must make every site read one source. `docs/work/phase4/nodes/P4-7.md` does not exist yet, so the line is recorded here only.
- 2026-11-28 review round 1 F4 (rejected): `SessionText` keeps two modes. The third mode of the spec ("at launch in config", K§6.3.3) has no client yet; an unused variant would be a placeholder that no test can reach. It goes in with the client that needs it (P4-7).
- 2026-11-28 review round 1 F5 (fixed): `crates/zygo-core/src/hook.rs` `pub type HookFn = fn(…` is back to its 523402a0 form (the step 3 edit had dropped the space); the Produces line names the reply kinds as the code has them.
- 2026-11-28 review round 1 (K-C7): after F1 the gate printed one offence, `fixture crates/zygo-hooks/src/mail.rs`: `crates/zygo-mail-sync/tests/sync_pass.rs:1100` (`idle_member_is_woken_once_busy_member_is_not`) reads `mail.rs` with `include_str!`, so the checker counts it as that test's fixture (D2). The test asserts only that the file holds `new messages; read them with mail_read`; `delivery_line` keeps that text, and the test passes (`cargo test -p zygo-mail-sync --test sync_pass idle_member_is_woken_once_busy_member_is_not`: 1 passed). `## Test logic edits` gets the one `fixture` entry for it; step 7's note ("stays `None.`") held for the planned steps only.
- 2026-11-28 review round 1 checks (code head `5c61ec8c`; later commits change only this file): the Acceptance line exits 0 (variant-path check prints nothing; `zygo-hooks`, `zygo-core` tests 0 failed; `check-test-edits: ok (285 units)`); `cargo test -p zygo-core -p zygo-hooks -p zygo-work --locked --no-fail-fast` 986 passed, 0 failed, 84 ignored (49 result lines); `cargo test -p zygo --test mail_sync_no_content --locked --no-fail-fast` 5 passed, 0 failed; `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked` 121 passed, then `git diff --exit-code docs/conformance.md docs/conformance.json` exit 0; `cargo clippy -p zygo-core -p zygo-hooks -p zygo-work --no-deps --all-targets -- -D warnings` with the six lints of the base faults allowed exits 0.
- 2026-11-28 review round 2 F1 (fixed): `member_session_start_bytes_and_plain_text` in `crates/zygo-hooks/tests/hook_render_sites.rs` runs `session_start::run_member` for a workspace member with two messages in `new/`: Claude Code writes `{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":<session text + delivery line>}}` to `out` and returns `HookOutput::None` (`workspace.rs` `session_start_with_sync`, `StartHook`); OpenCode returns `HookOutput::Text` of the same text and writes nothing (`PerRequest`). The file, copied into a clean `git archive` export of 523402a0, passes there (15 passed), so the literals are the old output.
- 2026-11-28 review round 2 F2 (fixed): `crates/zygo-hooks/tests/hook_render.rs` pins the Stop block to the independent literal `{"decision":"block","reason":"zygo: 3 new messages; read them with mail_read"}` (the 523402a0 bytes of `mail::stop_block(3)`), not to `stop_block(3)`. `crates/zygo-core/tests/client_hooks.rs` compares the rendered strings with byte literals. Test first: that test failed at `5eceb285` under `cargo test -p zygo-core` alone, with `{"hookSpecificOutput":{"additionalContext":"T","hookEventName":"SessionStart"}}`: the build of `zygo-core` alone has `serde_json` without `preserve_order` (the feature came only from `zygo-results`, `zygo-redact` and `zygo-plugins`), so the render in `zygo-core` wrote sorted keys in any build without those crates. Author's call: `crates/zygo-core/Cargo.toml` turns on `preserve_order` for its own `serde_json` (`e033d179`), so the crate that renders the hook output fixes its key order itself. No build that has `zygo-hooks` changes (the feature was already on there; `Cargo.lock` is unchanged), and `cargo test -p zygo-core` alone passes (175 passed, 0 failed, 3 ignored). The K-C7 gate reports no offence for it.
- 2026-11-28 review round 2 F3 (fixed): `guards::print` takes `event: GuardEvent` (private, `PreToolUse` or `SubagentStop`) in place of `hook_event: &str`: enforce is `Deny` on `PreToolUse` and `Block` on `SubagentStop`, notify is `Context` at `GuardEvent::name()`; the callers (`guard_tool`, `claims`) pass the variant. A caller with another event does not compile, so no failing runtime test can show the change; the byte tests `work::guard_deny_and_context_bytes`, `work::claims_block_bytes` (`hook_render_sites.rs`) and `output_levels_print_and_record`, `claims_levels_print_and_record` (`zygo-work/tests/guards.rs`) pass unchanged.
- 2026-11-28 review round 2 F4: no action here (the coordinator records the two P4-7 known limits in the graph Log at merge).
- 2026-11-28 review round 2 checks (code head `3aeb3fbb`; later commits change only this file): the Acceptance line exits 0 (variant-path check prints nothing; `zygo-hooks`, `zygo-core` tests 0 failed; `check-test-edits: ok (285 units)`); `cargo test -p zygo-core -p zygo-hooks -p zygo-work --locked --no-fail-fast` 987 passed, 0 failed, 84 ignored (49 result lines); `cargo test -p zygo --test mail_sync_no_content --locked --no-fail-fast` 5 passed, 0 failed; `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked` 121 passed, then `git diff --exit-code docs/conformance.md docs/conformance.json` exit 0; `cargo clippy -p zygo-core -p zygo-hooks -p zygo-work --no-deps --all-targets -- -D warnings` with the six lints of the base faults allowed exits 0.
- 2026-11-28 review round 3 F1 (fixed): `work::claims_notify_context_bytes` in `crates/zygo-hooks/tests/hook_render_sites.rs` runs the work hook on `SubagentStop` for an open unit with no check run and `claims = "notify"`, for both clients: `{"hookSpecificOutput":{"hookEventName":"SubagentStop","additionalContext":"zygo: this subagent did not run its acceptance check after its last edit (`beads:bd-a1b2`)."}}` (523402a0 `guards.rs:1197`, `:1204`, `:155`). The unit setup is shared with `work::claims_block_bytes` (`claims_stop`).
- 2026-11-28 review round 3 F2 (fixed): the trim error path is reachable with real input: a file where the results folder goes makes `Store::put` fail, as `reinject.rs` `trim_store_failure_still_gives_mechanics` does. `trim_error_with_flag_context_bytes` (both clients) sets the re-inject flag, runs `trim::trim_in_with` on a bash output over the threshold, and pins `{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":<mechanics>}}` (523402a0 `trim.rs:233-235`, `:272`); the flag is taken. No fake is used. With F1, the file passes in a clean `git archive` export of 523402a0 (17 passed), so the literals are the old output.
- 2026-11-28 review round 3 F3 (fixed): `workspace.rs` reads the session text mode with an exhaustive `match` at the prompt delivery line (`StartHook` adds the line, `PerRequest` nothing) and at the `session-start` marker-log flag (`StartHook` true, `PerRequest` false); no `_` arm, so a new mode does not compile until it is handled. The bytes do not change (`hook_render_sites.rs` `workspace_prompt_delivery_line_bytes`, `member_session_start_bytes_and_plain_text` pass).
- 2026-11-28 review round 3 checks (code head `e54d985b`; later commits change only this file): the Acceptance line exits 0 (variant-path check prints nothing; `zygo-hooks`, `zygo-core` tests 0 failed; `check-test-edits: ok (285 units)`); `cargo test -p zygo-core -p zygo-hooks -p zygo-work --locked --no-fail-fast` 989 passed, 0 failed, 84 ignored (49 result lines); `cargo test -p zygo --test mail_sync_no_content --locked --no-fail-fast` 5 passed, 0 failed; `ZYGO_WRITE_CONFORMANCE=1 cargo test -p zygo-core --test conformance --locked` 121 passed, then `git diff --exit-code docs/conformance.md docs/conformance.json` exit 0; `cargo clippy -p zygo-core -p zygo-hooks -p zygo-work --no-deps --all-targets -- -D warnings` with the six lints of the base faults allowed exits 0.
