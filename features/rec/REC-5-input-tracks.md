---
id: REC-5
title: Tracks of an input in Set up
status: done
summary: Set up chooses one track for all channels or a track each, and the tracks of the last recording or new ones.
code:
  - crates/ui/sw_record_ui/src/tracks.rs
  - crates/ui/sw_record_ui/src/laid.rs
tests:
  - crates/ui/sw_record_ui/tests/it/setup.rs
  - crates/ui/sw_record_ui/tests/it/states.rs
related: [REC-4, REC-18, TL-296]
agents:
  inside: TL-296 tells how to choose the tracks
---

- Sound cards offer it. Other inputs with several channels follow with REC-18.
- A choice is a call of `session.sources.lay_out`.
- An input with one channel offers only the same tracks or new ones.
