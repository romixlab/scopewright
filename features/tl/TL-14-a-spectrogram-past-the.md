---
id: TL-14
title: A spectrogram past the session's memory loses its first steps
status: done
summary: A session's store in memory dropped its oldest pieces past 256 MiB, so a long spectrogram lost its first steps.
related: [PLAT-39]
agents:
  inside: a bug fixed; PLAT-39 tells what happens when memory is full
---

The spectrogram of a sound of 45 s at 192 kHz read from step 253, so its lane was blank for its first 1.4 s.

A session's store refuses data at `session.memory_max` now instead of dropping any, and can move to disk, unless the
person set `session.memory_full` to drop the oldest (PLAT-39; `Captures::kept` in `sw_capture/src/lib.rs`).
