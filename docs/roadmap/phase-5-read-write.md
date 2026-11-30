# Phase 5: read and write paths

**Status:** technical overview, 2026-11-30. Not a spec. It decides nothing.
**Source:** `docs/roadmap/phase-5.md` (the roadmap). References here are `file:line` at commit `4e358c78` (`main`), not at the commits that the roadmap pins.

## TLDR

- Phase 5 adds six groups of reads and writes: the plan reader, the plan report, the status line config, the update state, the OpenCode 2 launch, and the module metrics.
- The feature-module rows (P5-10 to P5-30) add no new file. They change where an entry comes from (a registry), not what zygo writes. The P5-29 fixtures prove the same bytes.
- Three paths touch a written rule and need a spec amendment: the plan report sentence (free text), the module metrics (usage store columns), and line 1 colors from a layer other than user config (terminal escapes).
- Most new reads run in the status line hook. That hook has one deadline of 3 s for all reads (`BOUND`, `crates/zygo-hooks/src/statusline/mod.rs:24`). Each new read needs its own bound.
- Review findings: 8 (section "Findings").

## Scope

"Read" and "write" mean a read or a write of data outside the process: a file, the usage store, the config layers, the environment, or the network. A change that stays in memory (for example a registry lookup in place of a constant) is out of scope, except where it changes a file that zygo writes.

## Summary

| Group | Rows | Reads | Writes | Runs in | Rule it touches |
|---|---|---|---|---|---|
| Plan reader | P5-6, P5-8, P5-22 | `docs/work/*/graph.md` (all states, `**Run:**` line), `history.md` | none | status line hook | H-C2 (3 s), C6 |
| Plan report | P5-7, P5-8 | the report file and its time | the report file (new) | MCP tool or verb; hook reads | §14 no free text (`crates/zygo-mcp/src/tools/work.rs:59`), W-C7, §16.1, H-C6 |
| Status line config | P5-2 to P5-5 | config layers, `view.json`, `overrides.json` | `view.json` (launcher), `overrides.json` (verb) | launcher, verb, hook | H OP4, H OP7, H§8, H-C6 |
| Update state | P5-31, P5-32 | `update.json`, `update-clients.json`, release sources (network) | the same two files, `update.lock`, a `view.json` field | launcher thread, hook, `zygo status` | K§6.5.3, K-D36 |
| OpenCode 2 | P5-34 to P5-37 | OpenCode config files (more places) | per-session config, V2 plugin directory | launcher | P5-34 environment premise |
| Module metrics | P5-27 | usage store | usage store (new rows or table) | each contribution, report verb | "The HUD adds no column" (H, `:48`), §14 "Never" |
| Registry output | P5-13, P5-16, P5-17, P5-29 | none new | same files, same bytes | launcher, embedded plugin | P5-29 no-change proof |

## 1. Plan reader (P5-6)

**Today.** `graph_rows` (`crates/zygo-work/src/sources.rs:75`) lists `docs/work/` under `co.main_root`, reads each `graph.md` whole with `std::fs::read_to_string` (`:85`), keeps only files with `<!-- work-graph -->` (`:86`), and parses the first table under `## Nodes` (`:90-95`). The `work-graph` source uses only the `IN-PROGRESS` rows that name the checkout (`:155`). zygo does not read `history.md`, `nodes/` or the `**Run:**` line.

**Phase 5 adds.**

- The rows in all six states, and the rows of `history.md`, so that done/total counts archived rows (as `work_graph.py` does).
- The `parallel` value of the `**Run:**` line.
- The derived sets: ready rows, stuck rows, `IN-PROGRESS` ids.
- A "progress" method on the source contract (P5-22, author recommendation), so that line 2 is not bound to one format.

**Where it runs.** In the status line hook, on each call, inside the 3 s deadline. The roadmap asks for a bounded read (P5-6) and names three choices: a bounded read, a cache like H AU4, or a read only when the files change (open question 20).

## 2. Plan report (P5-7)

**New write.** The agent sends one short status sentence through a new MCP tool (`plan_status`) or a verb. zygo stores the sentence and its time. The hook reads it for line 2 and shows its age.

**Rules that apply today.**

- The usage store holds no free text: `work_verdict` drops `findings` (`crates/zygo-mcp/src/tools/work.rs:59`).
- The workspace state holds no content (W-C7).
- Mail is the one exception, under `mail/` only (M-C2, `docs/specs/2026-11-22-workspace-mail-design.md:43`). M-C2 is the model for the amendment that the plan report needs.

**What the write needs.** A size limit, the secret pass (§16.1) before the write, a write by temp file and rename (the pattern of `Overrides::save`, `crates/zygo-core/src/overrides.rs:41-43`), escaping at render time (H-C6), and a stale age (open question 17).

## 3. Status line config (P5-2 to P5-5)

**Today.**

- Read chain of the hook: `statusline` in `overrides.json`, then `statusline_style` in `view.json`, then `compact` (`crates/zygo-hooks/src/statusline/mod.rs:26-34`).
- The launcher writes `statusline_style` into `view.json` (`crates/zygo-core/src/session_view.rs:36`). A `view.json` without the field reads as `compact` (serde default).
- `zygo statusline <style>` writes `overrides.json` through `set_session` (`crates/zygo/src/cmd/statusline.rs:66-73`). `[statusline]` is user config only (H§8; the comment at `:70`).

**Phase 5 changes.**

- The style value goes away (P5-2). An old `overrides.json` or `view.json` that holds `verbose` must still parse. Open question 1 decides: refuse, ignore with a notice, or map.
- New values: the line 1 layout, the width-drop order, the icon set and the colors (P5-3, P5-4). They follow the same chain: config, then `view.json`, then the session override (P5-5, open question 10).
- New `view.json` fields must use `#[serde(default)]`, as the existing fields do, so that a hook and a launcher of different versions agree.
- `zygo config check` refuses a bad layout. The hook falls back to the default layout (open question 11).

## 4. Update state (P5-31, P5-32)

**Status.** Not built. No `update_state` module exists on `main` (`crates/zygo-core/src/` has none). The spec is K§6.5.2, K§6.5.3 and K§6.5.5 (`docs/specs/2026-11-25-client-model-design.md:606-681`).

**Writes.**

- A background thread in the launcher, 60 s after start, then each 24 h: one GET with a 2 s limit, a body bound of 64 KiB, no system proxy, a generic `User-Agent`.
- `zygo_core::update_state` owns `update.json` (the U fields only), `update-clients.json` (client results, P5-32) and `update.lock` (blocking, 500 ms, never held during a GET). Writers keep unknown keys (K-D36).
- The launcher writes its running version into `view.json` (an additive field).

**Reads.** The hook reads both files on each call, bounded to 4 KiB each, no network, inside the 3 s deadline, for segment 16. `zygo status` and the exit line read the same files.

## 5. OpenCode 2 (P5-34 to P5-37)

**Writes today.** The launcher gives OpenCode its per-session config through `OPENCODE_CONFIG_CONTENT` and `OPENCODE_CONFIG_DIR` (`crates/zygo-launch/src/client/opencode/mod.rs:506`). It writes the embedded plugin (`PLUGIN`, `:24`) and each §15 plugin file as `plugins/plugin-<name>.js` in that directory (`:393`).

**Phase 5 changes.**

- P5-34: the shared background service of OpenCode 2 ignores the client environment. Thus zygo starts a private server (`--standalone`, or `--server` to a private `opencode serve`), so that the two environment values apply again.
- P5-35: the plugin becomes a V2 plugin in directory form. The written layout changes from one `.js` file to a directory, for the embedded plugin and for the `opencode/plugin.js` of each §15 plugin.
- P5-37: the config shape that zygo writes is V1-compatible or native V2 (`providers`, `agents`, `mcp.servers`).

**Reads today.** The preflight (`:511`) reads the files of `config_files` (`:593-606`): the user directory, `OPENCODE_CONFIG`, `opencode.json(c)` and `.opencode/opencode.json(c)` from the launch directory up to the repository root, and `~/.opencode/`. P5-37 adds the system config, the managed config and the V2 keys.

## 6. Module metrics (P5-27)

**New write.** Each module reports its effect through the host contract: a use count for each tool, a saving (tokens, cost, time) and an overhead. The roadmap does not decide the store (open question 1 of module metrics).

**Rules that apply.** "The HUD adds no column" to the usage store (H, `docs/specs/2026-11-21-statusline-hud-design.md:48`). The usage store never holds bodies, prompts or tool inputs (§14 "Never"). C7 and H-C5 hold.

**Base.** Phase 3 saving accounting is the first producer: the `readbacks` table and the `trims` columns `result_id`, `command`, `shaper` (O§6.5).

## 7. Registry output (P5-13, P5-16, P5-17, P5-29)

These rows add no file. The registry becomes the source of output that zygo writes today:

- The Claude Code hook wiring (`crates/zygo-launch/src/client/claude_code/mod.rs:498-565`).
- The OpenCode hook calls, in the V2 plugin (P5-35).
- The command files of the embedded `zygo` plugin (from `VERB_SPECS`).
- `tools/list` of `zygo mcp`.

P5-29 makes a fixture of each output before the migration. The migration passes only when each output has the same bytes.

## Findings

1. **The graph read has no size bound.** `graph_rows` reads each `graph.md` whole (`crates/zygo-work/src/sources.rs:85`). P5-6 adds `history.md`, which only grows. Both reads move into the status line hook. Recommendation: the spec gives a byte bound for each file and a time bound for the whole plan read, and a file over the bound gives "no plan" (C6).
2. **The plan reader reads the main checkout.** `graph_rows` reads under `co.main_root` (`:76`). The lead edits the graph on its working branch, which is often a linked worktree. Then line 2 shows the graph of the main checkout, not the graph that the lead changed. Open question 14 must name the checkout, not only the program.
3. **The plan report crosses a session boundary in a workspace.** A session directory holds the report (likely place). A member's hook reads its own session directory. If line 2 of a member shows the orchestrator's plan (open question 15), the report needs a workspace-level place, and the amendment of W-C7 must name it, as M-C2 does for `mail/`.
4. **Parallel agents can write the report at the same time.** The schedule runs up to `parallel` rows at once. A temp file and rename gives "last writer wins" with no torn file. If the spec wants one sentence for each agent, the write needs a key per agent or the C11 file lock (`crates/zygo-core/src/file_lock.rs`).
5. **Colors from a shared layer can carry escapes.** If open question 5 lets the repository file or the team config set colors, an untrusted `.zygo.toml` writes into the terminal. Recommendation: a color value is a number (SGR code or 256-color index) that config check parses. A raw escape string is refused.
6. **The hook deadline is shared by more reads.** In one call the hook reads `view.json`, `overrides.json`, the usage store, the mail directory, `update.json`, `update-clients.json`, the plan files and the report file. Recommendation: the host contract spec (question 4, deadlines) gives a bound for each read, so that one slow read cannot drop all of line 1.
7. **Old style values must still parse.** `Style::parse` ignores an unknown value at its layer (`crates/zygo-hooks/src/statusline/mod.rs:26-27`). After P5-2, an old `overrides.json` with `"statusline": "verbose"` and an old `view.json` with `statusline_style` must parse with no error. The P5-29 fixtures should include them.
8. **The roadmap references drift.** The roadmap pins `33fd7bc5` and `3fefd031`. At `4e358c78`, some lines moved by one or more lines (for example `BOUND` is at `crates/zygo-hooks/src/statusline/mod.rs:24`, not `:23`). The specs should pin their own commit.

## Open questions by spec

| Spec | Questions that decide a read or a write |
|---|---|
| Status line | 1 (style migration), 5 (layers), 10 (session scope), 11 (bad config), 14 (which plan), 15 (workspace), 17 (where the sentence is stored), 18 (tool or verb, who writes), 20 (cost of the read) |
| Host contract | 3 (session state access), 4 (deadlines) |
| Module metrics | 1 (storage), 4 (report) |
| OpenCode 2 | P5-34 (private server), P5-35 (plugin layout), P5-37 (config shape) |
