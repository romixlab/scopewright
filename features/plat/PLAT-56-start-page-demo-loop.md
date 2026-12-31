---
id: PLAT-56
title: Start-page demo loop
status: done
summary: While the session has no track, the Timeline page plays a loop of scenes.
code:
  - crates/domain/sw_demo
  - crates/ui/sw_timeline_ui/src/demo.rs
  - crates/ui/sw_timeline_ui/src/start_page.rs
  - crates/ui/sw_timeline_ui/src/hints.rs
  - crates/product/scopewright/src/window.rs
tests:
  - crates/domain/sw_demo/tests/it/main.rs
  - crates/ui/sw_timeline_ui/tests/it/demo.rs
  - crates/product/scopewright/tests/it/demo_loop.rs
agents:
  inside: the pictures that play on the empty timeline
---

Their signals draw the word SCOPEWRIGHT, from an in-memory store of their own; the start card stays whole below the
lanes. Any click, key, scroll or drop pauses it where it is; the transport's Play goes on from there, and it pauses
while the window is minimized. The transport's Stop puts it back to its start, held there until Play, so Stop then Play
replays it. A track or a recording ends it. While it records, the newest time stands at 80% of the view, under the
playhead. The setting `start.page` = `plain` turns it off, `own` plays the person's script instead (SCR-13), as does `start.demo_loop` = false of older
versions; while it plays, the app starts on the Timeline page, whichever
page was left. Scene 1: 8 bit lanes record the word live in a pixel font, then the view fits it. Where the view holds a
finished word it draws back slowly, so the picture never stands still (`sw_demo/src/creep.rs`). The next scene and the
CAN heat map are made on a thread ahead of their time (`sw_demo/src/ahead.rs`); a release test holds each frame of the
loop under 50 ms. After the last scene, 3
s of the plain start page follow (`crates/domain/sw_demo`, `crates/ui/sw_timeline_ui/src/demo.rs`; tests in
`sw_timeline_ui/tests/it/demo.rs`). While it plays, the project's tab, the window's title and the timeline's head say
Demo, and the start card says *Demo playing*; the session keeps its own name. New project or the project's Close ends it
for the rest of the run and leaves one empty untitled project. The setting stays, so the next start plays it again
(`end_demo`, `ProjectTabs::set_stand_in`, `scopewright/src/window.rs`; tests in `scopewright/tests/it/demo_loop.rs`).

With the setting `start.script_tour` on, a script plays the same scenes in place of this loop (SCR-13). The loop stays the default,
and the web build plays it whatever the setting says.

A session has one loop and one start card, however many timelines show it (`sw_timeline_ui/src/start_page.rs`). The
active timeline has them, else the first shown, and keeps them while it shows; closed or hidden, it hands them to the
next one where they stood. The others keep empty lanes and one line that says the session's tracks will show there. The
start card stays inside the lanes: with little height it drops its text, then sets its buttons in one row, then keeps
its title alone (`sw_timeline_ui/src/hints.rs`).
