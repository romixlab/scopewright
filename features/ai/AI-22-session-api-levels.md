---
id: AI-22
title: Session API levels
status: done
summary: The `session` area holds the process's sessions and one level per concern of the caller's session, each name without its area's prefix.
code:
  - crates/commands/sw_commands/src/session
  - crates/faces/sw_mcp/src/catalogue.rs
tests:
  - crates/faces/sw_mcp/tests/it/catalogue.rs
  - crates/tests/sw_commands_tests/tests/it
agents:
  inside: how the commands of a session are named and grouped
---

Code: `sw_session_api`, `sw_exports_api` (`session.exports`), `sw_commands/src/session/`.

- Done: `session.jobs` (`list`, `one`, `cancel`), `session.history` (`undo`, `redo`, `revert`, `changes`).
- Done: `session.project` (`save`, `save_as`, `suggest_path`, `spill`, `close`, `discard_and_close`, `storage`):
  the RAM state left `SessionInfo` for `storage`.
- Done: `session.tapes` (`list`, `rename`, `open_sound`, `open_file`, `open_file_onto`, `file_time`,
  `remove_file_run`, `extract`, `remove`, `on_no_tape`, `adopt`).
- Done: `session.sources` (`list`, `lay_out`, `attach_decoder`, `detach_decoder`).
- Done: `session.threads` (`list`, `user_items`, `comment`, `reply`, `resolve`, `edit`, `add_targets`,
  `remove_target`, `edit_items`, `delete_items`, `set_marker_kind`).
- Done: `session.analyses` (`start`, `list`, `drop`, `keep`, `offers`, `presets`): a spectrogram, bursts and a
  rate are kinds of one `start`, and `capture.analyses` moved to `offers`. A job of every kind is
  `session.analyses.start`, and a preset names its kind.
- Done: the MCP `list` names each area and level with its summary before its commands
  (`sw_mcp/src/catalogue.rs`). Tests: `sw_mcp/tests/it/catalogue.rs`, each level's in `sw_commands_tests/tests/it`.
