---
id: TL-17
title: Rate lane
status: done
summary: A rate lane under any events track counts the events that start in each window, of those whose field passes a filter.
code:
  - crates/domain/sw_jobs/src/rate.rs
  - crates/ui/sw_timeline_ui/src/rate.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/made/fields.rs
  - crates/tests/sw_commands_tests/tests/it/rate.rs
  - crates/product/scopewright/tests/it/analysis.rs
  - crates/ui/sw_timeline_ui/tests/it/rate.rs
related: [TL-300]
agents:
  area: analyse
  can: Count the events of a track in each window of time, as a rate lane.
  reach: [session.analyses.start#Rate]
  words: [rate, events per second]
---

Rate lane of any events track (bursts, decoded frames, edges, log lines), from eventfull's rate producer (its AX-23), as
a series lane: the events that start in each window, of those whose field passes a filter. A recording that runs is
counted as far as it is sealed when the rate begins (TL-300).

- Done: `session.analyses.start` counts them as a job, its run shown over its series track from the first window; the
  window, the step and a filter on a numeric field (a burst's peak over 0.25) are its settings, and new ones are a
  new run in place of the old. `session.analyses.list` lists them, also those of a saved project opened again, and
  `drop_rate` drops them (`sw_jobs/src/producer/rate.rs`, `sw_jobs/src/rate.rs`). A field of a quantity type, such
  as a burst's peak, reads by the API snapshots the app embeds (`Commands::set_snapshots`, eventfull's TL-228).
  Tests: `sw_commands_tests/tests/it/rate.rs`, `scopewright/tests/it/analysis.rs`.
- Done: an events lane's menu offers Analyse ▸ Rate, also on a recording's lane; the rate lane's menu ticks the
  window and the step, says the filter, and removes it (`sw_timeline_ui/src/rate.rs`). Tests:
  `sw_timeline_ui/tests/it/rate.rs` on a bursts lane and a UART's `rx` lane.
- Done: the filter's field takes the name `capture.items` shows, as well as its path; `capture.fields` lists
  the fields a track has, and a refusal names them. Tests: `sw_commands_tests/tests/it/made/fields.rs`.
