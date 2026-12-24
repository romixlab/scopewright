---
id: TL-362
title: Live light goes out at Stop
status: done
summary: A lane's light says "being recorded" after Stop until the project is saved; it goes out once the recording ends.
related: [TL-1]
code:
  - crates/domain/sw_session/src/record.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/live_light.rs
---

A run's writer stays open after Stop, until the project is saved or closed. The timeline took an open run for a track
being recorded. Stop puts each track over the span it was recorded, so the light now goes by that span
(eventfull TL-370): a lane says "live: being recorded" only while its span is open.

- A stream stopped alone loses its light; the others keep theirs.
- A sound card's take ends when the card goes away. Its light goes out, and the take that goes on after it lights again.
- A stream of a device that is away keeps its light until a Stop: its recording goes on by itself once it is back. The
  Inputs panel says it waits.
