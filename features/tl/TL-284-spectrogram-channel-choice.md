---
id: TL-284
title: Spectrogram channel choice
status: done
summary: A stereo or multichannel sound's spectrogram reads the channel picked in its lane's menu.
code:
  - crates/contracts/sw_session_api/src/spectrogram.rs
  - crates/domain/sw_jobs/src/spectrogram.rs
tests:
  - crates/domain/sw_sound/tests/it/spectrogram.rs
  - crates/domain/sw_commands/tests/it/spectrogram.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
---

- Done: the spectrogram's settings name a channel, from 0, and `session.analyses.start` refuses one the sound lacks.
- Done: the lane's menu lists the channels, from 1, for a sound of several; a change computes the lane again. Two
  lanes of one sound that read different channels say so in their heads (`sw_jobs/src/heads.rs`).
