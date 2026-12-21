---
id: TL-229
title: A reopened recording has no lane
status: bug
summary: The timeline gives a lane to the tracks of a put and of a run being written.
code:
  - crates/domain/sw_capture/src/shown.rs
---

A recording or bench run closes without a put (`sw_capture::Capture::close`), so a project saved with one and opened
again draws no lane for it, while an opened sound file's run keeps its put (`sw_capture/src/shown.rs`). The timeline is
not empty: `holds_none` counts the closed run. Fixed by putting a closed run on show.
