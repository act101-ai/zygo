#!/usr/bin/env python3
"""Stdio MCP server for run-opencode-v2.sh: tools probe_tool and result_view; logs each request.

Each request is appended as one JSON line to $N2_MCP_LOG (when set), so the run can read the
protocol version and client info that OpenCode sends in `initialize`, and the tool calls it makes.
The `initialize` reply echoes the client's protocol version unless $N2_MCP_PROTOCOL names another.
"""
import json
import os
import sys

LOG = os.environ.get("N2_MCP_LOG")


def log(obj):
    if LOG:
        with open(LOG, "a") as f:
            f.write(json.dumps(obj) + "\n")


for line in sys.stdin:
    try:
        msg = json.loads(line)
    except ValueError:
        continue
    mid, method = msg.get("id"), msg.get("method")
    log({"method": method, "params": msg.get("params"), "argv": sys.argv[1:],
         "env": {"N2_OC_MARK": os.environ.get("N2_OC_MARK")}})
    if mid is None:
        continue
    if method == "initialize":
        asked = msg.get("params", {}).get("protocolVersion", "2024-11-05")
        res = {"protocolVersion": os.environ.get("N2_MCP_PROTOCOL") or asked,
               "capabilities": {"tools": {}}, "serverInfo": {"name": "probe", "version": "0.0.2"}}
    elif method == "tools/list":
        res = {"tools": [
            {"name": "probe_tool", "description": "Returns a tracer.",
             "inputSchema": {"type": "object", "properties": {}}},
            {"name": "result_view", "description": "Returns numbered lines.",
             "inputSchema": {"type": "object", "properties": {"lines": {"type": "integer"}}}}]}
    elif method == "tools/call":
        p = msg.get("params", {})
        if p.get("name") == "result_view":
            n = int((p.get("arguments") or {}).get("lines") or 40)
            text = "".join("%4d tracer-v2-view\n" % i for i in range(1, n + 1))
        else:
            text = "tracer-mcp-probe-result"
        res = {"content": [{"type": "text", "text": text}]}
    else:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": "not found"}}) + "\n")
        sys.stdout.flush()
        continue
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": mid, "result": res}) + "\n")
    sys.stdout.flush()
