import { spawn } from "node:child_process";
import { Plugin } from "@opencode/plugin";

const ZYGO = __ZYGO_PATH__;
// The hooks of the session's zygo plugins (plugin host design PH§6.3 row "Hook"), in the order of `plugins.json`.
const HOOKS = __ZYGO_PLUGIN_HOOKS__;
// The timer of one `zygo` call (§8.7, C6; OpenCode 2 design V§6.4.2).
const CALL_MS = 10000;
// The events that end a session's turn (V§6.4.4; premise PV5: the names of `PV5.events`).
const TURN_END = ["session.execution.succeeded", "session.execution.failed", "session.execution.interrupted"];

// The OpenCode V2 plugin of the zygo plugin hooks. It goes after the zygo plugin in the inline `plugins` list, so the
// core hooks of a hook point run first (PH§6.3 order rule). A plugin hook declares no event: each hook point calls
// each hook with the Claude Code event name of the point, and the plugin answers the events it handles.
export default Plugin.define({
  id: "zygo-plugin-hooks",
  async setup(ctx) {
    const directory = (ctx.location && ctx.location.directory) || process.cwd();
    const unref = (t) => {
      if (t && typeof t.unref === "function") t.unref();
      return t;
    };
    // Runs `zygo hook <name> --agent opencode --event <event>` with `payload` and `cwd` on stdin; resolves to stdout on
    // exit 0 and to "" on any failure or after CALL_MS (V§6.4.2).
    const call = (name, event, payload) =>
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
          child = spawn(ZYGO, ["hook", name, "--agent", "opencode", "--event", event], { stdio: ["pipe", "pipe", "ignore"] });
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
    // Each hook in turn, each after the one before it ended; the replies in hook order.
    const each = async (event, payload) => {
      const replies = [];
      for (const name of HOOKS) replies.push(await call(name, event, payload));
      return replies;
    };
    const hookOutput = (text) => {
      try {
        return JSON.parse(text).hookSpecificOutput;
      } catch {
        return undefined;
      }
    };
    const toolInput = (event) => ({ tool: event.tool, sessionID: event.sessionID, callID: event.id, agent: event.agent });

    await ctx.tool.hook("execute.before", async (event) => {
      const payload = { input: toolInput(event), output: { args: event.input } };
      for (const text of await each("PreToolUse", payload)) {
        const h = hookOutput(text);
        if (h && h.permissionDecision === "deny") throw new Error(h.permissionDecisionReason);
      }
    });

    await ctx.tool.hook("execute.after", async (event) => {
      const r = event.result && typeof event.result === "object" ? event.result : {};
      const text = r.output && typeof r.output.output === "string" ? r.output.output : typeof r.output === "string" ? r.output : "";
      await each("PostToolUse", { input: { ...toolInput(event), args: event.input, status: event.status }, output: { output: text } });
    });

    await ctx.session.hook("prompt", async (event) => {
      await each("UserPromptSubmit", { session_id: event.sessionID });
    });

    await ctx.session.hook("compaction", async (event) => {
      await each("PreCompact", { session_id: event.sessionID });
    });

    // The one event loop, not awaited: the start and the turn end of a session.
    const controller = new AbortController();
    void (async () => {
      try {
        for await (const e of ctx.event.subscribe({ signal: controller.signal })) {
          if (!e || !e.data) continue;
          if (e.type === "session.created") each("SessionStart", { session_id: e.data.sessionID });
          if (TURN_END.includes(e.type)) each("Stop", { session_id: e.data.sessionID });
        }
      } catch {}
    })();
    return () => controller.abort();
  },
});
