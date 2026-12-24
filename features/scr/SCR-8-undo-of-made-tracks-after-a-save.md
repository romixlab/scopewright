---
id: SCR-8
title: Undo of made tracks after a save
status: planned
summary: Tracks that a script or an agent made can be undone after the project was saved.
related: [SCR-1, TL-7]
---

A tape is one item of the project with all its runs. Making tracks puts that item as the actor's entry. The end of a run
changes it, so the next save puts it again, and an undo after it is refused with `NothingToUndo`. Nothing is lost.

A save under another name also ends the undo of each entry before it: eventfull undoes nothing before a cut of the
project's piece. That needs a change there first.

- Each made run gets a small item of its own (tape and run), put by the actor's entry and never touched by a save.
- Taking that entry back removes the run.
