---
id: REC-26
title: How far live data is behind
status: done
summary: An input's row says how far what is drawn is behind its device, with the parts on hover, and records it as a track.
code:
  - crates/domain/sw_capture/src/delay.rs
  - crates/domain/sw_capture/src/record/noted.rs
  - crates/domain/sw_recording/src/delay_tracks.rs
  - crates/domain/sw_commands/src/session/delays.rs
  - crates/contracts/sw_session_api/src/delays.rs
  - crates/ui/sw_record_ui/src/delay.rs
tests:
  - crates/domain/sw_capture/src/delay/tests.rs
  - crates/domain/sw_live/tests/it/delays.rs
  - crates/tests/sw_commands_tests/tests/it/delays.rs
  - crates/ui/sw_record_ui/tests/it/delays.rs
related: [DEV-6, REC-6, REC-25, TL-4]
agents:
  area: record
  can: Tell how far what is drawn of a source is behind its device.
  reach: [session.sources.delays]
  words: [latency, delay, lag]
---

The row of an input says "12 ms behind" while it records or an open panel shows it live. The tooltip has the median and the
95 % of each part over the last 10 s:

- Device to PC: from the device's own time, mapped onto the session's clock, to the arrival in the app. It includes the
  wait in the app's queue. The error of the map stands beside it. It is "not known" where the device gives no time or its
  clock is not read yet, and for live values, whose map takes the shortest way as none.
- PC to store: from the arrival until the store has it.
- Store to frame: until the first frame that drew it, in the timeline or in a small lane of a panel. A lane that is hidden
  or shows another time draws nothing. How long the screen takes to show the frame is not in it.

With a part not known the number says "at least". The sum counts the parts that are known.

- The number grows steadily when each fifth of the last 10 s is slower than the one before, by 20 ms or more in all. The row
  then warns that the PC does not keep up.
- The newest item of a batch is a sample, at most one each 20 ms for a source. Nothing is logged per item, and what a
  device sends after a gap from its own memory does not count.
- `session.sources.delays` tells the same numbers.
- The delay is a source of its own while its input records, `<input> (how far behind)`. Recorded, by the button in the row
  or by `capture.record`, it has a value about every 100 ms while new samples come, and stays with the recording. It ends
  with its input. Recording every input leaves it out.
- The takes of a sound card go to their track past the recorder and have no delay.
