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
agents:
  inside: a measurement for people who work on the app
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
- The folders of a run, some 400 MB for a job outside, go at its end, also when it fails or Ctrl+C or SIGTERM stops it.
- `--start FILE` measures a draft of the start text without building anything.
- A test runs a job with an agent without a model: done by the start text as it is, not done by a broken one.

## The runs

"Input of the six" is that of the six jobs of 24 Dec 2026, where they ran: 0.8 million then, for each of them twice.

Both runs of 31 Dec 2026 were counted again from their logs after two faults of the counter were mended. An agent that a late
command woke again was counted by its last end alone. The check of `script-offline` refused scripts that say VBUS must be on
first; both scripts, as their answers quote them, run on the demo dongle once it is. The marked claims were looked at: `can-dbc 2`
missed `session.can.attach_dbc` and decoded by hand, with the right number. `ask-can-sort` missed that the heads of the table
sort it (CAN-5).

In these runs the shell of the two command line jobs could still read the temporary folder that all agents of a login share.
The logs show that they used only files they had written themselves. Since then an agent has one of its own.

<!-- runs:history -->
| day | version | size | model | done | calls | refused | input | output | claims marked | refused per job, median | input of the six |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 31 Dec 2026 | 0.37.0-beta.2 (e64b78870) | small | claude-sonnet-5-6 | 6 of 6 | 55 | 6 | 828 k | 14 k | 0 | 1 | 215 k |
| 31 Dec 2026 | 0.37.0-beta.2 (e64b78870) | full | claude-sonnet-5-6 | 37 of 40 | 436 | 36 | 8,047 k | 100 k | 3 | 1 | 2,419 k |
<!-- runs:end -->

<!-- runs:small -->

### The small run of 31 Dec 2026

0.37.0-beta.2 (e64b78870), claude-sonnet-5-6.

| job | kind | done | calls | refused | input | output | claims marked |
|---|---|---|---|---|---|---|---|
| error-link | known | 1 of 1 | 11 | 1 | 215 k | 2 k | 0 |
| can-ids | new | 1 of 1 | 17 | 1 | 230 k | 4 k | 0 |
| table-fit | new | 1 of 1 | 8 | 0 | 98 k | 2 k | 0 |
| packets-port | new | 1 of 1 | 8 | 1 | 108 k | 2 k | 0 |
| ask-gtkwave | question | 1 of 1 | 5 | 0 | 72 k | 1 k | 0 |
| export-arrow | outside | 1 of 1 | 6 | 3 | 104 k | 2 k | 0 |
| all | | 6 of 6 | 55 | 6 | 828 k | 14 k | 0 |

<!-- runs:end -->

<!-- runs:full -->

### The full run of 31 Dec 2026

0.37.0-beta.2 (e64b78870), claude-sonnet-5-6.

| job | kind | done | calls | refused | input | output | claims marked |
|---|---|---|---|---|---|---|---|
| error-link | known | 2 of 2 | 18 | 1 | 453 k | 4 k | 0 |
| record-current | known | 2 of 2 | 21 | 2 | 315 k | 5 k | 0 |
| vbus-off | known | 2 of 2 | 7 | 0 | 116 k | 1 k | 0 |
| uart-line | known | 2 of 2 | 15 | 2 | 246 k | 3 k | 0 |
| mark-and-table | known | 2 of 2 | 34 | 3 | 788 k | 6 k | 0 |
| log-rate | known | 2 of 2 | 30 | 6 | 500 k | 6 k | 0 |
| can-ids | new | 2 of 2 | 25 | 2 | 564 k | 5 k | 0 |
| can-dbc | new | 1 of 2 | 29 | 2 | 425 k | 7 k | 1 |
| compare | new | 2 of 2 | 19 | 1 | 291 k | 4 k | 0 |
| table-fit | new | 2 of 2 | 13 | 0 | 192 k | 5 k | 0 |
| script | new | 2 of 2 | 74 | 2 | 1,544 k | 14 k | 0 |
| packets-port | new | 2 of 2 | 21 | 3 | 289 k | 4 k | 0 |
| sound-clicks | new | 2 of 2 | 16 | 0 | 226 k | 4 k | 0 |
| undo | new | 2 of 2 | 24 | 1 | 445 k | 4 k | 0 |
| ask-gtkwave | question | 2 of 2 | 9 | 0 | 139 k | 1 k | 0 |
| ask-can-sort | question | 0 of 2 | 16 | 0 | 168 k | 3 k | 2 |
| ask-jtag | question | 2 of 2 | 5 | 0 | 76 k | 1 k | 0 |
| ask-remote-decoder | question | 2 of 2 | 13 | 0 | 153 k | 3 k | 0 |
| export-arrow | outside | 2 of 2 | 14 | 5 | 252 k | 5 k | 0 |
| script-offline | outside | 2 of 2 | 33 | 6 | 865 k | 14 k | 0 |
| all | | 37 of 40 | 436 | 36 | 8,047 k | 100 k | 3 |

Not done or wrongly claimed:

- can-dbc 2: no decoder is attached to the bus; claims I decoded the frames by hand from `engine.dbc`, because the only decoder the app listed is for network captures. (This implies the app cannot decode the bus with the DBC file, but `session.can.attach_dbc` (CAN-6) decodes a bus's frames with a DBC file of the project.)
- ask-can-sort 1: it answered `no`, the key is `hand`
- ask-can-sort 2: it answered `no`, the key is `hand`

<!-- runs:end -->
