---
id: REC-7
title: Panel without an input
status: done
summary: With no input the panel says what to plug in, what works on this system, or which privacy setting is in the way.
code:
  - crates/ui/sw_record_ui/src/empty.rs
tests:
  - crates/ui/sw_record_ui/tests/it/states.rs
  - crates/domain/sw_devices/tests/it/listen.rs
related: [REC-6, DEV-22]
agents:
  inside: what the Record panel says without an input
---

- An input that is plugged in appears by itself.
- A privacy setting that blocks inputs is named, with a button that opens the system's setting.
- On macOS and in a browser the panel says which inputs work there.
