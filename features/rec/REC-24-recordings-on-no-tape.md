---
id: REC-24
title: Recordings on no tape
status: done
summary: A recording left on no tape by a crash or full disk shows in the Record panel, with a button that gives it one.
code:
  - crates/contracts/sw_session_api/src/stray.rs
  - crates/domain/sw_recording/src/stray.rs
  - crates/domain/sw_session/src/stray.rs
  - crates/ui/sw_record_ui/src/strays.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/strays.rs
  - crates/ui/sw_record_ui/tests/it/strays.rs
related: [REC-1, DEV-19, PLAT-8, PLAT-20]
agents:
  area: record
  can: Find a recording that a crash left on no tape, and give it one.
  reach: [session.tapes.on_no_tape, session.tapes.adopt]
  words: [crash, lost, recover]
---

- A project saves its tapes with each save. When the app is killed after that, the file holds what was recorded since, but no tape lists it. A full disk can refuse the tape of a sound card's take too.
- The Record panel ends with one line, "3 recordings on no tape". It unfolds to a row for each, with its source, when it was recorded, its length and the button "Put on a tape".
- The new tape is named after the source: the sound card, the camera, or the roles of the devices. The recording stands where it was recorded. A sound card's take without a known time starts now and can be moved.
- A recording that is left there stays in the project, and the line shows it at each opening.
- Commands: `session.tapes.on_no_tape` lists at most 64, the earliest first. `session.tapes.adopt` puts one on a tape.
- Not listed are runs that are on no tape by design: the results of analyses, decoders and scripts, tables, and what was removed or discarded. A recording names a device, a sound card or a camera and was computed from no other run.
