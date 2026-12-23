---
id: PWR-4
title: USB PD
status: wip
summary: What the plug offers as a source, and the contract in force.
code:
  - crates/domain/sw_portwright/src/pd.rs
  - crates/ui/sw_portwright_ui/src/pd.rs
tests:
  - crates/ui/sw_portwright_ui/tests/it/pd.rs
related: [DEC-5]
---

The USB PD panel starts and stops the source, shows how far it got with the device, what is offered, taken and drawn,
and lists the messages as they were on the wire. A new offer to a running source is sent at once.
Left: the volt and amp map of the mockup, the arrows between dongle and device, and the names of the messages.
