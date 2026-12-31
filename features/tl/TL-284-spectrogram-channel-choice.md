---
id: TL-284
title: Spectrogram channel choice
status: done
summary: The spectrogram of a series with several channels reads the channel picked in its lane's head or menu.
code:
  - crates/contracts/sw_analyses_api/src/spectrogram.rs
  - crates/domain/sw_jobs/src/spectrogram.rs
  - crates/domain/sw_jobs/src/heads.rs
  - crates/ui/sw_timeline_ui/src/head.rs
tests:
  - crates/tests/sw_sound_import_testkit/tests/it/spectrogram.rs
  - crates/tests/sw_commands_tests/tests/it/spectrogram.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
agents:
  inside: a setting of the spectrogram, which TL-10 tells
---

- Done: the spectrogram's settings name a channel, from 0, and `session.analyses.start` refuses one the sound lacks.
- Done: the lane's menu lists the channels, from 1, for a sound of several; a change computes the lane again. Two
  lanes of one sound that read different channels say so in their heads (`sw_jobs/src/heads.rs`).
- Done: a small switch in the lane's head names the channel read and picks another without the menu.
