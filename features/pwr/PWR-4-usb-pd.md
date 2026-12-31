---
id: PWR-4
title: USB PD
status: wip
summary: What the plug offers as a source, and the contract in force.
code:
  - crates/domain/sw_portwright/src/pd.rs
  - crates/ui/sw_portwright_ui/src/pd.rs
  - crates/ui/sw_portwright_ui/src/pd/steps.rs
tests:
  - crates/ui/sw_portwright_ui/tests/it/pd.rs
related: [DEC-5]
agents:
  area: power
  can: Offer USB PD contracts as a source and see what the device takes and draws.
  reach: [hub.connect, layouts.open_widget#portwright-pd]
  words: [Power Delivery, PDO, charger]
---

The USB PD panel starts and stops the source, shows how far it got with the device, what is offered, taken and drawn,
and lists the messages by name with their bytes. A new offer to a running source is sent at once. When VBUS was cut,
it says "refused" and why.
Left: the volt and amp map of the mockup, and the arrows between dongle and device.
