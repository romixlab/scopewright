---
id: TL-230
title: Derived tracks saved by setting
status: done
summary: A derived track keeps its recipe in the project, and a setting per analysis kind says whether its data is saved too.
code:
  - crates/contracts/sw_items/src/derived.rs
  - crates/domain/sw_session/src/recipes.rs
  - crates/domain/sw_jobs/src/recipes.rs
  - crates/foundation/sw_settings/src/analysis.rs
  - crates/domain/sw_jobs/src/analysis/keep.rs
  - crates/commands/sw_commands/src/saving.rs
  - crates/commands/sw_commands/src/memory.rs
  - crates/domain/sw_capture/src/shown.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/spectrogram.rs
  - crates/tests/sw_commands_tests/tests/it/derived.rs
related: [TL-242, TL-278]
agents:
  inside: a setting for what is saved; TL-242 tells how to keep one result
---

A derived track (spectrogram, bursts, rate) keeps its recipe in the project, and its data is saved or not by a setting
per analysis kind, `analysis.<kind>.save`: always, never or under a size. The spectrogram's default is never; an opened
project computes such a track again as a job.

- Done: a save writes each result's recipe as an item of the project: producer, settings, input, run and whether
  its data is whole (`sw_items/src/derived.rs`, `sw_session/src/recipes.rs`, `sw_jobs/src/recipes.rs`). An opened
  project computes again, as a job, each result whose job still ran at the save, and those reading one computed
  again, in the order of their inputs. Test: `sw_commands_tests/tests/it/spectrogram.rs`.
- Done: the setting `analysis.<kind>.save` (`sw_settings/src/analysis.rs`). A result whose setting is not
  `always`, or whose input is itself unsaved, is computed as an eventfull unsaved run: its lane head shows the
  hatched band, a save leaves its data out and writes its recipe as not saved, and an opened project computes it
  again (`sw_jobs/src/analysis/keep.rs`, `storage`, `keep`; `sw_commands/src/saving.rs`). A Save As copy takes a
  finished one along (TL-278). A save keeps an unsaved result whose setting now says so: `always`, or `under` and smaller. Its bytes count toward
  `session.memory_max` and its own bound, not toward `session.spill_bytes`; dropping it lets its RAM go
  (`sw_commands/src/memory.rs`, `sw_capture/src/shown.rs`). Test: `sw_commands_tests/tests/it/derived.rs`.
- Done: an untitled session's first Save As keeps an unsaved result its setting saves, or one the person kept
  (TL-242): once its store lies in the new folder, eventfull's `Store::save_run` saves it there and its recipe is
  stored again (`sw_commands/src/saving.rs`, `moved_to`). Test:
  `an_untitled_save_as_keeps_what_the_setting_or_the_person_keeps` in `sw_commands_tests/tests/it/derived.rs`.
