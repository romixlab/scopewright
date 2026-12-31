---
id: FILE-25
title: Raw IQ and SigMF export
status: testing
summary: Recorded samples, real or complex, are written as they are stored to a raw file or to SigMF, for radio tools.
code:
  - crates/domain/sw_export/src/series/blocks.rs
  - crates/domain/sw_export/src/raw.rs
  - crates/domain/sw_export/src/opened.rs
  - crates/domain/sw_export_programs/src/exports.rs
  - crates/product/scopewright/src/export_cli/open_project.rs
tests:
  - crates/domain/sw_export/tests/it/blocks.rs
  - crates/tests/sw_commands_tests/tests/it/exports.rs
  - crates/product/scopewright/tests/it/export_cli.rs
  - crates/ui/sw_timeline_ui/tests/it/lane_export.rs
related: [FILE-15, FILE-16, FILE-20, FILE-21, FILE-23]
agents:
  area: project
  can: Write recorded samples, complex ones too, as raw IQ or SigMF for radio tools.
  reach: [session.exports.start, scopewright export]
  lacks: Raw IQ has no place for gaps, rate, start and type.
  words: [SDR, GNU Radio, baseband]
---

The samples go out block by block from the store, so memory stays bounded however long the recording is. The SigMF format
is MOD-24 of eventfull; raw IQ is a format of Scopewright's own.

- Done: a complex channel is pairs of I and Q; several channels take turns. A span, a run and some of the channels are
  chosen as for any export (`sw_export/src/series/blocks.rs`).
- Done: SigMF writes `x.sigmf-data` and `x.sigmf-meta`. The person names the first and one question names both; both are
  written, or none. An agent or a script lists the second in `files`.
- Done: SigMF keeps a gap: each unbroken stretch is a capture with its place and its time. Its samples stand one after
  the other in the data.
- Done: raw IQ is one file, `x.iq`, and goes to a pipe too. It has no place for gaps, rate, start and type, which is said
  before the export (`sw_export/src/raw.rs`).
- Done: samples keep the type they were recorded in. Runs of several scales go out as 64-bit floats, and this is said.
- Done: booleans, runs of different numbers of channels and, for SigMF, 64-bit integers are refused with the reason.
- A span with more than 1024 runs is refused, with the advice to take a shorter one.
