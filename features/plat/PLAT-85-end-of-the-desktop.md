---
id: PLAT-85
title: An ended desktop is no crash
status: wip
summary: When the display server goes away, the app closes its projects; the next start says so and offers to open them, without a crash note.
code:
  - crates/product/scopewright/src/display.rs
  - crates/product/sw_launch/src/lib.rs
  - crates/ui/sw_session_ui/src/recover/last_run.rs
tests:
  - crates/product/scopewright/tests/it/last_run.rs
agents:
  inside: what the app does when the desktop ends
---

A logout, or a display server that ends or crashes, ends the event loop of the app with a failure. That is no crash of the app.

- Done: after a failure or a panic the app looks at the socket of the display server, Wayland's or X11's. Where it is gone, answers
  nobody or is another one, the desktop ended. A failure with the server still there is told as a crash, as before.
- Done: the open projects are closed as at a stop by the system. The app exits with `sw_launch::DESKTOP_ENDED`, for which the
  launcher writes no crash note, and the next start says in the bottom bar that the desktop ended the connection.
  Tests: in `scopewright/src/display.rs` and `sw_launch/src/lib.rs`.
- Done: what the next start says stays in an item of the bottom bar until the person read it, also after a project named on the
  command line opened. A click tells what happened and lists the projects that were open, untitled ones too, each with Open; Got it
  takes the item away. The note `desktop-ended` in the app's data holds their paths. Tests: in `scopewright/src/display.rs`,
  `scopewright/tests/it/last_run.rs`.
- Left: on Wayland the windows' threads belong to vhrd_egui. Once the event loop failed it neither saves their state, so what changed
  since the last autosave is lost, nor keeps them from drawing, so one may still panic on its thread while the app ends.
