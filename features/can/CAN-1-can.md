---
id: CAN-1
title: CAN
status: wip
summary: CAN frames show on the timeline and in a table, can be sent, and decode through DBC files.
related: [CAN-2, CAN-3, CAN-5, CAN-6, CAN-7, CAN-8, CAN-9]
agents:
  area: can
  can: Record a bus, each frame an event that can be read by identifier, data or time.
  reach: [capture.record, capture.items]
  lacks: It reads J1939 and CANopen only as far as a DBC file names their signals.
  words: [id, arbitration, traffic]
---

A device serves its buses with `ww_can_bus`. Scopewright never changes the bit rate or the mode of a bus by itself.
J1939 and CANopen are later work.
