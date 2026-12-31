---
id: DEC-5
title: USB PD messages
status: wip
summary: The USB PD log of a device decoded into messages with their offers, requests and receipts, as a track.
code:
  - crates/decoders/sw_decode_usb_pd/src
  - crates/contracts/sw_items/src/pd
  - crates/domain/sw_portwright/src/pd/describe.rs
  - fuzz/fuzz_targets/usb_pd.rs
tests:
  - crates/decoders/sw_decode_usb_pd/tests/it
related: [PWR-4, DEC-1]
agents:
  area: power
  can: Decode the USB PD log of a device into messages with offers, requests and receipts.
  reach: [session.sources.attach_decoder#usb-pd]
  words: [Power Delivery, PDO, vendor message]
---

- Done: the decoder writes an item per message with its sender, its offers, requests or vendor command, its receipt,
  or why the frame cannot be read; fuzzed, its corpus replayed by a test.
- Done: each item is told as one line and its facts, with a class for resets and one for trouble (`sw_portwright`).
- Missing: a run through the app's decoder host onto a track, tested from the device's log to the timeline (DEC-1).
