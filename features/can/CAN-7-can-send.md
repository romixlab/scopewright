---
id: CAN-7
title: Send CAN frames
status: wip
summary: A frame is sent once or again and again, from the panel, a script or an agent.
code:
  - crates/contracts/sw_session_api/src/can.rs
  - crates/domain/sw_recording/src/can_frames.rs
  - crates/domain/sw_recording/src/can_timers.rs
  - crates/domain/sw_can/src/port.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/can.rs
  - crates/tests/sw_commands_tests/tests/it/can_timers.rs
related: [CAN-5]
---

- `session.can.send` sends one frame. It acts on a real bus, so an agent asks as it does for an I2C or UART write.
- A frame that no bus carries is refused with the reason; nothing is padded.
- Sending never changes the bit rate, the mode or the filters of the bus.
- `session.can.send_every` sends a frame at once and then every 1 ms to 1 h, at most 32 on a bus. It ends with its caller,
  project or device, or when its caller is stopped, and never starts again by itself.
- Times that pass while the queue is full count as missed.
- Missing: frames on a timer in the panel.
