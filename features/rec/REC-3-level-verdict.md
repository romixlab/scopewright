---
id: REC-3
title: Verdict on the level
status: done
summary: A line under the level says whether it is fine, too loud or too quiet, and what to do about it.
code:
  - crates/ui/sw_record_ui/src/verdict.rs
tests:
  - crates/ui/sw_record_ui/tests/it/meter.rs
  - crates/ui/sw_record_ui/tests/it/states.rs
related: [REC-2, REC-10]
agents:
  inside: a line of the Record panel for a person
---

- The words are: Too loud, Nearly too loud, Very quiet, Quiet, Level is fine.
- The zone is −24 to −6 dB, judged by the highest peak of the last 30 s, so the verdict does not flicker. All three are settings.
- Clipped samples show as "Too loud, 37 samples clipped" with Clear, which clears this view and never the recording's counters.
- The advice names the control that sets the level: the slider where the driver's gain is the only one, else the knob on the device with the gain at 0 dB.
- A value of another unit at the end of its range says so in place of "clipped".
- The line keeps its height when it is empty.
