# zygo marketplace

This repository is the plugin marketplace of [zygo](https://github.com/act101-ai/zygo). Each zygo binary release
writes a baseline tag `v<version>` with compiled-in baseline revision evidence (`marketplace-pin.toml`).
Compatible non-privileged plugin updates can also be published independently under immutable tags (for example
`marketplace-v<version>` via `scripts/publish-marketplace.sh --marketplace-only`) without a new zygo binary
release, binary-tag collision, or zygo CI run (D12). Do not edit this repository by hand.

A plugin id is `zygo:<plugin>`, for example `zygo:zygo-hud`. Binary release tags match zygo tags (`v<version>`);
independent marketplace-only tags use `marketplace-v<version>` so they never collide with binary release tags.

## Plugins

| Plugin | What it is |
| --- | --- |
| `act-lite` | AST-aware code queries over MCP. An external entry of `act101-ai/act-lite`. |
| `act101-skills` | The development workflow skills alone, off by default: `act-lite` already holds them. An external entry of `act101-ai/engineering-skills`. |
| `structured-dialog` | The output style. An external entry of `act101-ai/structured-dialog`. |
| `zygo-compact` | The MCP tool `compact`. |
| `zygo-hud` | The status line segments of line 1. |
| `zygo-mail` | The workspace mail: MCP tools, the verb `mail` and two status line segments. |
| `zygo-shaping` | The shaping of command output. |
| `zygo-work` | The work unit tools and guards. |
| `zygo-workspace` | The workspace tools. |

Each zygo plugin holds `.claude-plugin/plugin.json`, `zygo/plugin.toml` and `zygo/plugin.wasm`.

## How zygo uses it

Each zygo release uses the zygo plugins of this repository at exactly one commit, the commit that the binary pins.
It does not take a later tag, and these plugins need no approval.

The external entries (`act-lite`, `act101-skills`, `structured-dialog`) come from their own repositories. A version
`ref` in such an entry is a semantic version range: it is the minimum, and zygo takes the highest release of the same
major version (including major zero: `0.x` stays below `1.0.0`). An entry with no `ref` stays at the commit that zygo
recorded, until `zygo marketplace update` or a new zygo release. Their approval rules apply.

Privileged first-party host rights (`SESSION_FILES`, `WORK_UNITS`, `IDLE`, `hook_owner`) remain bound to the
compiled-in digests from the zygo release pin (`marketplace-pin.toml`).

Claude Code can read this repository as a marketplace too:

```
claude plugin marketplace add act101-ai/zygo-marketplace
```

## Licence

MIT. See `LICENSE`.
