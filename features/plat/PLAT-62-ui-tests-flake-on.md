---
id: PLAT-62
title: UI tests flake on a slow runner
status: done
summary: "`keep::save_in_the_ask_saves_to_the_suggested_path_then_closes` (CI 50594504814) and `spectrogram::the_bands_save_keeps_an_unsaved_spectrogram_with_the_project` of `sw_timeline_ui` (CI 50693858136) failed under load."
tests:
  - crates/product/scopewright/tests/it/settled.rs
related: [PLAT-53]
agents:
  inside: a fault of tests
---

Since PLAT-53 a save, a spill, a file's read, an analysis and the disk work run on threads, while the tests counted
frames that step at once.

- Done: `sw_commands::SettledTasks` (feature `test-support`) counts the session's work that ends by itself;
  `sw_ui_testkit::Calls::settle_with` waits for it and settles the calls it answered at the end of each frame. The
  product's `Settled` harness and `sw_timeline_ui`'s harness run their sessions on it (`tests/it/settled.rs`,
  `tests/it/session.rs`).
