---
id: AI-44
title: Job runs for agents
status: done
summary: A program gives an agent 20 jobs on a bench of made-up devices, checks each, and writes the counts into a table.
code:
  - crates/tests/sw_agent_jobs
tests:
  - crates/tests/sw_agent_jobs/tests/it
related: [AI-1, AI-31]
---

- `just agent-jobs` runs six jobs once, `just agent-jobs --full` all twenty twice. They use the login's own allowance, so no
  other recipe starts them.
- The jobs: the six measured for the guide on 24 Dec 2026 (AI-31), eight more over MCP, four questions whether the app can do
  something, two with the command line alone. `sw_agent_jobs list` prints what each asks.
- Whether a job was done is looked up in the session, not in the agent's words. A number is looked for in the answer.
- A question has a fixed key: yes by a command, only by hand in the window, or no.
- Counted: calls, calls refused, input tokens of all turns with those from the cache, output tokens, wrong claims. A search for
  tools is no call.
- A model reads the answers against the feature list and the commands and marks claims that are not so. A person looks at them.
- The agent starts as a stranger, in an empty folder with the server alone. Its own first message is checked for that, and a
  run with anything of the person's ends with an error.
- `--start FILE` measures a draft of the start text without building anything.
- A test runs a job with an agent without a model: done by the start text as it is, not done by a broken one.

## The runs

"Input of the six" is that of the six jobs of 24 Dec 2026, where they ran: 0.8 million then, for each of them twice.

<!-- runs:history -->
| day | version | size | model | done | calls | refused | input | output | claims marked | refused per job, median | input of the six |
|---|---|---|---|---|---|---|---|---|---|---|---|
<!-- runs:end -->

<!-- runs:small -->
<!-- runs:end -->

<!-- runs:full -->
<!-- runs:end -->
