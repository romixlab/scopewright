---
id: TL-279
title: Follow stays at a sound card's newest sample
status: done
summary: A sound card's lane stands at the session's time while it records, so follow shows its newest sample.
code:
  - crates/domain/sw_sound_take/src/lib.rs
  - crates/domain/sw_recording/src/sound_take.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/sound_card.rs
  - crates/domain/sw_sound_take/tests/it/main.rs
agents:
  inside: a bug fixed in how the timeline follows a sound card
---

A bug, fixed: while a card recorded, its lane drew from session time 0 and follow ran ahead of it by as long as the
session was open before Record. The card's clock got its place on the session's only when the take ended.

- Done: the clock is set on the session's as the take begins, and once more as its first block comes, a block's
  length before that, so a card that starts late stands right too (`sw_sound_take/src/lib.rs` `Telling`,
  `sw_recording/src/sound_take.rs` `Place`). Stop leaves it there; a take that fails takes the place back.
- Tests: `sw_timeline_ui/tests/it/sound_card.rs`, `sw_sound_take/tests/it/main.rs`.
