# Decisions

The decisions of the auth providers program. The design is `docs/specs/2026-12-03-auth-providers-design.md` (A§n).

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-03 | The design and the graph as pushed. | author | — | proposed |
| D2 | 2026-12-03 | Design the auth providers now; decide later when to plan them. | operator | — | approved 2026-12-03 "let's design it then decide when to plan it" |
| D3 | 2026-12-03 | Use of the ChatGPT subscription through zygo is accepted; the operator's account carries the terms risk. | operator | The operator already does this with OpenCode. | approved 2026-12-03 "my account takes this risk of its own volition. i've been doing it with opencode." "I do!" |
| D4 | 2026-12-03 | A change of model in the middle of a tool call is out of scope. | operator | — | approved 2026-12-03 "don't want to change in the middle of a call." |
| D5 | 2026-12-03 | No Google auth provider. | operator | — | approved 2026-12-03 "I won't take that risk with Google because my life is in there." |
| D6 | 2026-12-03 | An auth provider layer; Claude subscription passthrough moves into it. | operator | — | approved 2026-12-03 "i think we need a proper auth provider. that means moving claude passthrough into an auth provider." |
| D7 | 2026-12-03 | More than one account per auth provider, through config directories; not advertised. | operator | — | approved 2026-12-03 "it means we could have multiple accounts per provider via config-dir auth provider. (we don't advertise this, it's just there.)" |
| D8 | 2026-12-03 | CLI: `zygo auth <provider> <verb>`. | operator | — | approved 2026-12-03 "so we have providers and provider-verbs. zygo auth chatgpt add, zygo auth claude list?" |
| D9 | 2026-12-03 | An account is a vendor config directory. zygo reads and refreshes the vendor's token file there and does not copy the token into its key store (A§5.1). | author | One login and one refresh chain shared with the vendor CLI; a second chain conflicts when the refresh token rotates. | proposed |
| D10 | 2026-12-03 | The account `default` is the vendor's default directory (`~/.codex`, `~/.claude`), with no `add` step (A§5.1). | author | An existing Codex login works at once. | proposed |
| D11 | 2026-12-03 | `zygo auth <provider> add` runs the vendor CLI login (`codex login`, `claude` `/login`) with the directory set; zygo has no OAuth login code (A§5.2, A§8). | author | The vendor CLI already does the login; zygo keeps only the refresh. Cost: the vendor CLI must be installed to add an account. | proposed |
| D12 | 2026-12-03 | A built-in `chatgpt` provider serves the GPT models; the built-in roles stay Claude models (A§5.3). | author | A GPT model is one `/model <id>` or one profile override away; no session changes behaviour by default. | proposed |
| D13 | 2026-12-03 | The `claude` auth provider has client mode (passthrough as today) and account mode (token from a config directory, usable by any client, also OpenCode) (A§5.5). | author | D6 and D7 together; PA4 can limit account mode per OS. | proposed |
| D14 | 2026-12-03 | Auth providers are local only; `zygo serve` refuses them (A§5.6). | author | §12.1: a subscription credential never passes through a shared server. | proposed |
| D15 | 2026-12-03 | A usage row on an auth provider has cost 0 and the label `subscription:<provider>/<account>` (A§5.3). | author | As passthrough today (`role = subscription`), plus which account. | proposed |
