---
kind: reference
---

# sw_guide

What an agent is told of Scopewright (AI-31): the start text, worked calls by topic.

Layer `foundation`, no dependencies on the workspace.

- `START` is `guide/start.md`, what an agent reads when its session opens.
- `TOPICS` holds a file per topic, `guide/*.md`, read when a job needs it.

Each worked call is a fenced `json` block, which `sw_mcp`'s tests run.
