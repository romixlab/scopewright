---
id: AI-36
title: Questions over the project
status: done
summary: An agent asks the open project eventfull's questions, such as what a result was made from, its layers, storage or statistics.
code:
  - crates/contracts/sw_capture_api/src/ask.rs
  - crates/commands/sw_commands/src/asked.rs
  - crates/domain/sw_questions
  - crates/faces/sw_mcp/src/json_text.rs
  - crates/foundation/sw_guide/guide/questions.md
tests:
  - crates/tests/sw_commands_tests/tests/it/asked.rs
  - crates/faces/sw_mcp/tests/it/questions.rs
  - crates/faces/sw_mcp/tests/it/cost.rs
  - crates/faces/sw_mcp/tests/it/guide.rs
related: [AI-31, AI-35, TL-7]
agents:
  area: read
  can: Ask a project for statistics, histograms, spectra, tones or the source of a result.
  reach: [capture.questions, capture.ask]
  words: [average, distribution, FFT, provenance]
---

- The questions are those of `eventfull_query`, and `tones`. `sw_api` names no question, so a new one there is asked here
  without a change to the contract.
- `capture.questions` lists them in one line each, with the arguments that several take told once. The question
  `questions` tells one in full. `capture.ask` takes one as JSON and gives its answer as JSON. Both are reads.
- `sw_questions` gives the answers a shape an agent can afford. Evenly spaced rows (buckets, samples, steps, bands) are
  columns, in stretches with one start and one exact step; a gap or another run starts a stretch. Other rows keep a
  time each.
- `fields` picks columns, `bytes` limits the answer as the agent reads it, `cursor` goes on.
- `tones` gives per step of time the strongest tone, its level, how far it is over the floor, and the level in up to 16
  bands. eventfull makes the spectrum of each step.
- The API gives numbers in full precision. The MCP face writes six significant digits; whole numbers and times stay exact.
- A test holds the answers about two recordings of 9 s and 15 s to a number of bytes.
- `sw_mcp` shows that JSON as an object, not as a text with quotes in it.
- The store is the session's own (`Source::of`), so runs being written and unsaved ones are in the answers. The item types
  are read by the app's decoders.
- A question reads files, so it runs on a thread of its own. A session answers at most 4 at once and
  refuses a further one as busy.
- Limits are eventfull's: rows, items and values read. A reply is also held to `READ_REPLY_MAX`: too long, and it answers
  with fewer rows and the cursor to go on.
- Tracks go by name or by the first digits of their id, runs by those of theirs, as the question `tracks` gives them.
- Times count on the session's clock, also for a sound recording with a clock of its own.
- `check` needs a file, so an unsaved project answers why it cannot.
- The guide gets a topic `questions`, its worked calls run by the guide's test. `capture` keeps the reads a person's panels
  use too: items, values and measures.
