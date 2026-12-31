---
id: PLAT-65
title: Audio input panel tests flake under load
status: done
summary: Two toast tests of the audio input panel failed under load, since they counted frames while the session and fake card ran.
tests:
  - crates/ui/sw_audio_in_ui/tests/it/toasts.rs
agents:
  inside: a fault of tests
---

`toasts::a_toast_closes_on_its_cross_and_a_stop_asked_raises_none` of `sw_audio_in_ui` failed once in the full nextest
("audio0: device gone: not within 10000 frames"), and on 2 loaded cores `a_gap_and_a_device_gone_raise_a_toast_each`
failed 2 runs in 10. The tests counted frames while the session's work and the fake card's thread ran beside them. A
gap's toast goes after 12 s of egui time, so a slow device gone came after it had left.

- Done: the panel's sessions run on `SettledTasks`, and `sw_ui_testkit::settled_with` settles the calls and the
  session's work at the end of each frame. A wait on the fake card's own thread (a take's stop, a window's levels)
  reads the card until it holds, within the wall-clock `CARD_WAIT_MAX`; frames count only after it.
  Code: `crates/ui/sw_audio_in_ui/tests/it/main.rs` (`Bench::until_card`, `Bench::until_stopped`).
