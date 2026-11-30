# Results

The results of the live checks and of the premise probes of the CI cascade program. A line has the form `result.<key> = <value> (<evidence>)`, with no space before `result`; one key has one line. The node tracking of this program is dropped (decision D-32 in `decisions.md`). The work graph and the node contracts, which named the keys, are in the git history.

This file is no input of a unit but the scan (C§6.3), so a new line starts no premises leg.

## Lines

result.p1_case1 = no (run 46388848188 attempt 1, job `write`: the `createRef` mutation to commit X gives HTTP 200 with `"data":{"a0":null}` and the error `UNPROCESSABLE`, "refs/ci/probe/p1/<hash> is not a valid ref name."; log line `OUTCOME p1_case1_mutation=refused`)
result.p1_case2 = yes (run 46388848188 attempt 1, job `write`: the push method to commit H, the carrier head 785c9ee3, which adds two workflow files; log lines `OUTCOME p1_case2=created` and `rest ci/probe/p1/3ac82c78... http=200 sha=785c9ee3...`)
result.alias_independent = na (run 46388848188 attempt 1, job `write`: the mutation method is refused, so the selected method has no alias; log line `OUTCOME alias_new_ref=na (write_method=push)`)
result.write_method = push (run 46388848188 attempt 1, job `write`: `git push` from an empty repository that fetched commit X with `--depth=1 --filter=tree:0`; log lines `OUTCOME p1_case1_push=pushed`, `OUTCOME write_method=push` and `rest ci/probe/p1/b3808ce8... http=200 sha=69f82c81...`)
result.p2 = no (run 46388848188 attempt 1, job `read`: the query of C§6.6 gives HTTP 200 with `{"data":{"repository":{"r0":null,"r1":null}}}` for a ref that exists (r0) and a name that does not exist (r1); log line `OUTCOME p2_graphql=no`)
result.read_method = fetch (probe from the controller session 2026-11-30: ref-prefix lines sent, 0 other refs advertised, exit 1 when nothing matches)
result.read_fallback = rest (run 46388848188 attempt 1, job `read`: `GET /repos/{owner}/{repo}/git/ref/ci/probe/p2/<hash>` gives `http=200 sha=69f82c81...` for the ref that exists and `http=404` for the name that does not exist; this is the fallback of C§12 P2, confirmed on a runner)
result.p3 = yes (run 46388848188 attempt 1: the job `standin / test` is skipped, `standin / scope` passes, the job `after` runs; log lines `OUTCOME p3_after=ran` and `OUTCOME p3_standin_result=success p3_after_result=success`)
result.store = refs (run 46388848188 attempt 1: `write_method = push`, and the read methods `fetch` and `rest` read refs, so no method is `artifact`)
result.full_run_before = 14 min 24 s for the test job, 15 min wall clock (run 46397464374, pull request #312: one cargo call for the workspace on ubuntu, with the Rust cache)
result.full_run_after = 15 min 52 s for the test job, 16 min 16 s wall clock (run 46408583625, pull request #317 after the merge of the rustfmt reformat: one cargo call for each of the 16 crates on ubuntu, with no Rust cache for the new key; run 46404884273 before that merge: 16 min 10 s)
result.first_record_write = records written: 21, present: 0, refused: 0, lines dropped: 0 (log of the record job, runs 46404884273 and 46408583625; the record job took 7 s to 8 s)
