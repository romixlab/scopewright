---
id: SCR-13
title: Scripts on the timeline
status: wip
summary: Play starts a script as it crosses its place on the timeline, once the person agreed to what the scripts do.
code:
  - crates/contracts/sw_items/src/script_entry.rs
  - crates/contracts/sw_items/src/check_source.rs
  - crates/contracts/sw_script_api/src/entries.rs
  - crates/contracts/sw_script_api/src/start.rs
  - crates/contracts/sw_capture_api/src/blocks.rs
  - crates/domain/sw_session/src/items/entries.rs
  - crates/domain/sw_session/src/made_blocks.rs
  - crates/commands/sw_commands/src/blocks.rs
  - crates/domain/sw_script/src/unasked.rs
  - crates/domain/sw_script/src/signals/mod.rs
  - crates/domain/sw_script_rhai/src/signals.rs
  - crates/domain/sw_script/src/start_sample.rhai
  - crates/domain/sw_script/src/shipped.rs
  - crates/domain/sw_script/src/tour/word.rhai
  - crates/domain/sw_script/src/tour/data.rhai
  - crates/domain/sw_script/src/tour/shape.rhai
  - crates/domain/sw_script/src/tour/start.rhai
  - crates/domain/sw_demo/src/tour.rs
  - crates/commands/sw_script_track/src/lib.rs
  - crates/commands/sw_script_track/src/whereabouts.rs
  - crates/commands/sw_script_track/src/checks/lane.rs
  - crates/commands/sw_script_track/src/checks/again.rs
  - crates/commands/sw_script_track/src/check_runs.rs
  - crates/domain/sw_jobs/src/lineage.rs
  - crates/commands/sw_commands/src/lane_checks.rs
  - crates/commands/sw_demo_commands/src/stage/mod.rs
  - crates/commands/sw_demo_commands/src/open.rs
  - crates/commands/sw_demo_commands/src/fill.rs
  - crates/commands/sw_demo_commands/src/parts.rs
  - crates/commands/sw_demo_commands/src/reset.rs
  - crates/commands/sw_scripts/src/entering.rs
  - crates/commands/sw_scripts/src/agreed.rs
  - crates/ui/sw_script_track_ui/src/lib.rs
  - crates/ui/sw_script_track_ui/src/when.rs
  - crates/ui/sw_script_track_ui/src/armed.rs
  - crates/ui/sw_script_track_ui/src/needs.rs
  - crates/ui/sw_script_track_ui/src/design.rs
  - crates/ui/sw_script_ui/src/start.rs
  - crates/ui/sw_timeline_ui/src/scripts.rs
  - crates/ui/sw_timeline_ui/src/start_script.rs
  - crates/ui/sw_timeline_ui/src/stage.rs
  - crates/product/scopewright/src/start_keeper.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/entries.rs
  - crates/tests/sw_commands_tests/tests/it/entries_armed.rs
  - crates/tests/sw_commands_tests/tests/it/newcomer.rs
  - crates/tests/sw_commands_tests/tests/it/entries_checks_lanes.rs
  - crates/tests/sw_commands_tests/tests/it/demo_tour.rs
  - crates/domain/sw_script_rhai/tests/it/tour.rs
  - crates/product/scopewright/tests/it/demo_tour.rs
  - crates/product/scopewright/tests/it/script_track.rs
  - crates/product/scopewright/tests/it/script_menu.rs
  - crates/product/scopewright/tests/it/notices.rs
  - crates/product/scopewright/tests/it/script_tour.rs
  - crates/domain/sw_script_rhai/tests/it/start_page.rs
  - crates/domain/sw_script_rhai/tests/it/start_loop.rs
  - crates/ui/sw_timeline_ui/tests/it/start_script.rs
  - crates/product/scopewright/tests/it/start_page.rs
related: [SCR-1, TL-286, AI-1, PLAT-8, PLAT-56, PLAT-60]
agents:
  area: scripts
  can: Start scripts when play or a recording reaches their place, check lanes of numbers, show captions, try a start page.
  reach: [scripts.entries.put, scripts.entries.list, scripts.entries.verify, scripts.start.get, scripts.start.check, scripts.start.try_out, view.caption, view.captioned, view.wait_next]
  lacks: Only the person agrees that play may start them.
  words: [trigger, limit check, start page, pass or fail]
---

A script of the project is put at a time from a lane's menu, "Run a script here". The Scripts lane shows a flag there with its
name and how it went. Only play starts it: a cursor that is set, a jump and a pause start nothing.

- The session starts the scripts, not a frame of the window: the timeline tells it how it plays. A script starts also while the
  timeline is hidden, and its flag says how late it started. Measured on a loaded PC on 27 Dec 2026, over 40 starts: 8 ms from the call to the
  script's first printed line (the median), 39 ms at worst.
- The first play by the person waits for a card that lists what the scripts do. "Run them" agrees on this PC. Another text,
  place, time or setting of a script that drives a device asks again. "Play without them" switches the scripts off.
- An agent's play runs the scripts with the agent's own permissions, and needs no card.
- A script, a check or a step of a bench run starts only while the very caller who asked for it is connected and not stopped.
  Otherwise its state says so, and the bench run ends. The run's recording goes on once its caller left.
- A project whose scripts are not known on this PC plays and starts nothing until the person agreed.
- A script that drives a device runs only forwards at 1x.
- Scripts that start each other over and over are switched off.
- An entry is an item of the project: undone as any edit. A version that keeps scripts at paths but does not know entries
  saves the project without losing them. v0.37.0-beta.2 and older refuse a project with any script (SCR-1).
- `scripts.entries` has the same for agents and scripts: `list`, `put`, `change`, `remove`, `check`, `run`, `stop_all`. Only the
  person agrees and switches.
- `scripts.entries.here` tells a script its own entry, as it was met at the start, and where the playhead is, whether the
  timeline plays and how fast now. A script that moves with play asks it and never counts time itself.

"When it runs" in the menu of a flag sets what starts the script: play, a recording, or a check. A choice that does not fit its
place is off with the reason: only an entry on a track is a check.

- One set to run while recording starts with each recording and ends with it. What the person has not agreed to does not start.
  The card asks when the script is set so, and at a click on its flag. It never opens over a recording that starts.
- Its flag says "waits for a recording", "waits for your yes", "waiting, fired 3 times", "runs" or "failed". The card over it
  says how often it was held back and how far it lies behind.

An entry of a menu that cannot be used now is off with the reason: the script needs a device that is not connected, the lane
holds no series of numbers to check, or a bench run holds the bench. It is looked at again each second while a menu is open.

A check can sit on a lane of numbers that an analysis made, such as a rate. The project keeps with it the recording and each step
that makes the lane, so the check finds the lane again after it was computed anew, and on another PC.

- The check waits while its lane is computed. One that has run before runs again when the analysis is computed again or gets other
  settings. Its card and the report then say what the lane was when the check was put on it.
- When a step of its lane is removed, the check stays and says so. Undo brings back the lane, with the settings it had last, and
  the check; redo removes the lane again. The removal of a lane that no check reads is no edit, and undo does not take it back.
- A lane of events, such as a filter's, takes no check: a check reads numbers.

What a script or an agent tells the person with `session.notify` is a toast with its name. It takes no keyboard focus and covers no
terminal: it stands at another edge, and where a terminal fills the window only the bottom bar's messages have it.

A script can be the start page of this PC. The "Start page" menu on the start card opens it for writing ("Design my start
page") and chooses between one's own, the shipped and the plain page.

- The script's tile shows a row for it: "Try" plays the text in the Start page tile, "Use as my start page" copies it to this
  PC. What a start page may not call is marked at its line as the person types, with the reason, and the text is not used.
- It plays without a click, so it may call only a closed list of commands: tracks and data of its own, the view, its tiles and
  built-in analyses. The list is held while it runs, not only by the check. No devices, files, network, sound input, agents or
  other projects.
- Each pass runs in a session of its own that is never saved, within limits of time, memory, tracks and tiles. The page rests
  while nobody sees it.
- A click, a key, a scroll or a drop pauses it. The ways to start stay under it and work the whole time.
- A page that stops leaves the plain page and a line with the script's line and the reason. It starts again when its text
  changes, at Play again, or with the app.
- After two starts with it that reached no working window the plain page shows and says so.
- The choice and the text belong to this PC. No project can set them, so nothing that came with a file runs by itself.
- The web build shows one's own page as off, with the reason.

The shipped start page is a script too, `start page`, of the same closed list. "Design my start page" opens a copy of it while this
PC has no own page. With the setting `start.script_tour` on, "Shipped start page" plays it in place of the loop written in Rust
(PLAT-56). A browser runs no scripts and always plays the loop.

- It makes the loop's tracks as if they were recorded, starts the same analyses, and moves the view along the same places. A test
  compares both at every frame of a round.
- A round takes 60 s. The first round makes the data. The later ones move the view over the same data, because a start page has room
  for 64 tracks and 64 MB. After 5 minutes it starts anew in another session.
- Stop puts it back to its start, held there until Play. A minimized window holds it. A script that fails leaves the plain page
  with one line that says where, and the loop does not take its place.
- What the loop shows and the script does not: the mark on the column the view dives into, because `view.select` is not on the closed
  list; the spectrogram painted over 2 s, which the script shows at once; and the plain page during the 3 s of rest, in which the last
  picture stands. No command sets the heights and value ranges of lanes, so they are those of any project.

The demo project (PLAT-60) can bring the tour of the start page's loop as scripts. The setting `start.script_tour`, off by
default, opens it so on the desktop. The loop itself stays as it is, on the desktop and on the web, and the web opens the demo
without a tour. The person presses play; until then nothing moves.

| From | To | Script | What it does |
|---|---|---|---|
| 0 s | 17 s | tour word | Follows the GPIO port, 3 s wide, the playhead at 80 % |
| 6.146 s | | | glides to the whole word in 300 ms; from 6.646 s creeps back 1 % a second |
| 9 s | | | dives into a column of the O in 2.8 s, at 11.8 s into the word written there in 2.8 s |
| 14.6 s | | | goes on to its samples in 1.4 s, at 16 s back out to the whole word in 1 s |
| 7.5 s | 11.4 s | tour mark | Selects the column the view dives into |
| 17 s | 29 s | tour sound | Follows the sound; at 23 s shows all 6 s of it, from 23.5 s creeps |
| 29 s | 42 s | tour PWM | Follows the 4 PWM lanes; at 37 s zooms into a few periods in 2 s, from 39 s creeps |
| 29 s | 42 s | tour XY view | Opens the XY view of the two outputs beside its tiles, 45 % wide, and closes it at the end |
| 42 s | 57 s | tour CAN | Follows the CAN frames and 8 filter lanes; at 48 s shows all 6 s, from 48.5 s creeps |
| 50 s | | | shows the heat map in place of the 8 lanes |

- The scenes lie at the loop's times. The first picture spans about 48 s with gaps between the scenes, not the 29 s of the demo
  without a tour, and the XY view is not open yet.
- The sound's spectrogram shows from the start of its scene. The loop adds it once the sound is recorded, at 23 s.
- A script that comes with the app is known by its exact text and plays without a question. A copy with one letter changed asks.
- They call what a start page may, and two commands more: `scripts.entries.here`, and `view.select` in their own project. A
  test holds the list.
- The app puts them there: no undo takes them back, and they are no change to save.
- A scroll by the person takes the view until play starts the next script. A selection of the person's stays, and so does an XY
  view they opened.

A script writes generated data in blocks. `capture.create_block_tracks` makes tracks that are kept as recorded ones are, so a sound
plays, a filter reads the frames, and the store holds them as small as a recording.

| Holds | Filled by | Most in a call |
|---|---|---|
| `Levels`: 1 to 8 digital lines, a byte a sample | `capture.append_levels` | 100,000 samples |
| `Numbers`: single precision | `capture.append_samples` | 16,384 numbers |
| `CanFrames`: standard data frames; the app sets each end by the bit rate; listed as `CAN`, the name is on the lane | `capture.append_frames` | 1,024 frames |

They have the owner, the limits and the undo of the tracks of `capture.create_tracks`. An agent's script writes them under the rights
it has.

Where a loop for each sample is too slow, a function of the language makes a block at once. Each gives the same at every run, on every
PC, and costs steps by its length.

| Function | Gives |
|---|---|
| `random(seed)`, `.next()`, `.next(count)` | Numbers from 0 to 1 |
| `noise(seed, points, hop)`, `.next(amplitudes)` | The next `hop` samples of a noise that is as loud at each frequency as asked |
| `.next_column(picture, column, low, loud, quiet)` | The next block of a noise as loud as a column of a filled outline |
| `fill_outline(rings, columns, rows)`, `.cells(column)` | How much of each cell of a grid the outline covers, 0 to 1 |
| `points_along(path, count)`, `nearest_points(a, b)` | Points an even way apart; where two rings are closest |
| `evenly(from, apart, count)` | Times, each so long after the one before |
| `rows_of(columns)` | A list of maps from a map of lists, for the frames or items of a call |
| `straight_between(list, steps)`, `scaled(list, factor, offset)` | Steps from each number to the next; numbers in single precision |
| `pulse_width(period)`, `.next(duties)` | The levels of a PWM output |
| `low_pass(cutoff, rate, held)`, `.next(levels, every, first)` | Levels or numbers through a filter of second order |

With the setting `start.script_tour` on, the script `demo data` makes the tracks of the demo: the word on 8 lines, the sound, the PWM
outputs and the CAN frames, the same at every run. It lies in the demo's project beside the scripts of the tour, for a person to read,
change and run. Opening the demo runs it 4 times side by side, each run told in its text which scene it makes. The analyses of a scene start once it is there. Together they are the
job `session.demo` of the session the caller is on, with its progress; a cancel stops them, and the demo does not open then. They run
without a click, so they reach only the commands that make tracks and fill them, for at most 60 s, 64 MB and 64 tracks in all. In a
build without a language for scripts the Rust scenes write the tracks, as with the setting off.

**Reset the demo** in the menu of the project's tab (`session.reset_demo`) brings the shipped scripts and their places on the timeline
back. Tracks, comments and other scripts stay, and undo takes each step back. A changed copy of a script asks as any project's does.

Missing: scripts prepared ahead of their time; scripts that a project carries; the demo's
data kept for its next opening, the tour and the script of the start page as the default.

A check reads the places that came late to its result, and counts the bad ones. One that did not run says why: nobody asked for
it, it is off, it was stopped, or its run left no result (`NotRunWhy`).
