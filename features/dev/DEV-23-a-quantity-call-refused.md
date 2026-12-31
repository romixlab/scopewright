---
id: DEV-23
title: A quantity call refused by the B135B
status: done
summary: "`can[0].set_termination(On(120 Ω))` failed with ArgsDesFailed."
tests:
  - crates/tests/sw_commands_tests/tests/it/tree/termination.rs
  - crates/tests/sw_fake_device/src/can.rs
agents:
  inside: a fault that is fixed
---

The form wrote the whole number as an `i32`, which the firmware was built without, while its bundle lists it
(P2401#21dec-1117). wire_weaver INT-30 writes it in the narrowest type, `u8` first; SRV-105 says what a device's error
means. Test: `sw_commands_tests/tests/it/tree/termination.rs` against the fake CAN bus (`sw_fake_device/src/can.rs`).
