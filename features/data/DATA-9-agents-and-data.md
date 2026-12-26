---
id: DATA-9
title: Agents and data
status: wip
summary: An agent lists, reads, plots and makes tables through the commands a person uses, within its permissions.
code:
  - crates/domain/sw_actors/src/data.rs
  - crates/domain/sw_commands/src/data_asks.rs
  - crates/domain/sw_commands/src/data_shown.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/data.rs
  - crates/tests/sw_commands_tests/tests/it/data_shown.rs
related: [AI-1]
---

- Done: `agents.data_asks` names what an agent asks for: removing a person's data, taking data out, reading a file.
- Done: an agent takes data out only where the folder rule lets it write. Files that agents follow as instructions ask each time.
- Done: a question says what it is about: names, size, version, place. A yes counts for that state alone.
- Done: a file above `data.ask_above`, with what the agent has open, or into `data.keep_free`, asks once when its size is said.
- Done: a yes to replace, change or take out holds for what lay there as it was asked.
- Done: so does a yes to keep entries on this PC, and to take them from there over those of the project.
- Done: the app's own folders and any `scopewright.toml` are never a target; none is read among the projects.
- Done: `data.open_outside`, `data.rename_on_pc` and `data.remove_on_pc` are refused to agents.
- Left: the maker of an entry. Until it is known, each entry counts as a person's when `remove` is on.
- Left: the commands answer once the project's store holds data.
