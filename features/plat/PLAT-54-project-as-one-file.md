---
id: PLAT-54
title: Project as one file
status: done
summary: A project on disk is its file `<name>.wwt` and the folder `<name>.files/` of its stream files beside it.
code:
  - crates/domain/sw_capture/src/project_file.rs
  - crates/domain/sw_commands/src/joining.rs
  - crates/domain/sw_commands/src/recovery.rs
  - crates/foundation/sw_paths/src/migrate.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/joining.rs
  - crates/tests/sw_commands_tests/tests/it/big.rs
related: [PLAT-46]
agents:
  inside: how a project lies on the disk
---

Save, save as, spill, recovery, rename, copy, Recent and the start's move of projects (PLAT-46) treat the two as one
project. A project kept as a folder of pieces, as 0.28 and earlier saved them, opens as any other; its first save with
no recording running joins the pieces into one file under its name, reads it back and puts the folder in the system's
trash. A save as joins it first. A join that fails leaves the folder as it was.

- Code: `sw_capture/src/project_file.rs`, `sw_commands/src/joining.rs`, `saving.rs`, `recovery.rs`,
  `sw_paths` (`Trash`, `migrate.rs`).
- Tests: `sw_commands_tests/tests/it/joining.rs` (a folder of two pieces saved and saved as; a real folder project named
  by `SCOPEWRIGHT_FOLDER_PROJECT`, ignored without it), `tests/it/big.rs` (a 700 MB sound import saved as one file,
  ignored as heavy), `sw_paths/src/migrate.rs`, `sw_capture/src/project_file.rs`.
