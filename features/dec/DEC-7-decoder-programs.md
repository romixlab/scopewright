---
id: DEC-7
title: Decoders and analyses as programs
status: wip
summary: A program in the folder of modules takes tracks and settings and gives tracks, as a built-in decoder or analysis does.
code:
  - crates/domain/sw_modules/src/pipelines.rs
  - crates/domain/sw_pipelines/src/run.rs
  - crates/domain/sw_pipelines/src/results.rs
  - crates/domain/sw_jobs/src/programmed.rs
  - crates/commands/sw_commands/src/program_starts.rs
  - crates/domain/sw_programs/src/work.rs
  - crates/domain/sw_programs/src/takes.rs
tests:
  - crates/domain/sw_programs/src/tests/judged.rs
  - crates/tests/sw_commands_tests/tests/it/export_modules/tracks.rs
related: [DATA-14, DEC-4, SCR-4, AI-1]
agents:
  area: modules
  can: Run a decoder or an analysis of a module program on a track or a span.
  reach: [session.analyses.start#Program, session.analyses.start_span#Program]
  lacks: Only the person can allow a module, in Settings.
  words: [plugin, external program]
---

A program speaks the pipeline contract of eventfull. It lies in a folder of its own in `modules`, as programs of exports,
readers and steps do, and stands in the same list (DATA-14).

- The card on the Settings page: what each of its decoders and analyses reads and gives, what it asks for and why. The person
  allows it there, and nobody else does.
- Start: Analyse on a lane, Analyse span on a selection, or `session.analyses.start` and `start_span` with a `Program`
  setting: the program, its decoder or analysis, and the settings as JSON over the program's own. A program that does not
  read the lane is off, with the reason.
- What it gets: that track, or a copy of the span in memory, and no other. Its own tracks are named by the app, so it
  replaces no other track, whatever it sends.
- A bank of signals goes to a program as any other track, also a span of it.
- Network: a program that has it gets the lane's data only by a direct start. The start counts as a call that sends data out,
  so an agent needs the person's yes. Compute again and new recordings do not start it.
- Results: lanes of any kind, at most 32 per start. The run keeps the program, its version and its settings. Compute, Compute
  again, another span, keep and remove work as for a built-in analysis. The old result shows until the new one is whole.
- A crash or a hang: it is started again up to 3 times in 10 min, then the job fails with a reason. Its unfinished runs are
  removed. It writes at most what the session lets analyses add.
- Over a recording that still runs it waits for the end.
- Left: settings in a form at the lane, a list of the settings by command, a pipeline of several input tracks, and a program
  that follows a recording.
