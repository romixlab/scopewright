---
id: TL-234
title: A removed spectrogram keeps its RAM
status: bug
summary: Remove or a change of settings hides the spectrogram's run, but a session in RAM keeps its bytes, and they count toward `session.spill_bytes`.
code:
  - crates/domain/sw_capture/src/shown.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/derived.rs
related: [TL-230]
agents:
  inside: a bug in how memory is freed
---

On a 45 s sound file a spectrogram replaced once holds 410 MB.

- Done: a result not saved with the project (TL-230), the spectrogram's default, is discarded on Remove and its
  RAM goes (`sw_capture/src/shown.rs`, `drop_run`). Test: `sw_commands_tests/tests/it/derived.rs`.
- Missing: a result saved with the project (`analysis.<kind>.save = "always"`) keeps its RAM, because an eventfull
  memory store cannot drop a run.
