---
id: DATA-9
title: Agents and data
status: wip
summary: An agent lists, reads, plots and makes tables through the commands a person uses, within its permissions.
code:
  - crates/domain/sw_actors/src/data.rs
  - crates/commands/sw_data_commands/src/asks.rs
  - crates/commands/sw_data_commands/src/shown.rs
  - crates/domain/sw_script_rhai/src/data.rs
  - crates/foundation/sw_guide/guide/data.md
tests:
  - crates/tests/sw_commands_tests/tests/it/data.rs
  - crates/tests/sw_commands_tests/tests/it/data_shown.rs
  - crates/domain/sw_script_rhai/tests/it/data.rs
related: [AI-1]
agents:
  inside: which commands on data ask the person first, and what an agent is refused
---

- Done: `agents.data_asks` names what an agent asks for: removing a person's data, taking data out, reading a file.
- Done: an agent takes data out only where the folder rule lets it write. Files that agents follow as instructions ask each time.
- Done: a question says what it is about: names, size, version, place. A yes counts for that state alone.
- Done: a file above `data.ask_above`, with what the agent has open, or into `data.keep_free`, asks once when its size is said.
- Done: a yes to replace, change or take out holds for what lay there as it was asked.
- Done: so does a yes to keep entries on this PC, and to take them from there over those of the project.
- Done: the app's own folders and any `scopewright.toml` are never a target; none is read among the projects.
- Done: `data.open_outside`, `data.rename_on_pc` and `data.remove_on_pc` are refused to agents.
- Done: a script has `data.table`, `row`, `rows`, `finish`, `plot`, `data.column` and `data.tables`. Each is made of the commands of `data`, so the gate rules them.
- Done: a cell in another unit, or a bare number in a column with a unit, is refused. The end of a script, an error and a stop finish its tables.
- Left: the list before a first run names the commands, not the path of the table they write.
- Left: a table that a script made does not name the script.
- Left: the maker of an entry. Until it is known, each entry counts as a person's when `remove` is on.
- Left: the commands answer once the project's store holds data.
