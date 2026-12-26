---
id: FILE-19
title: Channel tracks play together
status: done
summary: A recording whose channels have a track each plays as one sound, each channel on its side; tracks can be left out by command.
code:
  - crates/domain/sw_sound/src/mix.rs
  - crates/domain/sw_sound/src/lane.rs
  - crates/contracts/sw_view_api/src/lib.rs
  - crates/domain/sw_session/src/view.rs
  - crates/domain/sw_commands/src/view.rs
  - crates/ui/sw_timeline_ui/src/play.rs
tests:
  - crates/domain/sw_sound/tests/it/take.rs
  - crates/ui/sw_timeline_ui/tests/it/play_live.rs
  - crates/tests/sw_commands_tests/tests/it/view.rs
related: [FILE-7, TL-376, TL-286, AI-1]
---

- The tracks of sound of one run play together, and with them every later run on one of these tracks. Channels are
  placed in the order they were recorded: the first is the left, the second the right. A single track plays on every
  side.
- On a device with fewer channels each side is the mean of the channels that fall on it.
- `view.silence` leaves the sound of the given tracks out, in place of those left out before, and is heard at once. The
  other tracks stay on their side. `view.silenced` lists them. The choice is not saved.
- The track heads have no mute or solo button yet.
