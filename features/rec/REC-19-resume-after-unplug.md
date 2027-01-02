---
id: REC-19
title: Recording goes on after an unplug
status: done
summary: An input unplugged while it records goes on by itself on the same tracks when it comes back, with the missing time marked.
code:
  - crates/domain/sw_recording/src/sound_take/resume.rs
  - crates/domain/sw_recording/src/sound_take/onto.rs
  - crates/domain/sw_recording/src/record/reopen.rs
  - crates/domain/sw_recording/src/hub/held.rs
  - crates/ui/sw_record_ui/src/offer.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/resume.rs
  - crates/tests/sw_commands_tests/tests/it/readings.rs
  - crates/ui/sw_record_ui/tests/it/states.rs
related: [REC-6, TL-4, DEV-19]
agents:
  area: record
  can: Choose whether a recording goes on by itself when an unplugged device comes back, and try again one that did not.
  reach: [session.inputs.when_back, session.inputs.record_on]
  words: [reconnect, unplug, gap]
---

- Only the same device on the same port goes on, and only if it recorded when it went.
- Another port is a new input, with the offer to use it as the missing one.
- A sound card used as the missing one goes on with its tracks if it is of the same model and serial number and the
  missing one is gone. With another rate, other channels or bits it gets new tracks, and the panel says so.
- Waiting ends with Stop waiting, with a stop of everything, or as the project closes.
- The time away counts as one gap of the recording, with what was lost in it.
- The panel offers Stop waiting. Choosing beforehand to wait for a click is a command alone: `session.inputs.when_back`.
