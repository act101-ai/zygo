import { spawn } from "node:child_process";
import { Plugin } from "@opencode/plugin";

const ZYGO = __ZYGO_PATH__;
// The timer of one `zygo` call (§8.7, C6; OpenCode 2 design V§6.4.2).
const CALL_MS = 10000;
// The K2 and K3 window of the session kind (V§6.4.3).
const KIND_MS = 10000;
// The file-edit tools of the lead rule (V§6.4.5 step 3; premise PV3: the names of `PV3.tools`).
const FILE_EDIT = ["edit", "write"];

// The one OpenCode V2 plugin of zygo (V§6.4.1). `setup` registers the hooks, starts the event loop without a wait and
// returns; it waits for no `zygo` call.
export default Plugin.define({
  id: "zygo",
  async setup(ctx) {
    const directory = (ctx.location && ctx.location.directory) || process.cwd();
    // Runs `zygo hook <name> --agent opencode [extra...]` with `payload` and `cwd` on stdin; resolves to stdout on
    // exit 0 and to "" on any failure or after CALL_MS (V§6.4.2).
    const run = (name, payload, extra = []) =>
      new Promise((resolve) => {
        let out = "";
        let done = false;
        let child;
        const timer = setTimeout(() => {
          if (child) child.kill();
          finish("");
        }, CALL_MS);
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
    // A workspace member (W§9.1). OC-6 adds the member rules of V§6.4.4, V§6.4.5 steps 1 and 2 and V§6.4.8.
    const MEMBER = typeof process.env.ZYGO_WORKSPACE === "string" && process.env.ZYGO_WORKSPACE !== "";
    void MEMBER;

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
        prune();
        const oldest = pending.values().next();
        if (!oldest.done) leave(oldest.value);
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

    // V§6.4.5 `execute.before`. OC-6 adds steps 1 and 2 (member `pre-tool`).
    await ctx.tool.hook("execute.before", async (event) => {
      const k = sight(event.sessionID);
      const payload = { input: toolInput(event), output: { args: event.input } };
      // Step 3: the lead rule.
      const role = process.env.ZYGO_MAIN_ROLE;
      if (role && k === "top" && FILE_EDIT.includes(event.tool)) {
        const r = hookOutput(await run("role-guard", payload));
        if (denied(r)) throw new Error(r.permissionDecisionReason);
      }
      // Step 4.
      const g = hookOutput(await run("guard", payload));
      if (denied(g)) throw new Error(g.permissionDecisionReason);
      // Step 5: no step threw (K2).
      if (event.tool === "subagent" && isId(event.id)) {
        pending.add(event.id);
        entered.set(event.id, performance.now());
      }
    });

    // V§6.4.5 `execute.after`. OC-6 adds step 1 (member `tool-end`).
    await ctx.tool.hook("execute.after", async (event) => {
      sight(event.sessionID);
      if (event.tool === "subagent" && event.status === "error") leave(event.id);
      const payload = { input: { ...toolInput(event), args: event.input, status: event.status }, output: { output: textOf(event) } };
      // Step 2.
      const h = hookOutput(await run("trim", payload));
      if (h && h.updatedToolOutput && typeof h.updatedToolOutput.stdout === "string") {
        event.result = { ...event.result, content: h.updatedToolOutput.stdout };
        payload.output.output = h.updatedToolOutput.stdout;
      }
      // Step 3: the reply is not read.
      await run("work", payload);
    });

    // V§6.4.6, T§7.2: each `zygo/` model; the main role as is, each other case `--event subagent`.
    await ctx.session.hook("context", async (event) => {
      sight(event.sessionID);
      const model = event.model;
      if (!model || model.providerID !== "zygo" || !Array.isArray(event.system)) return;
      const role = process.env.ZYGO_MAIN_ROLE;
      const extra = role && model.id === role ? [] : ["--event", "subagent"];
      const input = { sessionID: event.sessionID, agent: event.agent, model: { providerID: model.providerID, id: model.id } };
      const text = await run("session-start", { input, output: {} }, extra);
      if (text) event.system.push({ type: "text", text });
    });

    // V§6.4.7.
    await ctx.session.hook("compaction", async (event) => {
      sight(event.sessionID);
      const text = await run("pre-compact", { input: { sessionID: event.sessionID }, output: {} });
      if (text && Array.isArray(event.system)) event.system.push({ type: "text", text });
    });

    // The one event loop, not awaited. OC-6 adds the member events.
    const controller = new AbortController();
    void (async () => {
      try {
        for await (const e of ctx.event.subscribe({ signal: controller.signal })) {
          if (e && e.type === "session.created") created(e.data);
        }
      } catch {}
    })();
    return () => controller.abort();
  },
});
