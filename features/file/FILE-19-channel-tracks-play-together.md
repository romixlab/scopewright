---
id: FILE-19
title: Channel tracks play together
status: done
summary: All sound tracks play together, mixed; M and S on their heads and two commands mute and solo them, kept with the project.
code:
  - crates/domain/sw_sound/src/timeline.rs
  - crates/domain/sw_sound/src/shelf.rs
  - crates/domain/sw_sound/src/limiter.rs
  - crates/domain/sw_sound/src/choice.rs
  - crates/domain/sw_sound/src/mix.rs
  - crates/domain/sw_sound/src/lane.rs
  - crates/contracts/sw_view_api/src/lib.rs
  - crates/contracts/sw_items/src/sound_choice.rs
  - crates/domain/sw_session/src/sounds.rs
  - crates/domain/sw_session/src/view.rs
  - crates/commands/sw_commands/src/view.rs
  - crates/commands/sw_pictures/src/lane_sounds.rs
  - crates/ui/sw_timeline_ui/src/play.rs
  - crates/ui/sw_timeline_ui/src/play/playing.rs
  - crates/ui/sw_timeline_ui/src/sounds.rs
tests:
  - crates/tests/sw_sound_import_testkit/tests/it
  - crates/domain/sw_video/tests/it/sound.rs
  - crates/ui/sw_timeline_ui/src/play/playing/tests.rs
  - crates/ui/sw_timeline_ui/tests/it/sounds.rs
  - crates/ui/sw_timeline_ui/tests/it/play_live.rs
  - crates/tests/sw_commands_tests/tests/it/view.rs
  - crates/tests/sw_commands_tests/tests/it/lane_sounds.rs
related: [FILE-7, TL-376, TL-286, AI-1, PLAT-82]
agents:
  area: sound
  can: Play all sound tracks together, and mute some or hear some alone.
  reach: [view.play, view.silence, view.solo, view.silenced, view.soloed]
  words: [mixer, solo, listen, playback]
---

- Every sound track plays wherever the playhead is, each at its own time, rate and channels. Between its runs a track is
  silent. Tracks of numbers, such as a current, are never heard.
- The tracks are added up, so one more never makes another quieter. Where the sum goes past full scale it is turned down
  softly, and the heads of the tracks heard show a triangle. A single track within full scale is not changed.
- The channels of one recording are placed in the order they were recorded: the first is the left, the second the right.
  A single track plays on every side. On a device with fewer channels each side is the mean of the channels that fall on
  it.
- M on a head mutes the track. S solos it: only soloed tracks are heard, and there can be several. Alt+click on S solos
  this one alone. Mute wins over solo. The lane's menu has the same under "Mute and solo", also where the head has no room.
- A sign on the head tells a track that is heard, muted, silent because another one is soloed, or silent because it cannot
  be read in time; its tooltip says why.
- `view.silence` and `view.solo` set the muted and the soloed tracks whole, and are heard at once. `view.silenced` and
  `view.soloed` list them. The project keeps the choice; it is no undo step and no unsaved change.
- A change of what is heard while it plays leaves no gap: the sound read before plays on until the new one is read, and
  they cross over in 10 ms. Where the new one takes longer than half a second, there is silence, the playhead goes on, and
  the heads say "Not heard yet".
- Each track is read and resampled on a thread of its own. One that is too slow is silent and says so, and the others
  play on.
- A take that begins while others play is heard from its first sample. It joins as its samples come; play waits at its newest sample.
- A film of the live screens records the same mix. A film of a stretch of one lane has that lane's sound alone.
- The web build plays no sound and has no M and S.
