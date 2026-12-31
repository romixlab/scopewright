---
id: TL-376
title: Play a take while it records
status: done
summary: Play sounds a take behind its own recording, waits at the newest sample without a click, and goes on as more is recorded.
code:
  - crates/domain/sw_sound/src/track.rs
  - crates/domain/sw_sound/src/grid.rs
  - crates/domain/sw_sound/src/reach.rs
  - crates/ui/sw_timeline_ui/src/play.rs
  - crates/ui/sw_timeline_ui/src/play/edge.rs
tests:
  - crates/tests/sw_sound_import_testkit/tests/it/take.rs
  - crates/ui/sw_timeline_ui/tests/it/play_live.rs
related: [TL-286, FILE-19, FILE-7, TL-279]
agents:
  area: sound
  can: Play a take while it still records, a little behind its newest sample.
  reach: [view.play]
  lacks: The app never plays an input itself.
  words: [monitor, live, listen]
---

- The sound of a take that records has no end yet: its source reads on into what is recorded meanwhile. Frames the
  card lost are silence of their length.
- Play that reaches the newest sample waits there. It goes on once 0.4 s more is recorded, so it stays that far behind
  and does not stutter. When the take ends, the rest plays and play stops at the take's last sample.
- eventfull's player fades the sound out and in around the wait (eventfull TL-376).
- Play only reads the store. The recording never waits for it and never slows down.
- The app never plays an input itself: there is no monitor. It also mutes and stops nothing. While sound plays and a
  sound card records, the panel's status says that a microphone, or an input of the system's own sound, records what
  the speakers play. Headphones or a pause are the person's choice.
