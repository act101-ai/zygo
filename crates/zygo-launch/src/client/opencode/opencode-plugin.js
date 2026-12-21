import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { Plugin } from "@opencode/plugin";

const ZYGO = __ZYGO_PATH__;
const STYLE = __ZYGO_STYLE__;
// The timer of one `zygo` call (§8.7, C6; OpenCode 2 design V§6.4.2).
const CALL_MS = 10000;
// The K2 and K3 window of the session kind (V§6.4.3).
const KIND_MS = 10000;
// The MCP tool `plan_status` in OpenCode's name form `<server>_<tool>` (status line design SL§6.9; the descriptor's
// `mcp_tool`); its lead check is V§6.4.5 step 4.
const PLAN_STATUS = "zygo_plan_status";
// The end of the member hold: 10 s after the last moment at which the turn set had a session (V§6.4.4).
const HOLD_MS = 10000;
// The events that end a session's turn (V§6.4.4; premise PV5: the names of `PV5.events`).
const TURN_END = ["session.execution.succeeded", "session.execution.failed", "session.execution.interrupted"];

// The one OpenCode V2 plugin of zygo (V§6.4.1). `setup` registers the hooks, starts the event loop without a wait and
// returns; it waits for no `zygo` call.
export default Plugin.define({
  id: "zygo",
  async setup(ctx) {
    const directory = (ctx.location && ctx.location.directory) || process.cwd();
    // A timer of the plugin does not keep the OpenCode process alive (V-C5).
    const unref = (t) => {
      if (t && typeof t.unref === "function") t.unref();
      return t;
    };
    // Runs `zygo hook <name> --agent opencode [extra...]` with `payload` and `cwd` on stdin; resolves to stdout on
    // exit 0 and to "" on any failure or after CALL_MS (V§6.4.2).
    const run = (name, payload, extra = []) =>
      new Promise((resolve) => {
        let out = "";
        let done = false;
        let child;
        const timer = unref(
          setTimeout(() => {
            if (child) child.kill();
            finish("");
          }, CALL_MS),
        );
        const finish = (v) => {
          if (done) return;
          done = true;
          clearTimeout(timer);
          resolve(v);
        };
        try {
          child = spawn(ZYGO, ["hook", name, "--agent", "opencode", ...extra], { stdio: ["pipe", "pipe", "ignore"] });
          child.stdin.on("error", () => {});
          child.stdout.setEncoding("utf8");
          child.stdout.on("data", (d) => (out += d));
          child.on("error", () => finish(""));
          child.on("close", (code) => finish(code === 0 ? out : ""));
          child.stdin.end(JSON.stringify({ ...payload, cwd: directory }));
        } catch {
          finish("");
        }
      });
    const hookOutput = (text) => {
      try {
        return JSON.parse(text).hookSpecificOutput;
      } catch {
        return undefined;
      }
    };
    const denied = (h) => h && h.permissionDecision === "deny";
    const isId = (s) => typeof s === "string" && s !== "";
    // A workspace member (W§9.1): the member rules of V§6.4.4, V§6.4.5 steps 1 and 2, `execute.after` step 1 and
    // V§6.4.8.
    const MEMBER = typeof process.env.ZYGO_WORKSPACE === "string" && process.env.ZYGO_WORKSPACE !== "";
    // The one member chain (V§6.4.2): `zygo hook workspace --event <event>`, each call after the one before it ended,
    // in decision order; it gives that call's stdout. `run` never rejects, so the chain cannot break. A call with no
    // `await` is queued; an `await` waits for it. After the stop function ran, no queued call starts; each gives "".
    let chain = Promise.resolve("");
    let stopped = false;
    const ws = (event, payload) => (chain = chain.then(() => (stopped ? "" : run("workspace", payload, ["--event", event]))));

    // Session kind (V§6.4.3). `kinds`: the final K1 kind of each session with a `session.created` event. `seen`: the
    // K3 kind of a session first seen in a hook, with the time of that sight. `pending`: the `event.id` of each open
    // `subagent` call (K2), oldest first, with the time it entered in `entered`. The windows end by time stamps of the
    // monotonic clock `performance.now()` that are read here; the plugin starts no timer for them.
    const kinds = new Map();
    const seen = new Map();
    const pending = new Set();
    const entered = new Map();
    const leave = (id) => {
      pending.delete(id);
      entered.delete(id);
    };
    const prune = () => {
      const now = performance.now();
      for (const id of pending) if (now - entered.get(id) >= KIND_MS) leave(id);
    };
    // The kind of a session ("top" or "child"); the first call for a session with no K1 kind records its K3 kind.
    const kind = (sessionID) => {
      const k1 = kinds.get(sessionID);
      if (k1) return k1;
      const s = seen.get(sessionID);
      if (s) {
        if (s.kind === "child" && performance.now() - s.at >= KIND_MS) s.kind = "top";
        return s.kind;
      }
      prune();
      const k3 = pending.size > 0 ? "child" : "top";
      seen.set(sessionID, { kind: k3, at: performance.now() });
      return k3;
    };
    // Each hook with a `sessionID` records the first sight of the session (K3).
    const sight = (sessionID) => (isId(sessionID) ? kind(sessionID) : "top");
    // K1, and the K2 leave: a child `session.created` event takes the oldest open call.
    const created = (data) => {
      const id = data && data.sessionID;
      if (!isId(id) || kinds.has(id)) return;
      const child = data.parentID !== undefined && data.parentID !== null;
      kinds.set(id, child ? "child" : "top");
      seen.delete(id);
      if (child) {
        if (isId(data.parentID)) parents.set(id, data.parentID);
        prune();
        const oldest = pending.values().next();
        if (!oldest.done) leave(oldest.value);
      }
    };

    // The member state (V§6.4.4). `activated`: the activation number of each activated top session; `deleted`: the
    // sessions of a `session.deleted` event; `sent`: the last main session sent; `turn`: the turn set; `holds`: the
    // parent id of each open hold (`null` for a child with no known parent); `counted`: the counted tool calls
    // (V§6.4.5). The hold timer is the plugin's one timer outside `run`.
    const parents = new Map();
    const activated = new Map();
    const deleted = new Set();
    const turn = new Set();
    const counted = new Set();
    let holds = [];
    let activations = 0;
    let sent = null;
    let busy = false;
    let holdTimer = null;
    // The top session, not deleted, that was activated last; `null` when there is none.
    const mainSession = () => {
      let main = null;
      let at = -1;
      for (const [id, n] of activated) {
        if (n > at && !deleted.has(id) && kind(id) === "top") {
          main = id;
          at = n;
        }
      }
      return main;
    };
    // A change of the main session sends `--event session` with its id; no main session sends nothing.
    const sendMain = () => {
      const main = mainSession();
      if (main !== null && main !== sent) {
        sent = main;
        ws("session", { sessionID: main });
      }
    };
    const activate = (id) => {
      if (!isId(id) || deleted.has(id) || kind(id) !== "top") return;
      activated.set(id, ++activations);
      sendMain();
    };
    // Busy while the turn set is not empty or a hold is open; only a change sends a signal, which forgets the counted
    // calls (AU27). The hold timer runs while the turn set is empty and a hold is open.
    const signal = () => {
      if (turn.size > 0 && holdTimer !== null) {
        clearTimeout(holdTimer);
        holdTimer = null;
      }
      if (turn.size === 0 && holds.length > 0 && holdTimer === null) {
        holdTimer = unref(
          setTimeout(() => {
            holdTimer = null;
            holds = [];
            signal();
          }, HOLD_MS),
        );
      }
      const now = turn.size > 0 || holds.length > 0;
      if (now === busy) return;
      busy = now;
      counted.clear();
      const main = mainSession();
      ws(now ? "prompt" : "stop", main === null ? {} : { sessionID: main });
    };
    const key = (event) => (isId(event.sessionID) && isId(event.id) ? event.sessionID + "\n" + event.id : null);
    // The member events of the event loop (V§6.4.4).
    const member = (type, data) => {
      const id = data && data.sessionID;
      if (type === "session.created") {
        // K1 can make an activated session a child: the main session is computed again.
        if (isId(id) && kind(id) === "top") activate(id);
        else sendMain();
        return;
      }
      if (!isId(id)) return;
      if (type === "session.deleted") {
        deleted.add(id);
        turn.delete(id);
        sendMain();
        signal();
      } else if (type === "session.execution.started") {
        const k = sight(id);
        holds = holds.filter((p) => p !== id && !(p === null && k === "top"));
        turn.add(id);
        activate(id);
        signal();
      } else if (TURN_END.includes(type)) {
        turn.delete(id);
        if (kind(id) === "child") holds.push(parents.has(id) ? parents.get(id) : null);
        signal();
      }
    };

    // The text of `execute.after` (V§6.4.2): always a string.
    const textOf = (event) => {
      const r = event.result && typeof event.result === "object" ? event.result : {};
      if (event.tool === "shell" && r.output && typeof r.output.output === "string") return r.output.output;
      if (typeof r.output === "string") return r.output;
      if (Array.isArray(r.content)) {
        return r.content
          .filter((p) => p && p.type === "text" && typeof p.text === "string")
          .map((p) => p.text)
          .join("\n");
      }
      return "";
    };
    const toolInput = (event) => ({ tool: event.tool, sessionID: event.sessionID, callID: event.id, agent: event.agent });

    // The wiring table: the only place where a `zygo hook` name is bound to an OpenCode hook point.

    // V§6.4.5 `execute.before`.
    await ctx.tool.hook("execute.before", async (event) => {
      const k = sight(event.sessionID);
      const payload = { input: toolInput(event), output: { args: event.input } };
      const call = key(event);
      if (MEMBER && event.tool === "subagent") {
        // Step 1: in each session; wait.
        const r = hookOutput(await ws("pre-tool", { sessionID: event.sessionID, tool_name: "Agent" }));
        if (denied(r)) throw new Error(r.permissionDecisionReason);
        if (call) counted.add(call);
      } else if (MEMBER && k !== "child") {
        // Step 2: queued, with the OpenCode tool name.
        ws("pre-tool", { sessionID: event.sessionID, tool_name: event.tool });
        if (call) counted.add(call);
      }
      // Step 4: the lead check of `plan_status` (SL§6.7). OpenCode gives no `agent_id`; the plugin sets it to the
      // child's `sessionID`, so `zygo hook work --event status` refuses the call with the text of SL§6.7.
      if (event.tool === PLAN_STATUS && k === "child") {
        const r = hookOutput(await run("work", { ...payload, agent_id: event.sessionID }, ["--event", "status"]));
        if (denied(r)) throw new Error(r.permissionDecisionReason);
      }
      // Step 5.
      const g = hookOutput(await run("guard", payload));
      if (denied(g)) throw new Error(g.permissionDecisionReason);
      // Step 6: no step threw (K2).
      if (event.tool === "subagent" && isId(event.id)) {
        pending.add(event.id);
        entered.set(event.id, performance.now());
      }
    });

    // V§6.4.5 `execute.after`.
    await ctx.tool.hook("execute.after", async (event) => {
      sight(event.sessionID);
      if (event.tool === "subagent" && event.status === "error") leave(event.id);
      // Step 1: a counted call, once; queued.
      const call = key(event);
      if (MEMBER && call && counted.delete(call)) ws("tool-end", { sessionID: event.sessionID });
      const payload = { input: { ...toolInput(event), args: event.input, status: event.status }, output: { output: textOf(event) } };
      const trimmedText = (u) => {
        if (!u || typeof u !== "object") return null;
        if (typeof u.stdout === "string") return u.stdout;
        if (u.file && typeof u.file.content === "string") return u.file.content;
        if (typeof u.content === "string") return u.content;
        if (typeof u.result === "string") return u.result;
        if (Array.isArray(u.filenames) && u.filenames.every((x) => typeof x === "string")) return u.filenames.join("\n");
        return null;
      };
      // Step 2.
      const h = hookOutput(await run("trim", payload));
      const trimmed = h ? trimmedText(h.updatedToolOutput) : null;
      if (typeof trimmed === "string") {
        event.result = { ...event.result, content: trimmed };
        payload.output.output = trimmed;
      }
      // Step 3: the reply is not read.
      await run("work", payload);
    });

    // Check the active instructions each time: resumed or compacted contexts can be rebuilt.
    const applyStyle = (event, sessionKind) => {
      if (!STYLE || !isId(event.sessionID) || sessionKind !== "top" || !Array.isArray(event.system)) return;
      if (!event.system.some((item) => typeof item?.text === "string" && item.text.includes(STYLE))) {
        event.system.push({ type: "text", text: STYLE });
      }
    };

    // Local sessions use session tracking; proxy sessions retain provider and model role selection.
    let local = false;
    try {
      local = JSON.parse(readFileSync(join(process.env.ZYGO_SESSION_DIR, "view.json"), "utf8")).transport === "local-only";
    } catch {}
    await ctx.session.hook("context", async (event) => {
      const sessionKind = sight(event.sessionID);
      applyStyle(event, sessionKind);
      const model = event.model;
      if (!model || (!local && model.providerID !== "zygo") || !Array.isArray(event.system)) return;
      const role = process.env.ZYGO_MAIN_ROLE;
      const baseModel = typeof model.id === "string" ? model.id.split("#")[0].split("@")[0] : "";
      const extra = (local ? sessionKind === "top" : role && (model.id === role || baseModel === role)) ? [] : ["--event", "subagent"];
      const input = { sessionID: event.sessionID, agent: event.agent, model: { providerID: model.providerID, id: model.id } };
      const text = await run("session-start", { input, output: {} }, extra);
      if (text) event.system.push({ type: "text", text });
    });

    // V§6.4.7.
    await ctx.session.hook("compaction", async (event) => {
      applyStyle(event, sight(event.sessionID));
      const text = await run("pre-compact", { input: { sessionID: event.sessionID }, output: {} });
      if (text && Array.isArray(event.system)) event.system.push({ type: "text", text });
    });

    // V§6.4.4 (activation by the prompt hook), V§6.4.8 (the mail line): only a member's top session waits for
    // `--event message`; the first line of a reply becomes one synthetic message, then `message-seen` is queued.
    await ctx.session.hook("prompt", async (event) => {
      const id = event.sessionID;
      sight(id);
      if (!MEMBER || !isId(id)) return;
      activate(id);
      if (kind(id) !== "top") return;
      const line = (await ws("message", { sessionID: id })).split("\n")[0].trim();
      if (!line) return;
      try {
        await ctx.session.synthetic({ sessionID: id, text: line, description: "zygo mail" });
      } catch {
        return;
      }
      ws("message-seen", { sessionID: id });
    });

    // V§6.4.4 "Load" (premise PV8 `holds`): commits the pending start; not awaited.
    if (MEMBER) ws("session", {});

    // The one event loop, not awaited.
    const controller = new AbortController();
    void (async () => {
      try {
        for await (const e of ctx.event.subscribe({ signal: controller.signal })) {
          if (!e) continue;
          if (e.type === "session.created") created(e.data);
          if (MEMBER) member(e.type, e.data);
        }
      } catch {}
    })();
    return () => {
      stopped = true;
      controller.abort();
      if (holdTimer !== null) clearTimeout(holdTimer);
      holdTimer = null;
    };
  },
});
