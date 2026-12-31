---
id: REC-6
title: Trouble comes up by itself
status: done
summary: An input shows a line for each trouble with what was lost and the button that helps, and nothing while all is well.
code:
  - crates/ui/sw_record_ui/src/trouble.rs
  - crates/ui/sw_audio_in_ui/src/toasts.rs
  - crates/product/scopewright/src/inputs.rs
tests:
  - crates/ui/sw_record_ui/tests/it/states.rs
  - crates/ui/sw_audio_in_ui/tests/it/toasts.rs
  - crates/product/scopewright/tests/it/ways_in.rs
related: [REC-1, REC-12, REC-19, REC-26]
agents:
  inside: lines of the Record panel for a person
---

- While a recording runs without loss the row says "no gaps".
- A gap, a stall or an overrun has a line with its time, its loss and Show, which goes to it on the timeline.
- An input that falls behind more and more says that the PC does not keep up (REC-26).
- An input held by another program names the program. Record takes it over where the program lets go.
- An unplugged input that recorded says it waits, with Stop waiting.
- Toasts of a gap or a lost device open the panel at that input.
- Each state of the accepted States page has a picture test.
