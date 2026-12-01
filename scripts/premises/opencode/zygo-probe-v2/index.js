// Probe plugin for OpenCode 2.x (V2 plugin API, directory form). It appends one JSON line per hook
// call and per event to $N2_OC_LOG/calls.jsonl. Markers in the tool input or the prompt select what
// a hook changes, so one plugin serves every part of run-opencode-v2.sh.
import { spawnSync } from "node:child_process";
import { appendFileSync, mkdirSync } from "node:fs";
import { Plugin } from "@opencode/plugin";

// The plugin id; run-opencode-v2.sh makes copies with other ids (a `sed` of this line). Each log line names it.
const id = "zygo-probe";
const dir = process.env.N2_OC_LOG;
const copy = (v) => {
  try {
    return JSON.parse(JSON.stringify(v ?? null));
  } catch (e) {
    return { uncopyable: String(e), keys: Object.keys(v || {}) };
  }
};
function log(hook, data) {
  if (!dir) return;
  try {
    mkdirSync(dir, { recursive: true });
    appendFileSync(`${dir}/calls.jsonl`, JSON.stringify({ t: Date.now(), plugin: id, hook, data }) + "\n");
  } catch {}
}
const child = (word) => {
  try {
    const r = spawnSync("/bin/echo", [word], { encoding: "utf8" });
    return { status: r.status, stdout: r.stdout };
  } catch (e) {
    return { error: String(e) };
  }
};
const text = (v) => JSON.stringify(v ?? null);

export default Plugin.define({
  id,
  async setup(ctx) {
    const delay = Number(process.env.N2_OC_SETUP_DELAY_MS || 0);
    log("setup.start", {
      ctxKeys: Object.keys(ctx).sort(),
      toolKeys: Object.keys(ctx.tool || {}).sort(),
      sessionKeys: Object.keys(ctx.session || {}).sort(),
      location: copy(ctx.location),
      options: copy(ctx.options),
      app: copy(ctx.app),
      child: child("tracer-v2-child-setup"),
      env: { N2_OC_MARK: process.env.N2_OC_MARK ?? null },
      argv: process.argv.slice(1, 6),
      pid: process.pid,
      ppid: process.ppid,
    });
    if (delay > 0) await new Promise((r) => setTimeout(r, delay));

    await ctx.tool.hook("execute.before", (event) => {
      log("tool.execute.before", { keys: Object.keys(event).sort(), event: copy(event), child: child("tracer-v2-child-hook") });
      const t = text(event.input);
      if (t.includes("tracer-v2-rewrite")) event.input = { ...event.input, command: "echo tracer-v2-rewritten-by-hook" };
      if (t.includes("tracer-v2-deny")) throw new Error("tracer-v2-deny-reason");
    });
    await ctx.tool.hook("execute.after", (event) => {
      log("tool.execute.after", { keys: Object.keys(event).sort(), event: copy(event) });
      if (event.status === "completed" && text(event.input).includes("tracer-v2-replace")) {
        event.result = { ...event.result, content: "V2-REPLACED-output" };
      }
    });
    await ctx.permission.hook("evaluate", (event) => {
      log("permission.evaluate", { keys: Object.keys(event).sort(), event: copy(event) });
      if (text(event.resources).includes("tracer-v2-permdeny")) {
        event.effect = "deny";
        event.message = "tracer-v2-permdeny-reason";
      }
    });
    await ctx.session.hook("prompt", (event) => {
      log("session.prompt", { keys: Object.keys(event).sort(), event: copy(event) });
      if (event.prompt && typeof event.prompt.text === "string" && event.prompt.text.includes("tracer-v2-mail")) {
        event.prompt.text += "\ntracer-v2-prompt-line";
      }
      // A synthetic message from the hook, without waiting for it (the hook runs at admission).
      if (event.prompt && typeof event.prompt.text === "string" && event.prompt.text.includes("tracer-v2-synthetic")) {
        const input = { sessionID: event.sessionID, text: "tracer-v2-synthetic-line", description: "tracer-v2-synthetic-label" };
        Promise.resolve()
          .then(() => ctx.session.synthetic(input))
          .then((r) => log("session.synthetic.result", copy(r)))
          .catch((e) => log("session.synthetic.error", String(e)));
      }
    });
    await ctx.session.hook("context", (event) => {
      log("session.context", {
        keys: Object.keys(event).sort(),
        sessionID: event.sessionID,
        model: copy(event.model),
        agent: copy(event.agent),
        systemEntries: event.system.length,
        systemShape: copy(event.system.map((s) => ({ type: s.type, keys: Object.keys(s).sort(), chars: (s.text || "").length }))),
        messages: event.messages.length,
        lastMessage: copy(event.messages[event.messages.length - 1]),
        tools: Object.keys(event.tools || {}).sort(),
        options: copy(event.options),
      });
      event.system.push({ type: "text", text: "tracer-v2-session-context" });
      // A text block added to the last user message of this request only (not saved).
      const last = event.messages[event.messages.length - 1];
      if (last && last.role === "user" && Array.isArray(last.content) && text(last.content).includes("tracer-v2-ctxpart")) {
        last.content.push({ type: "text", text: "tracer-v2-context-part" });
      }
    });
    await ctx.session.hook("compaction", (event) => {
      log("session.compaction", {
        keys: Object.keys(event).sort(),
        sessionID: event.sessionID,
        model: copy(event.model),
        agent: copy(event.agent),
        systemEntries: event.system.length,
        messages: event.messages.length,
        result: copy(event.result),
      });
      event.system.push({ type: "text", text: "tracer-v2-compaction-context" });
    });
    await ctx.session.hook("title", (event) => {
      log("session.title", {
        keys: Object.keys(event).sort(),
        sessionID: event.sessionID,
        model: copy(event.model),
        systemEntries: event.system.length,
        messages: event.messages.length,
      });
      event.system.push({ type: "text", text: "tracer-v2-title-context" });
    });
    const controller = new AbortController();
    void (async () => {
      try {
        for await (const event of ctx.event.subscribe({ signal: controller.signal })) log("event", copy(event));
      } catch (e) {
        log("event.error", String(e));
      }
    })();
    log("setup.end", {});
    return () => controller.abort();
  },
});
