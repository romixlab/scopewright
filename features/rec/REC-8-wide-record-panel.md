---
id: REC-8
title: Wide Record panel
status: done
summary: From 720 points of width the panel shows the list beside a large meter of the input selected in it.
code:
  - crates/ui/sw_record_ui/src/wide.rs
tests:
  - crates/ui/sw_record_ui/tests/it/wide.rs
related: [REC-1, REC-2]
agents:
  inside: the layout of the Record panel
---

- The same widgets draw the narrow and the wide panel.
- The selection stays when the panel gets narrow and wide again.
- An input that goes away hands the selection to the next one.
