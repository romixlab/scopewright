---
id: FILE-21
title: Export from the command line
status: testing
summary: "`scopewright export` writes a track of a project, from its file or open in the app, as a file or to a pipe."
code:
  - crates/product/scopewright/src/export_cli.rs
  - crates/product/scopewright/src/export_cli
tests:
  - crates/product/scopewright/tests/it/export_cli.rs
related: [FILE-15, FILE-17, FILE-20, AI-12]
agents:
  area: project
  can: Export a track of a project file in a shell, without the app, to a file or a pipe.
  reach: [scopewright export]
  lacks: Formats of other programs' modules need the running app.
  words: [command line, CI, batch, convert]
---

- Done: `scopewright export FILE.wwt TRACK --format F` reads the project's file without the app. The file is opened to
  read only.
- Done: with `--project NAME` the running window that has the project open writes the file, and the command brings it to
  its place. The command shows in the Agents panel, and the policy asks the person as for any agent.
- Done: `--from` and `--to` count from the start of the first run that holds the track.
- Done: the data alone goes to standard output. The progress shows on a terminal's standard error.
- Done: Ctrl-C stops the export and leaves no file. The exit codes are in `--help`.
- Done: the shell completes projects, their tracks and the formats.
- Formats of other programs' modules need the app, which asks before it starts one. A sound does not go to a pipe from a
  file, as its head is completed at the end.
