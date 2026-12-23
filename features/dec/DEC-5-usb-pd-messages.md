---
id: DEC-5
title: USB PD messages
status: wip
summary: The USB PD log of a device decoded into messages with their offers, requests and receipts, as a track.
code:
  - crates/decoders/sw_decode_usb_pd/src
  - crates/contracts/sw_items/src/pd.rs
  - crates/contracts/sw_items/src/pd
  - fuzz/fuzz_targets/usb_pd.rs
tests:
  - crates/decoders/sw_decode_usb_pd/tests/it
related: [PWR-4, DEC-1]
---
