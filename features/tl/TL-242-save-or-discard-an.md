---
id: TL-242
title: Save or discard an unsaved result from its band
status: done
summary: The hatched band on the head of a result not saved with the project (TL-230) opens Save and Discard.
code:
  - crates/ui/sw_timeline_ui/src/analyse.rs
  - crates/domain/sw_jobs/src/analysis/keep.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
  - crates/tests/sw_commands_tests/tests/it/derived.rs
related: [TL-230, AI-1]
agents:
  area: analyse
  can: Keep the data of a computed result with the project, or drop the result.
  reach: [session.analyses.keep, session.analyses.drop]
  words: [save, discard, unsaved]
---

Each goes through a session command, as every act does (AI-1).

- Done: eventfull's band only reports the choice (`SaveAsked`, `DiscardAsked`). Discard drops the result with its
  command (`drop_spectrogram`, `drop_bursts`, `drop_rate`), so the session lists it no more, its job stops and its
  run goes. Save keeps it with `session.analyses.keep`, which saves its data into the project whatever its setting
  says; in an untitled session in RAM it is marked and its first Save As saves it (`sw_timeline_ui/src/analyse.rs`,
  `Analyses::unsaved`; `sw_jobs/src/analysis/keep.rs`, `keep_one`). Tests: `sw_timeline_ui/tests/it/spectrogram.rs`,
  `sw_commands_tests/tests/it/derived.rs`.
