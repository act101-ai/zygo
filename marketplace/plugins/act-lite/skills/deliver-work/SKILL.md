---
name: deliver-work
description: Takes finished work to one pull request and one CI round, and merges or discards only when the operator authorizes it. Use when implementation is complete and the operator asks to finish, wrap up, ship, deliver or open a PR for the work ("open a PR", "ship it", "we're done, wrap this up"), to respond to review feedback on that PR, to merge a finished branch ("merge it", "land it on main") or to discard one.
---

# Deliver Work

This skill takes a finished branch to one pull request and one CI round.

Read `../work-graph/references/process-common.md` ("common §n") one time
in the session.

## Procedure

1. **Find the work.**
   - **Branch:** the current branch, unless the operator names one. On the
     default branch, create a work branch at the current commit before
     anything is pushed.
   - **Uncommitted changes:** commit those of the work. Leave the rest.
   - **Base,** the first that exists: the base of the branch's open PR; the
     base that the operator or the project declares; the default branch.
     Never the branch's own upstream. With no commit after the base, there
     is nothing to deliver: say so and stop.
   - **A graph** with a node that is not `DONE` or `DROPPED`: name the
     nodes. Do not stop. The PR body lists them as carried to the backlog,
     and step 3 moves them.

2. **Review,** only when no Log has a `completion review` entry (Small
   work): the review, its fix pass and the full floor (common §9, §7).
   The reviewer is a `judgment` subagent; without a graph, write its
   brief by hand: the diff range, the request, and the rules and
   severity scale of common §9. The backlog lines go in the PR body.

3. **Close the program,** with a graph. Run `report` first, for step 8.
   Then run
   `work_graph.py close <graph> --sweep --approval "<words>"` and commit
   its changes in the delivery branch.
   - It carries each node that is not `DONE` or `DROPPED` to `backlog.md`
     as an open line.
   - It adds a closeout row to `decisions.md`: `approved` with the words,
     `proposed` without `--approval`.
   - A merged delivery PR leaves no `graph.md`, `history.md` or `nodes/`
     behind. `decisions.md`, `design.md` and a `backlog.md` with open lines
     stay (format §1).
   - `--sweep` also closes each other program of the repository whose
     nodes are all `DONE` or `DROPPED`, in the same PR. It keeps a program
     that a still-open program's files name; report it.
   - For `<words>`, quote exactly what the operator wrote in this session
     to authorize the delivery (for example "ship it"). Never invent them:
     with none, leave `--approval` out.
   - Keep the ledger summary that `close` prints for the PR body and the
     report.

4. **Read the CI configuration** one time, to know what a push starts.
   Do not run a local copy of the CI matrix.

5. **Open the PR** one time, as ready, after Gate 2 (common §6).
   - Merge the base into the work branch only for a conflict.
   - Use the project's conventions for the title and the body. Otherwise
     the body gives what changed, why, each check with its result, the
     review result, the open items and a "Ledger" section with the ledger
     summary of `close`.
   - A rejected push: merge the new remote commits and push again.

6. **One CI round.** Wait by common §10.
   - On a failure, read the log of the failing job. Fix what the work
     caused, test-first.
   - All fixes for one CI round go in one push.
   - The delivery gets at most two fix pushes. Then stop pushing and add
     an `open` row to `decisions.md` (common §5; in the report when there
     is no graph).
   - Report a failure that the work did not cause, with the log excerpt.

7. **Review feedback** from a PR reviewer. Read every item first. Check
   each item against the code. Fix the correct ones test-first, in one
   push. Answer each item where it was raised.

8. **Report** the branch, the base, the PR link, each check with its
   result, the ledger summary of `close`, each program that the sweep
   kept, and the CI and PR state. With a graph, the state comes from the
   `report` of step 3 (common §10).

## After delivery

Merge, discard, force push, branch deletion and checkout removal each need
the operator's authorization: their words in this session, or a standing
authorization in a project instruction file.

- "Ship it" authorizes the PR, not a merge.
- Before a discard, name what will be lost and get confirmation.
- Never force without it.
