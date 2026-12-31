---
id: TL-299
title: Sound card events in words
status: done
summary: The events lane of a sound card's recording says what happened in words, with frames and losses as fields, not bytes.
related: [AI-20, DEV-20]
code:
  - crates/domain/sw_sound/src/event.rs
tests:
  - crates/tests/sw_sound_import_testkit/tests/it/events.rs
  - crates/ui/sw_timeline_ui/tests/it/sound_card.rs
agents:
  inside: how a sound card's events read in words
---

- Done: `EventDescriber` tells each event of a card's stream: started, stopped, frames lost, overrun, stalled, gain
  changed. Its class says whether samples are missing.
- Done: the frame, the frames lost and the gain are fields, so a filter, the event table and an agent read them.
