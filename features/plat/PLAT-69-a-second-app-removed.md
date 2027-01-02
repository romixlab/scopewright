---
id: PLAT-69
title: A second app removed the first one's autosave
status: done
summary: At start, the recovery scan took a scratch file that a running app holds for no project, and removed it.
code:
  - crates/commands/sw_commands/src/recovery.rs
agents:
  inside: a fault that is fixed
---

Now it stays, and is not offered (`sw_commands/src/recovery.rs`).

- Test: `recovery::tests::a_project_another_process_writes_stays_and_is_not_offered`.
