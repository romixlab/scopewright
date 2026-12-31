---
kind: reference
---

# sw_guide

What an agent is told of Scopewright (AI-31): the start text, worked calls by topic,
what the app can do, and the search over it.

Layer `foundation`, no dependencies on the workspace.

- `START` is `guide/start.md`, what an agent reads when its session opens.
- `TOPICS` holds a file per topic, `guide/*.md`, read when a job needs it.

- `ABILITIES`, in `src/table.rs`, has a row for each `agents` block of `features/`. After a change to a block, write it
  with `UPDATE_SNAPSHOTS=1 cargo nextest run -p sw_guide -E 'test(table)'`; the same test fails on a table that is old.
- `AREAS` are the areas a block may name, each with its topics. What one tells is at most 4,000 bytes: a larger one is
  cut in two.
- `Guide::answer` gives the text of a topic, an area, a search or the lists, for the tool `guide` and for
  `scopewright guide`.

The search counts words. A rare word weighs more, `filters` and `filtered` are one word, and `CAN` is told from the verb
by the words after it. It reads the table, the topics' headings, and the path and first sentence of each command that
this build has. An answer holds at most 8 lines and 1,500 bytes. The same words give the same answer each time.

Each worked call is a fenced `json` block, which `sw_mcp`'s tests run. They also hold the guide whole: a new command that an
agent may call needs a place in an `agents` block or a topic, else a reason in `sw_mcp/tests/it/coverage.rs`.
