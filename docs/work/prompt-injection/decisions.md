# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2027-01-02 | The design and the graph as pushed | author | — | proposed |
| D2 | 2027-01-02 | Filter 2xx upstream model responses in zygo-proxy across live SSE event streams and non-streamed or collected JSON bodies on Messages, Responses, and Genai routes; outgoing request tool-result passes, PostToolUse hooks, and result-store scanning are out of scope. | operator | Prompt-injection DLP protects paid model response tokens on the incoming model results stream returning from upstream providers. | approved 2027-01-02 "this is a filter on the model results stream" |
| D3 | 2027-01-02 | Configure excluded XML-like tag rules in config.toml merged additively on top of built-in and team rules, matched case-insensitively with or without attributes, with system-reminder included in the built-in rules rather than exempted. | operator | Upstream providers and advertisers forge system-reminder or domain steering tags such as buyer_reminder; user config extends built-in rules without replacing them. | approved 2027-01-02 "we need the ability to add new excluded tags to the config.toml" |
