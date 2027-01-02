---
id: DEV-41
title: Panel files
status: testing
summary: A panel of the project is a KDL file that draws values, controls and charts of devices and settings.
code:
  - crates/domain/sw_panel_files/src/file.rs
  - crates/domain/sw_panel_files/src/faults.rs
  - crates/domain/sw_panel_files/src/part.rs
  - crates/domain/sw_panel_files/src/places.rs
  - crates/domain/sw_panel_files/src/setting.rs
  - crates/domain/sw_panel_files/src/bind.rs
  - crates/domain/sw_panel_files/src/fit.rs
  - crates/domain/sw_panel_files/src/value.rs
  - crates/domain/sw_panel_files/src/number.rs
  - crates/domain/sw_panel_files/src/condition.rs
  - crates/domain/sw_panel_files/src/allow.rs
  - crates/contracts/sw_panels_api/src/lib.rs
  - crates/commands/sw_panel_commands/src/lib.rs
  - crates/commands/sw_panel_commands/src/open.rs
  - crates/commands/sw_panel_commands/src/acts.rs
  - crates/commands/sw_panel_commands/src/check.rs
  - crates/commands/sw_commands/src/panels_host.rs
  - crates/domain/sw_tree/src/items.rs
  - crates/commands/sw_commands/src/panel_files.rs
  - crates/ui/sw_device_panels/src/device/items.rs
  - crates/ui/sw_panel_files_ui/src/tile.rs
  - crates/ui/sw_panel_files_ui/src/view.rs
  - crates/ui/sw_panel_files_ui/src/parts.rs
  - crates/ui/sw_panel_files_ui/src/seats.rs
  - crates/ui/sw_panel_files_ui/src/allowed.rs
tests:
  - crates/ui/sw_panel_files_ui/tests/it/file.rs
  - crates/ui/sw_panel_files_ui/tests/it/values.rs
  - crates/ui/sw_panel_files_ui/tests/it/fields.rs
  - crates/ui/sw_panel_files_ui/tests/it/asking.rs
  - crates/ui/sw_panel_files_ui/tests/it/allowing.rs
  - crates/ui/sw_panel_files_ui/tests/it/devices.rs
  - crates/ui/sw_panel_files_ui/tests/it/settings.rs
  - crates/ui/sw_panel_files_ui/tests/it/speed.rs
  - crates/faces/sw_mcp/tests/it/panels.rs
agents:
  area: devices
  can: "Write a bench's panel as a text file, check and open it, read its parts, set and press them."
  reach: ["data.put_file", "panels.list", "panels.check", "panels.open", "panels.read", "panels.set", "panels.press", "layouts.open_widget#panel-file"]
  lacks: "Only the person allows a panel what it sets, by a click in its tile."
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
- **Fields.** A part that shows, and a condition, also names a field of a struct: `meter.reading.current`. An element of a tuple or
  of an array of a fixed length has its number as its name. A control sets a whole value only.
- **Setting a value** goes the way of the app's own device panels: the same command, gate and levels. A call that destroys or
  resets asks each time. Where the panel cannot ask, such a part is off.
- **Permission.** A panel sets nothing before the person allowed it once with the list of what it sets. The permission is kept on
  this PC, for this project, this file name and this list. A changed list asks again and marks what is new.
- **Charts.** A property has the small lane of every device panel, with the span the file asks for. It draws any number, also one
  that the device does not let be observed: that one is read each second. A stream shows its last 512 samples.
- **Commands.** `panels.list`, `check`, `open`, `read`, `set` and `press` do for agents and scripts what the tile does for a person.
  A check tells every faulty part with its line, and what each part finds on the connected devices. A read tells the value, the
  unit and why a part is off, and leaves blank what the tile leaves blank.
- **An agent is asked as without the panel.** `set` and `press` send the write or the call of the item itself as a command of the
  agent, so the gate asks for that item. The person's permission for a panel gives an agent nothing, and no command gives it.
- **Quiet panels** cost their drawing alone: a part is worked out again only when something behind it moved.

What stays open:

- `canvas`, `settings`, `value`, `table` of a module and `call` of a module are off: a panel file has no module.
- A button calls a method without arguments only.
- A yes or no, and a name out of a few, have no chart: the small lane draws numbers alone.
- A field of a struct is added in the text only: the list of parts (DEV-43) has whole items.
