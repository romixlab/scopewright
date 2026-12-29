---
id: FILE-24
title: Give back the space of files taken off the timeline
status: wip
summary: A command says what files taken off the timeline still take, and another deletes them for good.
code:
  - crates/contracts/sw_session_api/src/project.rs
  - crates/domain/sw_commands/src/freeing.rs
  - crates/domain/sw_session/src/space.rs
  - crates/domain/sw_capture/src/remove.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/freeing.rs
related: [FILE-2, FILE-4, PLAT-8, DATA-11]
---

- Done: an imported file that is removed, or whose import is undone, keeps its data in the project for the undo.
  `session.project.off_timeline` names these files with their sizes, says whether an undo brings each back, and changes
  nothing.
- Done: `session.project.delete_off_timeline` saves the project, deletes these files and writes the project file again
  without them. It answers how many files went and how much smaller the project is. An agent is asked, as for every
  command that loses data.
- Done: only files known to come from an import are deleted. A recording, a made track, a clip, a result of an analysis,
  a run named by a path and an import under way stay.
- Done: it is refused in words: a recording, an import or another job runs, a script fills a track, the project has no
  file or is open read-only, or the disk has too little room for the second copy.
- Done: a crash at any step leaves the old project file or the new one, whole.
- Open: a project saved from RAM lies in small pieces, and the rewrite repeats all definitions in each. Beside much data
  that stays, the first deletion frees less than told, or nothing; the answer says what was really freed.
- Open: a project saved from RAM is refused until it is closed and opened again.
- Open: while another undone track lies in the project, the deletion is refused, for the store would remove that one too.
- Not on the web: a page has no project file to make smaller.
