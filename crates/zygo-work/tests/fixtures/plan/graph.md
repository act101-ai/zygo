# fx Work Graph

<!-- work-graph -->

**Run:** parallel=9

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| F-1 | Done in the graph | — | DONE | implementation | — |
| F-2 | Running, with `a | b` in a code span | F-1 | IN-PROGRESS | implementation | — |
| F-3 | Blocked | — | BLOCKED(the operator decides) | judgment | — |
| F-4 | Dropped | — | DROPPED(merged into F-5) | — | — |
| F-5 | Ready on a history row | H-1 | TODO | implementation | — |
| F-6 | Planned and ready | F-1, H-2 | PLANNED | implementation | — |
| F-7 | Waits for a running row | F-2 | TODO | implementation | — |
| F-8 | Waits for a blocked row | F-3 | PLANNED | implementation | — |
| F-9 | Names no row | Z-99 | TODO | implementation | — |
