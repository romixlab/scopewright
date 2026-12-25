---
id: REC-13
title: Listening before a recording
status: done
summary: The panel listens to a sound card only after Show level or while it records, and lets it go once it is hidden.
code:
  - crates/domain/sw_devices/src/sound/listen.rs
  - crates/ui/sw_record_ui/src/drawn.rs
  - crates/ui/sw_record_ui/src/follow.rs
tests:
  - crates/domain/sw_devices/tests/it/listen.rs
  - crates/ui/sw_record_ui/tests/it/asked.rs
  - crates/ui/sw_record_ui/tests/it/states.rs
related: [REC-2, REC-16, DEV-19]
---

- Listening opens the card's stream for its levels alone. Its samples are read and dropped.
- Listening takes a card from the other programs, their playback too. So the app opens no card that nobody asked for.
- An input tells whether listening takes it from others (`listening_takes`). One that takes nothing, as a dongle's, is listened to by itself.
- The row of a card without a level says why, and what Show level does. The choice lasts while the panel lives, not across a start.
- Disconnect closes the stream and forgets Show level. Nothing opens the card again until a person or an agent asks.
- A recording at the same rate and bits joins the running stream.
- The card is let go once the panel is hidden or closed, and taken again when the panel is shown.
- Two panels or agents that listen share one stream.
