---
id: SCR-1
title: Scripting and a CLI
status: wip
summary: Rhai scripts in the app and a command line drive Scopewright through the command API.
code:
  - crates/contracts/sw_script_api/src/lib.rs
  - crates/domain/sw_script/src/run.rs
  - crates/domain/sw_script/src/check.rs
  - crates/domain/sw_script_rhai/src/lib.rs
  - crates/domain/sw_script_rhai/src/walk/names.rs
  - crates/foundation/sw_script_engine/src/lib.rs
  - crates/foundation/sw_script_engine/src/work.rs
  - crates/domain/sw_link/src/script/mod.rs
  - crates/domain/sw_script_process/src/lib.rs
  - crates/foundation/sw_process/src/lib.rs
  - crates/product/sw_worker/src/main.rs
  - crates/domain/sw_scripts/src/lib.rs
  - crates/domain/sw_scripts/src/ending.rs
  - crates/domain/sw_scripts/src/drafts.rs
  - crates/domain/sw_scripts/src/names.rs
  - crates/domain/sw_session/src/old_scripts.rs
  - crates/ui/sw_script_ui/src/tile.rs
  - crates/product/scopewright/src/script_cli.rs
tests:
  - crates/domain/sw_link/tests/it/script.rs
  - crates/domain/sw_script_process/tests/it/main.rs
  - crates/product/sw_worker/tests/it/scripts.rs
  - crates/foundation/sw_script_engine/tests/it/main.rs
  - crates/domain/sw_script_rhai/tests/it/gate.rs
  - crates/domain/sw_script_rhai/tests/it/names.rs
  - crates/domain/sw_script_rhai/tests/it/files.rs
  - crates/domain/sw_script_rhai/tests/it/limits.rs
  - crates/domain/sw_script_rhai/tests/it/ends.rs
  - crates/tests/sw_commands_tests/tests/it/script_ends.rs
  - crates/tests/sw_commands_tests/tests/it/old_scripts.rs
  - crates/tests/sw_commands_tests/tests/it/made/mod.rs
  - crates/tests/sw_commands_tests/tests/it/made/lanes.rs
  - crates/tests/sw_commands_tests/tests/it/made/samples.rs
  - crates/tests/sw_commands_tests/tests/it/made/fields.rs
  - crates/product/scopewright/tests/it/opens_on_span.rs
  - crates/tests/sw_commands_tests/tests/it/save_span.rs
  - crates/domain/sw_clip/src/clip.rs
  - crates/tests/sw_commands_tests/tests/it/wait_item.rs
  - crates/ui/sw_script_ui/tests/it/tile.rs
  - crates/ui/sw_script_ui/tests/it/keeps.rs
  - crates/ui/sw_script_ui/tests/it/manages.rs
  - crates/product/scopewright/tests/it/quit_scripts.rs
  - crates/product/scopewright/tests/it/script_cli.rs
  - crates/product/scopewright/tests/it/scripts_run.rs
related: [AI-1, AI-6, SCR-3, SCR-4, SCR-5, SCR-9, DEC-6]
agents:
  area: scripts
  can: Write, check and run scripts that call the commands of the app and of its devices.
  reach: [scripts.create, scripts.check, scripts.run, scopewright script check, scopewright script test, scripts.list, scripts.rename, scripts.remove, scripts.runs, scripts.pause]
  words: [Rhai, automate, macro, sequence]
---

A script calls the commands of `sw_api` and nothing beside them, so effects, approvals, undo and the Who track apply
to it as to an agent. Its actor is a tool.

- The engine is Rhai, part of the binary, so nothing is installed. A checker finds wrong command names, argument
  counts and units before the run.
- The engine with its limits is a crate of its own without the commands and the host, so other programs can use it.
- Python is not brought into the app; it drives the app from outside (SCR-3).
- Rights come from who started a script or a program, never from the script. One an agent started has that agent's
  permissions, inside the app and outside.
- What a person's own script may do is a setting. The default: everything the person may, after one look at the list
  of what it will touch, shown again when the list grows.
- What happens to the device when a script stops or fails is a setting. The default: the script's `on_end` runs, then
  the app lists what is still on, with a button to switch it off.
- Nothing starts a script by itself: not the app's start, not opening a project, not connecting a device.
- Scripts live in the project, on its Data page (DATA-1), with copies kept on this PC (DATA-8).
- A script lies at the path `scripts/<name>` of the project, and a `/` in the name makes a folder. The Data page renames,
  moves and removes it as any entry, and one undo takes that back. A script that runs is not removed.
- Scripts of an older version stay where they are: listed and read, never run, edited or removed. Run says why. A save
  keeps them.
- "Bring them in" on the Data page, or `data.bring_in_old`, puts them at their paths in one step with undo. A name that a
  path cannot have is changed, a taken one gets a number. Each keeps its number, so its analyses find it.
- A script brought in has no rights from before: it asks as a new one. Removing it makes the old one show again.
- One step brings in at most 2 MiB of texts; the line above the list stays while some are left.
- On the web the script tile is disabled with the reason, until a web worker runs scripts (PLAT-6). The project keeps
  its scripts.

Each run, analysis and script decoder has a process of its own: the worker's program beside the app. The app checks
the rights of each call as before and trusts nothing the process says: frames, queues and made tracks have limits.

- The language is the first wall: it has no word for a file, the network or another program. The process is the second.
- Linux closes files, network, other programs and more memory to the process. An older kernel closes less.
- Windows starts the process in an app container without rights and in its job, both there before its first instruction. That
  closes the person's files, the network and other programs. Open stay drives without permissions, the clipboard and the
  screen, and services that answer every container. Where Windows refuses the container, the process does not start.
- All these processes share one container on Windows, which stays on the PC with a rule on the worker's files.
- The process gets nothing the app has open but its own input, output and standard error.
- macOS does not close files, network and other programs to it, so there the first wall holds alone. Apple's calls for it are
  deprecated or need the program signed for them.
- What stays open is written beside Run in the script's tile, and is the first line a run prints.
- The system holds the process to the script's memory limit on Linux and Windows. On macOS the app looks at the
  process's size five times a second and ends it past the limit. Once a second the size counts memory the system
  compressed or swapped out too, as `footprint` tells it; where that tells nothing, only what lies in memory counts.
- A call with more than 32 MiB is an error of that call, and the script goes on.
- Whatever ends the process also ends what it started.
- A process that dies, whatever the reason, is a failed run with that reason. The app then puts written properties back
  and lists what is still on. The script's `on_end` does not run.
- A script that ignores its stop for 2 s is ended with its process. The run then shows as failed, not stopped, and says
  that `on_end` did not run or did not finish.
- A process that does not start fails the run. Nothing runs in the app instead.
- The process ends with the app, also when the app crashes. One that ignores a stop for 2 s is ended.

A script is untrusted input. Its steps, the memory of a text, a list and a map, the depth of its calls, its printed lines
and the time of its `on_end` each have a limit, and reaching one is an error with its line. It has no files, no
network, no import and no `eval`.

- What a text costs before it runs has a limit too: one with too many constants, names or `switch` cases is refused by the
  check, a run, an analysis and a decoder alike.
- At a stop, a call that went to the device without an answer counts as done, so `on_end` may take it back. One that
  still waited for the person's yes does not.
- An agent asks before it stops or holds a run of a person, or closes the project where one goes on.
- A script writes the unit of a quantity; a plain number is refused. A wrong argument says what it takes and what came.
- A name the script binds itself (`let`, `const`, a parameter, a loop's variable, a caught error, a function) wins over an
  area or a device of that name within its scope, in the check as in the run. So a new area stops no saved script.
- The check gives one warning for each such name. Where a place may see the variable or the area, the list has the calls of
  both. The permission check goes by the path of a command, never by the name a script uses.
- The check finds wrong names, units and arguments and lists every command a script can reach. Before a first run a card
  shows that list, marked where the list grew. The person's yes counts for the list shown: when it changed meanwhile,
  the card asks again. It says which commands write a file, and in which folder.
- The card also names each command that reads a file of this PC by its path, although that changes nothing.
- Completion and help come from the command table of the open project, so a device's commands are in them.
- A script and an agent make tracks, append values, save a span of time as a tape of its own and wait for an item. Made
  tracks save with the project, and lie on the timeline while they fill and after. A saved span that does not fit the session's RAM limit spills it to disk, or is
  refused without one, so it never ends a recording.
- A saved span copies banks of signals, each with what its signals were at the start of the span.
- A track of `Series` has a start, an exact period and channels, and takes samples in blocks. The XY view, the spectrum,
  the spectrogram, analyses and exports read it as a recorded one. Points, spans and states take items with times.
- A run of made tracks lies where its items lie, open or closed, whatever the session's time was as they were written.
  An empty one lies nowhere. While one is open, the bottom bar names who writes it.
- A view opened on a track it cannot show is refused at the call, which says what the track lacks.
- A script that waits for an approval says so in its state and its tile.
- What scripts and agents append, save as a span and compute has one limit per session: the setting `session.added_max`,
  4 GiB by default, or a quarter of the RAM limit where the session drops its oldest data. Appends, spans and results of
  analysis scripts that go past it are refused before they are written.
- The app's own analyses count each step once it is written, so the step under way may end past the limit.
- An analysis that reaches the limit ends, and no recording gives way to it. Its reason names what agents, scripts and
  analyses used, and the setting that raises the limit.
- The results of analysis scripts count whoever starts them, those of the app's own analyses unless a person does.
- A result that another one replaces, and that no save kept, no longer counts: an analysis can follow a long recording.
- After a run, properties go back to their value from before by the setting, and the tile lists what is still on. An
  entry stays, also over later runs, until it is off or the person chooses Leave on.
- Closing a project or the app stops its scripts first: their `on_end` runs and values go back on the session they
  belong to. The question about unsaved changes names the running scripts. What stays on is told before the window
  goes. A stop of the system does the same without a question.
- A script that is closed or unbound from its session is stopped before its connection goes. None starts meanwhile.
- What the person types is a draft of the session. It outlives the tile, counts as unsaved work and saves with the
  project. A draft whose script another writer changed saves as a script of its own.
- A call the script never did in a run of the person is marked new on the card. This PC remembers it per project file.
- The tile shows another script of the project, makes one, and renames or removes its own.
- A long output continues in a file under the session's folder.
- `scopewright script check` and `script test` check a script and run it on the demo dongle, without a window.

Missing: `script run` against an open window (SCR-3), an undo of a saved span
after a save, and spectrograms, keyed states and byte tracks in a saved span.
