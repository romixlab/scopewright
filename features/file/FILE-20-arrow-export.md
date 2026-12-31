---
id: FILE-20
title: Export as Arrow
status: testing
summary: Samples and events are written as an Arrow file with stored numbers, scale, unit, runs and gaps, for Polars and pandas.
code:
  - crates/domain/sw_export/src/series.rs
  - crates/domain/sw_export/src/items/by_run.rs
  - crates/domain/sw_export/src/origin.rs
tests:
  - crates/domain/sw_export/tests/it/arrow.rs
related: [FILE-15, FILE-16, FILE-17, FILE-27, SCR-11]
agents:
  area: project
  can: Write samples or events as an Arrow file with exact numbers, units and gaps, for Polars or pandas.
  reach: [session.exports.start, scopewright export]
  lacks: Runs that differ in type, unit or scale go out one by one.
  words: [Python, dataframe, Feather]
---

An Arrow IPC file, not compressed, so a program maps it into memory. The format is CORE-244 of eventfull; the columns are
those of the Python package (SCR-11). A row names its run, and the file lists the runs with their name, start and source.

- Done: samples as stored, a column per channel, the scale and the unit in the metadata of the field. Numbers with no one
  exact scale are refused, never written as floats.
- Done: `frame` counts the samples of a run, those not recorded too: a gap is a jump, and the file lists the gaps.
- Done: events with `start` and `duration` from the start of their run and a typed column per field. An event that does
  not decode keeps its bytes in `payload`.
- Done: runs whose types, units or scales differ are refused, with the advice to export them one by one.
