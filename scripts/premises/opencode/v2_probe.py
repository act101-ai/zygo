#!/usr/bin/env python3
"""Helper of run-opencode-v2.sh (P5-33, OpenCode 2.x premises). Python 3 stdlib only.

v2_probe.py summary                          -> a compaction summary in OpenCode 2's template
v2_probe.py config <kind> <mock url> <run> <premises dir> <dummy key>
                                             -> one config as JSON; kinds: user, global, project,
                                                project-disable, inline, client, tui (V1 shape),
                                                native (V2 shape), native-skill (native with the
                                                inline skill folder of OC-1), native-edit (native
                                                without the edit deny rules)
v2_probe.py first-session <session list json> -> the id of the first (newest) session
v2_probe.py child-session <calls.jsonl>      -> the id of the first session with a parentID
v2_probe.py tui-session <calls.jsonl>        -> the id of the first session the plugin saw
v2_probe.py analyze <run> <fixture dir> <version> <schema url> <date> <session key> <server password> <dummy key>
                                             -> writes the fixture files; ids, times, ports and
                                                hashes are replaced, so two runs differ only in
                                                timing.txt and in the order of concurrent events
v2_probe.py v-default <fixture dir>          -> OC-1: sets the key v_premises of <fixture dir>/result.json
                                                to the 11 not-run entries (V_DEFAULTS) and removes
                                                <fixture dir>/v-premises/
v2_probe.py v-analyze <run> <out dir> <version>
                                             -> OC-1: applies the rule of each premise and probe that
                                                ran (<run>/v/<id>.ran), writes the evidence files to
                                                <out dir>/v-premises/ and all entries to
                                                <out dir>/v_premises.json
v2_probe.py v-merge <fixture dir> <v_premises.json>
                                             -> OC-1: sets the key v_premises (the last key) of
                                                <fixture dir>/result.json; the other keys stay
                                                byte for byte
v2_probe.py v-notes <fixture dir>            -> OC-1: sets the note keys (unconfirmed, notes) of each entry
                                                of v_premises that ran, from the stored evidence of
                                                <fixture dir>/v-premises/; v-analyze sets the same keys
"""
import collections
import json
import os
import re
import shutil
import sqlite3
import sys


def summary():
    return "\n".join([
        "## Objective", "- tracer-v2-summary objective", "", "## Requirements", "- (none)", "", "## Decisions", "- (none)", "",
        "## Work State", "### Completed", "- (none)", "", "### Active", "- (none)", "", "### Blocked", "- (none)", "",
        "## Next Move", "1. (none)", "", "## Relevant Files", "(none)", "", "## Important Context", "- (none)"])


def config(kind, url, run, prem, dummy):
    mcp = ["python3", "-I", prem + "/opencode/mcp_probe_v2.py"]
    token = "{file:" + run + "/sess dir/token}"
    lim = lambda n: {"limit": {"context": n, "output": 4000}}

    def layer(name, model, context, edit):
        return {"$schema": "https://opencode.ai/config.json", "model": "zygo/" + model,
                "provider": {"zygo": {"npm": "@ai-sdk/anthropic",
                                      "options": {"baseURL": url + "/v1", "apiKey": token,
                                                  "headers": {"X-Layer": name, "X-Layer-" + name: "1"}},
                                      "models": {model: lim(context), "lead": lim(context)}}},
                "agent": {"build": {"model": "zygo/" + model}},
                "permission": {"edit": edit, "bash": "allow"},
                "mcp": {name + "-mcp": {"type": "local", "command": mcp + [name], "enabled": True}}}

    if kind == "user":
        c = layer("user", "user-model", 111111, "allow")
        # POC2: a provider of the user config (at the mock, path /other) and a disable of zygo.
        c["provider"]["other"] = {"npm": "@ai-sdk/anthropic", "options": {"baseURL": url + "/other/v1", "apiKey": dummy},
                                  "models": {"other-model": lim(100000)}}
        c["disabled_providers"] = ["amazon-bedrock", "zygo"]
        return c
    if kind in ("project", "project-disable"):
        c = layer("project", "project-model", 222222, "ask")
        c["mcp"]["zygo"] = {"type": "local", "command": mcp + ["project-zygo"], "enabled": True}
        if kind == "project-disable":
            c["disabled_providers"] = ["zygo", "google"]
        return c
    if kind == "global":
        # <OPENCODE_CONFIG_DIR>/opencode.json: the file that OpenCode 2 reads in place of the user config.
        return layer("configdir", "configdir-model", 444444, "allow")
    if kind in ("inline", "client", "tui"):
        # The shape that zygo writes for OpenCode 1.x (crates/zygo-launch/src/client/opencode/mod.rs, inline_config).
        name = "client-env" if kind == "client" else "inline"
        c = {"$schema": "https://opencode.ai/config.json", "model": "zygo/lead", "small_model": "zygo/read",
             "enabled_providers": ["zygo"], "disabled_providers": ["amazon-bedrock", "google"],
             "provider": {"zygo": {"npm": "@ai-sdk/anthropic", "name": "zygo",
                                   "options": {"baseURL": url + "/v1", "apiKey": token,
                                               "headers": {"X-Layer": name, "X-Layer-inline": "1", "X-Zygo-Session": "tracer-v2-header"}},
                                   "models": {r: dict(lim(333333), name=r) for r in ("lead", "code", "read")}}},
             "agent": {"build": {"model": "zygo/lead", "permission": {"edit": "deny"}},
                       "plan": {"model": "zygo/lead", "permission": {"edit": "deny"}},
                       "general": {"model": "zygo/code"},
                       "explore": {"model": "zygo/read", "permission": {"edit": "deny"}},
                       "zygo-code": {"mode": "subagent", "description": "tracer-v2-agent-description",
                                     "prompt": "tracer-v2-agent-prompt", "model": "zygo/code"},
                       "zygo-read": {"mode": "subagent", "description": "read role", "prompt": "tracer-v2-read-prompt",
                                     "model": "zygo/read", "permission": {"edit": "deny"}},
                       "zygo-steps": {"mode": "primary", "description": "turn cap probe", "model": "zygo/lead", "steps": 2},
                       "zygo-ask": {"mode": "primary", "description": "ask probe", "model": "zygo/lead", "permission": {"bash": "ask"}}},
             "permission": {"edit": "deny", "bash": "allow"},
             "command": {"zygo-cmd": {"description": "tracer-v2-command description", "template": "tracer-v2-command body: $ARGUMENTS"}},
             "mcp": {"zygo": {"type": "local", "command": mcp}}}
        if kind == "tui":
            c["default_agent"] = "plan"
        return c
    if kind == "native-skill":
        # OC-1 (PV1, probe-inline-paths): the form of V§6.1.4, each entry one skill folder.
        c = config("native", url, run, prem, dummy)
        c["skills"] = [run + "/v/skills/zygo-inline-skill"]
        return c
    if kind == "native-edit":
        # OC-1 (PV3): the native shape without the edit deny rules.
        c = config("native", url, run, prem, dummy)
        del c["permissions"]
        del c["agents"]["zygo-code"]["permissions"]
        return c
    if kind == "native":
        return {"$schema": "https://opencode.ai/config.json", "model": "zygo/lead",
                "policies": [{"action": "provider.use", "resource": "*", "effect": "deny"},
                             {"action": "provider.use", "resource": "zygo", "effect": "allow"}],
                "providers": {"zygo": {"package": "aisdk:@ai-sdk/anthropic", "name": "zygo",
                                       "settings": {"baseURL": url + "/v1", "apiKey": token},
                                       "headers": {"X-Layer": "native", "X-Zygo-Session": "tracer-v2-header"},
                                       "models": {r: dict(lim(333333), name=r) for r in ("lead", "code", "read")}}},
                "agents": {"build": {"model": "zygo/lead"},
                           "title": {"model": "zygo/read"},
                           "zygo-code": {"mode": "subagent", "description": "tracer-v2-agent-description",
                                         "system": "tracer-v2-native-agent-prompt", "model": "zygo/code",
                                         "permissions": [{"action": "edit", "resource": "*", "effect": "deny"}]}},
                "permissions": [{"action": "edit", "resource": "*", "effect": "deny"}],
                "commands": {"zygo-cmd": {"description": "tracer-v2-command description", "template": "tracer-v2-command body: $ARGUMENTS"}},
                "mcp": {"servers": {"zygo": {"type": "local", "command": mcp, "codemode": False, "protocol": "legacy"}}},
                "plugins": [run + "/plugin-by-key"]}
    raise SystemExit("unknown config kind " + kind)


def calls(path):
    out = []
    if os.path.exists(path):
        for line in open(path):
            try:
                out.append(json.loads(line))
            except ValueError:
                pass
    return out


def kind_of(c):
    return c["hook"] if c["hook"] != "event" else "event:" + str((c.get("data") or {}).get("type"))


def session_of(c):
    d = c.get("data") or {}
    for k in ("data", "event"):
        if isinstance(d.get(k), dict) and d[k].get("sessionID"):
            return d[k]["sessionID"]
    return d.get("sessionID")


def load(path, default=None):
    try:
        return json.load(open(path))
    except (OSError, ValueError):
        return default


def text_of(path):
    try:
        return open(path, errors="replace").read()
    except OSError:
        return ""


ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")


class Norm:
    """Replaces what differs from run to run: ids, hashes, ports, clock values."""
    ID = re.compile(r"\b(ses|msg|evt|sh|prt|job|pty|tool|per|frm|call)_[0-9A-Za-z]{16,}\b|\b(err)_[0-9a-f]{8}\b")
    HEX = re.compile(r"\b[0-9a-f]{32,64}\b")
    PORT = re.compile(r"(127\.0\.0\.1|localhost):[0-9]{2,5}")
    STAMP = re.compile(r"\b20[0-9]{2}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z?\b")
    CLOCK_KEYS = {"created", "updated", "busy", "idle", "started", "completed", "t", "wallTimeSeconds", "pid", "released",
                  "progressToken", "duration", "durationMs", "seq"}

    def __init__(self, run):
        self.ids = {}
        self.run = run

    def s(self, v):
        def rep(m):
            if m.group(0) == "ses_zygoprobe0000000000000001":
                return "ses-chosen-by-the-caller"
            pre = m.group(1) or m.group(2)
            n = self.ids.setdefault(m.group(0), len([k for k in self.ids if k.startswith(pre + "_")]) + 1)
            return "%s-%d" % (pre, n)
        v = self.ID.sub(rep, v)
        v = self.HEX.sub("<hex>", v)
        v = self.PORT.sub(r"\1:PORT", v)
        v = self.STAMP.sub("<time>", v)
        return v

    def o(self, v, key=None, cut=600):
        if isinstance(v, dict):
            return {k: self.o(x, k, cut) for k, x in v.items() if k != "traceparent"}
        if isinstance(v, list):
            return [self.o(x, key, cut) for x in v]
        if isinstance(v, str):
            if key == "slug":
                return "<slug>"
            v = self.s(v)
            return v if len(v) <= cut else v[:cut] + " [cut, %d characters]" % len(v)
        if isinstance(v, (int, float)) and not isinstance(v, bool) and key in self.CLOCK_KEYS:
            return 0
        return v


def analyze(run, fx, version, schema_url, date, key, server_pw, dummy):
    N = Norm(run)
    cap = run + "/cap/"
    os.makedirs(fx + "/help", exist_ok=True)

    def put(name, value, cut=600):
        path = os.path.join(fx, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            if isinstance(value, str):
                f.write(N.s(ANSI.sub("", value)))
                if value and not value.endswith("\n"):
                    f.write("\n")
            else:
                json.dump(N.o(value, cut=cut), f, indent=1, ensure_ascii=False)
                f.write("\n")

    recs = []
    if os.path.isdir(run + "/rec"):
        for f in sorted(os.listdir(run + "/rec")):
            if f[:1].isdigit() and f.endswith(".json"):
                r = load(run + "/rec/" + f)
                if r:
                    recs.append(r)
    posts = [r for r in recs if r.get("method") == "POST" and isinstance(r.get("body"), dict) and "messages" in r["body"]]
    js = lambda v: json.dumps(v, ensure_ascii=False)
    has = lambda r, s: s in js(r["body"])
    last = lambda r: r["body"]["messages"][-1]
    tools = lambda r: [t.get("name") for t in r["body"].get("tools") or []]
    is_title = lambda r: "You name conversations" in js(r["body"].get("system"))[:400]
    is_compaction = lambda r: "You MUST summarize the conversation" in js(last(r))

    def part(marker, title=False):
        return [r for r in posts if has(r, marker) and (title or not is_title(r))]

    def digest(r):
        h = r["headers"]
        return {"path": r.get("path"), "credential": r.get("credential"), "model": r["body"].get("model"),
                "max_tokens": r["body"].get("max_tokens"),
                "headers": {k: v for k, v in h.items() if k.startswith(("x-layer", "x-zygo", "x-opencode", "x-session", "x-parent", "user-agent"))},
                "tools": tools(r), "messages": len(r["body"]["messages"]),
                "kind": "title" if is_title(r) else "compaction" if is_compaction(r) else "main",
                "plugin text in system": [m for m in ("tracer-v2-session-context", "tracer-v2-title-context", "tracer-v2-compaction-context") if m in js(r["body"].get("system"))],
                "system[0] start": ((r["body"].get("system") or [{}])[0].get("text") or "")[:60] if isinstance(r["body"].get("system"), list) else None,
                "last message": last(r)}

    def tool_result(r):
        out = []
        for m in r["body"]["messages"][-1:]:
            for b in m.get("content") if isinstance(m.get("content"), list) else []:
                if b.get("type") == "tool_result":
                    out.append(b)
        return out

    def result_after(tool_use_id):
        for r in posts:
            for b in tool_result(r):
                if b.get("tool_use_id") == tool_use_id:
                    return b
        return None

    def result_text(b):
        if b is None:
            return None
        c = b.get("content")
        if isinstance(c, list):
            return "".join(x.get("text", "") for x in c if isinstance(x, dict))
        return c

    s1 = calls(run + "/plog-s1/calls.jsonl")
    first = {}
    count = collections.Counter()
    for c in s1:
        k = kind_of(c)
        count[k] += 1
        first.setdefault(k, c["data"])

    def hook_calls(log, name, pred=lambda e: True):
        return [c["data"] for c in log if c["hook"] == name and pred(c["data"].get("event") or c["data"])]

    def ev(log, type_):
        return [c["data"] for c in log if c["hook"] == "event" and c["data"].get("type") == type_]

    in_ = lambda e, s: s in js(e.get("input"))
    api = lambda n: load(cap + "api-" + n + ".json", {})
    data = lambda n: (api(n) or {}).get("data") or []

    # ---- A: config delivery --------------------------------------------------------------------
    hooks_req = part("tracer-v2-hooks")
    st_req = part("tracer-v2-standalone")
    st_log = calls(run + "/plog-standalone/calls.jsonl")
    setup = lambda log: next((c["data"] for c in log if c["hook"] == "setup.start"), {})
    mcp_s1 = calls(run + "/mcp-s1.log")
    mcp_native = calls(run + "/mcp-native.log")
    A = {
        "--standalone": {
            "the client starts its server as a child with these arguments (process.argv in the plugin)": setup(st_log).get("argv"),
            "OPENCODE_CONFIG_CONTENT applied: X-Layer header of the request": sorted({r["headers"].get("x-layer") for r in st_req}),
            "OPENCODE_CONFIG_CONTENT applied: model of the request": sorted({r["body"].get("model") for r in st_req}),
            "OPENCODE_CONFIG_DIR applied: the plugin of <config dir>/plugins/zygo-probe/ ran setup": bool(setup(st_log)),
            "environment of the client seen in the plugin (N2_OC_MARK)": (setup(st_log).get("env") or {}).get("N2_OC_MARK"),
            "processes of the run after `run --standalone` ended": text_of(cap + "procs-after-standalone.txt").splitlines(),
        },
        "private `serve --port 0` and `--server <url>`": {
            "serve prints the URL and a generated password on stdout": bool(re.search(r"^server listening on http://127\.0\.0\.1:\d+$", text_of(run + "/serve.out"), re.M)) and "server password " in text_of(run + "/serve.out"),
            "client without OPENCODE_PASSWORD": ANSI.sub("", text_of(cap + "run-nopw.out")).strip().splitlines()[-1:],
            "X-Layer header of the requests (the server has 'inline', the client has 'client-env')": sorted({str(r["headers"].get("x-layer")) for r in hooks_req}),
            "a request with the client's header value 'client-env'": any(r["headers"].get("x-layer") == "client-env" for r in posts),
            "N2_OC_MARK in the plugin (the server has 'server-env', the client has 'client-env')": (setup(s1).get("env") or {}).get("N2_OC_MARK"),
            "N2_OC_MARK in the MCP server process": sorted({str((c.get("env") or {}).get("N2_OC_MARK")) for c in mcp_s1}),
            "processes of the run after SIGTERM to the server": text_of(cap + "procs-after-serve.txt").splitlines(),
        },
        "TUI --standalone": {
            "processes while the TUI runs (command lines)": sorted({re.sub(r"^\s*\d+\s+", "", l).replace(os.path.dirname(os.path.realpath(sys.argv[0])), "<premises>/opencode") for l in text_of(cap + "procs-tui-running.txt").splitlines()}),
            "listening TCP sockets of these processes (ss -ltnp)": text_of(cap + "tui-listen.txt").strip() or "not run: no `ss` tool",
            "after SIGTERM to the TUI": text_of(cap + "tui-term.txt").splitlines(),
            "processes of the run after SIGTERM to the TUI": text_of(cap + "procs-after-tui-term.txt").splitlines(),
            "processes of the run 5 s after SIGKILL to the TUI": text_of(cap + "procs-after-tui-kill.txt").splitlines(),
        },
        "timing (seconds, this run)": text_of(cap + "timing.txt").splitlines(),
    }
    A["TUI --standalone"]["processes while the TUI runs (command lines)"] = [re.sub(r"\S*/(opencode|python3)\b", r"\1", l, count=1) for l in A["TUI --standalone"]["processes while the TUI runs (command lines)"]]

    # ---- B: config shape and precedence -----------------------------------------------------------
    models = {m.get("providerID", "") + "/" + m.get("id", ""): m for m in data("model")}
    agents = {a.get("id"): a for a in data("agent")}
    lead = models.get("zygo/lead") or {}
    layers = {111111: "user", 222222: "project", 333333: "inline", 444444: "config dir file"}
    listed = lambda n: [l.strip() for l in ANSI.sub("", text_of(cap + n)).splitlines() if re.match(r"^\s*[a-z0-9-]+/\S+\s*$", l)]
    poc2 = {
        "inline enabled_providers ['zygo'] and disabled_providers; the user config disables zygo; OPENCODE_CONFIG_DIR set (as zygo sets it): models": listed("poc2-a-user-disables-configdir-set.txt"),
        "the same without OPENCODE_CONFIG_DIR (the user config is read): models": listed("poc2-b-user-disables-no-configdir.txt"),
        "the same without OPENCODE_CONFIG_DIR: sources of `debug config`": [s.get("path") or s.get("source") or s.get("type") for s in load(cap + "poc2-b-debug-config.json", []) if isinstance(s, dict)],
        "the project .opencode/opencode.json disables zygo; OPENCODE_CONFIG_DIR set: models": listed("poc2-c-project-disables.txt"),
        "the project config disables zygo: `run` output": [l for l in ANSI.sub("", text_of(cap + "poc2-c-run.out")).splitlines() if l.strip()][-1:],
        "the project config disables zygo: a request reached the mock": bool([r for r in posts if has(r, "tracer-v2-poc2-project-disable")]),
    }
    edit_rules = lambda a: [p for p in (agents.get(a) or {}).get("permissions") or [] if p.get("action") == "edit"]
    hr = hooks_req[0] if hooks_req else None
    title_req = [r for r in posts if is_title(r)]
    flags_req = part("tracer-v2-model-flag")
    mlist = [l.strip() for l in ANSI.sub("", text_of(cap + "models.txt")).splitlines() if "/" in l]
    nat_req = part("tracer-v2-native")
    direct_req = part("tracer-v2-direct")
    dbg = load(cap + "debug-config.json", [])
    dbg_native = load(cap + "debug-config-native.json", [])
    src = lambda d: [{"type": s.get("type"), "path": s.get("path"), "source": s.get("source"), "keys": sorted((s.get("info") or {}).keys())} for s in d if isinstance(s, dict)]
    B = {
        "POC2 provider disable": poc2,
        "V1 shape (what zygo writes today); layers: user config, <config dir>/opencode.json, project, inline": {
            "sources of `debug config`, in order": src(dbg),
            "the user config ~/.config/opencode/opencode.json is a source (OPENCODE_CONFIG_DIR is set)": any("/home/.config/opencode" in str(s.get("path")) for s in dbg if isinstance(s, dict)),
            "zygo/lead limit.context (user 111111, project 222222, inline 333333, config dir file 444444)": (lead.get("limit") or {}).get("context"),
            "zygo/lead limit.context winner": layers.get((lead.get("limit") or {}).get("context")),
            "zygo/lead headers (merged from the layers?)": lead.get("headers"),
            "zygo/lead settings.baseURL is the mock": "/v1" in str((lead.get("settings") or {}).get("baseURL")),
            "zygo/lead package (from npm @ai-sdk/anthropic)": lead.get("package"),
            "the API reply of GET /api/model holds the provider key in clear": key in text_of(cap + "api-model.json"),
            "the API reply of GET /api/provider holds the provider key in clear": key in text_of(cap + "api-provider.json"),
            "the API reply of GET /api/config holds the provider key in clear": key in text_of(cap + "api-config.json"),
            "`opencode debug config` shows the provider key as": sorted(set(re.findall(r'"apiKey": "([^"]*)"', text_of(cap + "debug-config.json")))),
            "agent build: model": (agents.get("build") or {}).get("model"),
            "agent build: edit rules, in order (config dir file allow, project ask, inline deny)": edit_rules("build"),
            "agent plan: edit rules": edit_rules("plan"),
            "agents from the inline config (id, mode, model, system)": {k: {x: a.get(x) for x in ("mode", "model", "system", "description", "steps")} for k, a in agents.items() if str(k).startswith("zygo-")},
            "agent title: model (from small_model)": (agents.get("title") or {}).get("model"),
            "models listed by `opencode models`": mlist,
            "a model of the user-config provider 'other' is listed": any(l.startswith("other/") for l in mlist),
            "a request reached the user-config provider (path /other/...)": any("/other/" in str(r.get("path")) for r in recs),
            "zygo is listed although the user and project configs disable it": any(l.startswith("zygo/") for l in mlist),
            "providers of GET /api/provider": [{k: p.get(k) for k in ("id", "activation", "package")} for p in data("provider")],
            "main request: model": hr and hr["body"].get("model"),
            "main request: path": hr and hr.get("path"),
            "main request: credential the mock saw ('alt' is the session key of the {file:} token file)": hr and hr.get("credential"),
            "main request: x-layer headers": hr and {k: v for k, v in hr["headers"].items() if k.startswith(("x-layer", "x-zygo"))},
            "main request: max_tokens (limit.output 4000)": hr and hr["body"].get("max_tokens"),
            "main request: tools (inline permission.edit deny; config dir file allow; project ask)": hr and tools(hr),
            "title requests: models (small_model zygo/read)": sorted({r["body"].get("model") for r in title_req}),
            "mcp servers after the first prompt (GET /api/mcp)": data("mcp-after"),
            "mcp.zygo command: arguments of the started servers (the same-name entry of the project layer has the argument project-zygo)": sorted({js(c.get("argv")) for c in mcp_s1 if c.get("method") in ("initialize", "server/discover")}),
            "`run -m zygo/code --agent plan`: model and tools of the request": flags_req and {"model": flags_req[0]["body"].get("model"), "tools": tools(flags_req[0])},
            "files of the run that hold the session key": [l for l in text_of(cap + "key-files.txt").splitlines()],
        },
        "native V2 shape (providers, agents, permissions, policies, mcp.servers, commands, plugins)": {
            "sources of `debug config`, in order": src(dbg_native),
            "models listed by `opencode models`": [l.strip() for l in ANSI.sub("", text_of(cap + "models-native.txt")).splitlines() if "/" in l],
            "main request: model": nat_req and nat_req[0]["body"].get("model"),
            "main request: credential": nat_req and nat_req[0].get("credential"),
            "main request: x-layer headers": nat_req and {k: v for k, v in nat_req[0]["headers"].items() if k.startswith(("x-layer", "x-zygo"))},
            "main request: tools (permissions: edit deny; mcp codemode false)": nat_req and tools(nat_req[0]),
            "title request model (agents.title.model zygo/read)": sorted({r["body"].get("model") for r in posts if is_title(r) and has(r, "tracer-v2-native")}),
            "plugin of the `plugins` key (an absolute folder path) ran setup": bool(setup(calls(run + "/plog-native/calls.jsonl"))),
            "agent zygo-code named in the main request": bool(nat_req) and has(nat_req[0], "tracer-v2-agent-description"),
        },
        "system and managed config": "not run: /etc/opencode/opencode.json(c) needs administrator rights; this run does not write it",
    }

    # ---- C: plugin ----------------------------------------------------------------------------------
    plugins = data("plugin")
    local = [p for p in plugins if (p.get("source") or {}).get("type") != "builtin"]
    before = hook_calls(s1, "tool.execute.before")
    after = hook_calls(s1, "tool.execute.after")
    perm = hook_calls(s1, "permission.evaluate")
    b_of = lambda s: next((d for d in before if in_(d["event"], s)), None)
    a_of = lambda s: next((d for d in after if in_(d["event"], s)), None)
    race = calls(run + "/plog-race/calls.jsonl")
    t_of = lambda log, name: next((c["t"] for c in log if kind_of(c) == name), None)
    race_req = part("tracer-v2-race")
    mail_req = part("tracer-v2-mail")
    big_all = part("tracer-v2-big") + [r for r in posts if has(r, "tracer-v2-summary objective")]
    comp_req = [r for r in posts if is_compaction(r)]
    after_comp = [r for r in posts if "<conversation-checkpoint>" in js(r["body"]["messages"]) and not is_title(r)]
    sub_child = [r for r in posts if has(r, "tracer-v2-child-prompt") and r["headers"].get("x-opencode-parent-session-id")]
    created = ev(s1, "session.created")
    child_created = [e for e in created if (e.get("data") or {}).get("parentID")]
    ctx = [c["data"] for c in s1 if c["hook"] == "session.context"]
    child_ids = {(e.get("data") or {}).get("sessionID") for e in child_created}
    types = sorted(k[6:] for k in count if k.startswith("event:"))
    syn = [c["data"] for c in s1 if c["hook"].startswith("session.synthetic")]
    cut = lambda v, n=300: v if v is None or len(v) <= n else v[:n] + " [cut]"
    C = {
        "loading": {
            "local plugins of GET /api/plugin (source, state)": [{"id": p.get("id"), "source": p.get("source"), "state": p.get("state")} for p in local],
            "builtin plugins of GET /api/plugin (count)": len(plugins) - len(local),
            "`import { Plugin } from \"@opencode/plugin\"` resolved in a folder with no package.json and no node_modules": bool(setup(s1)),
            "ctx keys": setup(s1).get("ctxKeys"),
            "ctx.session keys": setup(s1).get("sessionKeys"),
            "ctx.tool keys": setup(s1).get("toolKeys"),
            "ctx.location": setup(s1).get("location"),
            "ctx.app": setup(s1).get("app"),
            "1.x plugin file <config dir>/plugins/zygo.js: its init log exists (it ran)": os.path.exists(run + "/plog-s1/plugin-init.json"),
            "private server, before the first prompt: agent ids of GET /api/agent": [a.get("id") for a in data("agent-early")],
            "private server, before the first prompt: an agent of GET /api/agent has a model": any(a.get("model") for a in data("agent-early")),
            "private server, before the first prompt: MCP servers of GET /api/mcp": data("mcp"),
            "private server, after the first prompt: agent ids of GET /api/agent": [a.get("id") for a in data("agent")],
        },
        "node:child_process (spawnSync /bin/echo)": {"in setup": setup(s1).get("child"), "in the execute.before hook": (before[0].get("child") if before else None)},
        "tool execute.before": {
            "event keys": before[0]["keys"] if before else None,
            "tools seen": sorted({d["event"].get("tool") for d in before}),
            "deny by throw: tool_result the model got": result_text(result_after("toolu_hk_02_shell")),
            "deny by throw: is_error": (result_after("toolu_hk_02_shell") or {}).get("is_error"),
            "deny by throw: execute.after ran for that call": a_of("tracer-v2-deny-me") is not None,
            "deny by throw: session.tool.failed data": next(((e.get("data") or {}) for e in ev(s1, "session.tool.failed") if (e.get("data") or {}).get("id") == "toolu_hk_02_shell"), None),
            "deny by ctx.permission.hook('evaluate') effect deny: tool_result the model got": result_text(result_after("toolu_hk_03_shell")),
            "deny by permission hook: execute.after ran for that call (status)": (a_of("tracer-v2-permdeny-me") or {}).get("event", {}).get("status"),
            "permission.evaluate event keys": perm[0]["keys"] if perm else None,
            "permission.evaluate first event": perm[0]["event"] if perm else None,
            "input replaced in the hook (event.input = ...): tool_result the model got": result_text(result_after("toolu_hk_04_shell")),
            "subagent tool: the hook saw it before the child session": b_of("tracer-v2-child-prompt") is not None,
            "subagent tool denied by throw: tool_result": cut(result_text(result_after("toolu_sub_00_subagent"))),
            "subagent tool denied by throw: a child session was made for it": any("denied child" in js(e) for e in created),
        },
        "tool execute.after": {
            "event keys": after[0]["keys"] if after else None,
            "result keys (shell)": sorted((after[0]["event"].get("result") or {}).keys()) if after else None,
            "result of the first shell call": after[0]["event"].get("result") if after else None,
            "event.result.content replaced by a string: tool_result the model got": result_text(result_after("toolu_hk_01_shell")),
            "unchanged call: tool_result the model got": result_text(result_after("toolu_hk_00_shell")),
        },
        "session hook context (system text)": {
            "event keys": first.get("session.context", {}).get("keys"),
            "system entry shape": first.get("session.context", {}).get("systemShape"),
            "text pushed to event.system is in every main request": bool(hooks_req) and all("tracer-v2-session-context" in js(r["body"].get("system")) for r in hooks_req),
            "the pushed text is the last system block": bool(hooks_req) and (hooks_req[0]["body"]["system"][-1].get("text") == "tracer-v2-session-context"),
            "cache_control marks of the system blocks (main request)": hooks_req and [bool(s.get("cache_control")) for s in hooks_req[0]["body"]["system"]],
            "called for a title request": any("You name conversations" in js(d.get("lastMessage")) for d in ctx),
            "called for the compaction request": None,
            "a text block pushed to the last user message (this request only)": bool(mail_req) and has(mail_req[0], "tracer-v2-context-part"),
        },
        "session hook prompt (user prompt)": {
            "event keys": first.get("session.prompt", {}).get("keys"),
            "first event": first.get("session.prompt", {}).get("event"),
            "event.prompt has a parts list": "parts" in (first.get("session.prompt", {}).get("event", {}).get("prompt") or {}),
            "text appended to event.prompt.text is in the request": bool(mail_req) and has(mail_req[0], "tracer-v2-prompt-line"),
            "ctx.session.synthetic from the hook: result": syn[0] if syn else None,
            "messages of the request (synthetic message, then the prompt)": mail_req and mail_req[0]["body"]["messages"],
            "called for the prompt of a child session (the subagent tool)": any(c["hook"] == "session.prompt" and session_of(c) in child_ids for c in s1),
        },
        "session hook compaction": {
            "event keys": first.get("session.compaction", {}).get("keys"),
            "calls": count.get("session.compaction", 0),
            "text pushed to event.system is in the compaction request": bool(comp_req) and "tracer-v2-compaction-context" in js(comp_req[0]["body"].get("system")),
            "compaction request: model, tools listed, system[0] start": comp_req and {"model": comp_req[0]["body"].get("model"), "tools": len(tools(comp_req[0])), "system[0]": comp_req[0]["body"]["system"][0]["text"][:60]},
            "compaction events": [t for t in types if "compaction" in t],
            "first request after the compaction holds the summary as <conversation-checkpoint>": bool(after_comp),
        },
        "session hook title": {
            "event keys": first.get("session.title", {}).get("keys"),
            "model": first.get("session.title", {}).get("model"),
            "text pushed to event.system is in the title request": bool(title_req) and any("tracer-v2-title-context" in js(r["body"].get("system")) for r in title_req),
            "the context hook text is in a title request": any("tracer-v2-session-context" in js(r["body"].get("system")) for r in title_req),
        },
        "events (ctx.event.subscribe)": {
            "event keys (session.created)": sorted(created[0].keys()) if created else None,
            "session.created data of a top session": next(((e.get("data") or {}) for e in created if not (e.get("data") or {}).get("parentID")), None),
            "session.created data of a child session": (child_created[0].get("data") if child_created else None),
            "event types seen": types,
            "1.x names seen (session.status, session.idle, session.updated, session.deleted)": [t for t in ("session.status", "session.idle", "session.updated", "session.deleted") if t in types],
            "an event has `properties`": any("properties" in (c["data"] or {}) for c in s1 if c["hook"] == "event"),
            "session.execution.started data": (ev(s1, "session.execution.started") or [{}])[0].get("data"),
            "session.execution.succeeded data": (ev(s1, "session.execution.succeeded") or [{}])[0].get("data"),
        },
        "load order (plugin setup waits 6 s, `run --standalone`)": {
            "setup.end before the prompt hook": None if not race else (t_of(race, "setup.end") or 0) <= (t_of(race, "session.prompt") or 0),
            "time from setup.start to the prompt hook": None if not race or t_of(race, "session.prompt") is None else "about %d s" % round((t_of(race, "session.prompt") - t_of(race, "setup.start")) / 1000.0),
            "the first tool call went through execute.after (the model got the replaced output)": result_text(result_after("toolu_race_00_shell")),
            "the first main request holds the context hook text": bool(race_req) and "tracer-v2-session-context" in js(race_req[0]["body"].get("system")),
        },
    }
    C["session hook context (system text)"]["called for the compaction request"] = any("You MUST summarize" in js(d.get("lastMessage")) for d in ctx)

    # ---- D: MCP ---------------------------------------------------------------------------------------
    mcp_req = part("tracer-v2-mcp")
    view = "".join("%4d tracer-v2-view\n" % i for i in range(1, 401))
    view40 = "".join("%4d tracer-v2-view\n" % i for i in range(1, 41))

    def po4(tid, reply):
        seen = result_text(result_after(tid))
        if seen is None:
            return None
        return {"reply bytes": len(reply), "seen bytes": len(seen), "reply found": reply in seen, "wrapper bytes": len(seen) - len(reply) if reply in seen else None,
                "wrapper": seen.replace(reply, "<reply>") if reply in seen and len(seen) != len(reply) else ""}

    own = lambda log: [c for c in log if not c.get("argv")]  # the inline mcp.zygo entry has no extra argument
    proto = lambda log: [{"method": c.get("method"), "protocolVersion": ((c.get("params") or {}).get("protocolVersion") or ((c.get("params") or {}).get("_meta") or {}).get("io.modelcontextprotocol/protocolVersion"))} for c in log if c.get("method") in ("server/discover", "initialize")]
    mb = [d for d in before if str(d["event"].get("tool")).startswith("zygo_")]
    D = {
        "default (codemode on)": {
            "MCP server status (GET /api/mcp after the first prompt)": data("mcp-after"),
            "handshake requests of OpenCode to the server of the inline mcp.zygo entry, in order": proto(own(mcp_s1))[:4],
            "MCP servers started (the extra argument names the layer of the entry)": sorted({js(c.get("argv")) for c in mcp_s1}),
            "clientInfo": next(((c.get("params") or {}).get("clientInfo") for c in mcp_s1 if c.get("method") == "initialize"), None),
            "tools/call _meta keys": sorted({k for c in mcp_s1 if c.get("method") == "tools/call" for k in ((c.get("params") or {}).get("_meta") or {})}),
            "tool names in the request": mcp_req and tools(mcp_req[0]),
            "a zygo_ tool is in the request tool list": bool(mcp_req) and any(str(t).startswith("zygo_") for t in tools(mcp_req[0])),
            "the system text lists tools.zygo.probe_tool for the `execute` tool": bool(mcp_req) and "tools.zygo.probe_tool" in js(mcp_req[0]["body"].get("system")),
            "the model calls zygo_probe_tool by that name: tool_result": cut(result_text(result_after("toolu_mc_00_zygo_probe_tool")), 400),
            "the model calls execute with tools.zygo.probe_tool({}): tool_result": result_text(result_after("toolu_mc_01_execute")),
            "tool names in the plugin hooks (execute.before)": sorted({d["event"].get("tool") for d in mb}),
            "hook event `codemode` and info.options of the MCP tool": mb and {"codemode": mb[-1]["event"].get("codemode"), "options": (mb[-1]["event"].get("info") or {}).get("options")},
            "permission action of the MCP tool": sorted({d["event"].get("action") for d in perm if str(d["event"].get("action")).startswith("zygo_")}),
            "PO4 result_view through execute, 400 lines": po4("toolu_mc_02_execute", view),
            "PO4 result_view through execute, 40 lines": po4("toolu_mc_03_execute", view40),
        },
        "codemode false and protocol legacy (native shape run)": {
            "handshake requests of OpenCode (three OpenCode starts), in order": proto(mcp_native)[:4],
            "tool names in the request": direct_req and tools(direct_req[0]),
            "zygo_probe_tool and zygo_result_view are in the request tool list": bool(direct_req) and {"zygo_probe_tool", "zygo_result_view"} <= set(tools(direct_req[0])),
            "direct call zygo_probe_tool: tool_result": result_text(result_after("toolu_dr_00_zygo_probe_tool")),
            "PO4 result_view direct, 400 lines": po4("toolu_dr_01_zygo_result_view", view),
            "PO4 result_view direct, 40 lines": po4("toolu_dr_02_zygo_result_view", view40),
        },
    }

    # ---- E: command line --------------------------------------------------------------------------------
    helps = {}
    for f in sorted(os.listdir(run + "/help")):
        t = text_of(run + "/help/" + f)
        helps[f[:-4]] = t
        put("help/" + f, t)
    usage = lambda t: next((l.strip() for l in t.splitlines() if l.strip().startswith("opencode")), None)
    flag_cmds = lambda flag: sorted(k for k, t in helps.items() if re.search(r"^\s+%s\b" % re.escape(flag), t, re.M) and "-" not in k)
    res_req = part("tracer-v2-second-prompt")
    sl_after = load(cap + "session-list-after.json", [])
    sl_ids = [s.get("id") for s in sl_after] if isinstance(sl_after, list) else []
    ask_off = ANSI.sub("", text_of(cap + "run-ask-off.out"))
    E = {
        "usage line of each help capture": {k: usage(t) for k, t in helps.items()},
        "second-level help prints the root usage (opencode <subcommand> ...)": sorted(k for k, t in helps.items() if "-" in k and usage(t) == usage(helps.get("opencode", ""))),
        "commands whose help lists --model": flag_cmds("--model"),
        "commands whose help lists --agent": flag_cmds("--agent"),
        "commands whose help lists --auto": flag_cmds("--auto"),
        "commands whose help lists --session": flag_cmds("--session"),
        "commands whose help lists --standalone": flag_cmds("--standalone"),
        "TUI with -m zygo/lead": [l for l in ANSI.sub("", text_of(cap + "tui-m.txt")).splitlines() if l.strip()][-6:],
        "TUI with --agent plan": [l for l in ANSI.sub("", text_of(cap + "tui-agent.txt")).splitlines() if l.strip()][-6:],
        "`run --command zygo-cmd`": [l for l in ANSI.sub("", text_of(cap + "run-command-flag.txt")).splitlines() if l.strip()][-3:],
        "TUI model and agent: status line of the prompt box with config model zygo/lead and default_agent plan": [l.strip(" ┃│") for l in text_of(cap + "tui-start.txt").splitlines() if "lead" in l and "zygo" in l][:2],
        "TUI: --auto is accepted before or after other root flags (`opencode --standalone --auto` started)": "ctrl+p" in text_of(cap + "tui-start.txt"),
        "`run -s <id>`: the request of the second prompt holds the first prompt": bool(res_req) and has(res_req[0], "tracer-v2-first-prompt"),
        "`run --session=ses_zygoprobe0000000000000001` (unknown id): a session with that id exists after": "ses_zygoprobe0000000000000001" in sl_ids,
        "`run --session=ses_...` (unknown id): the request carried that id in x-opencode-session-id": any(r["headers"].get("x-opencode-session-id") == "ses_zygoprobe0000000000000001" for r in part("tracer-v2-chosen-id")),
        "`run --session=zygo-not-an-id`": [l for l in ANSI.sub("", text_of(cap + "run-badid.out")).splitlines() if l.strip()][-2:],
        "agent with permission bash ask, `run` without --auto: output": [l for l in ask_off.splitlines() if l.strip()][-6:],
        "agent with permission bash ask, without --auto: the command ran": result_text(result_after("toolu_ask_00_shell")),
        "agent with permission bash ask, `run --auto`: the command ran": result_text(result_after("toolu_aut_00_shell")),
    }

    # ---- F: sessions --------------------------------------------------------------------------------------
    db = run + "/home/.local/share/opencode/opencode.db"
    dbinfo = {"exists": os.path.exists(db)}
    try:
        con = sqlite3.connect("file:" + db + "?mode=ro", uri=True)
        tabs = [r[0] for r in con.execute("select name from sqlite_master where type='table' order by name")]
        dbinfo["tables"] = tabs
        for t in tabs:
            if t in ("session", "session_v2"):
                cols = [r[1] for r in con.execute("pragma table_info(%s)" % t)]
                dbinfo[t + " columns"] = cols
                dbinfo[t + " rows"] = con.execute("select count(*) from %s" % t).fetchone()[0]
                pc = next((c for c in cols if "parent" in c.lower()), None)
                if pc:
                    dbinfo[t + " rows with a value in " + pc] = con.execute("select count(*) from %s where %s is not null" % (t, pc)).fetchone()[0]
        con.close()
    except sqlite3.Error as e:
        dbinfo["error"] = str(e)
    child = api("session-child")
    child = child.get("data", child) if isinstance(child, dict) else child
    sid_env = result_text(result_after("toolu_hk_06_shell"))
    F = {
        "database (XDG_DATA_HOME/opencode/opencode.db)": dbinfo,
        "paths of `opencode debug paths` (names)": [l.split()[0] for l in text_of(cap + "paths.txt").splitlines() if l.strip()],
        "request headers of a top session": hr and {k: v for k, v in hr["headers"].items() if k.startswith(("x-opencode", "x-session", "x-parent"))},
        "request headers of a child session": sub_child and {k: v for k, v in sub_child[0]["headers"].items() if k.startswith(("x-opencode", "x-session", "x-parent"))},
        "x-opencode-session-id of a child request differs from the parent's id": bool(sub_child) and sub_child[0]["headers"].get("x-opencode-session-id") != sub_child[0]["headers"].get("x-opencode-parent-session-id"),
        "`session list --format json`: keys of an entry": sorted(sl_after[0].keys()) if isinstance(sl_after, list) and sl_after else None,
        "`session list` shows a child session": bool(child_ids & set(sl_ids)),
        "GET /api/session/<child id>": child if not isinstance(child, dict) else {k: child.get(k) for k in ("id", "parentID", "agent", "model", "title", "outcome") if k in child},
        "plugin hooks carry sessionID (execute.before, prompt, context)": all(bool(first.get(h, {}).get("event", first.get(h, {})).get("sessionID")) for h in ("tool.execute.before", "session.prompt", "session.context") if h in first),
        "shell tool: OPENCODE_SESSION_ID in the command's environment is the session id": None if sid_env is None or not hr else sid_env.strip() == "sid=" + str(hr["headers"].get("x-opencode-session-id")),
        "MCP tools/call carries the session id in _meta[\"ai.opencode/sessionID\"]": any("ai.opencode/sessionID" in ((c.get("params") or {}).get("_meta") or {}) for c in mcp_s1),
    }

    # ---- G: files in the config folder -----------------------------------------------------------------------
    skills = {s.get("id"): s for s in data("skill")}
    commands = {c.get("name"): c for c in data("command")}
    G = {
        "skill <config dir>/skills/zygo-probe-skill/SKILL.md listed (GET /api/skill)": "zygo-probe-skill" in skills,
        "skill named in the main request": bool(hr) and has(hr, "zygo-probe-skill"),
        "agent <config dir>/agents/zygo-file-agent.md listed (GET /api/agent)": {k: (agents.get("zygo-file-agent") or {}).get(k) for k in ("mode", "description", "system")} if "zygo-file-agent" in agents else False,
        "agent file named in the main request (subagent tool text)": bool(hr) and has(hr, "tracer-v2-file-agent description"),
        "command <config dir>/commands/zygo-file-cmd.md listed (GET /api/command)": commands.get("zygo-file-cmd", False),
        "command file expanded with its arguments (session.command of the API)": bool(part("tracer-v2-file-command body: tracer-v2-filecmd-args")),
        "inline command zygo-cmd listed": commands.get("zygo-cmd", False),
        "inline command expanded with its arguments (session.command of the API)": bool(part("tracer-v2-command body: tracer-v2-cmd-args")),
        "inline subagent zygo-code named in the main request": bool(hr) and has(hr, "tracer-v2-agent-description"),
    }

    # ---- H: the other premise rows ------------------------------------------------------------------------------
    cap_req = part("tracer-v2-steps")
    child_ctx = [d for d in ctx if d.get("sessionID") in child_ids]
    comp_t = t_of(s1, "session.compaction")
    ctx_after_comp = [c["data"] for c in s1 if c["hook"] == "session.context" and comp_t is not None and c["t"] >= comp_t and "conversation-checkpoint" in js(c["data"].get("lastMessage"))]
    tui_first = part("tracer-v2-tui-first")
    tui_second = part("tracer-v2-tui-second")
    schema = load(cap + "config-schema.json")
    q7 = "not run: the schema was not fetched (" + (text_of(cap + "config-schema.err").strip() or "no reply") + ")"
    if isinstance(schema, dict):
        props = schema.get("properties") or {}
        blob = js(schema)
        q7 = {"source": schema_url, "retrieved": date,
              "top-level keys zygo writes today (V1 names) in the schema": {k: k in props for k in ("model", "small_model", "enabled_providers", "disabled_providers", "provider", "agent", "default_agent", "mcp", "command", "permission", "plugin")},
              "V1 names marked deprecated in the schema": sorted(k for k in ("small_model", "enabled_providers", "disabled_providers", "provider", "agent", "command", "permission", "plugin") if (props.get(k) or {}).get("deprecated")),
              "V2 names in the schema": {k: k in props for k in ("providers", "agents", "commands", "permissions", "policies", "plugins", "skills")},
              "mcp.servers in the schema": "servers" in js(props.get("mcp")),
              "codemode in the schema": "codemode" in blob, "top-level key count": len(props)}
    names = text_of(cap + "binary-env-names.txt")
    H = {
        "PO3 shell tool: both streams in one output (execute.after result.output.output)": next((d["event"].get("result", {}).get("output") for d in after if in_(d["event"], "err-line")), None),
        "PO3 tool_result the model got": result_text(result_after("toolu_hk_05_shell")),
        "A-20 agent with steps 2 and two scripted tool calls: requests": [{"tools": len(tools(r)), "tool_choice": r["body"].get("tool_choice"), "last message": cut(js(last(r)), 260)} for r in cap_req],
        "ST3 context hook calls after the compaction (model, agent) whose last message is the checkpoint": [{"model": d.get("model"), "agent": d.get("agent")} for d in ctx_after_comp][:2],
        "ST3 the first main request after the compaction holds the context hook text": bool(after_comp) and "tracer-v2-session-context" in js(after_comp[0]["body"].get("system")),
        "ST4 context hook calls for the child session (model, agent)": [{"model": d.get("model"), "agent": d.get("agent")} for d in child_ctx][:2],
        "ST4 the child request: model, system[0], context hook text": sub_child and {"model": sub_child[0]["body"].get("model"), "system[0]": sub_child[0]["body"]["system"][0]["text"][:60], "context text": "tracer-v2-session-context" in js(sub_child[0]["body"].get("system"))},
        "PW4 child run: parent request after the subagent call": cut(result_text(result_after("toolu_sub_01_subagent")), 260),
        "PW4 child result reaches the parent as a new user message": any("<background-result kind=\\\"subagent\\\"" in js(last(r)) for r in posts),
        "PW4 order: execute.before(subagent) before session.created of the child": None if not child_created else (next((c["t"] for c in s1 if c["hook"] == "tool.execute.before" and in_(c["data"]["event"], "tracer-v2-child-prompt")), 0) <= next((c["t"] for c in s1 if kind_of(c) == "event:session.created" and (c["data"].get("data") or {}).get("parentID")), 0)),
        "PM2 TUI: a prompt typed with send-keys -l and a separate Enter made a request": bool(tui_first),
        "PW9 TUI: after SIGTERM, `--session=<id>` resumed; the request of the second prompt holds the first prompt and its reply": bool(tui_second) and has(tui_second[0], "tracer-v2-tui-first") and len(tui_second[0]["body"]["messages"]) >= 3,
        "PW9 messages of that request (role, text)": tui_second and [[m.get("role"), cut(result_text(m) if isinstance(m.get("content"), list) else str(m.get("content")), 80)] for m in tui_second[0]["body"]["messages"]],
        "TUI: session.created reached the plugin before the first prompt hook": None if not calls(run + "/plog-tui/calls.jsonl") else (t_of(calls(run + "/plog-tui/calls.jsonl"), "event:session.created") or 1e18) <= (t_of(calls(run + "/plog-tui/calls.jsonl"), "session.prompt") or 0),
        "`run` on a server that already loaded the plugin: session.created reached the plugin for each new top session": len([e for e in created if not (e.get("data") or {}).get("parentID")]),
        "Q7 config schema": q7,
        "Q7 names in the executable (count of occurrences)": {n: (re.search(r"(\d+) %s$" % n, names, re.M) or [None, "0"])[1] for n in ("OPENCODE_CONFIG_CONTENT", "OPENCODE_CONFIG_DIR", "OPENCODE_CONFIG", "OPENCODE_CLI_CONFIG_CONTENT", "OPENCODE_PASSWORD", "OPENCODE_SESSION_ID", "OPENCODE_DISABLE_AUTOUPDATE", "OPENCODE_DISABLE_PROJECT_CONFIG")} if names else "not run: no `strings` tool",
        "SP1 (a detached sync child with the user's SSH agent and credential helper)": "not run: it needs private GitHub repositories and the user's SSH and gh credentials (scripts/premises/live-sp1.sh)",
    }

    result = {"OpenCode": version, "A config delivery": A, "B config shape": B, "C plugin": C, "D MCP": D, "E command line": E, "F sessions": F, "G files in the config folder": G, "H other premises": H}
    put("result.json", result, cut=1500)

    # ---- raw captures ------------------------------------------------------------------------------------------
    put("paths.txt", text_of(cap + "paths.txt"))
    put("timing.txt", text_of(cap + "timing.txt"))
    put("debug-config.json", dbg, cut=400)
    put("debug-config-native.json", dbg_native, cut=400)
    for n in ("models.txt", "models-native.txt", "mcp-list.txt", "plugin-list.txt", "run-nopw.out", "run-badid.out", "run-ask-off.out",
              "run-hooks.out", "run-mcp.out", "run-sub.out", "tui-m.txt", "tui-agent.txt", "run-command-flag.txt"):
        put("out/" + n, "\n".join(l.rstrip() for l in ANSI.sub("", text_of(cap + n)).splitlines() if l.strip()))
    for n in ("tui-start.txt", "tui-after-prompt.txt", "tui-resumed.txt"):
        # Only the lines with words: the prompt box status, the messages, the footer; path lines left out.
        keep = []
        for l in text_of(cap + n).splitlines():
            for seg in re.split(r"[┃│]", l):
                seg = re.sub(r"\d+(\.\d+)?(ms| tok/s|s\b)", "<n>", seg.strip())
                if re.search(r"tracer-v2|\b(Build|Plan)\b.*lead|MCP /mcps|plugin failed|^ok$", seg) and "/" not in seg.replace("/mcps", "").replace("/plugins", "").replace("tok/s", ""):
                    keep.append(re.sub(r"\s{3,}", "   ", seg))
        put("tui/" + n, "\n".join(keep))
    put("api/agent.json", [{k: a.get(k) for k in ("id", "mode", "model", "system", "description", "steps", "permissions")} for a in data("agent") if str(a.get("id")).startswith("zygo-") or a.get("id") in ("build", "plan", "title", "general", "explore")], cut=160)
    put("api/model.json", [{k: v for k, v in m.items() if k != "variants"} for m in data("model")])
    put("api/provider.json", data("provider"))
    put("api/mcp.json", {"before the first prompt": data("mcp"), "after the first prompt": data("mcp-after")})
    put("api/plugin.json", {"local": local, "builtin ids": sorted(p.get("id") for p in plugins if p not in local)})
    put("api/skill.json", [{k: s.get(k) for k in ("id", "name", "description", "path")} for s in data("skill")], cut=200)
    put("api/command.json", data("command"))
    put("api/session-child.json", child)
    put("api/session-list.json", sl_after)
    oa = load(cap + "openapi.json")
    if isinstance(oa, dict):
        ops = sorted("%s %s %s" % (m.upper(), p, (o or {}).get("operationId")) for p, ms in (oa.get("paths") or {}).items() for m, o in ms.items() if isinstance(o, dict))
        put("api/openapi-operations.txt", "\n".join(ops))
    trim = lambda d: {k: v for k, v in d.items()}
    hooks = {}
    for k in sorted(first):
        if not k.startswith("event:"):
            d = json.loads(js(first[k]))
            info = (d.get("event") or {}).get("info")
            if isinstance(info, dict) and "description" in info:
                info["description"] = "[omitted]"
            hooks[k] = {"calls": count[k], "first": d}
    for label, d in (("tool.execute.before (subagent)", b_of("tracer-v2-child-prompt")), ("tool.execute.after (subagent)", a_of("tracer-v2-child-prompt")),
                     ("tool.execute.after (MCP tool through execute)", next((x for x in reversed(after) if x["event"].get("tool") == "zygo_probe_tool"), None)),
                     ("tool.execute.after (execute)", next((x for x in after if x["event"].get("tool") == "execute"), None)),
                     ("session.context (child session)", child_ctx[0] if child_ctx else None)):
        if d:
            d = json.loads(js(d))
            info = (d.get("event") or {}).get("info")
            if isinstance(info, dict) and "description" in info:
                info["description"] = "[omitted]"
            hooks[label] = {"first": d}
    put("plugin-hooks.json", hooks, cut=500)
    put("events.json", {k[6:]: {"count": count[k], "first": first[k]} for k in sorted(first) if k.startswith("event:")}, cut=300)
    # Hooks and session events of the subagent run, in the order the plugin saw them.
    parent = next((session_of(c) for c in s1 if c["hook"] == "session.prompt" and "tracer-v2-sub" in js(c["data"])), None)
    fam = {parent} | {(e.get("data") or {}).get("sessionID") for e in child_created if (e.get("data") or {}).get("parentID") == parent}
    skip = ("step.", "text.", "usage", "tool.input", "inbox", "instructions", "tool.progress", "reasoning")
    order = []
    for c in s1:
        k, sid = kind_of(c), session_of(c)
        if sid in fam and parent and not any(x in k for x in skip):
            tool = ((c["data"].get("event") or {}).get("tool")) or ""
            order.append("%-6s %s%s" % ("parent" if sid == parent else "child", k, " " + tool if tool and k.startswith(("tool.", "permission")) else ""))
    put("event-order-subagent.txt", "\n".join(order))
    put("requests.json", [digest(r) for r in posts], cut=700)
    put("mcp-log.jsonl", "\n".join(js(N.o(c)) for c in own(mcp_s1)[:8]) + "\n# native shape run (codemode false, protocol legacy)\n" + "\n".join(js(N.o(c)) for c in mcp_native[:6]))
    if isinstance(q7, dict):
        put("q7-schema.json", q7)
    if names:
        put("binary-env-names.txt", "# %s executable: OPENCODE_* names (strings | grep -o | uniq -c)\n%s" % (version, names))
    put("inline-config.json", load(run + "/inline.json"), cut=2000)
    put("inline-config-native.json", load(run + "/inline-native.json"), cut=2000)


# ---- OC-1: the V premises (V§11 of the OpenCode 2 design spec) ---------------------------------------------
# The entry of each id that did not run: the default branch and the more keys of the contract line **Premises**.
V_DEFAULTS = {
    "PV1": {"branch": "holds"},
    "PV2": {"branch": "fails", "cases": {"v1-project": "not-run", "v1-user": "not-run", "native-project": "not-run", "native-user": "not-run"}},
    "PV3": {"branch": "holds", "tools": [{"name": "edit", "keys": ["filePath", "newString"]}, {"name": "write", "keys": ["filePath"]}]},
    "PV4": {"branch": "holds"},
    "PV5": {"branch": "holds", "events": {"interrupted": "session.execution.interrupted", "failed": "session.execution.failed"}},
    "PV6": {"branch": "fails"},
    "PV7": {"branch": "fails", "paths": {"linux": ["/etc/opencode/opencode.json", "/etc/opencode/opencode.jsonc"], "macos": [], "windows": []}},
    "PV8": {"branch": "holds", "setup_at": "not-run"},
    "probe-config-dir": {"branch": "holds"},
    "probe-server-socket": {"branch": "holds"},
    "probe-inline-paths": {"branch": "holds"},
}
V_EVIDENCE = "fixtures/opencode-v2/v-premises/"
# PV7: the folder text of each platform; a platform is confirmed when a line of the strings capture holds its text.
PV7_CANDIDATES = {"linux": (["/etc/opencode"], "/etc/opencode"),
                  "macos": (["/Library/Application Support/opencode"], "/Library/Application Support/opencode"),
                  "windows": (["ProgramData", "opencode"], "%ProgramData%\\opencode")}
# The line of pv7-paths.txt after which only the summary lines of the rule ("<platform>: <list>") follow.
PV7_MARKER = "documentation: not read (the run makes no call to an outside host)"


def v_not_run(vid, reason=None):
    e = {"result": "not-run", "branch": V_DEFAULTS[vid]["branch"], "version": "", "evidence": []}
    e.update(json.loads(json.dumps({k: v for k, v in V_DEFAULTS[vid].items() if k != "branch"})))
    if reason:
        e["reason"] = reason
    return e


def v_default(fx):
    v_merge(fx, {vid: v_not_run(vid) for vid in V_DEFAULTS})
    shutil.rmtree(os.path.join(fx, "v-premises"), ignore_errors=True)


def v_merge(fx, record):
    if not isinstance(record, dict) or set(record) != set(V_DEFAULTS):
        raise SystemExit("v-merge: the record does not have the 11 keys")
    path = os.path.join(fx, "result.json")
    d = json.load(open(path))
    d.pop("v_premises", None)
    d["v_premises"] = record
    # The form that scrub.py gives the file (indent 2): the keys that exist stay byte for byte.
    with open(path, "w") as f:
        json.dump(d, f, indent=2, ensure_ascii=False)
        f.write("\n")


class NotRun(Exception):
    pass


def v_notes(vid, evd):
    """Note keys of an entry that ran, from its evidence file in <evd> (also the stored fixture folder: v-notes).

    probe-inline-paths: `unconfirmed`, when the record value of skill.updated is not "seen" (that the server watches
    the skill folder is not confirmed). PV7: `notes`, the managed config is not measured, and each path of a list that
    is not in the strings capture as a whole path (the rule adds the file name to the observed folder text).
    """
    if vid == "probe-inline-paths":
        d = load(os.path.join(evd, "probe-inline-paths.json"), {}) or {}
        seen = d.get("skill.updated event after a new file in the skill folder")
        if seen == "not run" or seen is None:
            return {"unconfirmed": ["the server watches the skill folder: the folder watch was not measured"]}
        if seen != "seen":
            return {"unconfirmed": ["the server watches the skill folder: skill.updated %s after a new file in the skill folder "
                                    "(notes.md, not SKILL.md)" % seen]}
    if vid == "PV7":
        lines = text_of(os.path.join(evd, "pv7-paths.txt")).splitlines()
        # The summary lines of the rule follow the last marker line; the strings lines are between the header line and
        # the last "count of lines with opencode.json: " line before the marker (a strings line can look like either).
        mark = max((i for i, l in enumerate(lines) if l == PV7_MARKER), default=len(lines))
        count = max((i for i, l in enumerate(lines[:mark]) if l.startswith("count of lines with opencode.json: ")), default=mark)
        cap, summary = lines[1:count], lines[mark + 1:]
        notes = ["the managed config is not measured: the run reads only the strings of the executable (no managed or "
                 "MDM config source, no documentation)",
                 "strings lines longer than 200 characters were not searched"]
        for l in summary:
            for plat in PV7_CANDIDATES:
                if l.startswith(plat + ": "):
                    for p in json.loads(l[len(plat) + 2:]):
                        # A whole path is a whole token: ".json" does not match inside ".jsonc".
                        token = re.compile(r"(?<![A-Za-z0-9_./\\-])" + re.escape(p) + r"(?![A-Za-z0-9_.-])")
                        if not any(token.search(c) for c in cap):
                            notes.append("%s: %s is not in the strings as a whole path; the rule adds the file name to the "
                                         "observed folder text" % (plat, p))
        return {"notes": notes}
    return {}


def v_notes_fixture(fx):
    """v-notes: the note keys of each entry that ran, from the stored evidence of <fx>/v-premises/ (no run folder)."""
    d = json.load(open(os.path.join(fx, "result.json")))
    record = d["v_premises"]
    for vid, e in record.items():
        if e.get("result") in ("holds", "fails"):
            for k in ("unconfirmed", "notes"):
                e.pop(k, None)
            e.update(v_notes(vid, os.path.join(fx, "v-premises")))
    v_merge(fx, record)


def v_analyze(run, out, version):
    N = Norm(run)
    vdir = run + "/v/"
    evd = os.path.join(out, "v-premises")
    os.makedirs(evd, exist_ok=True)
    m = re.search(r"\d+\.\d+\.\d+", version or "")
    ver = m.group(0) if m else ""
    js = lambda v: json.dumps(v, ensure_ascii=False)
    recs = []
    if os.path.isdir(run + "/rec"):
        for f in sorted(os.listdir(run + "/rec")):
            if f[:1].isdigit() and f.endswith(".json"):
                r = load(run + "/rec/" + f)
                if r:
                    recs.append(r)
    posts = [r for r in recs if r.get("method") == "POST" and isinstance(r.get("body"), dict) and "messages" in r["body"]]
    is_title = lambda r: "You name conversations" in js(r["body"].get("system"))[:400]

    def main_req(marker):
        """The first recorded POST whose body holds the marker and that is not a title request."""
        return next((r for r in posts if marker in js(r["body"]) and not is_title(r)), None)

    reached = lambda marker: any(marker in js(r.get("body")) for r in recs)
    rc = lambda name: text_of(vdir + name + ".rc").strip()
    last_line = lambda name: (ANSI.sub("", text_of(vdir + name)).strip().splitlines() or [""])[-1]
    plog = lambda name: calls(run + "/plog-" + name + "/calls.jsonl")
    ran_plugin = lambda log, pid: any(c.get("plugin") == pid and c.get("hook") == "setup.start" for c in log)

    def put(name, value):
        with open(os.path.join(evd, name), "w") as f:
            if isinstance(value, str):
                f.write(N.s(ANSI.sub("", value)))
                if not value.endswith("\n"):
                    f.write("\n")
            else:
                json.dump(N.o(value, cut=2000), f, indent=1, ensure_ascii=False)
                f.write("\n")
        return V_EVIDENCE + name

    def probe_config_dir():
        if rc("pcd-b-agents.txt") != "0":
            raise NotRun("debug agents of run B (no OPENCODE_CONFIG_DIR) ended with status " + (rc("pcd-b-agents.txt") or "none"))
        runs = {}
        for x in ("a", "b"):
            runs[x] = {"OPENCODE_CONFIG_DIR set": x == "a",
                       "user agent listed": "zygo-user-agent" in text_of(vdir + "pcd-%s-agents.txt" % x),
                       "user plugin ran": ran_plugin(plog("probe-config-dir-" + x), "zygo-user-probe"),
                       "debug agents status": rc("pcd-%s-agents.txt" % x), "run status": rc("pcd-%s-run.out" % x)}
        a, b = runs["a"], runs["b"]
        # A crash or a timeout (a status that is not 0) of any of the four commands: the measure is not valid.
        for x, r in (("A", a), ("B", b)):
            for k in ("debug agents status", "run status"):
                if r[k] != "0":
                    raise NotRun("run %s: %s is %s" % (x, k, r[k] or "none"))
        ok = not a["user agent listed"] and not a["user plugin ran"] and b["user agent listed"] and b["user plugin ran"]
        return ok, [put("probe-config-dir.json", {"run A (OPENCODE_CONFIG_DIR set to an empty folder)": a, "run B (no OPENCODE_CONFIG_DIR)": b})], {}

    def probe_server_socket():
        pid = text_of(vdir + "pss-pid.txt").strip()
        if not pid:
            raise NotRun("no `serve --stdio` process of the run was found")
        listen = [l.split() for l in text_of(vdir + "pss-listen.txt").splitlines() if l.strip()]
        addrs = [f[3].rsplit(":", 1)[0] for f in listen if len(f) > 3]
        count = text_of(vdir + "pss-pwcount.txt").strip()
        codes = [l.split() for l in text_of(vdir + "pss-codes.txt").splitlines() if l.strip()]
        ok = bool(addrs) and all(a == "127.0.0.1" for a in addrs) and count == "1" and len(codes) == 3 and all(c[-1] == "401" for c in codes)
        lines = ["listen %s:PORT" % a for a in addrs] or ["listen: none"]
        lines.append("OPENCODE_PASSWORD in the server environment: %s" % ("yes" if count not in ("", "0") else "no"))
        lines += ["GET %s without the password: %s" % (c[0], c[-1]) for c in codes]
        return ok, [put("probe-server-socket.txt", "\n".join(lines))], {}

    def probe_inline_paths():
        if rc("pip-config.json") != "0":
            raise NotRun("debug config ended with status " + (rc("pip-config.json") or "none"))
        log = plog("probe-inline-paths")
        skill_dir = run + "/v/skills/zygo-inline-skill"
        dbg = text_of(vdir + "pip-config.json")
        wlog = plog("probe-inline-paths-watch")
        t_write = text_of(vdir + "pip-write-time.txt").strip()
        seen = None
        if t_write:
            seen = any(c.get("hook") == "event" and (c.get("data") or {}).get("type") == "skill.updated" and c.get("t", 0) >= int(t_write) for c in wlog)
        d = {"inline plugin ran": ran_plugin(log, "zygo-probe-by-key"), "user plugin ran": ran_plugin(log, "zygo-user-probe"),
             "skill folder in debug config": skill_dir in dbg or os.path.realpath(skill_dir) in dbg,
             "skill.updated event after a new file in the skill folder": "not run" if seen is None else "seen" if seen else "not seen"}
        ok = d["inline plugin ran"] and d["user plugin ran"] and d["skill folder in debug config"]
        return ok, [put("probe-inline-paths.json", d)], {}

    def pv1():
        inline, control = main_req("tracer-v2-pv1-inline"), main_req("tracer-v2-pv1-configdir")
        if not inline or not control:
            raise NotRun("a main request is absent (inline: %s, configdir: %s)" % (bool(inline), bool(control)))
        c_named = "zygo-probe-skill" in js(control["body"])
        if not c_named:
            raise NotRun("the control (skill in the config folder) is not named in its main request; the measure is not valid")
        named = "zygo-inline-skill" in js(inline["body"])
        d = {"inline": {"skill": "zygo-inline-skill", "named in the main request": named,
                        "listed by GET /api/skill": "zygo-inline-skill" in text_of(vdir + "pv1-skill-api.json")},
             "configdir": {"skill": "zygo-probe-skill", "named in the main request": c_named}}
        return named, [put("pv1-skill.json", d)], {}

    def pv2():
        if not reached("tracer-v2-pv2-base"):
            raise NotRun("the base case (no project file, no user file) has no mock record with its marker")
        cases, d = {}, {"base": {"models lists zygo/lead": "zygo/lead" in text_of(vdir + "pv2-base-models.txt"),
                                 "request reached the mock": True, "run output, last line": last_line("pv2-base-run.out")}}
        for case in ("v1-project", "v1-user", "native-project", "native-user"):
            path = text_of(vdir + "pv2-%s-path.txt" % case).strip()
            dbg = text_of(vdir + "pv2-%s-config.json" % case)
            src = bool(path) and (path in dbg or os.path.realpath(path) in dbg)
            hit = reached("tracer-v2-pv2-" + case)
            d[case] = {"file": path, "file content": load(vdir + "pv2-%s-file.json" % case), "file is a source of debug config": src,
                       "models lists zygo/lead": "zygo/lead" in text_of(vdir + "pv2-%s-models.txt" % case),
                       "request reached the mock": hit, "run output, last line": last_line("pv2-%s-run.out" % case)}
            if not src:
                raise NotRun("debug config of the case %s does not name its file as a source" % case)
            cases[case] = "zygo-enabled" if hit else "zygo-disabled"
        ok = all(v == "zygo-enabled" for v in cases.values())
        return ok, [put("pv2-cases.json", d)], {"cases": cases}

    def pv6():
        log = plog("PV6")
        st = next((c for c in log if c.get("hook") == "setup.start"), None)
        if not st:
            raise NotRun("no setup.start line came from `opencode acp`")
        acp = text_of(vdir + "pv6-acp-pid.txt").strip()
        procs1 = [l.split(None, 2) for l in text_of(vdir + "pv6-procs1.txt").splitlines() if l.strip()]
        parent = {p[0]: p[1] for p in procs1 if len(p) >= 2}
        pid = str((st.get("data") or {}).get("pid", ""))
        below, seen = False, set()
        while pid and pid not in seen:
            if pid == acp:
                below = True
                break
            seen.add(pid)
            pid = parent.get(pid, "")
        mark = ((st.get("data") or {}).get("env") or {}).get("N2_OC_MARK") == "pv6-acp-env"
        service = any("--service" in (p[2] if len(p) > 2 else "") for p in procs1)
        left = len([l for l in text_of(vdir + "pv6-procs2.txt").splitlines() if l.strip()])
        prem = os.path.dirname(os.path.realpath(sys.argv[0]))
        cmd = lambda f: [re.sub(r"^\s*\d+\s+\d+\s+", "PID PID ", l).replace(prem, "<premises>/opencode") for l in text_of(vdir + f).splitlines() if l.strip()]
        lines = ["first capture:"] + cmd("pv6-procs1.txt") + ["second capture (after the end of acp):"] + cmd("pv6-procs2.txt") + [
            "server is the acp process or below it: " + ("yes" if below else "no"),
            "mark in the server environment: " + ("yes" if mark else "no"),
            "--service in a command line: " + ("yes" if service else "no"),
            "processes left after the end of acp: %d" % left]
        return below and mark and not service and left == 0, [put("pv6-acp.txt", "\n".join(lines))], {}

    def pv7():
        lines = text_of(vdir + "pv7-strings.txt").splitlines()
        n_json, n_jsonc = text_of(vdir + "pv7-count-json.txt").strip() or "0", text_of(vdir + "pv7-count-jsonc.txt").strip() or "0"
        paths = {}
        for plat, (texts, folder) in PV7_CANDIDATES.items():
            confirmed = any(all(t in l for t in texts) for l in lines)
            sep = "\\" if plat == "windows" else "/"
            paths[plat] = ([folder + sep + "opencode.json"] if confirmed and n_json != "0" else []) + \
                          ([folder + sep + "opencode.jsonc"] if confirmed and n_jsonc != "0" else [])
        ev = ["strings of the executable (lines that hold /etc/opencode, Application Support/opencode, ProgramData or managed):"] + lines + [
            "count of lines with opencode.json: " + n_json, "count of lines with opencode.jsonc: " + n_jsonc,
            PV7_MARKER] + ["%s: %s" % (p, js(v)) for p, v in paths.items()]
        return all(paths.values()), [put("pv7-paths.txt", "\n".join(ev))], {"paths": paths}

    def pv3():
        denied, edit = main_req("tracer-v2-pv3-denied"), main_req("tracer-v2-pv3-edit")
        if not denied or not edit:
            raise NotRun("a main request is absent (denied: %s, edit: %s)" % (bool(denied), bool(edit)))
        names = lambda r: [t.get("name") for t in r["body"].get("tools") or []]
        dn = set(names(denied))
        tools = sorted(({"name": t.get("name"), "keys": sorted(((t.get("input_schema") or {}).get("properties") or {}).keys())}
                        for t in edit["body"].get("tools") or [] if t.get("name") not in dn), key=lambda t: t["name"])
        log = plog("PV3-edit")
        before = [((c.get("data") or {}).get("event") or {}) for c in log if c.get("hook") == "tool.execute.before"]
        hooked = [{"tool": e.get("tool"), "input keys": sorted((e.get("input") or {}).keys()) if isinstance(e.get("input"), dict) else []} for e in before]
        hk = lambda n, ks: any(h["tool"] == n and all(k in h["input keys"] for k in ks) for h in hooked)
        has = lambda n, k: any(t["name"] == n and k in t["keys"] for t in tools)
        ok = (sorted(t["name"] for t in tools) == ["edit", "write"] and has("edit", "filePath") and has("edit", "newString")
              and has("write", "filePath") and hk("edit", ["filePath", "newString"]) and hk("write", ["filePath"]))
        f = vdir + "pv3-file.txt"
        d = {"tools": tools, "tool names of the main request (edit denied)": sorted(dn), "tool names of the main request (edit allowed)": sorted(names(edit)),
             "tool.execute.before of the edit run": hooked, "pv3.txt after the run": text_of(f) if os.path.exists(f) else "absent"}
        return ok, [put("pv3-tools.json", d)], {"tools": tools}

    def pv4():
        log = plog("PV4")
        idx = next((i for i, c in enumerate(log) if c.get("hook") == "tool.execute.before" and "tracer-v2-pv4-kid-tool" in js(((c.get("data") or {}).get("event") or {}).get("input"))), None)
        if idx is None:
            raise NotRun("no tool.execute.before line with the tool call of the child")
        child = session_of(log[idx]) or (((log[idx].get("data") or {}).get("event") or {}).get("sessionID"))
        ok = any(session_of(c) == child and (c.get("hook") == "session.prompt" or kind_of(c) == "event:session.created") for c in log[:idx])
        parent = next((session_of(c) for c in log if c.get("hook") == "session.prompt" and "tracer-v2-pv4-parent" in js(c.get("data"))), None)
        skip = ("step.", "text.", "usage", "tool.input", "inbox", "instructions", "tool.progress", "reasoning")
        order = []
        for i, c in enumerate(log):
            k, sid = kind_of(c), session_of(c)
            if sid in (parent, child) and sid and not any(x in k for x in skip):
                tool = (((c.get("data") or {}).get("event") or {}).get("tool")) or ""
                order.append("%-6s %s%s%s" % ("parent" if sid == parent else "child", k, " " + tool if tool and k.startswith(("tool.", "permission")) else "",
                                              "   <- the first tool call of the child" if i == idx else ""))
        return ok, [put("pv4-order.txt", "\n".join(order))], {}

    def pv5():
        log = plog("PV5")
        if rc("pv5-interrupt.txt") != "0":
            raise NotRun("the session.interrupt call ended with status " + (rc("pv5-interrupt.txt") or "none"))
        fail_sid = next((session_of(c) for c in log if c.get("hook") == "session.prompt" and "tracer-v2-pv5-fail" in js(c.get("data"))), None)
        int_sid = next((session_of(c) for c in log if c.get("hook") == "tool.execute.before" and "sleep 60" in js(((c.get("data") or {}).get("event") or {}).get("input"))), None)
        types = lambda sid: [(c.get("data") or {}).get("type") for c in log if sid and c.get("hook") == "event" and session_of(c) == sid
                             and str((c.get("data") or {}).get("type", "")).startswith("session.execution.")]
        events, lines = {}, []
        for case, sid, out in (("interrupted", int_sid, "pv5-int-run.out"), ("failed", fail_sid, "pv5-fail-run.out")):
            t = types(sid)
            if "session.execution.started" not in t:
                raise NotRun("the session of the case %s has no session.execution.started event" % case)
            ends = [x for x in t if x != "session.execution.started"]
            events[case] = ends[-1] if ends else None
            lines += ["case %s: %s" % (case, " ".join(t)), "case %s, last line of the run output: %s" % (case, last_line(out))]
        ok = events == {"interrupted": "session.execution.interrupted", "failed": "session.execution.failed"}
        return ok, [put("pv5-events.txt", "\n".join(lines))], {"events": events}

    def pv8():
        if not reached("tracer-v2-pv8-first"):
            raise NotRun("no mock record holds the marker of the first prompt")
        before, after = calls(vdir + "pv8-before.jsonl"), calls(vdir + "pv8-after.jsonl")
        if not any(c.get("hook") == "setup.start" for c in after):
            raise NotRun("pv8-after.jsonl has no setup.start line")
        early = any(c.get("hook") == "setup.start" for c in before)
        lines = ["setup.start before the first prompt: " + ("yes" if early else "no"),
                 "setup.start after the first prompt: yes", "hook kinds after the first prompt, in order:"] + [kind_of(c) for c in after]
        return early, [put("pv8-setup.txt", "\n".join(lines))], {"setup_at": "start" if early else "first-prompt"}

    rules = {"probe-config-dir": probe_config_dir, "probe-server-socket": probe_server_socket, "probe-inline-paths": probe_inline_paths,
             "PV1": pv1, "PV2": pv2, "PV3": pv3, "PV4": pv4, "PV5": pv5, "PV6": pv6, "PV7": pv7, "PV8": pv8}
    record = {}
    for vid in V_DEFAULTS:
        if not os.path.exists(vdir + vid + ".ran"):
            record[vid] = v_not_run(vid, text_of(vdir + vid + ".skip").strip() or "the run did not reach this premise")
            continue
        try:
            ok, evidence, more = rules[vid]()
        except NotRun as e:
            record[vid] = v_not_run(vid, str(e))
            continue
        res = "holds" if ok else "fails"
        record[vid] = {"result": res, "branch": res, "version": ver, "evidence": evidence}
        record[vid].update(more)
        record[vid].update(v_notes(vid, evd))
    with open(os.path.join(out, "v_premises.json"), "w") as f:
        json.dump(record, f, indent=1, ensure_ascii=False)
        f.write("\n")


def main():
    cmd = sys.argv[1]
    if cmd == "summary":
        print(summary())
    elif cmd == "config":
        print(json.dumps(config(*sys.argv[2:7])))
    elif cmd == "first-session":
        d = load(sys.argv[2], [])
        d = d.get("data", d) if isinstance(d, dict) else d
        print(d[0]["id"] if d else "")
    elif cmd == "child-session":
        for c in calls(sys.argv[2]):
            d = (c.get("data") or {}).get("data") or {}
            if kind_of(c) == "event:session.created" and d.get("parentID"):
                print(d["sessionID"])
                break
    elif cmd == "tui-session":
        for c in calls(sys.argv[2]):
            if session_of(c):
                print(session_of(c))
                break
    elif cmd == "analyze":
        analyze(*sys.argv[2:10])
    elif cmd == "v-default":
        v_default(sys.argv[2])
    elif cmd == "v-analyze":
        v_analyze(*sys.argv[2:5])
    elif cmd == "v-merge":
        v_merge(sys.argv[2], load(sys.argv[3]))
    elif cmd == "v-notes":
        v_notes_fixture(sys.argv[2])
    else:
        raise SystemExit("unknown command " + cmd)


if __name__ == "__main__":
    main()
