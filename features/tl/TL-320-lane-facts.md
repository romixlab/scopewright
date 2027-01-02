---
id: TL-320
title: Lane heads say what the lane holds
status: done
summary: Each lane's head says in a few words what the lane holds or how it was made, and explains it on hover.
code:
  - crates/ui/sw_timeline_ui/src/facts.rs
  - crates/ui/sw_timeline_ui/src/facts
  - crates/foundation/sw_describe/src/lib.rs
  - crates/domain/sw_jobs/src/heads.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/lane_heads.rs
  - crates/product/scopewright/tests/it/dbc.rs
  - crates/ui/sw_timeline_ui/tests/it/uart.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
  - crates/domain/sw_describers/src/lib.rs
agents:
  inside: what the head of a lane says
---

- Done: a lane of a type the app describes says it in words (`Describe::holds`): "UART bytes", "I2C transactions",
  "CAN frames · 500 kbit/s", "commands to hardware", "recording events".
- Done: an imported sound says its file's rate, sample format and channels; a result lane its settings (TL-249); the
  demo's lanes how they were made.
- Done: any other lane of numbers says its unit, then its rate and channels, and its source where it has no unit. Items of
  a type the app does not know are "events" of their source. The kind's icon is the timeline's (eventfull TL-312, TL-319).
- Done: a lane of a number in the items of a track, whose name is only `value`, says whose: "Engine.Speed · rpm".
- Done: no line names a type of the code. The card over the line says how the items are stored.
- Done: lanes of one name that hold the same begin with what tells them apart: the decoder's output, the device, the bus,
  the file or the track they were made from.
- Done: a timeline made anew by a loaded layout says the same from its first frame.
- Limit: a lane at its least height, 32 points, has no second line on its head: what tells it apart shows in the card of
  its name alone. So do lanes too many to grow into the window.
