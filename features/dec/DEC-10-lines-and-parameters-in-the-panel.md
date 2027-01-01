---
id: DEC-10
title: Lines and parameters in the decoder panel
status: testing
summary: A decoder of logic lines gets its channels and its parameters in the panel, before it is attached.
code:
  - crates/ui/sw_decode_ui/src/lanes.rs
  - crates/ui/sw_decode_ui/src/lines.rs
  - crates/ui/sw_decode_ui/src/params.rs
  - crates/ui/sw_decode_ui/src/view.rs
tests:
  - crates/ui/sw_decode_ui/tests/it/lines.rs
related: [DEC-1, DEC-8]
agents:
  inside: the form for the lines and parameters of a decoder in its panel
---

- Each line of the decoder takes a channel of a digital lane, by its name; one without a name goes by its number. A line that
  may be missing can stay empty.
- A channel named as a line is chosen for it at first and stands first in the list.
- The parameters of a decoder show as a form made from their type, with their first values.
- A value the decoder does not take is told at its field, before the decoder is attached.
- What the session refuses shows at the line or field it names.
- A capture that the recording got late names the channels as any other.
