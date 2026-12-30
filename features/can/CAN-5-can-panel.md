---
id: CAN-5
title: The CAN panel
status: wip
summary: A bus has a panel with its frames as they came, or one row per identifier with count, period and last data.
code:
  - crates/ui/sw_can_ui
  - crates/domain/sw_can/src/table.rs
tests:
  - crates/ui/sw_can_ui/tests/it
related: [CAN-6, CAN-7]
---

- The device view opens it on a bus. The bytes that changed since the frame before are underlined.
- Lost frames stand among the frames that came, and are counted.
- Missing: the message and signals of a DBC file in each row, sorting and filtering, saved frames, frames on a timer and
  the state of the bus.
