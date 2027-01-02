---
id: PLAT-32
title: Comparison of projects
status: done
summary: Several projects lie on one timeline, lined up, each in lanes of its own, while layers inside one project still merge.
code:
  - crates/commands/sw_commands/src/compare.rs
  - crates/domain/sw_session/src/compare.rs
  - crates/domain/sw_compare/src/lib.rs
  - crates/contracts/sw_session_api/src/compare.rs
  - crates/ui/sw_timeline_ui/src/compared.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/compare.rs
  - crates/product/scopewright/tests/it/tabs.rs
  - crates/product/scopewright/tests/it/opens_on_span.rs
agents:
  area: project
  can: Compare several projects on one timeline, lined up by time of day, start, a marker or matching events.
  reach: [session.compare, session.compared, session.align]
  lacks: A comparison loses a project that is saved under another name later.
  words: [overlay, align, side by side]
---

`session.compare` makes `<a>-vs-<b>.compare.wwt` in the projects folder: an eventfull project with no runs that attaches
the compared projects (CORE-168), holds their alignment as map segments and the view's layout as its item
(`eventfull_view::Layout`, each project kept apart). A session in RAM spills first; its bar says why
(`Storage::compared`). It opens in a session of its own with a tab, and each compared session keeps a tab; opening the
file opens its projects or finds their sessions. Alignment: wall time, start, a marker in each, or a MapFit over two
tracks' events; `session.align` writes only the segments that move, undone as any entry. A marker, comment or analysis
on one project's tracks goes to that project's session as an unsaved change; a ruler marker and a comment on two
projects stay in the comparison. A follower takes what the compared sessions add. The timeline draws the comparison's
layout and keeps a change of it with `session.set_layout`; its tab is named `<a>-vs-<b>` and tagged `compare`. Layers
inside one project still merge (TRK-21). Code: `sw_commands/src/compare.rs`, `sw_session/src/compare.rs`,
`sw_compare/src/lib.rs`, `sw_session_api/src/compare.rs`, `sw_timeline_ui/src/compared.rs`. It
opens on the span of the compared projects' recordings (`Tapes::attached_span`). Tests:
`sw_commands_tests/tests/it/compare.rs`, `scopewright/tests/it/tabs.rs`, `scopewright/tests/it/opens_on_span.rs`.

An item that came late to a track of a compared project is found by the run that holds it, for markers and for events that
align.
