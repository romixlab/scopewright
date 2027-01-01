---
id: DATA-25
title: Menu entries of modules
status: wip
summary: Entries that a module in use names stand in the app's menus of lanes, selections, tables, devices and modules.
code:
  - crates/domain/sw_module_entries/src
  - crates/ui/sw_module_menus/src
  - crates/contracts/sw_data_api/src/module_entries.rs
  - crates/ui/sw_data_ui/src/module_menu.rs
  - crates/ui/sw_data_ui/src/page/module_entries.rs
  - crates/ui/sw_timeline_ui/src/on_lanes.rs
  - crates/ui/sw_timeline_ui/src/exporting.rs
  - crates/ui/sw_devices_ui/src/list.rs
  - crates/product/scopewright/src/window/follow.rs
tests:
  - crates/domain/sw_module_entries/src/entries/tests.rs
  - crates/ui/sw_module_menus/src/rows.rs
  - crates/tests/sw_commands_tests/tests/it/module_entries.rs
  - crates/ui/sw_timeline_ui/tests/it/module_entries.rs
  - crates/ui/sw_data_ui/tests/it/entry.rs
  - crates/ui/sw_data_ui/tests/it/menu.rs
  - crates/ui/sw_devices_ui/tests/it/list.rs
  - crates/product/scopewright/tests/it/module_menu.rs
related: [DATA-26, DATA-14, DATA-17, DATA-23, DATA-24, AI-41, TL-375, DEC-7, FILE-15, FILE-26]
agents:
  area: modules
  can: List the entries that modules put into the app's menus, what each runs, and why one is off.
  reach: [data.module_entries]
  lacks: An entry that runs a step, reader, decoder or format is started with the command for that work.
  words: [menu, plugin, extension]
---

The shape file of a module names entries for the app's menus. The app reads them without starting the module.

- Done: `data.module_entries` lists the entries of the modules in use, page by page. The menus show the same list.
- Done: each entry stands under the name and the id of its module. Its words are cleaned, cut and shown on one line.
- Done: an entry stands where its place fits: a lane or a selection by the type of its track, a table by the names and units of
  its columns, a device by the crate of its API.
- Done: an entry that can't run stands disabled with the reason. A module that is off, not allowed or withdrawn shows none.
- Done: a choice goes the way of the app's own menu. A decoder starts as under Analyse, a step opens its view, a format opens
  the export window with it chosen, and a reader asks for a file. A module gets no permission by it.
- Done: on the Data page the entries for certain columns show once the table is picked and read. A line in the menu says so.
- Done: the menu Tools, Modules is there while a module in use names an entry for it.
- Done: an entry that calls its module does so by a command of its own (DATA-26).
- Left: panels, charts and commands of the app are off with the reason.
- Left: of the works of a module only a call takes a device, so any other entry of a device is off.
- Left: a device fits by the crate of its API alone. It does not tell its wire version before it is connected.
- Left: the menu of a lane draws no line between two groups. Only their order follows the module.
