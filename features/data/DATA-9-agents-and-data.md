---
id: DATA-9
title: Agents and data
status: wip
summary: An agent lists, reads, plots and makes tables through the commands a person uses, within its permissions.
code:
  - crates/domain/sw_actors/src/data.rs
  - crates/domain/sw_commands/src/data_asks.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/data.rs
related: [AI-1]
---

- Done: `agents.data_asks` names what an agent asks for: removing a person's data, taking data out, reading a file.
- Done: an agent takes data out only where the folder rule lets it write. Files that agents follow as instructions ask each time.
- Done: `data.open_outside` is refused to agents.
- Left: the maker of an entry. Until it is known, each entry counts as a person's when `remove` is on.
- Left: the commands answer once the project's store holds data.
