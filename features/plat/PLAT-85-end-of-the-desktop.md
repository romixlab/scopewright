---
id: PLAT-85
title: An ended desktop is no crash
status: wip
summary: When the display server goes away, the app closes its projects and the next start says so, without a crash note.
code:
  - crates/product/scopewright/src/display.rs
  - crates/product/sw_launch/src/lib.rs
---

A logout, or a display server that ends or crashes, ends the event loop of the app with a failure. That is no crash of the app.

- Done: after a failure or a panic the app looks at the socket of the display server, Wayland's or X11's. Where it is gone, answers
  nobody or is another one, the desktop ended. A failure with the server still there is told as a crash, as before.
- Done: the open projects are closed as at a stop by the system. The app exits with `sw_launch::DESKTOP_ENDED`, for which the
  launcher writes no crash note, and the next start says in the bottom bar that the desktop ended the connection.
  Tests: in `scopewright/src/display.rs` and `sw_launch/src/lib.rs`.
- Left: on Wayland the windows' threads belong to vhrd_egui. Once the event loop failed it neither saves their state, so what changed
  since the last autosave is lost, nor keeps them from drawing, so one may still panic on its thread while the app ends.
