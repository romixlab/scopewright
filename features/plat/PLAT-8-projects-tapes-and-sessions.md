---
id: PLAT-8
title: Projects, tapes and sessions
status: wip
summary: A tape is a named group of runs, a project holds tapes, devices, decoders, comments and its last layout.
code:
  - crates/product/scopewright/src/session.rs
  - crates/domain/sw_session/src/tapes.rs
  - crates/commands/sw_commands/src/memory.rs
  - crates/commands/sw_commands/src/spilling.rs
  - crates/commands/sw_commands/src/saving.rs
  - crates/commands/sw_commands/src/quitting.rs
  - crates/commands/sw_commands/src/recovery.rs
  - crates/product/scopewright/src/app/quit.rs
  - crates/product/scopewright/src/stop.rs
  - crates/commands/sw_commands/src/suggest.rs
  - crates/ui/sw_session_ui/src/keep
  - crates/product/scopewright/src/app.rs
  - crates/foundation/sw_settings/src/session.rs
  - crates/commands/sw_commands/src/process.rs
  - crates/commands/sw_commands/src/opening.rs
  - crates/commands/sw_commands/src/closing.rs
  - crates/commands/sw_commands/src/open_refused.rs
  - crates/commands/sw_commands/src/following.rs
  - crates/commands/sw_commands/src/read_only.rs
  - crates/commands/sw_commands/src/tabs.rs
  - crates/commands/sw_commands/src/similar.rs
  - crates/ui/sw_session_ui/src/tabs
  - crates/foundation/sw_settings/src/projects.rs
  - crates/product/scopewright/src/window.rs
  - crates/product/scopewright/src/project_window.rs
  - crates/product/scopewright/src/project_app.rs
  - crates/product/scopewright/src/app/windows.rs
  - crates/ui/sw_across/src/lib.rs
  - crates/commands/sw_commands/src/window.rs
  - crates/domain/sw_session/src/colour.rs
  - crates/commands/sw_commands/src/colour.rs
  - crates/ui/sw_timeline_ui/src/lib.rs
  - crates/domain/sw_session_host/src/recorders.rs
  - crates/domain/sw_recording/src/cuts.rs
  - crates/commands/sw_commands/src/cutting.rs
  - crates/domain/sw_session/src/stored.rs
  - crates/domain/sw_session/src/run.rs
  - crates/commands/sw_sound_commands/src/sound/mod.rs
  - crates/domain/sw_session/src/extract.rs
  - crates/commands/sw_commands/src/extract.rs
  - crates/domain/sw_session/src/items
  - crates/domain/sw_session/src/layout.rs
  - crates/product/scopewright/src/own_layout.rs
  - crates/product/scopewright/src/own_tabs.rs
  - crates/commands/sw_layout_commands/src/layouts/mod.rs
  - crates/product/scopewright/src/app/opened.rs
  - crates/domain/sw_session/src/tape_tests.rs
  - crates/domain/sw_session/src/items/tests.rs
  - crates/ui/sw_timeline_ui/src/glide.rs
  - crates/ui/sw_timeline_ui/src/place.rs
  - crates/contracts/sw_items/src/timeline.rs
  - crates/domain/sw_session/src/compare.rs
  - crates/ui/sw_timeline_ui/src/compared.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/cuts.rs
  - crates/tests/sw_commands_tests/tests/it/quitting.rs
  - crates/product/scopewright/tests/it/quit_ask.rs
  - crates/product/scopewright/tests/it/close_changed.rs
  - crates/product/scopewright/tests/it/quitting.rs
  - crates/product/scopewright/tests/it/stop.rs
  - crates/product/scopewright/tests/it/tabs.rs
  - crates/product/scopewright/tests/it/opens_on_span.rs
  - crates/product/scopewright/tests/it/opens_still.rs
  - crates/product/scopewright/tests/it/windows.rs
  - crates/tests/sw_window_tests/tests/it/apart.rs
  - crates/tests/sw_commands_tests/tests/it/windows.rs
  - crates/tests/sw_commands_tests/tests/it/sessions.rs
  - crates/tests/sw_commands_tests/tests/it/layouts.rs
  - crates/product/scopewright/tests/it/project_layout.rs
  - crates/product/scopewright/tests/it/desks.rs
  - crates/tests/sw_commands_tests/tests/it/project.rs
  - crates/product/scopewright/tests/it/layouts.rs
  - crates/ui/sw_timeline_ui/tests/it/main.rs
  - crates/ui/sw_timeline_ui/tests/it/lane_order.rs
  - crates/tests/sw_commands_tests/tests/it/compare.rs
related: [PLAT-73, PLAT-39, PLAT-46, PLAT-67, FILE-12, PLAT-32, TL-11, PLAT-26, PLAT-27, PLAT-28]
agents:
  area: project
  can: Open, create, save and close projects, several at once, each with its recordings in groups called tapes.
  reach: [session.list, session.new, session.open, session.attach, session.project, session.tapes]
  lacks: A recording moves to another tape as a whole, never a part of it.
  words: [session, wwt, tab, run]
---

Each open project is a session in a tab, or in its own window. One timeline shows tracks of several tapes, aligned by
time or by a marker (`sw_session`).

- Done: the window holds one session, the command API behind its gate with the logged-in person as its first
  actor, on the host's clock (`scopewright/src/session.rs`, `sw_commands::SystemClock`).
- Done: every widget takes its commands from the shared context (`sw_panels`).
- Done: a timeline first drawn on a session that holds recordings opens on the span they cover, an opened project's too;
  one drawn while it records keeps the live window (`sw_timeline_ui/src/glide.rs`, `open`; test
  `scopewright/tests/it/opens_on_span.rs`). The window the project was saved with is not taken; the playhead and the lane
  scroll are. While the project stays open, each timeline comes back to its own window (`sw_timeline_ui/src/place.rs`).
- Done: an opened project is laid out before the focus moves to it, and its first frame shows the heads, heights, tiles
  and window it settles on (`sw_commands/src/opening.rs`, `scopewright/src/app/opened.rs`; test
  `scopewright/tests/it/opens_still.rs`).
- Done: tapes are named, renamed and removed (`sw_session/src/tapes.rs`, `sw_commands/src/session.rs`).
- Done: a new session keeps its data in RAM, up to `session.memory_max`, a share of the machine's RAM; what happens
  there is PLAT-39 ram-limit-mode. It spills to `untitled/<record>-<n>.wwt` under `~/Scopewright` (PLAT-46) on
  `session.project.spill`, when the session ends with tapes or comments, and, once set, past `session.spill_bytes` or
  after data sat unsaved for `session.spill_idle`; both are off by default. A recording goes on through the spill.
  `session.current` tells the size and where the data lies (`sw_commands/src/memory.rs`). A spill copies on a task of
  its own with no lock of the session held, so the window and the acts go on (`sw_commands/src/spilling.rs`).
- Done: `session.project.save` stores the project in place while its runs go on, a recording too.
  `session.project.save_as` of a session in RAM or spilled moves it to one project file there and goes on recording
  into it; of a project opened from disk it copies the project and goes on in the copy. A save runs as a job of the
  session on a task of its own: `session.jobs.list` shows its step, the session answers meanwhile, one save runs at a
  time and to its end, and a close waits for it (`sw_commands/src/saving.rs`).
- Done: every way out of the window ends each open session once (`Commands::quit`, called by `App::on_exit`). A save
  or a spill that runs goes to its end. The recording, the jobs and the runs end, and the file closes with its final
  index. An untitled project with tapes or comments spills first. A session let go of without a quit closes its file
  as it drops (`sw_commands/src/quitting.rs`, `scopewright/src/app/quit.rs`).
- Done: a quit puts every run on its tape, also a recording nobody saved, as nobody may be there to ask. What a person
  discards is taken back before the quit.
- Done: a discard of a saved project hides the runs no save put on a tape, so neither they nor what was computed over
  them show again (`sw_session/src/unsaved.rs`). Their bytes stay in the file until it is compacted.
- Done: SIGTERM, SIGINT and SIGHUP on Linux and macOS close the open projects at once and without an ask, on a thread of
  their own, then the window. A SIGHUP ignored at the start, as under nohup, stays ignored. A window that does not close
  within 5 s ends by the signal (`scopewright/src/stop.rs`). Tests: `scopewright/tests/it/stop.rs`, on a real process
  stopped while it records.
- Done: the start's look into the untitled files closes them too and keeps their modified times
  (`sw_commands/src/recovery.rs`).
- Done: `session.project.suggest_path` names a free file in the projects folder after the first opened file, else the
  first role, and the date (`sw_commands/src/suggest.rs`). A person is told the whole path, an agent or a script the one
  within the folder, as `save_as` takes it from them (`sw_mcp/tests/it/projects.rs`).
- Done: the bottom bar shows the session's size and whether it lies in RAM, in the untitled folder or saved; once
  spilled, a quiet item says where and offers Save as to a path filled with the suggested one. A spill says when on
  the session's clock and why (past `session.spill_bytes`, unsaved for `session.spill_idle`, asked, a file opened or a
  comparison), with the bytes it held, in a notice, that item and `session.current` (`SpillNote`); the log has
  `session.spilled`. The File menu has Save (Ctrl+S; for an untitled session it asks as Save as does, PLAT-67), Save as… (Ctrl+Shift+S, FILE-12), Open projects folder, Recent and Close session (Ctrl+W). Closing
  the session with unsaved changes asks Save, Discard or Cancel (plain buttons), the app's one modal. A
  change the window had not read yet, or one between the save and the close, is asked about the same way, never an error.
  A recording stopped at the RAM limit is a notice. The limits come from the settings and the machine's RAM, and follow a change
  of them. While a save runs, the bar's Jobs list shows how far it got, with no Cancel, the window works on, and
  closing the window waits for the save's end (`sw_session_ui/src/keep/`). The message of a save that failed turns neutral
  and offers nothing once a later save of that project works (`scopewright/src/window/messages.rs`).
- Done: closing the app, also by the update's Restart, asks the same about every open project with unsaved changes,
  one after the other. Each is asked about in the window that shows it, a hidden tab brought to the front. Cancel at
  any one keeps the app open and discards nothing; a save made before stays. The discards run after the last answer
  and save; one that fails keeps the app open and says why (`Commands::unfinished`, `scopewright/src/app/quit.rs`).
  An app that stays open forgets the restart planned: the next quit only quits. Tests: `scopewright/tests/it/quit_ask.rs`.
- Done: the process holds up to `session.open_max` sessions (default 16, never past the contract's own bound,
  `sw_session_api::SESSIONS_MAX`), one per open project, apart from its own state: actors, gate, devices, hub,
  roles, UART lines and layouts (`sw_settings/src/session.rs`, `sw_commands/src/process.rs`, `state.rs`,
  `sessions.rs`). A call acts on its connection's session; a connection binds to the focused session when it
  arrives, and the person's tabs are more connections of the person (`Actors::also_on`). `session.list`,
  `current`, `attach` and `new` act; `session.open` opens a project in a session of its own, or attaches to the
  one that has it. `close` and `discard_and_close` end the caller's session, or start an untitled project in the
  only one. A session left empty closes unless a tab of the person is on it (`sw_commands/src/comings.rs`).
- Done: a change feed follows its connection: once the connection moves, it goes on with the new session's
  changes (`sw_commands/src/following.rs`). A session opened, closed or saved under another name is
  `ChangeKind::Sessions`.
- Done: a project of a newer Scopewright is refused as one, never as another file: `SessionError::NewerProject` holds
  the wire or tape format it states and the one this build reads, a damaged one is `DamagedProject`
  (`sw_commands/src/open_refused.rs`; test `sw_commands_tests/tests/it/newer.rs`). The window then offers Restart where
  a newer release is installed, else a check for updates (`scopewright/src/updates`). The version that saved it is not
  shown: the file states it only in records on the wire this build refuses. A file recorded under a keep rule is refused so by
  a build from before the rules, which the dialog of the rule says (REC-27).
- Done: a project another process writes opens read-only (`SessionInfo::read_only`). The gate refuses every
  change of it and every act on hardware; the view still moves. Its store follows the file, and the session reads
  its tapes again and tells its feed what grew (`sw_commands/src/read_only.rs`, `sw_capture::Captures::open_read`).
- Done: `session.tab` keeps a tab of the caller on a session: a connection of its actor bound there, so an empty
  session stays open while the person looks at another. The tab ends with its session; a project opened or
  made from an untouched session takes its place (PLAT-73, `sw_commands/src/tabs.rs`), and the window asks for no tab on
  a session that closed since it read them.
- Done: `session.similar` lists the open sessions with the same device and file track keys, Who tracks aside
  (`sw_commands/src/similar.rs`).
- Done: a tab per open session at the top of the window, with its unsaved dot and a read-only tag; the panels
  draw the focused tab's session. A click focuses a tab, `+` opens a new session in the place of an untouched one
  (PLAT-73), a tab's close asks Save, Discard or Cancel when unsaved. A project opened again focuses its tab. The
  setting `projects.similar_opens` (`tab` or `compare`) says how a similar project opens; `compare` opens it compared with the similar sessions on
  one timeline (PLAT-32), in a tab tagged `compare` (`sw_session_ui/src/tabs/`, `sw_settings/src/projects.rs`).
  Tests: `scopewright/tests/it/tabs.rs`.
- Done: a tab's menu moves its project to an OS window of its own, with its pages and panels, and back; closing
  that window brings it back too. The window calls on a connection of its own of the person
  (`Commands::window`, up to `WINDOWS_MAX`), so its panels draw its session while the main window shows another
  (`sw_api::Caller`). The main window keeps one tab, marks a tab shown elsewhere and raises its window on a click
  (`scopewright/src/window.rs`, `project_window.rs`, `sw_commands/src/window.rs`). Tests:
  `scopewright/tests/it/windows.rs`, `sw_commands_tests/tests/it/windows.rs`.
- Done: on Wayland each OS window, a project's or a popped-out tile's, runs on a thread of its own with an egui context
  of its own (vhrd_egui PLT-25, WID-24), so a slow or hidden one holds no other up. X11, Windows, macOS and the web draw
  all windows on one thread. What the windows show alike is one object (`sw_across`): the linked view,
  toasts, transport, puck and lane folds; a change wakes only the windows that show an older version of it. A tile of
  live data has the store wake its window (`sw_linked_ui/src/live.rs`), so none waits for another window's frames.
  While the timeline plays, a view linked to it works out the playhead at its own frames (eventfull API-1), so it moves at its
  window's rate with the timeline's window on another workspace, in a tab behind or minimized; that one then only ticks,
  ten times a second, and still decides when play ends (`sw_timeline_ui/src/transport/unseen.rs`). Test:
  `sw_timeline_ui/tests/it/popped_out.rs`. A project's window is an app of
  its own (`scopewright/src/project_app.rs`); the main app orders things of it and hears from it over channels
  (`project_window.rs`, `app/windows.rs`). Test: `sw_window_tests/tests/it/apart.rs`, in a headless sway, skipped where sway
  or a GPU is missing. Closing the OS window of a popped-out tile closes the tile (vhrd_egui FRM-25; test
  `scopewright/tests/it/windows.rs`).
- Measured in a headless sway with the main window hidden, draws a second of the popped-out tile and its longest gap
  (`sw_window_tests/tests/it/apart.rs`); the main window ticks 10 times a second and draws nothing:

  | Tile | Main window | Draws | Gap |
  |---|---|---|---|
  | XY view, playing | another workspace, 60 Hz | 61 | 17 ms |
  | XY view, playing | another workspace, 120 Hz | 120 | 10 ms |
  | XY view, playing | a tab behind, 60 Hz | 61 | 23 ms |
  | XY view, playing | the scratchpad, on no output, 60 Hz | 60 | 28 ms |
  | Table of a converter's channel, read every 5 ms | another workspace, 60 Hz | 61 | 23 ms |
  | Table of a converter's channel, read every 5 ms | the scratchpad, on no output, 60 Hz | 61 | 16 ms |

  Sway has no minimize; the scratchpad is the nearest to it.
- Done: each project has its own colour, an index into the host's palette, kept as a user item of the project; a
  new session's default is picked among the colours the sessions open hold the fewest, lowest index first
  (`sw_items::colour`, `sw_session/src/colour.rs`, `sw_commands/src/colour.rs`). `session.set_colour` and a tab's
  menu change it; the colour bands the tab, with a menu entry per colour (`sw_session_ui/src/tabs/`). Tests:
  `sw_session/src/colour.rs`, `sw_commands/src/colour.rs`, `sw_commands_tests/tests/it/sessions.rs`.
- Done: through eventfull's project colours (TRK-22), the colour bands a comparison's lane heads and source
  badges too, read by `Commands::project_colour` across the open sessions (`sw_commands/src/colour.rs`,
  `sw_timeline_ui/src/lib.rs`). Tests: `scopewright/tests/it/tabs.rs`.
- Done: a recording and an act on hardware go to the caller's session. A device stream is recorded by one session
  at a time; another asking for it gets `CaptureError::Taken`, naming the first (`sw_session_host/src/recorders.rs`).
  A close, a removed tape, a change of the devices or a loaded layout ends only a recording that ran when the call was
  judged; one that began since goes on, and the caller is told to ask again (`sw_commands/src/cutting.rs`,
  `sw_recording/src/cuts.rs`; test `sw_commands_tests/tests/it/cuts.rs`).
  Changes of the process (devices, roles, sources, layouts, actors, grants, approvals) reach every session's
  feed.
- Done: each tape is a user item of the project (`sw_items::tape`, wire line w1.4), put at a save and deleted with
  the tape. An opened project lists its tapes, their runs closed, and reads their acts. A project of the line w1.3
  opens each old tape as a tape of one run that gathers nothing (`sw_session/src/stored.rs`).
- Done: one tape by default. A tape has its own id and holds runs: a recording, a bench run of acts, an opened
  file. Tape 1 gathers every new run; a recording continues the open bench run (`sw_session/src/tapes.rs`,
  `run.rs`, `tape.rs`). `capture.record` with `RecordOnto::Own` starts a tape of its own for a source heavy from
  its start, and closes the bench run. A growing capture is cut into chain pieces of its run, never into tapes.
- Done: `session.tapes.open_sound` puts a file on tape 1, or on a tape of its own with `own_tape`. A file at least
  `session.new_tape_offer_bytes` large (default 4 GiB) comes back with `offer_own_tape`
  (`sw_settings/src/session.rs`, `sw_sound_commands/src/sound/mod.rs`).
- Done: `session.tapes.extract` moves whole runs to a new tape as one entry of the caller; `session.history.undo`
  takes it back. After an undo, a redo or a revert each run follows its tape's item (`sw_session/src/extract.rs`,
  `sw_commands/src/extract.rs`).
- A save without a recording closes the tapes' runs, and the next act opens a new run on tape 1. A close is
  refused while changes are unsaved, one made while it closes too (`sw_commands/src/closing.rs`). The timeline draws the focused session's store (`Commands::stores`).
- Done: comments and markers are eventfull's own user items, put, changed and deleted as entries of the project
  track, each by its actor (`sw_session/src/items/`). An actor undoes its own entries; anyone reverts any entry.
  `session.threads.user_items` lists them. A discard of a saved project takes back the entries since its last save.
- Done: each open project has its own tabs and tiles on every page, its timelines and device panels among them. The
  project in front shows its own; a switch leaves the others' as they are. They move with the project to a window of
  its own and back (`scopewright/src/own_tabs.rs`, `app/opened.rs`). A widget the layout gains opens among the tiles
  of the project whose track it shows, so a demo's stay off a project beside it. Tests: `scopewright/tests/it/desks.rs`.
- Done: a start goes on with the tiles in front at the last exit (`Settings::desk`); the other projects' come back as
  their projects open. Test: `scopewright/tests/it/desks.rs`.
- Done: a project keeps its own layout as a user item of its project track: its tabs with their tiles, and the place
  of its own OS window when one shows it (`sw_items::layout::ProjectLayout`, `sw_session/src/layout.rs`,
  `scopewright/src/own_layout.rs`). A save asks the shell's `Arranger` for it, waiting at most 2 s. A tile that shows
  another project stays out. A layout saved by 0.35 or older is read in its form, with its splits
  (`arrange::of_this_version`).
- Done: an opened project is laid out as it was saved, in the main window or its own; other projects' tiles stay. The
  main window's only project opens its window's tiles there (`sw_layout_commands/src/layouts/mod.rs`,
  `scopewright/src/app/opened.rs`). Tests: `sw_commands_tests/tests/it/layouts.rs`,
  `scopewright/tests/it/project_layout.rs` and `desks.rs`, on projects 0.35.0 wrote (`tests/fixtures/`).
- Done: a project keeps its timeline's layout as a user item: the lanes' order, groups and sizes as the person left
  them (`sw_items::timeline`, eventfull TL-18). `session.set_layout` puts it once a change settles; a timeline nobody
  changed keeps none, and such a change alone does not mark the project unsaved.
- Tests: `sw_commands_tests/tests/it/project.rs`, `saving.rs`, `spilling.rs`, `sessions.rs`, `edits.rs`, `tapes.rs` and
  `memory.rs`, `sw_session/src/stored.rs`, `tape_tests.rs` and `items/tests.rs`, `scopewright/tests/it/layouts.rs`
  and `keep.rs`, `sw_timeline_ui/tests/it/main.rs`.
- Missing: the end of a Windows session, which still leaves the files as after a crash: its messages need a window hook
  in vhrd_egui.
- Missing: menu, palette and shortcut entries for open; the tab strip, a tab per session bound as its own
  connection of the person; markers in the window; the bar offering a large file a tape of its own. Comments are
  TL-11's. A measured rate is PLAT-26, a part of a run extracted is PLAT-27, a rate the device declares is PLAT-28.
