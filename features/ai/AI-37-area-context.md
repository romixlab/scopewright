---
id: AI-37
title: What an area holds
status: done
summary: "Each tile and table tells what an area drawn over it holds: title, kind, source, fields, rows and columns."
code:
  - crates/product/scopewright/src/context.rs
  - crates/ui/sw_timeline_ui/src/table_context.rs
tests:
  - crates/product/scopewright/src/context/tests.rs
---

- A widget tells it while it draws, and is asked only when the person drew (vhrd_egui PIC-4).
- It says whether it holds the app's own controls, recorded data or a terminal. One that says nothing counts as a
  terminal, so a report blanks it.
- The window's own bars and tab strips tell nothing yet, so a report blanks them.
