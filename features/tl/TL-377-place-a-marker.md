---
id: TL-377
title: Place and change a marker by hand
status: wip
summary: A person places a marker from a menu or by a key, names it in place, and renames, re-kinds or removes any marker.
code:
  - crates/contracts/sw_session_api/src/threads.rs
  - crates/domain/sw_session/src/items/mod.rs
tests:
  - crates/domain/sw_session/src/items/tests.rs
  - crates/tests/sw_commands_tests/tests/it/edits.rs
related: [TL-366, AI-5]
---

- `session.threads.set_marker_kind` changes a marker's kind and keeps its name, place and author. A comment is refused.
