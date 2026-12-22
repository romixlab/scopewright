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
  - crates/ui/sw_timeline_ui/tests/it/demo.rs
  - crates/product/scopewright/tests/it/demo_loop.rs
---

Their signals draw the word SCOPEWRIGHT, from an in-memory store of their own; the start card stays whole below the
lanes. Any click, key, scroll or drop pauses it where it is; the transport's Play goes on from there, and it pauses
while the window is minimized. The transport's Stop puts it back to its start, held there until Play, so Stop then Play
replays it. A track or a recording ends it. While it records, the newest time stands at 80% of the view, under the
playhead. The setting `start.demo_loop` turns it off; while it is on, the app starts on the Timeline page, whichever
page was left. Scene 1: 8 bit lanes record the word live in a pixel font, then the view fits it. After the last scene, 3
s of the plain start page follow (`crates/domain/sw_demo`, `crates/ui/sw_timeline_ui/src/demo.rs`; tests in
`sw_timeline_ui/tests/it/demo.rs`). While it plays, the project's tab, the window's title and the timeline's head say
Demo, and the start card says *Demo playing*; the session keeps its own name. New project or the project's Close ends it
for the rest of the run and leaves one empty untitled project. The setting stays, so the next start plays it again
(`end_demo`, `ProjectTabs::set_stand_in`, `scopewright/src/window.rs`; tests in `scopewright/tests/it/demo_loop.rs`).

A session has one loop and one start card, however many timelines show it (`sw_timeline_ui/src/start_page.rs`). The
active timeline has them, else the first shown, and keeps them while it shows; closed or hidden, it hands them to the
next one where they stood. The others keep empty lanes and one line that says the session's tracks will show there. The
start card stays inside the lanes: with little height it drops its text, then sets its buttons in one row, then keeps
its title alone (`sw_timeline_ui/src/hints.rs`).
