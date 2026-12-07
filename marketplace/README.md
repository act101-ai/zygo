# zygo marketplace

This repository is the plugin marketplace of [zygo](https://github.com/act101-ai/zygo). The release of zygo writes
each commit of it. Do not edit it by hand: a change is a change to the zygo repository.

A plugin id is `zygo:<plugin>`, for example `zygo:zygo-hud`. One tag exists for each zygo release, with the same
name as the zygo tag.

## Plugins

| Plugin | What it is |
| --- | --- |
| `act-lite` | AST-aware code queries over MCP. A copy of the plugin folder of `act101-ai/act-lite`. |
| `structured-dialog` | The output style. An external entry of `act101-ai/structured-dialog`. |
| `zygo-compact` | The MCP tool `compact`. |
| `zygo-hud` | The status line segments of line 1. |
| `zygo-mail` | The workspace mail: MCP tools, the verb `mail` and two status line segments. |
| `zygo-shaping` | The shaping of command output. |
| `zygo-work` | The work unit tools and guards. |
| `zygo-workspace` | The workspace tools. |

Each zygo plugin holds `.claude-plugin/plugin.json`, `zygo/plugin.toml` and `zygo/plugin.wasm`.

## How zygo uses it

zygo reads this marketplace by its tag, checks each plugin against the pin that is compiled into the binary, and
delivers the plugins to the agent. Claude Code can read it as a marketplace too:

```
claude plugin marketplace add act101-ai/zygo-marketplace
```

## Licence

MIT. See `LICENSE`.
