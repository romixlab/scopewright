---
id: TL-298
title: Blocks lane of a recording hidden
status: done
summary: The blocks lane of a sound card's recording starts hidden, and a lane's menu shows it again.
related: [TL-296]
code:
  - crates/domain/sw_recording/src/sound_take.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/sound_card.rs
agents:
  inside: which lane of a sound card starts hidden
---

The track of the card's blocks (frame count, position, host time) is still recorded, for the clock fit, but says
nothing to a reader of the sound.

- Done: eventfull's recorder declares its lane hidden (AUD-13); "Show hidden lane" in any lane's menu shows it (eventfull's TRK-25).
- Limit: a recording made before keeps its blocks lane shown.
- Tests: the snapshots `sound_card_recording` and `sound_card_second_take`.
