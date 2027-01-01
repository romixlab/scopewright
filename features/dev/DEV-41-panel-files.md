---
id: DEV-41
title: Panel files
status: testing
summary: A panel of the project is a KDL file that draws values, controls and charts of devices and settings.
code:
  - crates/domain/sw_panel_files/src/file.rs
  - crates/domain/sw_panel_files/src/bind.rs
  - crates/domain/sw_panel_files/src/fit.rs
  - crates/domain/sw_panel_files/src/number.rs
  - crates/domain/sw_panel_files/src/condition.rs
  - crates/domain/sw_panel_files/src/allow.rs
  - crates/domain/sw_tree/src/items.rs
  - crates/domain/sw_commands/src/panel_files.rs
  - crates/ui/sw_device_panels/src/device/items.rs
  - crates/ui/sw_panel_files_ui/src/tile.rs
  - crates/ui/sw_panel_files_ui/src/view.rs
  - crates/ui/sw_panel_files_ui/src/parts.rs
  - crates/ui/sw_panel_files_ui/src/seats.rs
  - crates/ui/sw_panel_files_ui/src/allowed.rs
tests:
  - crates/ui/sw_panel_files_ui/tests/it/file.rs
  - crates/ui/sw_panel_files_ui/tests/it/values.rs
  - crates/ui/sw_panel_files_ui/tests/it/asking.rs
  - crates/ui/sw_panel_files_ui/tests/it/allowing.rs
  - crates/ui/sw_panel_files_ui/tests/it/devices.rs
  - crates/ui/sw_panel_files_ui/tests/it/settings.rs
  - crates/ui/sw_panel_files_ui/tests/it/speed.rs
agents:
  area: devices
  can: "Write a panel for a bench as a text file: values, fields, switches, buttons and charts of its devices."
  reach: ["data.put_file", "layouts.open_widget#panel-file"]
  lacks: "No command checks the text or tells why a part is off: the tile shows it."
  words: [dashboard, control panel, KDL, HMI, gauge]
---

A project can hold panels of its own, one file each: `files/panels/NAME.kdl`. The Data page opens such a file as the panel it
writes, and "Text" in the tile shows the file. The words, the limits and the check are those of `ww_panel` in ww_stdlib
(`docs/ww_panel.md` there). The guide's topic `panels` has a worked example.

- **On save.** A changed file shows at once. A bad text names its line and column, and the last good panel stays with a note.
- **Devices.** A panel names an API and a role of its own. The device under that role is meant, else the only one with that API,
  else the person picks one. A panel in use never moves to another device by itself.
- **Binding.** A part names an item by its path, `psu.output.voltage`, or a setting of the project. What is missing, of another
  type or unit, or not connected is off and says why.
- **Setting a value** goes the way of the app's own device panels: the same command, gate and levels. A call that destroys or
  resets asks each time. Where the panel cannot ask, such a part is off.
- **Permission.** A panel sets nothing before the person allowed it once with the list of what it sets. The permission is kept on
  this PC, for this project, this file name and this list. A changed list asks again and marks what is new.
- **Charts.** A property has the small lane of every device panel, with the span the file asks for. A stream shows its last
  512 samples.
- **Quiet panels** cost their drawing alone: a part is worked out again only when something behind it moved.

What stays open:

- `grid` and `free` show their parts under each other.
- `canvas`, `settings`, `value`, `table` of a module and `call` of a module are off: a panel file has no module.
- A button calls a method without arguments only.
- No command checks a panel or tells an agent why a part is off.
