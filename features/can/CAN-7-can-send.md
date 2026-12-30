---
id: CAN-7
title: Send CAN frames
status: wip
summary: A frame is sent once or again and again, from the panel, a script or an agent.
code:
  - crates/contracts/sw_session_api/src/can.rs
  - crates/domain/sw_recording/src/can_frames.rs
  - crates/domain/sw_can/src/port.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/can.rs
related: [CAN-5]
---

- `session.can.send` sends one frame. It acts on a real bus, so an agent asks as it does for an I2C or UART write.
- A frame that no bus carries is refused with the reason; nothing is padded.
- Sending never changes the bit rate, the mode or the filters of the bus.
- Missing: frames on a timer. `session.can.send_every` says so. Such a frame will stop with its caller, the project or
  the device, and opening a project will send nothing.
