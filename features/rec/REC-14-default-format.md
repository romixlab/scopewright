---
id: REC-14
title: Rate and bits chosen by the app
status: done
summary: A sound card nobody has set yet records at 48 kHz and the most bits it takes, afterwards at what was used last.
code:
  - crates/domain/sw_devices/src/sound/format.rs
  - crates/domain/sw_devices/src/sound/card.rs
tests:
  - crates/domain/sw_devices/tests/it/listen.rs
related: [REC-9, REC-17, DEV-19]
agents:
  inside: which rate the app picks; REC-17 tells how to set it
---

- A card without 48 kHz takes the nearest rate above, else the nearest below.
- Of the bits, those that carry signal count, not the container's. All channels are recorded.
- The rate is the setting `record.default_rate`.
- What the person chose for a card stays with that card.
