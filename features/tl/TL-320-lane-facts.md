---
id: TL-320
title: Lane heads say what the lane holds
status: done
summary: Each lane's head says in a few words what the lane holds or how it was made, and explains it on hover.
code:
  - crates/ui/sw_timeline_ui/src/facts.rs
  - crates/foundation/sw_describe/src/lib.rs
  - crates/domain/sw_jobs/src/heads.rs
tests:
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
- Done: any other lane, such as a plug's current or port, keeps the timeline's own line: its rate and channels, or its
  type. The kind's icon is the timeline's (eventfull TL-312, TL-319).
