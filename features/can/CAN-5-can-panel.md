---
id: CAN-5
title: The CAN panel
status: wip
summary: A bus has a panel with its frames as they came, or one row per identifier with count, period and last data.
code:
  - crates/ui/sw_can_ui
  - crates/domain/sw_can/src/table.rs
  - crates/domain/sw_jobs/src/can.rs
tests:
  - crates/ui/sw_can_ui/tests/it
related: [CAN-6, CAN-7]
agents:
  area: can
  can: Show a bus as a table, a row per identifier with count, period and last data.
  reach: [layouts.open_widget#can-bus]
  lacks: Only the person's hand filters and sorts that table, and it does not show the errors of the bus.
  words: [id, panel, monitor, filter, sort]
---

- The device view opens it on a bus. The bytes that changed since the frame before are underlined.
- Lost frames stand among the frames that came, and are counted.
- The table sorts by its heads, and its filter takes a text and a range of identifiers. A fold opens the signals of a DBC
  file. A tooltip says what a changed byte was before.
- Frames as they came hold still while scrolled up; a button goes back to the end.
- The panel shows the state of the bus, its error counters and its bit rate, read only.
- It opens on a recorded track too, such as a bus of a log, without a device: from the menu of the lane or by a DBC file dropped
  there. A source that names the file and bus of a log opens its track. Sending, timers, Clear and the state of the bus
  are off there and say why. The layout keeps it.
- Missing: the errors of the bus in the panel. Filter, order and open folds last until the app closes.
