# CI-1 — Premise probes on a pull request: P1 cases 1 and 2, alias independence, P2, P3 by a stand-in

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§12 (first paragraph; P1 cases 1 and 2; the alias sentence; the artifact store; P2; P3), C§6.5, C§6.6 (the read query, the write mutation), C§4 C-C3
**Files:** —
**Consumes:** —
**Produces:** `result.p1_case1`, `result.p1_case2`, `result.alias_independent`, `result.write_method`, `result.p2`, `result.read_method`, `result.p3`, `result.store` (eight result lines in the `## Result` section of this file; the values are in "Contract detail")
**Acceptance:** `grep -cE '^result\.(p1_case1|p1_case2|alias_independent|write_method|p2|read_method|p3|store) = [a-z]+ \(.+\)$' docs/work/ci-cascade/nodes/CI-1.md` → `8`; `git ls-remote origin 'refs/ci/probe/*'` → no output
**Premises:** P1 case 1 (a `createRef` mutation, from a job with `contents: write` on a `pull_request` event, to a commit that is not on `main` and changes no workflow file): created → `p1_case1 = yes`, `write_method = mutation`; refused → the same job tries the fallback of C§12 (`git push` from an empty repository that fetched the commit with `--depth=1 --filter=tree:0`): pushed → `p1_case1 = no`, `write_method = push`; refused too → `p1_case1 = no`, `write_method = artifact`. P1 case 2 (the method that case 1 selected, to the head commit of the carrier, which changes a workflow file): created → `p1_case2 = yes`; refused → `p1_case2 = no`, no design change (C§12 case 2); `write_method = artifact` → `p1_case2 = yes`, because an upload creates no ref. Alias independence (one mutation with one alias for a ref that exists and one alias for a new ref): the new ref is created → `alias_independent = yes`; not created → `no`, and `record` sends one mutation for each record (C§12). P2 (a GraphQL `ref(qualifiedName:)` lookup from a job with `contents: read`): it returns the commit of a ref below `refs/ci/` and `null` for a name that does not exist → `p2 = yes`, `read_method = graphql`; not → `p2 = no`, and the same job tries `GET /repos/{owner}/{repo}/git/ref/ci/probe/...`: it returns the ref, and HTTP 404 for a name that does not exist → `read_method = rest`; not → `read_method = artifact`. P3 (a caller job that uses a stand-in called workflow in which one job is skipped and no job failed): the caller has the result `success` and a job with `needs` on it runs → `p3 = yes`; not → `p3 = no`. Store: `write_method = artifact` or `read_method = artifact` → `store = artifacts`, and the two methods are `artifact`; else → `store = refs`. The session cannot start a run (no workflow run starts for the carrier, or the session cannot push a branch or open a pull request) → each line gets the default value with the evidence `not-run: <reason>`: `p1_case1 = yes`, `p1_case2 = yes`, `alias_independent = yes`, `write_method = mutation`, `p2 = yes`, `read_method = graphql`, `p3 = no`, `store = refs` (C§6.5, C§6.6 as written; `p3` by D-15).

## Contract detail

This section is part of the contract.

- The probe runs on a carrier (`graph.md`, section "Live runs"). The probe workflow is a temporary file on the carrier only. It does not go into the node branch.
- The write probe uses the exact write method of C§6.6: one GraphQL request for the node id of the repository, then one `createRef` mutation. The read probe uses the exact read query of C§6.6 with the default read token (C§12, first paragraph).
- Two evidence commits separate case 1 from case 2 (D-16): commit X is one new commit whose parent is the head of `main`; it changes one docs file and no workflow file, and it is the head of a scratch branch that this node pushes; commit H is the head commit of the carrier. Each ref name is `refs/ci/probe/p1/<64 hex digits>`.
- The read probe must not depend on the write probe. The node creates the ref for the read probe with `git push` from its checkout, below `refs/ci/probe/`.
- The stand-in for P3 is a temporary called workflow with the trigger `workflow_call`: one job that passes, and one job with a matrix and an `if` that is false. The caller job has `permissions: contents: write`. A job `after` has `needs` on the caller and one `echo` step.
- A probe job must not fail when a premise is false: it prints each outcome, and the node reads the outcome from the log. A refused write is an outcome, not a failure of the node.
- When the node has its results, it deletes each ref below `refs/ci/probe/` that it made, the scratch branch and the carrier (C§12: "The builder deletes the probe refs after the check").
- The form of a result line: `result.<key> = <value> (<evidence>)`, one line for each key, with no space before `result`. The evidence is `run <id> attempt <n>` with the words of the log that show the outcome, or `not-run: <reason>`. Example, with a list mark so that this line is not a result: `- result.store = refs (run 123 attempt 1: two refs created)`.

## Plan

## Result
