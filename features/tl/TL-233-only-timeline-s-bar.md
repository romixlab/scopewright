---
id: TL-233
title: Only timeline's bar in the app bar
status: done
summary: With one timeline shown, its transport, readout, selection tools and view width sit in the app's bottom bar, and its own bar hides.
code:
  - crates/ui/sw_timeline_ui/src/app_bar.rs
  - crates/product/scopewright/src/window.rs
tests:
  - crates/product/scopewright/tests/it/timeline_bar.rs
related: [TL-237]
---

While a window shows one timeline, its transport and cursor readout sit at the left of the app's bottom bar and its
selection tools and view width at the right; its own bar is hidden and the lanes take its room. A timeline in a tab
behind another is not shown. With two or more shown, each keeps its own.

- Done: eventfull's bar parts (its TL-233, transport its TL-237) in three slots of vhrd_egui's bottom bar (its
  CHR-44): `Timeline transport`, `Timeline readout` and `Timeline tools` (`sw_timeline_ui/src/app_bar.rs`,
  `scopewright/src/window.rs`). A click there goes to the timeline. Tests: `scopewright/tests/it/timeline_bar.rs`.
