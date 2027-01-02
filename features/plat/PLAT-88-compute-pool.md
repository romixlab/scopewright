---
id: PLAT-88
title: One compute pool
status: done
summary: Analyses, filters, charts and decoders share one pool of threads at low priority, in turns; analysis.threads says how many.
code:
  - crates/foundation/sw_compute/src
  - crates/domain/sw_session_host/src/tasks.rs
  - crates/foundation/sw_settings/src/analysis.rs
tests:
  - crates/foundation/sw_compute/tests/it
  - crates/tests/sw_commands_tests/tests/it/derived.rs
agents:
  inside: how the app shares the cores between its own jobs; the person sets the number of threads
---

- Done: one pool for the process, with as many threads as the machine runs at once. `analysis.threads` sets a count instead, for
  example `{ count = 4 }`; a change takes effect at once, and a project may not set it.
- Done: jobs take turns. A long job lets the others go between two pieces, one that waits takes no thread, and a stopped one
  leaves its share to the next in line. A spectrogram and a read of samples also use the threads nobody else wants.
- Done: a recording is never slowed. Its writer, device I/O and the window are not on the pool and wait for nothing on it, and the
  pool's threads have a lower priority: nice 10 on Linux, `NSThread`'s on macOS. Windows has no such call in safe code, so
  the pool runs at normal priority there.
- On the pool: the analyses, operators and analysis scripts; spectrograms; the charts and the Spectrum view; imports; the steps of
  decoders; the filters of lanes, which wait on threads of their own.
- Not on the pool, for they mostly wait for a program, a device or the disk: programs run on a track, the looks of scripts, the
  worker process of a decoder, captures, saves and exports.
- On the web there are no threads: the same work runs on the page's thread, which draws between two pieces of a job.
