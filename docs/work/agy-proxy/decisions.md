# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-22 | The design and the graph as pushed | author | — | proposed |
| D2 | 2026-12-22 | zygo agy starts by default with no proxy and Gemini models; with an explicit auth profile it uses that profile with the proxy. | operator | zygo has no agy login that keeps it inside the terms. | approved 2026-12-22 "yes. i want zygo agy to default to no proxy, gemini models. if used with an auth profile it uses that profile with proxy. since we have no agy auth that keeps us on the right side of terms." |
| D3 | 2026-12-22 | agy may use the proxy with other models or API keys, never with a Google AI Ultra login. | operator | The operator's reading of the terms. | approved 2026-12-22 "true to TOS we can use agy + proxy with other models or api keys, just not with a google ai ultra login." |
| D4 | 2026-12-22 | The design docs/specs/2026-12-22-agy-proxy-design.md is approved, with its author's calls and the new text of the eight conformance exceptions of agy (AP§13.3). | operator | Approved after the summary with the limits, the author's calls and the exception texts. | approved 2026-12-22 "yes. write the work plan" |
| D5 | 2026-12-22 | One test runs the real agy with the operator's real Google login present: a local recorder refuses every outside connection, zygo reads no login data, and only 'equal' or 'not equal' is stored for the key. If gateway mode does not win over the login, the program stops before the launch work. | author | The earlier test used a made-up login. Without this proof, zygo cannot say that the Google login stays out of the proxy. | proposed |
