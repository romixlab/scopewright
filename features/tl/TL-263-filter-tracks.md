---
id: TL-263
title: Filter tracks
status: done
summary: A filter track keeps events whose field passes a filter, such as CAN frames in an ID range, under its source.
code:
  - crates/domain/sw_jobs/src/filter.rs
  - crates/domain/sw_jobs/src/follow.rs
  - crates/ui/sw_timeline_ui/src/analyse.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/filter.rs
  - crates/tests/sw_commands_tests/tests/it/made/fields.rs
agents:
  area: analyse
  can: Keep only the events whose field is in a range, as a track of their own.
  reach: [session.analyses.start#Filter, capture.fields]
  lacks: "The menu of a lane starts none: only the command does."
  words: [CAN id, range]
---

A child events track of the events whose field passes a filter, such as CAN frames of an ID range, as a lane under its
source.

- Done: `session.analyses.start` filters an events track as a job with eventfull's filter producer (its AX-33): the
  events whose numeric field is in a range are copied whole to a track of the result's run, labelled as the settings
  say, shown once an event passes. A track takes several filters, a lane each. `session.analyses.list` lists them,
  also those of a saved project opened again, and `session.analyses.drop` drops them (`sw_jobs/src/filter.rs`,
  `sw_jobs/src/producer/filter.rs`). Rate and filter run through eventfull's `EventsProducer` in one wrapper
  (`sw_jobs/src/producer/follow.rs`) and share their jobs, recipes and refusals (`sw_jobs/src/follow.rs`).
- Done: an events lane's menu shows Analyse ▸ Filter, off, saying that the command sets field and range; the filter
  lane's menu says what it passes, computes waiting runs and removes it (`sw_timeline_ui/src/analyse.rs`).
- Done: the field takes the name `capture.items` shows, as well as its path; `capture.fields` lists the fields
  a track has, and a refusal names them (`sw_commands_tests/tests/it/made/fields.rs`).
- Tests: `sw_commands_tests/tests/it/filter.rs`.
