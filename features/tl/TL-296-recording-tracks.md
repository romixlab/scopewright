---
id: TL-296
title: Tracks of a sound card's recording
status: done
summary: A sound card's chosen channels go onto one track or a track each, continuing its last tracks or starting new ones.
related: [DEV-20, TL-298, AI-22]
code:
  - crates/contracts/sw_session_api/src/takes.rs
  - crates/domain/sw_devices/src/takes.rs
  - crates/domain/sw_commands/src/take_layout.rs
  - crates/domain/sw_commands/src/sound_take.rs
  - crates/ui/sw_panels/src/take_layout.rs
tests:
  - crates/domain/sw_devices/tests/it/takes.rs
  - crates/domain/sw_commands/tests/it/sound_card.rs
  - crates/ui/sw_session_ui/tests/it/takes.rs
  - crates/ui/sw_audio_in_ui/tests/it/main.rs
---

How the channels a card delivers are put on tracks, set before a recording and kept per source.

- Done: "Tracks" under a sound card in Sources and in the audio input panel's recording settings is one widget
  (`sw_panels/src/take_layout.rs`): a check box per channel, One track or A track each, Same tracks or New tracks.
- Done: a channel switched off is not recorded, also when the card still delivers it. With none on, nothing records.
- Done: Same tracks continues the source's last tracks; the time between shows as not recorded.
- Done: `session.sources.lay_out` sets it and `session.sources.list` tells it, so an agent does the same.
- Done: the layout is kept by the device's key in `library/sources.json` (`sw_devices/src/takes.rs`).
- Limit: Play sounds only the first of several channel tracks.
- The recorder's routes are eventfull's AUD-13.
