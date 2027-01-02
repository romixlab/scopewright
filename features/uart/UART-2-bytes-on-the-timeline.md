---
id: UART-2
title: Bytes on the timeline
status: done
summary: Received UART bytes are drawn on the timeline, split into chunks by time.
code:
  - crates/domain/sw_uart/src/chunks.rs
  - crates/domain/sw_uart/src/describe.rs
  - crates/domain/sw_recording/src/lines.rs
agents:
  area: buses
  can: Record what a UART receives as chunks with their text, times and line errors.
  reach: [capture.record, capture.items]
  words: [serial log, framing error, parity]
---

- Done: a recorded `uart[i].rx` is a spans track; each chunk spans its first byte to its last, labelled by its text
  and coloured by its line errors (`sw_uart/src/chunks.rs`, `sw_uart/src/describe.rs`).
- Done: a chunk whose text does not fit its span shows the start of it, as much as fits; its length alone comes last.
- Done: the end is the chunk's measured `end`; without one the bytes are a character apart on the line the
  session's last `configure` set, else on the 115 200 8N1 default (`sw_recording/src/lines.rs`).
- Done: such an end is flagged `END_ESTIMATED`; the tooltip and the inspector's `end_estimated` field say so.
