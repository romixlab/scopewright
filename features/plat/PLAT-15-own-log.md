---
id: PLAT-15
title: Own log
status: wip
summary: The app logs to a logweaver project, `logs/scopewright` under its data folder.
code:
  - crates/product/scopewright/src/logging.rs
  - crates/product/scopewright/src/logging/left.rs
tests:
  - crates/product/scopewright/tests/it/log.rs
related: [PLAT-16, DEC-1, AI-6]
agents:
  inside: the app's own log, for its developers
---

One file a day in the data folder (`~/.local/share/scopewright` on Linux), kept for 14 days and up to 512 MiB in all.
Code: `crates/product/scopewright/src/logging.rs`, `sw_paths::Folders::logs`. Tests: `tests/it/log.rs`.

- Scopewright's crates log with `logweaver_marks`; what libraries report through `tracing` and `log` lands in the
  same run. `LOGWEAVER_LOG` selects what is recorded, `RUST_LOG` what the console prints; both start at info.
- A second window logs to `logs/scopewright_1`. A log that cannot start is a warning in the app, never fatal.
- A project that cannot be read, or that a release with another file format began, is left as it is, and the run
  logs into the next one. The bottom bar names an unread one with its reason, not as a warning.
- The other projects are held to the same 14 days and 512 MiB at each start, by the names, times and sizes of their files,
  and go whole: those of another format, and those of a window closed since. A damaged one stays, so does one that a
  process writes, and a folder that holds anything but a log's files. No link is followed.
- Spans: each frame with its page, each check of the gate with path and ruling, each act written to a tape.
- Calls held for a person, device calls and MCP tool calls are async spans (PLAT-16). A call's arguments are
  never logged.
- Missing: `sw_worker` and `sw_serve` have no process of their own yet; each sets up its log with its `main`
  (DEC-1, AI-6).
