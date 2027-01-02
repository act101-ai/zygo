# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2027-01-02 | The design and the graph as pushed | author | — | proposed |
| D2 | 2027-01-02 | Filter 2xx upstream model responses in zygo-proxy across live SSE event streams and non-streamed or collected JSON bodies on Messages, Responses, and Genai routes; outgoing request tool-result passes, PostToolUse hooks, and result-store scanning are out of scope. | operator | Prompt-injection DLP protects paid model response tokens on the incoming model results stream returning from upstream providers. | approved 2027-01-02 "this is a filter on the model results stream" |
