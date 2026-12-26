---
id: DATA-13
title: Spectra of LabSpec
status: wip
summary: An .ngs file of LabSpec becomes a spectrum with its axes, laser, exposure and history. Nothing opens it yet.
code:
  - crates/domain/sw_import_labspec/src
  - crates/domain/sw_readers/src/labspec.rs
  - crates/product/sw_labspec_reader/src
tests:
  - crates/domain/sw_import_labspec/tests/it
  - crates/domain/sw_readers/tests/it/labspec.rs
  - crates/product/sw_labspec_reader/tests/it
  - fuzz/fuzz_targets/labspec.rs
related: [DATA-6, DATA-4]
---

`sw_import_labspec` takes the bytes of a file and gives a spectrum. It opens no file, so it can run in a process that has
none, and later as a module.

- Done: the curve with name and unit of both axes, equal to LabSpec's own export as text.
- Done: laser, exposure, accumulations, grating, objective, filter, place of the stage, spectral width and detector as
  values with the units of the file. Every field is kept as text too, also one without a meaning here.
- Done: the history, each step with its time in UTC and its settings.
- Done: blocks and numbers whose meaning is not known are kept as such.
- Done: a version, a kind or a number of axes that no known file has is an error that says what the file has there. So
  are maps, series of spectra and curves of more than 16383 points.
- Done: each length is checked against the bytes left before memory is taken. The fuzz target is `labspec`.
- Done: the spectrum as a table of `eventfull_dataset`, each filled-in field a condition: `Laser = 532 nm`.
- Left: the import job and window; the code
  page of texts, which the file does not name, as a choice there.
