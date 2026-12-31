---
id: TL-281
title: A sound card's second take shows beside its first
status: done
summary: A sound card's second take in one session draws while it records, and the first stays visible.
code:
  - crates/domain/sw_recording/src/sound_take.rs
  - crates/domain/sw_session/src/file.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/sound_card.rs
  - crates/ui/sw_timeline_ui/tests/it/sound_card.rs
related: [TL-273, TL-279]
agents:
  inside: a bug fixed in how a second take draws
---

A bug, fixed: a card recorded twice in one session drew nothing while the second take recorded, then the second
alone. The first take's put showed the whole track, and the second's replaced it.

- Done: a take shows with an open put on its own clock from its first frame (`sw_recording/src/sound_take.rs`
  `Place::place`); Stop replaces it with one over the take's own span (`sw_session/src/file.rs` `add_recorded`). A
  take that fails takes the open put back.
- Tests: `sw_commands_tests/tests/it/sound_card.rs` (`a_cards_second_take_draws_live_and_leaves_the_first`),
  `sw_timeline_ui/tests/it/sound_card.rs` (the snapshot `sound_card_second_take`).
