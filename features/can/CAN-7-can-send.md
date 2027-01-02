---
id: CAN-7
title: Send CAN frames
status: wip
summary: A frame is sent once or again and again, from the panel, a script or an agent.
code:
  - crates/contracts/sw_session_api/src/can.rs
  - crates/commands/sw_commands/src/can_calls.rs
  - crates/commands/sw_commands/src/session/can_acts.rs
  - crates/domain/sw_recording/src/can_frames.rs
  - crates/domain/sw_recording/src/can_timers.rs
  - crates/ui/sw_can_ui/src/saved.rs
  - crates/ui/sw_can_ui/src/sections.rs
  - crates/ui/sw_can_ui/src/timers.rs
  - crates/domain/sw_can/src/port.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/can.rs
  - crates/tests/sw_commands_tests/tests/it/can_timers.rs
  - crates/ui/sw_can_ui/tests/it
related: [CAN-5]
agents:
  area: can
  can: Send a frame on a bus once or on a timer, which may ask the person first.
  reach: [session.can.send, session.can.send_every, session.can.sending, session.can.stop_sending]
  words: [transmit, write, periodic, cyclic]
---

- `session.can.send` sends one frame. It acts on a real bus, so an agent asks as it does for an I2C or UART write.
- A frame that no bus carries is refused with the reason; nothing is padded.
- Sending never changes the bit rate, the mode or the filters of the bus.
- `session.can.send_every` sends a frame at once and then every 1 ms to 1 h, at most 32 on a bus. It ends with its caller,
  project or device, or when its caller is stopped, and never starts again by itself.
- Times that pass while the queue is full count as missed.
- A frame sent once leaves an act on the Who track, with its bus and outcome. One on a timer leaves an act as it starts and
  one as it ends, none for each frame.
- The panel lists the timers of its bus, whoever started them. Those it started end with it, and it asks before it closes.
- Timers, saved frames and signals lie under folds whose heads count them, so the frames keep the room. The timers are open
  while one runs; what the person opens or folds is kept with the layout.
- Saved frames lie in `files/can/ROLE/BUS.toml`; a write puts the change into the file as it is then.
