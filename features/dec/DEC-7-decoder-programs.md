---
id: DEC-7
title: Decoders and analyses as programs
status: wip
summary: A program in the folder of modules takes tracks and settings and gives tracks, as a built-in decoder or analysis does.
code:
  - crates/domain/sw_modules/src/pipelines.rs
  - crates/domain/sw_programs/src/work.rs
  - crates/domain/sw_programs/src/takes.rs
tests:
  - crates/domain/sw_programs/src/tests/judged.rs
related: [DATA-14, DEC-4, SCR-4, AI-1]
---

A program speaks the pipeline contract of eventfull. It lies in a folder of its own in `modules`, as programs of exports,
readers and steps do, and stands in the same list (DATA-14).

- Done: the program's card on the Settings page: what each of its pipelines reads and gives, what it asks for and why. The
  person allows it there, and nobody else does.
