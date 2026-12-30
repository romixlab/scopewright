---
id: CAN-8
title: CAN logs read back
status: wip
summary: Logs of other programs come in as frame tracks, a bus each. The formats are candump, Vector ASC and pcapng.
code:
  - crates/domain/sw_can/src/log.rs
tests:
  - crates/domain/sw_can/tests/it
related: [CAN-2, CAN-3]
---

- The lines of `candump -l` are read into frames; a line with a mistake costs that line alone.
- Missing: a file opened into tracks, the lines of ASC (such a log is known by its head only), and pcapng.
