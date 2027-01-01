---
id: DATA-26
title: Menu entries that call their module
status: wip
summary: A menu entry can call its module about what was clicked. A call that may send or lose something asks each time.
code:
  - crates/contracts/sw_data_api/src/module_calls.rs
  - crates/domain/sw_data_commands/src/calls.rs
  - crates/domain/sw_data_commands/src/calls
  - crates/domain/sw_modules/src/calls.rs
  - crates/domain/sw_programs/src/called.rs
  - crates/domain/sw_module_entries/src/clicked.rs
  - crates/ui/sw_module_menus/src/asked.rs
  - crates/ui/sw_module_menus/src/calls.rs
  - crates/ui/sw_module_menus/src/calls/question.rs
  - crates/ui/sw_timeline_ui/src/calling.rs
  - crates/product/scopewright/src/window/module_calls.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/export_modules/called.rs
  - crates/product/scopewright/tests/it/module_menu.rs
  - crates/domain/sw_actors/src/tests/anyone.rs
  - crates/domain/sw_module_entries/src/entries/tests.rs
related: [DATA-25, DATA-14, DATA-23, AI-3, DEV-27]
agents:
  area: modules
  can: Call the module of a menu entry about a lane, a span, a table or a device, and read what it answers.
  reach: [data.call_module, data.module_called, data.module_entries]
  lacks: The person is asked each time before a call that sends or loses something, whatever was granted.
  words: [plugin, extension, action]
---

An entry of a module that the person allowed can call the module itself. The command names the entry and what was clicked.

- Done: `data.call_module` starts the module, sends the call once and ends the module. A short call is answered at once. Any other
  runs as a job with its progress and a cancel, and `data.module_called` answers what came of it.
- Done: the module gets the kind of a track, spans, names and units of columns, a count of rows or the API of a device. It never
  gets the name of a track, a table, a file or the project.
- Done: a call that is outbound, destructive or of an effect the app does not know asks the person each time, also for a call of
  the person. No grant, rule or earlier yes covers it. For an agent or a script a module with the network counts as outbound.
- Done: one dialog of the window shows the label, the module's id and the effect. A yes serves the one call it was asked for, and
  only for the files of the module that the question was about.
- Done: a module that is not allowed, was withdrawn or changed since it was allowed is not started.
- Done: the answer of the module stands in a toast and in the messages of the bottom bar. An error keeps its cause. Where nobody
  knows how far a call got, it says so. No call is sent again by itself.
- Done: `data.module_entries` names the effect of each entry that calls its module.
- Done: in a browser, which starts no program, these entries are off with the reason.
- Left: a call takes the default settings of the module. The dialog offers no others.
- Left: items picked one by one have no span, so an entry of a selection is off for them.
- Left: a table of another place than the project has no such entry.
- Left: the menu of a device does not know the wire version of its API. A call that does not fit it is refused with the reason.
- Left: the words of a module's progress are not shown, only how much is done.
