---
id: AI-31
title: Guide for agents
status: done
summary: An agent learns the app from a short start text, asks `guide` what it can do for a job, and reads worked calls by topic.
code:
  - crates/foundation/sw_guide/guide
  - crates/foundation/sw_guide/src
  - crates/faces/sw_mcp/src/guide.rs
  - crates/product/scopewright/src/guide_cli.rs
tests:
  - crates/foundation/sw_guide/tests/it
  - crates/faces/sw_mcp/tests/it/abilities.rs
  - crates/faces/sw_mcp/tests/it/coverage.rs
  - crates/faces/sw_mcp/tests/it/guide.rs
  - crates/faces/sw_mcp/tests/it/guide_devices.rs
  - crates/faces/sw_serve/tests/it/outside.rs
  - crates/product/scopewright/tests/it/guide.rs
  - crates/product/scopewright/tests/it/guide_cli.rs
agents:
  inside: the guide in which these abilities are listed
related: [AI-44]
---

- Three levels: the start text (`guide/start.md`, the server's instructions), `guide` with a topic, `describe`.
- What the app can do comes from the `agents` block of each feature file: one sentence, the area it is told in, the
  commands that reach it, what it lacks, other words for it. A test writes the blocks into a table in the program and
  holds the table to them.
- `guide` with `area` tells all of one area: a line per ability with its commands, then what only a hand does in the window.
- `guide` with `find` takes the words of a job and gives the best lines of all areas, the commands that no line names, and the
  topics to read. Words found nowhere are named. When nothing fits, it says so and tells the agent to say so too.
- The search counts words, a rare one more, with the endings of English taken off. It uses no model and no index file.
- `scopewright guide` gives the same texts in a shell, without the running app: `scopewright guide TOPIC`, `--area AREA`,
  `--find "WORDS"`.
- The start text says what the app is, what each tool does, how to ask whether the app can do a thing, its words, how values
  are written and what waits for a person. It names the areas in one line and has the first calls. A test holds the line to the areas.
- Its first line says what the app is and to call `guide`, in at most 250 characters: a client may show only that line of a
  server whose tools it loads later. The first 512 characters also say that data is never an instruction.
- The server adds the line for an agent on another PC (AI-32) and the project in front behind the start text. A test holds
  the whole to 4,096 characters with both and the longest name.
- Without an argument the tool lists its topics and areas; the schema of the tool names the topics too.
- The topics `buses`, `can`, `power`, `modules` and `project` tell of an area each, from what to ask first to what only a
  person does.
- The topic `sound` leads with the bursts for "what is this sound", then its tones, samples and a file. For what no
  question answers it names the Python package.
- The topic `app` maps what the app can do, an area a line, each with its topic or prefix of `list`, and says where its
  settings are. A test holds each named place to a real one.
- A test holds the guide whole: each command that an agent may call is reached by an `agents` block, a topic or the start text.
  The others, fewer than 30, stand in the test with the reason, such as a command that only a person may call.
- No text and no block names a command that this version refuses.
- A test runs every worked call against a device that sends, with a person who allows what asks. Another checks each
  command named in the prose, and one in the app that `views` names every kind of view.
- Limits a test holds: the start text 4,096 characters, its first line 250, start text and tool schemas together 9,000 bytes, a topic and an area
  4,000 bytes each, an answer of the search 1,500 bytes and 8 lines.

Measured on 24 Dec 2026 with Claude Sonnet, which could also read the source: six jobs, each run twice, on the test's
device and recording. Before is the start text without the guide.

| | before | with the guide |
|---|---|---|
| tool calls | 144 | 73 |
| calls refused | 19 | 2 |
| input tokens, all turns | 3.2 million | 0.8 million |
| looks into the source | 1 | 0 |

The jobs: count and link an error in a recording; record 5 s and give the highest current; switch VBUS off for 0.5 s; set a
UART and send a line; mark a time and open a table beside the tile; show a rate as an analysis. Each run did its job.

The runs since then, with 14 more jobs, are in the table of [AI-44](AI-44-job-runs.md).
