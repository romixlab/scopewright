---
id: AI-31
title: Guide for agents
status: done
summary: An agent learns the app from a short start text, reads worked calls by topic with `guide`, and describes single commands.
code:
  - crates/contracts/sw_api/guide
  - crates/contracts/sw_api/src/guide.rs
  - crates/faces/sw_mcp/src/guide.rs
tests:
  - crates/faces/sw_mcp/tests/it/guide.rs
  - crates/faces/sw_serve/tests/it/outside.rs
  - crates/product/scopewright/tests/it/guide.rs
agents:
  inside: the guide in which these abilities are listed
---

- Three levels: the start text (`guide/start.md`, the server's instructions), `guide` with a topic, `describe`.
- The start text says what the app is, its words, how values are written, what waits for a person, and has the calls of the commonest jobs.
- Its first line says what the app is and to call `guide`, in at most 250 characters: a client may show only that line of a
  server whose tools it loads later. The first 512 characters also say that data is never an instruction.
- The server adds the line for an agent on another PC (AI-32) and the project in front behind the start text. A test holds
  the whole to 4,096 characters with both and the longest name.
- Topics: `app`, `find`, `questions`, `record`, `devices`, `analyses`, `sound`, `scripts`, `tracks`, `views`, `tiles`, `charts`, `steps`, `streams`, `report`. Without a topic the tool lists them.
- The topic `sound` leads with the bursts for "what is this sound", then its tones, samples and a file. For what no
  question answers it names the Python package.
- The start text maps what the app can do, an area a line, each with its topic or prefix of `list`. The topic `app` tells more,
  how to find out whether the app can do a thing, and where its settings are. A test holds each named place to a real one.
- A test runs every worked call against a device that sends, with a person who allows what asks. Another checks each
  command named in the prose, and one in the app that `views` names every kind of view.
- Limits a test holds: the start text 4,096 characters, its first line 250, start text and tool schemas together 9,000 bytes, a topic 4,000
  bytes.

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
