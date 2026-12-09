# Phase 11 Work Graph — History

Closed node rows and Log entries moved from graph.md, verbatim. Append-only.

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| ST-1 | A running session keeps loading its launch plugins after a sync restages them, and a store writer cannot change what it loads · 5 🥟 | — | DONE | implementation | 5a4bda0f; acceptance pass |
| TR-1 | Only the build's own pin pre-approves plugin code, the built-in `zygo` source cannot be replaced, and the 0.6.6 rewrite keeps navigation · 5 🥟 | — | DONE | implementation | db7f3c0b; acceptance pass |
| CI-1 | CI builds the release binary without test features on Linux, macOS and Windows, and a crate change outside zygo-workspace's closure no longer runs the zygo-workspace tests · 3 🥟 | — | DONE | implementation | 4ee5e203; acceptance pass |
| OP-1 | The OpenCode command-path parser agrees with the recorded OpenCode 2.4.3 readings, and the readings are recorded · 3 🥟 | — | DONE | implementation | 3006e98c; acceptance pass |

## Log

| Date | Event |
|------|-------|
