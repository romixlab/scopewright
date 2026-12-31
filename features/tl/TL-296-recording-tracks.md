---
id: TL-296
title: Tracks of a sound card's recording
status: done
summary: A sound card's chosen channels go onto one track or a track each, continuing its last tracks or starting new ones.
related: [REC-5, TL-298, AI-22]
code:
  - crates/contracts/sw_session_api/src/takes.rs
  - crates/domain/sw_recording/src/take_layout.rs
  - crates/domain/sw_recording/src/sound_take.rs
  - crates/ui/sw_record_ui/src/tracks.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/sound_card.rs
  - crates/ui/sw_record_ui/tests/it/setup.rs
agents:
  area: record
  can: Choose a sound card's channels, on one track or a track each, continued or new.
  reach: [session.sources.lay_out]
  words: [channel, stereo, layout]
---

How the channels a card delivers are put on tracks, set before a recording and kept per source.

- Done: "Tracks" in the Record panel's Set up (REC-5): One track or A track each, Same tracks or New tracks. A tick
  beside each channel's level chooses the channels.
- Done: a channel switched off is not recorded, also when the card still delivers it. With none on, nothing records.
- Done: Same tracks continues the source's last tracks; the time between shows as not recorded.
- Done: `session.sources.lay_out` sets it and `session.sources.list` tells it, so an agent does the same.
- Done: the layout is kept by the device's key in `library/sources.json` (`sw_devices/src/takes.rs`).
- Limit: Play sounds only the first of several channel tracks.
- The recorder's routes are eventfull's AUD-13.
