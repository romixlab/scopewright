---
id: TL-11
title: Comment threads
status: done
summary: Comments are threads on any number of targets, with replies, resolve and reopen, shown in the commentary lane under the ruler.
code:
  - crates/domain/sw_session/src/items/posts.rs
  - crates/domain/sw_session/src/items/thread_tests.rs
  - crates/ui/sw_timeline_ui/src/comments.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/threads.rs
  - crates/ui/sw_timeline_ui/tests/it/comments.rs
agents:
  area: views
  can: Comment on items, spans or tracks, reply, and resolve a thread.
  reach: [session.threads.comment, session.threads.reply, session.threads.resolve, session.threads.list]
  words: [note, annotation, thread]
---

Comments are eventfull's threads (its MRK-5): a first comment on any number of targets, replies, a resolve or a reopen,
shown in the commentary lane under the ruler, as in Zyablik.

- Done: the command API reads and writes them, so an agent over MCP posts, answers and resolves as a person does.
  `session.threads.comment` takes targets (none: the whole session), and a target names a run of items or a stretch of
  a track; `session.threads.list` lists them by state, author, tag or text; `reply`, `resolve`, `edit_comment` with
  the version read, `add_targets` and `remove_target` (`sw_session/src/items/posts.rs`, `threads.rs`,
  `sw_commands/src/session.rs`). Comments saved before read as threads: the stored items did not change.
- Tests: `sw_session/src/items/thread_tests.rs`, `sw_commands_tests/tests/it/threads.rs`.
- Done: the timeline shows the commentary lane from the first frame. C on a selection opens the composer; a post,
  reply, resolve, edit, target change, delete or undo there is a session command, sent as the person at the window
  (`sw_timeline_ui/src/comments.rs`). Tests: `sw_timeline_ui/tests/it/comments.rs`.
