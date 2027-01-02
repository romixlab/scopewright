---
id: FILE-24
title: Give back the space of files taken off the timeline
status: done
summary: The Storage page and a command say what files taken off the timeline still take, and delete them for good.
code:
  - crates/contracts/sw_session_api/src/project.rs
  - crates/commands/sw_commands/src/freeing.rs
  - crates/domain/sw_session/src/space.rs
  - crates/domain/sw_capture/src/remove.rs
  - crates/product/scopewright/src/storage_page.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/freeing.rs
  - crates/product/scopewright/tests/it/storage.rs
related: [FILE-2, FILE-4, PLAT-8, DATA-11]
agents:
  area: project
  can: List the files taken off the timeline that still take space, and delete them for good.
  reach: [session.project.off_timeline, session.project.delete_off_timeline]
  lacks: Recordings and results stay, since only imported files are deleted.
  words: [shrink, compact, smaller, storage]
---

- Done: an imported file that is removed, or whose import is undone, keeps its data in the project for the undo.
  `session.project.off_timeline` names these files with their sizes, says whether an undo brings each back, and changes
  nothing.
- Done: `session.project.delete_off_timeline` saves the project, deletes these files and writes the project file again
  without them. It answers how many files went and how much smaller the project is. An agent is asked, as for every
  command that loses data.
- Done: the deletion takes the `list` that `off_timeline` answered. With another file off the timeline by then, also during
  the save, nothing is deleted. The question about an agent names the files, their count and their size.
- Done: what fails after the files are gone is told beside what was freed, as `untidied`.
- Done: only files known to come from an import are deleted. A recording, a made track, a clip, a result of an analysis,
  a run named by a path and an import under way stay.
- Done: it is refused in words: a recording, an import or another job runs, a script fills a track, the project has no
  file or is open read-only, or the disk has too little room for the second copy.
- Done: only the files named are deleted. An undone track beside them keeps its data.
- Done: `frees_min` tells how much the project gets smaller by at least. The rewrite also joins small pieces, so more may
  be freed.
- Done: undo and redo step over the steps of a deleted file, and the tooltip of the Edit menu names them. Older steps can
  still be undone.
- Done: a crash at any step leaves the old project file or the new one, whole.
- Done: the page "Storage" of the Settings window lists the files and deletes them after one question. File, Storage…, the
  palette and a click on the size in the bottom bar open it.
- Done: a project that began in RAM frees its space in the same session, right after its first save.
- A picture of a deleted comment keeps its bytes, so that undo can bring the comment back whole.
- Not on the web: a page has no project file to make smaller.
