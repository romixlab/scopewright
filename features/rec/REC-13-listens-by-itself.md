---
id: REC-13
title: Listening before a recording
status: done
summary: The panel listens to a sound card only while its Preview is on or while it records, and lets it go once it is hidden.
code:
  - crates/domain/sw_devices/src/sound/listen.rs
  - crates/ui/sw_record_ui/src/drawn.rs
  - crates/ui/sw_record_ui/src/follow.rs
  - crates/ui/sw_record_ui/src/preview.rs
tests:
  - crates/domain/sw_devices/tests/it/listen.rs
  - crates/ui/sw_record_ui/tests/it/asked.rs
  - crates/ui/sw_record_ui/tests/it/states.rs
related: [REC-2, REC-16, REC-23, DEV-19]
agents:
  inside: when the Record panel listens; REC-16 tells how to read a level
---

- Listening opens the card's stream for its levels alone. Its samples are read and dropped.
- Nothing listens to a sound card by itself, so nobody is heard unasked. Each card's row has Preview: a click starts it, the next one stops it.
- To a screen reader each Preview has the name of its input.
- Preview is off at every start and after the panel was hidden or closed.
- Preview shares the card with other programs where the system offers it (REC-23). Else its tooltip says that it takes the card meanwhile.
- An input tells whether it is listened to only when asked (`listens_when_asked`). One of a dongle has no microphone and is listened to by itself.
- Disconnect closes the stream and turns Preview off. Nothing opens the card again until a person or an agent asks.
- A recording at the same rate and bits joins the running stream.
- The card is let go once the panel is hidden or closed.
- Two panels or agents that listen share one stream.
