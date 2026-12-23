---
id: AI-36
title: Questions over the project
status: planned
summary: An agent asks the open project eventfull's questions, such as what a result was made from, its layers, storage or statistics.
---

- The questions are those of `eventfull_query`. `sw_api` names no question of its own, so a new one there is asked here
  without a change to the contract.
- `capture.questions` lists them with their arguments. `capture.ask` takes one as JSON and gives its answer as JSON. Both
  are reads.
- `sw_mcp` shows that JSON as an object, not as a text with quotes in it.
- The store is the session's own (`Source::of`), so runs being written and unsaved ones are in the answers. The item types
  are read by the app's decoders.
- A question reads files, so it runs on a thread of its own. One session asks one at a time.
- Limits are eventfull's: rows, items and values read. A reply is also held to `READ_REPLY_MAX`: too long, and it answers
  with fewer rows and the cursor to go on.
- Tracks and runs go by their ids as `capture.tracks` gives them, or by name. Times count on the session's clock, also
  for a sound recording with a clock of its own.
- `check` needs a file, so an unsaved project answers why it cannot.
- The guide gets a topic `questions`, its worked calls run by the guide's test. `capture` keeps the reads a person's panels
  use too: items, values and measures.
