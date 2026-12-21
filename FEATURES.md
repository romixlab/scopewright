# Scopewright features and roadmap

This file is the single source of truth for what Scopewright does, what is broken and what is planned.
[CHANGELOG.md](CHANGELOG.md) records what changed and when; this file records the current state.

## How to use this file

- **Status** of each item: ✅ done · 🚧 in progress (the note says what is missing) · 🐛 has known bugs · 📋 planned ·
  💡 idea · ⛔ blocked (the note says on what).
- **IDs** (`DEV-2`, `I2C-1`) are stable: never renumber or reuse one. New items take the next free number of their
  area. Use the ID in commit messages, CHANGELOG entries and code `TODO`s (`// TODO(DEV-2): ...`).
- When finishing work, update the item in the same commit: mark it ✅ and add a pointer to the code. Obsolete items
  move to *Dropped and superseded* with a one-line reason.
- The first scope is everything the Portwright dongle supports. Items marked `later` come after it.

## Platform (`PLAT`)

- ✅ **PLAT-1 App window**: top bar with build info and the app menu, saved settings, startup crash guard,
  `--version`, launcher entry and icon put by `just install` (`crates/product/scopewright`, `deploy/`).
- ✅ **PLAT-2 App shell**: on vhrd_egui's `ve_app`. Four pages: Timeline (the default), Devices, Library and
  Captures, each with tiles of its own. A pane sits in the page's tiles, floats, or moves to an OS window: alone, or
  into that window's tiles. The layout saves each place.
  - The left panel's rail shows the four pages as icons (vhrd_egui CHR-36), and the Sources and Agents tools at
    its foot (PLAT-21). A page icon shows the page and leaves the open tool as it was. The right panel is the
    Inspector.
  - A fresh layout starts with the left panel on its rail and the right panel hidden, so the timeline has the room.
    A saved layout keeps its own (`app.rs` `options`, vhrd_egui CHR-62; test `pages.rs`).
  - Pages: the rail, the View menu with Ctrl+1 to Ctrl+4, and the palette's `@` group.
  - The Timeline page always holds the timeline and the Devices page the device list, each a tile like any other: a
    layout without it, or a close, opens it again. The item table and the control widgets open beside the timeline.
    While nothing is recorded the timeline offers connect, open and the demo, what is not built yet disabled with the
    feature that brings it. The Timeline page keeps the id `session`, so a layout saved on the Session page opens it.
    The Library and Captures pages say what will appear there.
  - Code: `crates/product/scopewright/src/app.rs`, `src/pages.rs`; `sw_session_ui::SourcesPanel`,
    `sw_inspector_ui::inspector`, `sw_timeline_ui::take_start`. Tests: `tests/it/pages.rs`, `tests/it/ui.rs`,
    snapshots `tests/snapshots/page_*.png` and `timeline_empty.png`.
- ✅ **PLAT-56 Start-page demo loop**: while the session has no track, the Timeline page plays a loop of scenes. Their
  signals draw the word SCOPEWRIGHT, from an in-memory store of their own; the start card stays whole below the lanes.
  Any click, key, scroll or drop pauses it where it is; the transport's Play goes on from there, and it pauses while
  the window is minimized. The transport's Stop puts it back to its start, held there until Play, so Stop then Play
  replays it. A track or a recording ends it. While it records, the newest time stands at 80% of the view, under the
  playhead. The setting `start.demo_loop` turns it off; while it is on, the app starts on the Timeline page, whichever
  page was left. Scene 1: 8 bit lanes record the word live in a pixel font, then the view fits it. After the last
  scene, 3 s of the plain start page follow (`crates/domain/sw_demo`, `crates/ui/sw_timeline_ui/src/demo.rs`; tests
  in `sw_timeline_ui/tests/it/demo.rs`). While it plays, the project's tab, the window's title and the timeline's
  head say Demo, and the start card says *Demo playing*; the session keeps its own name. New project or the
  project's Close ends it for the rest of the run and leaves one empty untitled project. The setting stays, so the
  next start plays it again (`end_demo`, `ProjectTabs::set_stand_in`, `scopewright/src/window.rs`; tests in
  `scopewright/tests/it/demo_loop.rs`).
- ✅ **PLAT-57 Demo deep zoom**: the loop zooms into one lit pixel of scene 1's word down to single samples, and the
  word appears again at each level. The column it dives into is marked as scene 1 ends. The director moves the demo's
  own view on the loop's time, so the zoom pauses with the loop (`crates/domain/sw_demo/src/zoom.rs`).
- ✅ **PLAT-58 Demo sound**: scene 3 records a 6 s sound: noise whose loudness follows the letters. Then its
  spectrogram (TL-10), computed as the app computes one, paints the wordmark in 2 s. The sound is an inverse STFT of
  the wordmark's outline rasterized (`crates/domain/sw_demo/src/synth.rs`, `wordmark.rs`, `scene/sound.rs`).
- ✅ **PLAT-59 Demo PWM to XY**: scene 4 records two PWM lanes at a 10 kHz carrier for 8 s, each with its output
  through a 100 Hz low-pass under it. The duties follow the wordmark's outline at constant speed, so an XY tile (TL-262)
  beside the lanes traces the word. Then the view zooms into 8 carrier periods (`crates/domain/sw_demo/src/pen.rs`,
  `pwm.rs`, `scene/pwm.rs`; the tile in `crates/ui/sw_timeline_ui/src/demo.rs`).
- ✅ **PLAT-60 Demo project**: the empty timeline's *Try the demo* stops the loop and opens every scene as an untitled
  project to explore, each scene a tape. The live fake Portwright stays PLAT-10.
  - Done: `session.demo` makes a session named Demo whose store carries the CAN frames' bundle, writes each scene
    whole on a tape of its own, one after another, then starts the spectrogram, the 8 filter lanes and the heat map as
    the caller's jobs and opens the XY view of the PWM outputs; the empty session left closes
    (`crates/domain/sw_commands/src/demo.rs`, `crates/domain/sw_demo/src/project.rs`; the button in
    `crates/ui/sw_timeline_ui/src/hints.rs`). Closed, its session takes the name untitled again
    (`Session::forget_name`; test `sw_commands/tests/it/demo.rs`). Once it opened, the timeline glides to the span its
    scenes cover (`glide_to_session`, `Commands::runs_span`; test `scopewright/tests/it/pages.rs`). Its Close ends the
    loop too, so the untitled project left stays empty (test `scopewright/tests/it/demo_loop.rs`).
- ✅ **PLAT-61 Demo CAN**: a CAN bus with 8 filter tracks (TL-263) draws the word in frame densities, bursts as
  vertical strokes and dense runs as horizontal ones; the filters then fold into an ID heat map (TL-264).
  - Done: scene 5 records about 10,000 frames at 500 kbit/s over 6 s, a row of the word 4 identifiers, a column
    50 ms; each frame carries the letter it draws. 8 filters of 16 identifiers follow the frames live, the top lane the
    lowest, as the word's top row. Then the filter lanes fold into one heat map of frames per identifier, its axis
    falling (eventfull's TL-270) so the lowest identifiers stay on top (`crates/domain/sw_demo/src/can.rs`,
    `scene/can.rs`; the loop's lane settings in `crates/ui/sw_timeline_ui/src/demo.rs`). The filters and the heat map
    are the app's producers (`sw_producers`), which read the frames' identifiers with the app's API snapshots.
  - Tests: `sw_demo/tests/it/main.rs` (the frames pass the filters whole, the heat map's grid is 120 by 32).
- ✅ **PLAT-63 Demo sound axis fixed**: the demo's sound lane stands at -1..1 and the filtered PWM outputs at 0..1
  (`RangeRule::Bounds`) from before the first sample to the end of the scene, with no widening marks
  (`crates/ui/sw_timeline_ui/src/demo.rs`).
- ✅ **PLAT-64 Demo run ends with its recording**: a scene's run reaches the scene's time only while the scene
  records, then ends with its last sample, so no lane holds its last value past it (`Director::run_end` in
  `crates/domain/sw_demo/src/director.rs`, used in `crates/ui/sw_timeline_ui/src/demo.rs`).
  - Tests: `sw_demo/tests/it/main.rs` (the bits scene's run ends with the word); the `demo_word` snapshot.
- 📋 **PLAT-3 Translations**: every shown string comes from a catalogue; spirit_level's `ui-locale-strings` then
  denies literals.
- 📋 **PLAT-4 `--version` on Windows**: a release build has no console, so the line is lost there.
- ✅ **PLAT-43 Windows build**: Scopewright builds and runs on Windows 11 x86_64 with the MSVC toolchain;
  [BUILDING.md](BUILDING.md) lists the tools and steps, and `just install` has a Windows variant (`justfile`).
  - Done: a build in a new Cargo home, as on a new PC, finds wire_weaver's checkout: `Cargo.lock` names its release
    commit, not the tag object (wire_weaver API-82).
  - Done: the recipes run in Git for Windows' bash (`set windows-shell`); the 3D mouse's shared state is unix-only
    (`puck.rs`), so a Windows build has no warnings.
  - Done: the headless UI tests that open a WAV pass on Windows (`tests/it/open.rs`), and `scopewright mcp` opens
    one in the running app over a named pipe.
- 🐛 **PLAT-44 A snapshot that follows the temp folder**: `tabs_comparison` (`tests/it/tabs.rs`) fails where the
  temp folder's path is longer than `/tmp`, as on Windows. The comparison file holds the compared projects' absolute
  paths, so the session's size in the status bar reads 5.7 KiB, not 5.5 KiB.
- ✅ **PLAT-46 Projects in `~/Scopewright`**: saved projects and untitled spills lie in `~/Scopewright/projects` and
  `~/Scopewright/untitled` (Windows: `%USERPROFILE%\Scopewright`); settings, logs, sounds and layouts stay in the data
  folder. At the first start on this layout, what lay under the data folder moves there with a notice; a name already
  there is never overwritten, the old one stays and is listed in the notice; a second start moves nothing.
  - Code: `sw_paths` (`Folders::split`, `this_user_folder`, `migrate_projects`), `scopewright/src/session.rs`
    (`project_folders`). Tests: `sw_paths` unit tests.
- 📋 **PLAT-5 Packages**: Linux first (Arch, Debian), then Windows and macOS. `later`
- ✅ **PLAT-45 Release builds**: a tag `vX.Y.Z` (stable) or `vX.Y.Z-beta.N` (beta) on a passed `next` builds the
  packages in `.github/workflows/release.yml`. x86_64 and aarch64 Linux build on Ubuntu 22.04, x86_64 Windows on
  windows-latest, all with `--profile deploy --locked`.
  - Each package, `scopewright-VERSION-TARGET.tar.gz` (`.zip` on Windows), is the release folder, files at its top:
    the app `scopewright`, the launcher `scopewright-launch` (`crates/product/sw_launch`, vhrd_egui's `ve_launch`),
    the icon, the licences; on Linux also the desktop entry.
  - The launcher watches a graphical start (vhrd_egui CHR-50): the app runs as its child, stop requests reach it, an
    exit with `ve_launch::RESTART_CODE` starts it again, and an end other than 0 or a stop leaves a crash note.
  - Each package gets a `.sha256` and a build attestation (`gh attestation verify FILE -R romixlab/scopewright`).
  - The channel's manifest `CHANNEL.json` comes from vhrd_egui's `ve-release manifest`, unsigned; the tag makes a
    draft release of it all. A push that changes the workflow is a dry run: artifacts only, no release.
  - Actions are pinned by commit; only the attest and draft jobs may write.
  - Done: a dry run builds all three packages and the manifest; `gh attestation verify` passes on each.
- ✅ **PLAT-50 Release signing**: `just release-sign VERSION`, on the owner's PC after the release tag is pushed,
  runs vhrd_egui's `ve-release sign` (CHR-56) from the commit Cargo.lock pins. It waits for the release workflow,
  verifies each package's attestation and `.sha256`, checks the manifest against the packages, signs it with the
  owner's minisign key, publishes the draft and puts `CHANNEL.json` and its `.minisig` on the fixed `manifest`
  release the app reads. A `vX.Y.Z-beta.N` tag publishes a pre-release and moves only `beta.json`.
  - The keys: `deploy/release-keys/release.pub` and `backup.pub`, made with stock `minisign -G`; the secret keys stay
    in the owner's KeePassXC, encrypted. `keepassxc-cli` reads the attachment `scopewright.key` of the entry
    "Scopewright signing key" from the database at `SCOPEWRIGHT_RELEASE_KDBX` into a pipe, never a file; the
    database password and the key's passphrase are typed.
  - Code: `justfile` (`release-sign`), `deploy/release-keys/`. Tests: vhrd_egui `ve_release_cli_fixture`.
- ✅ **PLAT-53 No call on the GUI thread**: every call of the window runs as an im_promise promise on the session
  runtime, tokio workers named `sw-session` (`session.threads`, 2 by default), and a frame only reads the answers.
  The panels take the promise client wire_weaver generates for `Scopewright` (`sw_panels::Api`); the receive, watch
  and tree streams are `Follow`s. A read failing for a transient reason is tried again. Limits, retries and the
  slow-call and slow-frame thresholds are the `calls.*` settings. The commands' disk work (`session.open`,
  `session.recent`, `tapes.open_file`, `analyses.keep`, `layouts.import`) runs through `Tasks::blocking`, on
  tokio's blocking pool. U0002 `ui-blocking-call` also flags hand-polled futures (`futures_lite::future::block_on`,
  `Context::from_waker`). Code: `crates/product/scopewright/src/session.rs`, `sw_commands/src/host.rs`,
  `sw_panels/src/caller.rs`, `sw_settings/src/calls.rs`. Tests: `tests/it/projects.rs` (frames go on while an open's
  disk work is held), the UI crates' kittests on a manual runtime.
- ✅ **PLAT-62 UI tests flake on a slow runner**: `keep::save_in_the_ask_saves_to_the_suggested_path_then_closes`
  (CI 50594504814) and `spectrogram::the_bands_save_keeps_an_unsaved_spectrogram_with_the_project` of
  `sw_timeline_ui` (CI 50693858136) failed under load. Since PLAT-53 a save, a spill, a file's read, an analysis and
  the disk work run on threads, while the tests counted frames that step at once.
  - Done: `sw_commands::SettledTasks` (feature `test-support`) counts the session's work that ends by itself;
    `sw_ui_testkit::Calls::settle_with` waits for it and settles the calls it answered at the end of each frame. The
    product's `Settled` harness and `sw_timeline_ui`'s harness run their sessions on it (`tests/it/settled.rs`,
    `tests/it/session.rs`).
- ✅ **PLAT-67 Save goes where Open projects folder looks**: on 0.31.0 Save of an untitled session wrote without
  asking, and one opened back from File, Recent (an autosave, PLAT-20) kept its file in `untitled/` as its own: Save
  wrote there, outside the projects folder that Open projects folder shows.
  - Done: a project opened from the untitled folder stays untitled, its file a scratch file
    (`sw_commands/src/project.rs`, `memory.rs`). Save of an untitled session asks the save dialog as Save as does
    (`scopewright/src/window.rs`, `sw_session_ui/src/keep/mod.rs`); `session.project.suggest_path` makes the
    projects folder, so the dialog opens in it on Windows too (`sw_commands/src/suggest.rs`).
  - Done: a session opened back counts as unsaved while it holds anything, so a close asks before its file goes.
  - Tests: `recover::a_recovered_session_stays_untitled_and_saves_only_into_the_projects_folder` (`sw_commands`),
    `projects::save_of_an_untitled_session_asks_the_dialog_in_the_projects_folder` (`scopewright`).
- ✅ **PLAT-69 A second app removed the first one's autosave**: at start, the recovery scan took a scratch file that a
  running app holds for no project, and removed it. Now it stays, and is not offered (`sw_commands/src/recovery.rs`).
  - Test: `recovery::tests::a_project_another_process_writes_stays_and_is_not_offered`.
- ✅ **PLAT-65 Audio input panel tests flake under load**: `toasts::a_toast_closes_on_its_cross_and_a_stop_asked_raises_none`
  of `sw_audio_in_ui` failed once in the full nextest ("audio0: device gone: not within 10000 frames"), and on 2
  loaded cores `a_gap_and_a_device_gone_raise_a_toast_each` failed 2 runs in 10. The tests counted frames while the
  session's work and the fake card's thread ran beside them. A gap's toast goes after 12 s of egui time, so a slow
  device gone came after it had left.
  - Done: the panel's sessions run on `SettledTasks`, and `sw_ui_testkit::settled_with` settles the calls and the
    session's work at the end of each frame. A wait on the fake card's own thread (a take's stop, a window's levels)
    reads the card until it holds, within the wall-clock `CARD_WAIT_MAX`; frames count only after it.
    Code: `crates/ui/sw_audio_in_ui/tests/it/main.rs` (`Bench::until_card`, `Bench::until_stopped`).
- 🚧 **PLAT-52 Windows installer and `scopewright self`**: `Scopewright-VERSION-setup.exe`, built with Inno Setup 7
  in the release workflow's Windows job (`deploy/scopewright.iss`). Per user, no administrator: the launcher as
  `Scopewright.exe` in `%LOCALAPPDATA%\Programs\Scopewright`, a Start menu entry, a desktop icon (a task, off by
  default), the folder on the user's PATH (a task, on), an uninstall entry in HKCU. The entries and the window share
  the AppUserModelID `VHRD.Scopewright`, so the taskbar groups the window under the entry. The `.ico` comes from
  `deploy/scopewright.svg` (`just icon`).
  - `scopewright self install [--local]` keeps the release folder it runs from under `releases/<ID>/` and makes it
    current in `state.toml` (vhrd_egui's `ve_release`): a published release counts as good at once, a `--local` one
    is `VERSION-COMMIT-localN` on trial. `self releases` lists the kept releases, `self switch ID` changes the current
    one. On Linux the install is `~/.local/lib/scopewright` and also places the launcher, desktop entry and icon; on
    Windows the installer runs `self install --root {app}` from its payload.
  - `scopewright --self-check` says which build runs and, started by the launcher, which release of which install,
    and checks that the release holds its program and launcher. It changes nothing.
  - The uninstaller removes the install folder, the entries and the PATH entry; projects in
    `%USERPROFILE%\Scopewright` (PLAT-46) stay.
  - Code: `deploy/scopewright.iss`, `crates/product/scopewright/src/install.rs`, `src/cli.rs`; the smoke job in
    `release.yml`. Tests: `install.rs` unit tests, `tests/it/install.rs` (Linux, the real binary),
    `crates/product/sw_launch/tests/it/installer.rs` (the smoke test: silent install, self-check, an update to a local
    release, a switch back, an uninstall that leaves no file).
  - Missing: a person checks the installer once on a Windows PC by hand. An uninstall while the app runs leaves its
    locked release folder behind. An update by the app does not change the uninstall entry's version yet (W9).
- ✅ **PLAT-48 Updates in the app**: the updates live in the top bar's build badge (`crates/product/scopewright/src/updates/`),
  vhrd_egui's `ve_update::UpdateBadge` (its CHR-60) over `ve_self_update`, which checks, downloads and switches on its own thread: no network
  or a hanging server never delays a frame.
  - The badge shows the running version and the channel; a mark once a newer release is installed. Beside it: a
    newer release's download, its check and Restart. Its menu checks now and switches between the kept releases. A
    dev build and a distribution's package (`SW_UPDATE_EXPLANATION` at build time) say so in the menu. The bottom
    bar has no update entry.
  - The build embeds `deploy/release-keys/{release,backup}.pub` where both exist. Without them the menu's Check says
    why; the kept releases and switching still work.
  - Restart asks first while a capture of any open session records. After a restart into another release the bottom
    bar's messages say "Updated to VERSION"; the release's trial ends once its window has drawn. Under a launcher that watches it
    Restart exits with the launcher's restart code, and the window's placement waits for the new process.
  - On Windows the end of the trial also puts the release's launcher in place of `Scopewright.exe`. The launcher of
    0.31 and 0.32 cannot restart into an update (`os error 6`), so an update from them asks for one start by hand.
  - The `[updates]` settings (`crates/foundation/sw_settings/src/updates.rs`) and their Settings page; the commands
    `updates.status`, `check`, `download`, `switch` and `restart` act on the same updater.
  - `just install` on Linux adds the local build as a new kept release, on trial (`scopewright self install --local`).
- 📋 **PLAT-49 Folders per update channel**: the `[updates]` channel picks the app's folders through `sw_paths`,
  which names them per release channel. Beta's settings and data then stay apart from stable's, so a beta that
  changes a file format cannot break the stable release on the same PC.
- ✅ **PLAT-51 Linux install**: `curl -sSfL https://github.com/romixlab/scopewright/releases/latest/download/install.sh | sh`
  installs into the home folder, no root (`deploy/install.sh`). The release workflow stamps its version into the
  script, which fetches that release's package. The script picks the package by `uname -m`, checks it against its
  `.sha256` (refused without `sha256sum`), unpacks it into a temporary folder, stops on a missing shared library, and
  runs `scopewright self install` (PLAT-52) from there.
  - The release workflow attaches `install.sh` to every release, after it installed the x86_64 package in clean
    Ubuntu 24.04 and Arch containers, ran `--self-check` and `--version` through the launcher, found the menu entry
    and icon, and uninstalled.
  - `scopewright self uninstall` removes the launcher, menu entry, icon and every kept release; settings, logs and
    projects stay (`crates/product/scopewright/src/install.rs`, test in `tests/it/install.rs`).
- 📋 **PLAT-6 Web build**: a subset of the native app for wasm32, as one bundle with both wgpu backends. Native-only
  functions show as disabled there. WebGPU where the page offers it, WebGL2 elsewhere; `?renderer=webgpu|webgl` and
  a setting force one, as rerun's web viewer does.
  - Published per device API version. Every crate but the native binary, the worker and test support compiles for
    wasm32 (`crates.toml`).
  - Left before `scopewright` compiles for wasm32: a browser clock and task runner in place of `SystemClock` and
    `Threads`, and `sw_devices` as a dependency there too (`crates/product/scopewright/src/session.rs`).
- ✅ **PLAT-7 Logo**: a rising edge caught by the two trigger arrows, in red, black and grey
  (`assets/logo/trigger/`). `deploy/scopewright.svg` is the window and launcher icon (`just icon`); the README header
  comes in light and dark. The earlier trace S stays in `assets/logo/trace-s/`.

- 🚧 **PLAT-8 Projects, tapes and sessions**: a tape is a named group of runs, a project holds tapes, devices,
  decoders, comments and its last layout. Each open project is a session in a tab, or in its own window. One
  timeline shows tracks of several tapes, aligned by time or by a marker (`sw_session`).
  - Done: the window holds one session, the command API behind its gate with the logged-in person as its first
    actor, on the host's clock (`scopewright/src/session.rs`, `sw_commands::SystemClock`).
  - Done: every widget takes its commands from the shared context (`sw_panels`).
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
  - Done: `session.project.suggest_path` names a free file in the projects folder after the first opened file, else the
    first role, and the date (`sw_commands/src/suggest.rs`).
  - Done: the bottom bar shows the session's size and whether it lies in RAM, in the untitled folder or saved; once
    spilled, a quiet item says where and offers Save as to a path filled with the suggested one. A spill says when on
    the session's clock and why (past `session.spill_bytes`, unsaved for `session.spill_idle`, asked, a file opened or a
    comparison), with the bytes it held, in a notice, that item and `session.current` (`SpillNote`); the log has
    `session.spilled`. The File menu has Save (Ctrl+S; for an untitled session it asks as Save as does, PLAT-67), Save as… (Ctrl+Shift+S, FILE-12), Open projects folder, Recent and Close session (Ctrl+W). Closing
    the session or the window with unsaved changes asks Save, Discard or Cancel, the app's one modal. A recording
    stopped at the RAM limit is a notice. The limits come from the settings and the machine's RAM, and follow a change
    of them. While a save runs, the bar's Jobs list shows how far it got, with no Cancel, the window works on, and
    closing the window waits for the save's end (`sw_session_ui/src/keep/`, `scopewright/src/app.rs`).
  - Done: the process holds up to `session.open_max` sessions (default 16, never past the contract's own bound,
    `sw_session_api::SESSIONS_MAX`), one per open project, apart from its own state: actors, gate, devices, hub,
    roles, UART lines and layouts (`sw_settings/src/session.rs`, `sw_commands/src/process.rs`, `state.rs`,
    `sessions.rs`). A call acts on its connection's session; a connection binds to the focused session when it
    arrives, and the person's tabs are more connections of the person (`Actors::also_on`). `session.list`,
    `current`, `attach` and `new` act; `session.open` opens a project in a session of its own, or attaches to the
    one that has it. `close` and `discard_and_close` end the caller's session, or start an untitled project in the
    only one. A session left empty closes unless a tab of the person is on it (`sw_commands/src/opening.rs`).
  - Done: a change feed follows its connection: once the connection moves, it goes on with the new session's
    changes (`sw_commands/src/following.rs`). A session opened, closed or saved under another name is
    `ChangeKind::Sessions`.
  - Done: a project another process writes opens read-only (`SessionInfo::read_only`). The gate refuses every
    change of it and every act on hardware; the view still moves. Its store follows the file, and the session reads
    its tapes again and tells its feed what grew (`sw_commands/src/read_only.rs`, `sw_capture::Captures::open_read`).
  - Done: `session.tab` keeps a tab of the caller on a session: a connection of its actor bound there, so an empty
    session stays open while the person looks at another. The tab ends with its session; a project opened from an
    empty session takes its place (`sw_commands/src/tabs.rs`).
  - Done: `session.similar` lists the open sessions with the same device and file track keys, Who tracks aside
    (`sw_commands/src/similar.rs`).
  - Done: a tab per open session at the top of the window, with its unsaved dot and a read-only tag; the panels
    draw the focused tab's session. A click focuses a tab, `+` opens a new session, a tab's close asks Save,
    Discard or Cancel when unsaved. A project opened again focuses its tab. The setting `projects.similar_opens`
    (`tab` or `compare`) says how a similar project opens; `compare` opens it compared with the similar sessions on
    one timeline (PLAT-32), in a tab tagged `compare` (`sw_session_ui/src/tabs/`, `sw_settings/src/projects.rs`).
    Tests: `scopewright/tests/it/tabs.rs`.
  - Done: a tab's menu moves its project to an OS window of its own, with its pages and panels, and back; closing
    that window brings it back too. The window calls on a connection of its own of the person
    (`Commands::window`, up to `WINDOWS_MAX`), so its panels draw its session while the main window shows another
    (`sw_api::Caller`). The main window keeps one tab, marks a tab shown elsewhere and raises its window on a click
    (`scopewright/src/window.rs`, `project_window.rs`, `sw_commands/src/window.rs`). Tests:
    `scopewright/tests/it/windows.rs`, `sw_commands/tests/it/windows.rs`.
  - Done: each project has its own colour, an index into the host's palette, kept as a user item of the project; a
    new session's default is picked among the colours the sessions open hold the fewest, lowest index first
    (`sw_items::colour`, `sw_session/src/colour.rs`, `sw_commands/src/colour.rs`). `session.set_colour` and a tab's
    menu change it; the colour bands the tab, with a menu entry per colour (`sw_session_ui/src/tabs/`). Tests:
    `sw_session/src/colour.rs`, `sw_commands/src/colour.rs`, `sw_commands/tests/it/sessions.rs`.
  - Done: through eventfull's project colours (TRK-22), the colour bands a comparison's lane heads and source
    badges too, read by `Commands::project_colour` across the open sessions (`sw_commands/src/colour.rs`,
    `sw_timeline_ui/src/lib.rs`). Tests: `scopewright/tests/it/tabs.rs`.
  - Done: a recording and an act on hardware go to the caller's session. A device stream is recorded by one session
    at a time; another asking for it gets `CaptureError::Taken`, naming the first (`sw_session_host/src/recorders.rs`).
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
    (`sw_settings/src/session.rs`, `sw_commands/src/sound.rs`).
  - Done: `session.tapes.extract` moves whole runs to a new tape as one entry of the caller; `session.history.undo`
    takes it back. After an undo, a redo or a revert each run follows its tape's item (`sw_session/src/extract.rs`,
    `sw_commands/src/extract.rs`).
  - A save without a recording closes the tapes' runs, and the next act opens a new run on tape 1. A close is
    refused while changes are unsaved. The timeline draws the focused session's store (`Commands::stores`).
  - Done: comments and markers are eventfull's own user items, put, changed and deleted as entries of the project
    track, each by its actor (`sw_session/src/items/`). An actor undoes its own entries; anyone reverts any entry.
    `session.threads.user_items` lists them. A discard of a saved project takes back the entries since its last save.
  - Done: a project keeps its own layout as a user item of its project track: its tabs in the main window with their
    tiles, and its own OS window with its place and tiles (`sw_items::layout::ProjectLayout`,
    `sw_session/src/layout.rs`, `scopewright/src/own_layout.rs` and `own_tabs.rs`). A save asks
    the shell's `Arranger` for it, waiting at most 2 s. A tab with tiles of several projects is kept with this
    project's and the shared ones.
  - Done: an opened project adds its tabs beside the tabs open and opens its own window; other projects' tiles stay.
    The main window's only project opens its window's tiles there (`sw_commands/src/layouts.rs`,
    `scopewright/src/app/opened.rs`). Tests: `sw_commands/tests/it/layouts.rs`,
    `scopewright/tests/it/project_layout.rs`.
  - Tests: `sw_commands/tests/it/project.rs`, `saving.rs`, `spilling.rs`, `sessions.rs`, `edits.rs`, `tapes.rs` and
    `memory.rs`, `sw_session/src/stored.rs`, `tape_tests.rs` and `items/tests.rs`, `scopewright/tests/it/layouts.rs`
    and `keep.rs`, `sw_timeline_ui/tests/it/main.rs`.
  - Missing: menu, palette and shortcut entries for open; the tab strip, a tab per session bound as its own
    connection of the person; markers in the window; the bar offering a large file a tape of its own. Comments are
    TL-11's. A measured rate is PLAT-26, a part of a run extracted is PLAT-27, a rate the device declares is PLAT-28.
- 🚧 **PLAT-9 Layouts**: save and load the whole arrangement by name: windows with size and monitor, tabs, tiles,
  widget state. Layouts are files. They name sources by role; pinning a role to one device is optional
  (`sw_layouts`). Done: layout files with their widgets, saved, loaded, exported and imported through the `layouts`
  commands.
  - Done: a layout keeps the roles a person named or pinned. A load takes them back; a pinned role waits for its
    device (`sw_layouts::NamedRole`, `Roles::want` in `sw_devices`, `sw_commands/src/layouts.rs`). Tests:
    `sw_commands/tests/it/layouts.rs`, `sw_devices/tests/it/main.rs`.
  - Done: a save asks the shell's `Arranger` for its arrangement, waiting at most 2 s; a load hands the layout's
    over (`sw_commands/src/layouts.rs`). Tests: `sw_commands/tests/it/layouts.rs`.
  - Done: the app keeps its layouts in its data folder, `layouts/` (`Session::on_files`). Test:
    `scopewright/tests/it/layouts.rs`.
  - Done: `layouts.widgets` lists the current layout's widgets; the app opens a tab for each one it gains, built
    from the kinds the `_ui` crates submit (`sw_panels::WidgetKind`, `sw_panels::Opener`). Tests:
    `sw_panels/src/opener.rs`, `sw_commands/tests/it/layouts.rs`.
  - Done: the app's arranger keeps the projects in OS windows of their own, by saved path, with where each window
    was; a load opens each one in a window again (`scopewright/src/arrange.rs`). Test:
    `scopewright/tests/it/windows.rs`.
  - Done: the arrangement holds the main window's tiles and widgets beside the project windows, as vhrd_egui's
    `Shell::arrangement` gives them; a load arranges them in place (`scopewright/src/arrange.rs`). The app answers a
    save's ask at its next frame. Test: `scopewright/tests/it/windows.rs`.
  - Missing: the panels in the arrangement; closing a tab closes its layout widget; the menu and palette entries.
- ✅ **PLAT-68 Tiles name their project**: while tiles of more than one project are open, each tile's head carries a
  band in its project's colour, named in its tooltip (vhrd_egui's `Widget::owner`). A view of a track belongs to the
  project that holds the track, the timeline to the project in front (`sw_timeline_ui/src/linked.rs` `Owned`). Test:
  `scopewright/tests/it/project_layout.rs`.
- 📋 **PLAT-10 Demo session**: a fake Portwright records into a session, so the app can be tried without a device.
  The empty session's *Try the demo* turns on with it.
- 📋 **PLAT-11 Captures page**: saved sessions and imported files, to open, compare and export.
- 📋 **PLAT-12 Library page**: decoders, register maps, DBC files, saved command lists and layout presets.
- 🚧 **PLAT-15 Own log**: the app logs to a logweaver project, `logs/scopewright` under its data folder
  (`~/.local/share/scopewright` on Linux). One file a day, kept for 14 days and up to 512 MiB in all. Code:
  `crates/product/scopewright/src/logging.rs`, `sw_paths::Folders::logs`. Tests: `tests/it/log.rs`.
  - Scopewright's crates log with `logweaver_marks`; what libraries report through `tracing` and `log` lands in the
    same run. `LOGWEAVER_LOG` selects what is recorded, `RUST_LOG` what the console prints; both start at info.
  - A second window logs to `logs/scopewright_1`. A log that cannot start is a warning in the app, never fatal.
  - Spans: each frame with its page, each check of the gate with path and ruling, each act written to a tape.
  - Calls held for a person, device calls and MCP tool calls are async spans (PLAT-16). A call's arguments are
    never logged.
  - Missing: `sw_worker` and `sw_serve` have no process of their own yet; each sets up its log with its `main`
    (DEC-1, AI-6).
- ✅ **PLAT-16 Async spans**: a call held for a person, a device call and an MCP tool call each run as a logweaver
  async span, held across its `.await`; a call that is given up or cancelled drops its span and records as dropped.
  Code: `marks.rs`, `held.rs`, `acting.rs` in `sw_commands`; `marks.rs`, `server.rs` in `sw_mcp`. Tests:
  `tests/it/marks.rs` in both.
- 📋 **PLAT-17 Own log on the timeline**: Scopewright opens its own log as a tape through `logweaver_decoder`. `later`
- ✅ **PLAT-18 Layered settings**: settings come from the defaults, `/etc/scopewright/scopewright.toml`,
  `~/.config/scopewright/scopewright.toml`, the nearest project `scopewright.toml` (or `--config FILE`), the
  `SCOPEWRIGHT_*` variables and `--set KEY=VALUE`, the later over the earlier. They load through vhrd_cli's
  `vc_settings`; `sw_settings` declares them, each with its default and doc line (`Settings`, `McpSettings`).
  - `scopewright config show [KEY] [--origin] [--json]` prints them with where each value came from;
    `config schema` prints the JSON Schema; `check` refuses unknown keys and bad values (`scopewright/src/config.rs`).
  - The window starts without a bad value and says so in the bottom bar. Settings > Agents shows each setting with
    its origin and writes a change into the user file, keeping its comments; a setting a later layer decides is off
    with the reason; the rows are vhrd_egui's `ve_settings` (`scopewright/src/settings.rs`). A change to `mcp`
    opens the agents' socket again.
- ✅ **PLAT-19 Session time across starts**: each session records on a clock of its own, keyed by the session's
  record, and anchors its tick 0 to UTC: every run carries the map, and the project keeps it as a map segment. An
  opened project places the tapes, acts and comments of earlier sessions on the new session's clock through those
  anchors, so tapes of different days lie apart by their wall time. Code: `sw_capture/src/clocks.rs`
  (`SessionClock`, `Placement`), `sw_session/src/stored.rs`, `sw_commands/src/clock.rs` (`wall_zero`).
  - A project saved before has its runs on the old shared host clock and no anchor. Its anchor is estimated once
    from the file's time, as when its last run ended, and kept in the project. `TapeInfo.estimated` and the lane's
    note say so (`sw_timeline_ui`, `estimated_note`).
  - Tests: `sw_commands/tests/it/clocks.rs` with a project file 0.22 wrote (`tests/fixtures/project-0.22.wwt`),
    `sw_capture/tests/it/main.rs`.
- ✅ **PLAT-20 Untitled recovery**: a spilled untitled project stays in `untitled/` after a quit or a crash. At
  start, `recovery::scan` removes those without tapes or user items and those left `session.untitled_keep_days`
  or more (14 by default), each logged, and keeps the rest as `Recoverable`s on the process
  (`sw_commands/src/recovery.rs`, `lib.rs`, `process.rs`).
  - `session.untitled` lists them; `session.open` opens one back, still untitled (PLAT-67), and drops it from the
    list; `session.discard_untitled` removes one unopened (`sw_commands/src/session.rs`, `opening.rs`).
  - The bottom bar's `session.untitled` item names how many; a click opens a popover listing each with its name,
    size and age, Open and Discard (`sw_session_ui/src/recover`).
  - Tests: `sw_commands/src/recovery.rs` (empty, old, not-a-project), `sw_commands/tests/it/recover.rs`,
    `scopewright/tests/it/recover.rs` (kittest: opens one back from the bar).
- ✅ **PLAT-21 Tool panels**: Sources and Agents are tools at the foot of the left panel's rail (vhrd_egui CHR-37),
  drawn pressed while open; one is open at a time. The open tool fills the left panel, since no page has a panel
  of its own yet. A fresh layout picks Sources on the rail, and a click opens it; a saved one keeps its open tool.
  - The Agents tool draws the Agents panel itself: the waiting calls with their answers, actors, grants, the
    policy and the stop. The Agents widget shows the same in the centre, from the open-widget menu.
  - Code: `crates/product/scopewright/src/app.rs`, `src/pages.rs` (`tools`). Tests: `tests/it/pages.rs`,
    `tests/it/agents.rs`, snapshots `tests/snapshots/sources_tool.png` and `agents_tool.png`.
- 🐛 **PLAT-24 Track-less tape placement**: a run with no track names no clock, so an opened project
  shows it where its own session put it, not by wall time (PLAT-19). Code: `sw_session/src/stored.rs` (`closed_run`).
- 📋 **PLAT-25 Save as while recording, from disk**: `session.project.save_as` of a project opened from a file closes its
  runs, so it is refused while a recording runs. It waits for eventfull to transfer a project with open runs
  (CORE-182; `sw_commands/src/saving.rs`).
- 📋 **PLAT-26 Heavy rate measured**: a lane of tape 1 that writes more than the setting `session.heavy_rate` moves
  to a tape of its own while it records. Needs a byte-rate unit type. Today only `RecordOnto::Own` declares it.
- 📋 **PLAT-27 Extract part of a run**: `session.tapes.extract` moves whole runs today and refuses a run with a
  track not named (`SessionError::PartOfRun`). Moving some tracks needs eventfull to split a run's tracks.
- 📋 **PLAT-28 Rate declared by the device**: a device stream states its data rate, so a heavy stream starts on a
  tape of its own without the caller naming it.
- ✅ **PLAT-30 A spill stalls the window**: a spill to the untitled folder wrote the store with the project's lock
  held, and the window's read of the session (`session.current`) waited on that lock, so frames stopped until the
  spill ended.
  - Done: the spill copies on a task of its own and takes the project's lock only to pick its folder and to settle
    there (`sw_commands/src/spilling.rs`). Tests: `sw_commands/tests/it/spilling.rs`, `scopewright/tests/it/keep.rs`.
- ✅ **PLAT-31 Page snapshots follow the wall clock**: `pages.rs`'s `page_snapshots` and
  `the_empty_timeline_offers_the_ways_to_start` drew the empty timeline's ruler at the system clock's time
  (`Session::new`), so its labels, and the snapshots, changed with the time of day.
  - Done: fixed by 94634a4, which holds the session clock in the page snapshots (`tests/it/pages.rs`).
- ✅ **PLAT-32 Comparison of projects**: several projects on one timeline, lined up, each in lanes of its own;
  layers inside one project still merge (TRK-21). `session.compare` makes `<a>-vs-<b>.compare.wwt` in the projects
  folder: an eventfull project with no runs that attaches the compared projects (CORE-168), holds their alignment as
  map segments and the view's layout as its item (`eventfull_view::Layout`, each project kept apart). A session in
  RAM spills first; its bar says why (`Storage::compared`). It opens in a session of its own with a tab, and each
  compared session keeps a tab; opening the file opens its projects or finds their sessions. Alignment: wall time,
  start, a marker in each, or a MapFit over two tracks' events; `session.align` writes only the segments that move,
  undone as any entry. A marker, comment or analysis on one project's tracks goes to that project's session as an
  unsaved change; a ruler marker and a comment on two projects stay in the comparison. A follower takes what the
  compared sessions add. The timeline draws the comparison's layout and keeps a change of it with
  `session.set_layout`; its tab is named `<a>-vs-<b>` and tagged `compare`. Code: `sw_commands/src/compare.rs`,
  `sw_session/src/compare.rs`, `sw_capture/src/compare.rs`, `sw_session_api/src/compare.rs`,
  `sw_timeline_ui/src/compared.rs`. Tests: `sw_commands/tests/it/compare.rs`, `scopewright/tests/it/tabs.rs`.
- 🐛 **PLAT-33 Compared project moved**: `session.project.save_as` of a compared project moves its store, and the
  comparison still references the old path until it is relinked (`Store::relink`). Code: `sw_commands/src/compare.rs`.
- 🐛 **PLAT-34 Shadowed map tracks**: two compared projects of the same device share track ids, so their map tracks
  hide each other's (TRK-21). A comparison places each project's anchored clocks by manual segments instead; a clock
  only a map track anchors stays unplaced (`sw_capture/src/compare.rs`).
- ✅ **PLAT-35 One clock after close**: a session closed after a save went on untitled on the saved project's
  clock, so the two could not be compared (`CompareError::SharedClock`).
  - Done: the new untitled project gets a clock of its own, mixed from the session's record and how many stores it
    has held (`sw_commands/src/project.rs`, `fresh`). Tests: `sw_commands/tests/it/compare.rs`.
- ✅ **PLAT-36 Comparison lanes flip**: the timeline drew the compared projects' lanes in either order from run to
  run, so the `tabs_comparison` snapshot of `scopewright/tests/it/tabs.rs` failed most runs (5 of 6 on next 6f636dd).
  - Done: eventfull's `Apart` tie-broke lanes on the projects' random ids; eventfull 0.108.0 keeps attach order
    instead (eventfull TRK-21). Repinned Cargo.lock. Test:
    `comparing_the_same_two_projects_draws_their_lanes_in_the_same_order_every_time` in `tabs.rs`.
- ✅ **PLAT-39 RAM limit mode**: `session.memory_full` says what a session in RAM does at `session.memory_max`: stop
  the recording (the default), or drop the oldest data and go on. Dropped stretches read as evicted holes and stay
  holes in a spill and a save; a spilled session keeps every piece. A forecast from the fill rate of the last half
  minute of a recording tells when the limit is due, once within `session.memory_warn` (default 300 s, 0 for
  never).
  - Done: the store drops through eventfull's dropping `MemoryBound` (`sw_capture`, `Captures::kept`); the keeper
    samples the fill and forecasts (`sw_session_host/src/fill.rs`, `sw_commands/src/memory.rs`). `session.current` tells
    `at_limit`, `dropped` and `full_in`; contract version 34. The log has `session.memory_dropping`.
  - Done: the bottom bar's readout shows how full the limit is ("RAM 45%"). An item on the bar's left says what
    happens at the limit, when it is due, or how much was dropped; its popover offers Save as and Spill to disk. A
    notice tells the forecast and the first drop (`sw_session_ui/src/keep/ram.rs`).
  - Tests: `sw_commands/tests/it/memory.rs` (both modes at the limit, a spill and save after drops, the forecast,
    defaults off), `fill.rs`, `ram.rs`, `scopewright/tests/it/keep.rs`.
- ✅ **PLAT-54 Project as one file**: a project on disk is its file `<name>.wwt` and the folder `<name>.files/` of its
  stream files beside it. Save, save as, spill, recovery, rename, copy, Recent and the start's move of projects
  (PLAT-46) treat the two as one project. A project kept as a folder of pieces, as 0.28 and earlier saved them, opens
  as any other; its first save with no recording running joins the pieces into one file under its name, reads it back
  and puts the folder in the system's trash. A save as joins it first. A join that fails leaves the folder as it was.
  - Code: `sw_capture/src/project_file.rs`, `sw_commands/src/joining.rs`, `saving.rs`, `recovery.rs`,
    `sw_paths` (`Trash`, `migrate.rs`).
  - Tests: `sw_commands/tests/it/joining.rs` (a folder of two pieces saved and saved as; a real folder project named
    by `SCOPEWRIGHT_FOLDER_PROJECT`, ignored without it), `tests/it/big.rs` (a 700 MB sound import saved as one file,
    ignored as heavy), `sw_paths/src/migrate.rs`, `sw_capture/src/project_file.rs`.
- ✅ **PLAT-41 Contracts numbered per release**: a contract crate keeps its working schema in
  `schema/unreleased.json`, without a version; sessions write it. `just release-files`, which `perch release` runs
  after its bump, numbers each changed one: `VERSION` + 1 and `schema/v{N}.json`. Unchanged, `VERSION` stays. It
  also saves the API snapshots.
  - Done: `sw_api/tests/it/release.rs` (`release_files`, run with `SW_RELEASE_FILES=1`; scratch-release tests); the
    schema test writes `unreleased.json` (`schema.rs`).
- ✅ **PLAT-42 Tests against a library commit**: `just test-against LIB REV` runs the full tests with LIB moved to
  REV in Cargo.lock. LIB is eventfull, vhrd_egui, wire_weaver, or any crate of a git dependency. Crates named after
  REV move the git dependencies LIB shares to their newest commit. Cargo moves only the part LIB uses, and nextest
  refuses a repo at two commits. A library runs it in a check checkout before its release tag (`justfile`).
- ✅ **PLAT-66 Test coverage**: `just coverage` runs the nextest suite under cargo-llvm-cov, without the doctests
  (their coverage needs nightly). It writes `target/coverage/lcov.info`, the HTML report in `target/coverage/html`
  and the line coverage per crate as a Markdown table in `target/coverage/summary.md`, made by eventfull's
  `eventfull-coverage` from the commit Cargo.lock pins. CI's coverage job, on pushes to next and main and on pull
  requests, puts the table in the run's summary and keeps the lcov file as an artifact. No outside service, no
  threshold that fails the run (`justfile`, `.github/workflows/ci.yml`).
- ✅ **AI-1 Command API**: every action is a command of one wire_weaver API (`sw_api`), with a typed input, a typed
  result and an effect. The panels, the palette, the command line and MCP all call it (`sw_commands`). The shared
  types (`sw_api_types`), the seven areas' traits (`crates/contracts/sw_*_api`) and the root `ScopewrightApi` with
  the device mounts. A JSON round trip checks every command, and `sw_api/schema/` holds their schema
  (`sw_api/tests/it`). `sw_commands` serves the root behind the gate (`Served`) and mounts devices by role
  (`devices.<role>`); the areas it does not serve yet are AI-7.
- ✅ **AI-22 Session API levels**: the `session` area holds the process's sessions and one level per concern of
  the caller's session, each name without its area's prefix (`sw_session_api`, `sw_commands/src/session/`).
  - Done: `session.jobs` (`list`, `one`, `cancel`), `session.history` (`undo`, `redo`, `revert`, `changes`).
  - Done: `session.project` (`save`, `save_as`, `suggest_path`, `spill`, `close`, `discard_and_close`, `storage`):
    the RAM state left `SessionInfo` for `storage`.
  - Done: `session.tapes` (`list`, `rename`, `open_sound`, `open_file`, `open_file_onto`, `file_time`,
    `remove_file_run`, `extract`, `remove`).
  - Done: `session.sources` (`list`, `attach_decoder`, `detach_decoder`).
  - Done: `session.threads` (`list`, `user_items`, `comment`, `reply`, `resolve`, `edit`, `add_targets`,
    `remove_target`, `edit_items`, `delete_items`).
  - Done: `session.analyses` (`start`, `list`, `drop`, `keep`, `offers`, `presets`): a spectrogram, bursts and a
    rate are kinds of one `start`, and `capture.analyses` moved to `offers`. A job of every kind is
    `session.analyses.start`, and a preset names its kind.
  - Done: the MCP `list` names each area and level with its summary before its commands
    (`sw_mcp/src/catalogue.rs`). Tests: `sw_mcp/tests/it/catalogue.rs`, each level's in `sw_commands/tests/it`.
- ✅ **AI-2 MCP**: list, describe, query, execute and batch over the command API by dotted path, devices included
  (`sw_mcp`). The schema and the JSON come from the API's model through `ww_json`, nothing per command. Each
  session is an agent actor, and every call goes through the gate as it. A held call reports its approval as
  progress, and a reply over 64 KiB is refused (`sw_mcp/tests/it`). A page of the list holds up to 1000 commands,
  a batch up to 256 calls; the three limits are settings (`sw_settings::McpSettings`).
- ✅ **AI-3 Policies by effect**: per actor, device and effect, a command runs, asks or is refused. A person may
  approve one action, grant a device for the session, or let an agent run fully on its own.
  - The policy, grants, approvals held up to 5 minutes, the stop switch and path confinement live in `sw_actors`.
    The gate asks them on every call (`sw_commands/src/gate.rs`, `held.rs`).
  - The Agents panel, the Agents tool and a widget, answers waiting calls, lists actors and grants, edits the policy
    and holds the one stop button (`sw_actors_ui`, PLAT-21).
  - A call that starts to wait wakes the window: the Agents tool on the rail counts and blinks, and the bottom bar
    names the call (`sw_actors_ui/src/waiting.rs`).
  - Command-api.md section 7 runs as a test (`sw_commands/tests/it`, `sw_actors_ui/tests/it`).
- 🚧 **AI-4 Who track**: every action on hardware, with its actor, on the timeline next to what followed. A passive
  capture has none. Done: each device call that acts lands as an act with its actor, approver, authority and
  outcome on the Who track of the tape, or of a bench tape outside a recording (`sw_session/src/tapes.rs`,
  `sw_commands/src/acting.rs`); `actors.acts` reads them. The acts are spans in the store (AI-8). A send into a
  sink is one act; its items pass the gate one by one (`sw_commands/tests/it/held.rs`).
- 🚧 **AI-5 Shared view**: selection, cursors and visible range belong to the session, so an agent sees what the
  person sees and can point at items.
  - Done: the view and the presence of actors (`sw_session/src/view.rs`). An agent points at any time but moves the
    view only while the person follows it.
  - Done: `view.follow` switches that, for a person alone, and the presence tells who is followed. `view.mark` puts a
    marker in the project (PLAT-8). Tests: `sw_commands/tests/it/view.rs` and `edits.rs`.
  - Done: where the timeline's cursor rests is the view's playhead (`sw_timeline_ui/src/cursor.rs`), so File, Import
    places a file at it. Test: `sw_timeline_ui/tests/it/cursor.rs`.
  - Missing: the rest of the view in the timeline, and a switch to follow there.
- 📋 **AI-6 Headless host**: `scopewright serve` holds a session without a window for benches and CI, with the same
  MCP face. Portwright's MCP server at launch (`sw_serve`).
- 🚧 **AI-7 Areas served**: `sw_commands` serves `session`, `capture`, `hub`, `view`, `layouts` and `library` through
  the domain crates.
  - Done: `view`, `layouts` and `hub` (`sw_commands/src/view.rs`, `layouts.rs`, `hub.rs`).
  - Done: `session` lists the one session, its tapes and its jobs, renames and removes tapes (`session.rs`).
    `capture` records, gives the recording state, stops a recording and reads tracks (`capture.rs`, `record.rs`,
    `read/`).
  - Done: `session` opens and saves projects, edits and lists their comments and markers, and takes edits back
    (`project.rs`, `edits.rs`).
  - Done: `session.sources.list` lists the streams of every device under a role (`sources.rs`).
  - Missing: commands that wait for their feature answer `unimplemented` and name it in a `TODO`: those of
    decoders wait for DEC-1.
  - Missing: `library` waits for the decoder contract and a register-map model (PLAT-12).
- 🚧 **AI-8 Who track on the timeline**: the acts kept in the eventfull store as spans of the Who track, drawn on
  the timeline next to the tracks they touched.
  - Done: each tape is a run of the session's store in memory (`sw_capture::Captures`).
  - Done: an act is a `sw_items::act` span on its actor's track, labelled Who, the actor named in the store
    (`sw_session/src/who.rs`). `actors.acts` reads them back from the store.
  - Done: the stored act is `sw_items::act::Act`, its own type on wire line `w1.1` with an API snapshot and an
    evolution test (`sw_items/tests/it`). The call API's `ActView` stays on `w0`; `who.rs` converts.
  - Done: the timeline panel draws each act on its actor's lane, named by its command, coloured by its outcome
    (`sw_session/src/describe.rs`, AI-20). Its tooltip says who acted, on what authority, with which arguments and
    effects.
  - Missing: each actor's lane beside the device tracks its acts touched.
- ✅ **AI-13 Actors change feed**: the Agents panel follows `session.history.changes` and reads the actors area when an
  approval, a grant, an actor or the policy changed (`sw_actors_ui`, `sw_panels/src/changes.rs`).
  - The end of a timed grant or of a waiting call is no change: the panel reads again at that time.
  - A feed that ended or was refused is opened again after a second, and the area read anew.
  - Tests: `sw_actors_ui/tests/it/follow.rs`, `sw_panels/src/changes.rs`.
- ✅ **AI-9 Agent file reach**: the file commands (open, save as, export, import) pass an agent's paths through
  `sw_actors::confine`; a person's path is used as given. An agent's relative path lies in the app's folder for the
  command. Two settings say how far it reaches (`sw_settings/src/agents.rs`):
  - `agents.read_anywhere`, on by default: an agent opens any file the user can read, a project, a sound file or a
    layout to import. Off, it reads only inside the app's folders.
  - `agents.write_anywhere`, off by default: a save as and an export stay inside the app's folders. An absolute
    path, a `..` or a link out of the folder, also one that leads nowhere, is refused. On, it writes anywhere.
  - The section is used whole or not at all: one that a project file sets, or with a key this version does not know,
    is held, and an agent then reads and writes only inside the app's folders.
  - Layout export and import use the layouts folder (`sw_commands/src/layouts.rs`), sound files the sounds folder.
  - Project open and save-as use `<data>/projects`; a path without an extension gets `.wwt`. Without
    `agents.read_anywhere`, a project that refers to a project outside the folder (eventfull run references) does
    not open for an agent. The untitled projects stay out of an agent's reach whatever the settings: they hold other
    sessions' unsaved data (`sw_commands/src/project.rs`). A save writes the file the project was opened from.
  - Tests: `sw_actors/src/paths.rs`, `sw_settings/src/lib.rs`,
    `sw_commands/tests/it/{project,sound,layouts,files}.rs`.
- ✅ **AI-10 Change feed**: `session.history.changes` streams what changed in the session, never the data. It resumes
  from a cursor; a resume from before the kept changes starts with a gap (`sw_session/src/changes.rs`,
  `sw_commands/src/feed.rs`).
  - Every area served notes its changes: tapes, recording and acts, comments and markers, the view, the layouts, the
    devices and roles, the actors, grants and approvals. A policy change counts as one of the actors. A refused call,
    or one that changes nothing, is no change.
  - Appends to one track fold into one change per 250 ms.
  - The sources change as a device under a role comes, goes or serves another API (`sw_commands/src/sources.rs`).
- ✅ **AI-11 Streams over MCP**: an agent follows a stream or feeds a sink by path, through the gate with its
  policy and acts (`sw_mcp/src/streams.rs`).
  - `follow` takes a stream's items for up to 30 s or 1000 items. A counted or reliable stream,
    `session.history.changes` among them, answers each item at its position, its gaps and a cursor; `from` goes on from
    it.
  - `follow` opens only streams that only read. `send` writes up to 256 items into a sink; each item passes the gate.
  - Tests: `sw_mcp/tests/it/streams.rs`, against `sw_fake_device::FakeNumbers`.
- ✅ **AI-12 MCP hosted**: a running Scopewright takes agents over MCP. `claude mcp add scopewright -- scopewright mcp`
  connects Claude Code.
  - Each window listens on a socket of its own, `ww/scopewright/mcp_N.sock` in the user's runtime folder
    (`sw_serve/src/host.rs`). The setting `mcp.socket` turns it off; it is on by default.
  - Only the same user gets in: a folder of mode 0700, a socket of mode 0600, the peer's user checked at each accept.
    On Windows it is a named pipe with that user as its one access entry.
  - Each connection is an agent actor of its own, behind the gate with its policies and approvals.
  - `scopewright mcp` carries stdio to a window's socket (`sw_serve/src/bridge.rs`). It holds no session, so it has
    no way around the gate.
  - Bounds: 32 sessions at once, 30 s to open one, 1 MiB a message.
  - Tests: `sw_serve/tests/it`, `scopewright/tests/it/agents_socket.rs`.
- ✅ **AI-21 Analyses offers**: `session.analyses.offers(track)` answers the exact entries a track's lane menu offers:
  its own settings and Remove where it holds a result, and Analyse ▸ Spectrogram, Bursts, Table and Histogram where the
  track takes them.
  - Done: the menu's logic moved out of `sw_timeline_ui` into `sw_jobs::offers`, pure and UI-independent
    (`sw_jobs/src/offers.rs`, `bursts.rs`, `rate.rs`, `spectrogram.rs`); the panel and the command both call it.
  - Done: the wire type `AnalysisOffer` and the command sit in `sw_session_api/src/analyses.rs` and
    `sw_commands/src/session/analyses.rs`; `capture.analyses` moved there (AI-22).
  - Test: `sw_commands/tests/it/analyses.rs` proves a sound track's answer equals what `sw_jobs::offers::of` gives
    the lane menu.
- ✅ **AI-20 Items told once**: the crate that owns an item type tells its items through one `Describe`
  (`sw_capture/src/describing.rs`): a line, a short label, a class, the rows of its details and its fields. The
  timeline draws them (`sw_timeline_ui/src/described.rs`) and `capture.items` answers with them
  (`sw_reader/src/value.rs`): an agent reads an item in the line its tooltip is titled with.
  - Describers: acts (`sw_session/src/describe.rs`), I2C calls (`sw_i2c/src/describe.rs`), UART chunks
    (`sw_uart/src/describe.rs`) and bursts (`sw_jobs/src/describe.rs`); `sw_commands/src/describe.rs` registers them.
  - Tests: each describer's unit tests; `sw_timeline_ui/tests/it/i2c.rs` reads a transaction over MCP and in its
    tooltip.

## Devices (`DEV`)

- ✅ **DEV-1 Device list**: devices found through the WireWeaver hub and directly (DEV-8), with role, label, serial
  number, firmware, state and route; identify a device by its LEDs; connect and disconnect.
  - The Devices panel, which the Devices page always holds (`sw_devices_ui`). Every action is a `hub` command
    (`sw_commands/src/hub.rs`). It follows the devices live (DEV-12).
  - The port over wire_weaver's device list (`sw_devices/src/ww_hub`). No hub is started to list or open a device.
  - Roles are named on arrival, `pw0`, `pw1` and on; an open device is mounted under the role it has then
    (`sw_devices/src/roles.rs`).
- 📋 **DEV-2 Device info**: firmware, board, last reset, counters, device log.
- 📋 **DEV-3 Device settings**: read, edit and reset the settings a device declares.
- 📋 **DEV-4 Firmware update** over the device's own update interface.
- ✅ **DEV-5 Generic device view**: the API tree from introspection; call any method, read and write any property,
  watch any stream.
  - Open API on a device's card opens it as a tab of kind `device-api` through `layouts.open_widget`
    (`sw_devices_ui/src/list.rs`, `sw_tree_ui/src/widget.rs`).
  - The model and every request by role through the gate (`sw_tree`). The drawing is split by concern in
    `sw_tree_ui/src`. The tree, its arrays stacked or unrolled: `level.rs`, `label.rs`. Call forms: `method.rs`,
    `editor.rs`. Reads and writes: `property.rs`. Watches and sinks: `stream.rs`, `watching.rs`. Effects:
    `effects.rs`. Answers as Rust expressions or debug: `outcome.rs`.
  - A trait that a `_ui` crate shows on its own offers its dedicated view, for one element, all of an array or every
    place at once (`dedicated.rs`).
- 🚧 **DEV-6 Device clock**: device time mapped onto the host clock, so tracks of several devices align.
  - Done: a recording reads each device's clock once, at its start (`sw_clock`, `sw_devices/src/clock.rs`).
  - Missing: the drift of the device's crystal, followed while the recording runs.
- 📋 **DEV-7 Devices in the browser**: a device's own start page reaches it over same-origin WebSocket. The https
  page reaches it over WebUSB in Chromium. The bundle picks the transport at start.
- ✅ **DEV-8 Devices without a hub**: the list shows every device reachable, through the hub while it runs and directly
  on USB, the LAN and in this process, live. A line above the list names where it looks; RTT is off there with its
  reason (DEV-16).
  - wire_weaver's `DeviceList` and its watch (`sw_devices/src/ww_hub/mod.rs`, `list.rs`); a device reached only
    directly opens directly (`device.rs`). `hub.sources` tells where (`sw_devices_api`, `sw_commands/src/hub.rs`).
  - The sources line: `sw_devices_ui/src/sources.rs`.
  - Tests: `sw_devices/tests/it/ww_hub.rs`, `sw_commands/tests/it/hub.rs`, `sw_devices_ui/tests/it/hub.rs`.
- ✅ **DEV-9 Move a device**: an open device moves from direct to the hub and back from its card, its route shown. A
  refused move shows its error, naming the programs that use the device. Only a move into the hub starts a hub.
  - `hub.move_to` with `MoveError` (`sw_devices_api`), `HubArea::move_to` (`sw_commands/src/hub.rs`), wire_weaver's
    `move_to_hub` and `move_to_direct` (`sw_devices/src/ww_hub/device.rs`). A USB device opens directly, the hub
    taking it only on a move: by its serial number, or by its port when it has none (`usb_key`, `usb_direct`).
  - The Move button: `sw_devices_ui/src/list.rs`. Tests: `sw_devices/tests/it/ww_hub.rs`, `sw_commands/tests/it/hub.rs`,
    `sw_devices_ui/tests/it/list.rs`, snapshot `devices.png`.
- ✅ **DEV-10 Short product names**: roles take the short name a device's API declares, `pw0` and `pw1` for
  Portwrights; a device without one takes its product's name, `portwright0`. A role a person gave stays.
  - `ApiInfo.short_name` from wire_weaver's list (`sw_devices/src/ww_hub/list.rs`); the names in
    `sw_devices/src/roles.rs`. Tests: `sw_devices/tests/it/main.rs`, `sw_devices_ui/tests/it/list.rs`.
- ✅ **DEV-11 Remove a role**: a command and a button that take a role out of the session. A role a person gave stays
  without a device when the device gets another name, until removed.
  - `hub.remove` (`sw_devices_api`, `Roles::remove` in `sw_devices`, `HubArea::remove` in `sw_commands`).
  - The Remove button in "Roles without a device" (`sw_devices_ui/src/roles.rs`). Tests: `sw_devices/tests/it/main.rs`,
    `sw_commands/tests/it/hub.rs`, `sw_devices_ui/tests/it/list.rs`.
- ✅ **DEV-12 Devices follow the changes**: the Devices panel reads the devices again when `session.history.changes`
  tells of a change of the devices or roles: a device plugged in or out, the hub gone or back.
  - The port tells its followers each listing, with where it looked, and `None` while the devices cannot be read
    (`sw_devices/src/port.rs`, `ww_hub/mod.rs`); the session notes either as a change of the devices
    (`sw_commands/src/hub.rs`). The panel: `sw_devices_ui/src/lib.rs`.
  - Tests: `sw_devices/tests/it/ww_hub.rs`, `sw_commands/tests/it/changes.rs`, `sw_devices_ui/tests/it/hub.rs`,
    `scopewright/tests/it/devices.rs`.
- ✅ **DEV-14 Device API view follows its role** (bug, fixed): the view opened while its device is away says "No device
  connected as ROLE, waiting" and opens the device by itself once it is connected.
  - Cause: the hub lists a device as open before `hub.connect` mounts it, so a view that read on that change found
    the role empty and read nothing after. Each mount or unmount is now a change of the devices
    (`sw_commands/src/hub.rs`).
  - A device that goes ends its watches; its open places stay for its return, forgotten only for another API
    (`sw_tree_ui/src/panel.rs`).
  - Tests: `sw_commands/tests/it/changes.rs`, `sw_tree_ui/tests/it/tree.rs`, `scopewright/tests/it/devices.rs`.
- ✅ **DEV-15 Device API view stays in view** (bug, fixed): after calls, a sideways scroll and Unroll, the view
  showed blank space with nothing to click.
  - Cause: a row wider than the tile (a long signature, an answer after it) overflowed, so the frame's fallback
    scrolled the whole tree sideways, header included; the short rows, every folded trait after Unroll, lay left
    of the view. Rows and the header now wrap at the view's width (`sw_tree_ui/src/level.rs`, `header.rs`).
  - Test: `scopewright/tests/it/devices.rs`, snapshot `device_api_unrolled.png`.
- 📋 **DEV-16 Debug probes without a hub**: the list finds devices on RTT debug probes itself, as it does USB. Today
  they show only through a running hub. Costs wire_weaver's `rtt` feature: probe-rs, 142 more crates, and on macOS
  the C bindings `io-kit-sys` and `core-foundation-sys` (already in the graph through nusb).
- ✅ **DEV-17 Open API connects its device** (bug, fixed): Open API on a device not yet connected showed "No device
  connected" with a Reconnect button; now it connects the device itself, the step Reconnect took, and shows its API.
  - Cause: the command only opened the generic view (`layouts.open_widget`); it never called `hub.connect`.
  - `open_api` now calls `hub.connect` before `layouts.open_widget` (`sw_devices_ui/src/model.rs`). Reconnect stays
    for a device that drops after the view opened.
  - Test: `scopewright/tests/it/devices.rs`.

- ✅ **DEV-18 Discover the LAN on demand**: on Windows the app opens no network socket at start, so the firewall does
  not ask then. Discover on the Devices panel's sources line starts the search of the local network (mDNS, UDP port
  5353), and the firewall asks with it. Elsewhere the search starts with the app; Discover retries one that failed.
  - `hub.discover` and `DeviceSources.discover` (`sw_devices_api`, `sw_commands/src/hub.rs`). `LanStart` picks when
    the search starts; the port then watches a device list with the LAN (`sw_devices/src/ww_hub/mod.rs`). Windows
    takes `LanStart::OnDiscover` in `Session::find_devices` (`scopewright/src/session.rs`).
  - The button: `sw_devices_ui/src/sources.rs`. Tests: `sw_devices/tests/it/ww_hub.rs`, `sw_commands/tests/it/hub.rs`,
    `sw_commands/tests/it/ww_hub.rs`, `sw_devices_ui/tests/it/hub.rs`.
- 🚧 **DEV-19 Sound cards as devices**: each capture endpoint of a sound card is listed beside the hub's devices and
  opened as a mount of eventfull's `AudioInputApi`, so the generic view and agents read its probe, state and notices
  and set its format, period and hardware setup. `capture.record` takes its `samples` stream: the take runs on a
  thread through `eventfull_audio_record` and joins the recording's tape as a run of its own, what it tells served
  with the endpoint's notices. On Windows the app lists them through WASAPI exclusive, on Linux through ALSA `hw:`
  devices (eventfull AUD-10), taking the card from PipeWire through the device reservation while a take runs. Its
  dedicated view is the audio input panel (DEV-20).
  - `SoundPort` wraps the hub's port: key `sound:<endpoint id>`, product the device's name, location the endpoint's;
    a recording reaches the open endpoint through `HubPort::sound` (`sw_devices/src/sound.rs`). A take opens through
    the server's metered open, so every client reads its levels, counters and clock fit; each endpoint's server
    probes again as the system tells changes (eventfull AUD-8).
  - The take: `sw_commands/src/sound_take.rs`, `sw_capture/src/sound.rs`; its sound item `sw_sound/src/card.rs`.
  - Tests: `sw_devices/tests/it/sound.rs`, `sw_capture/tests/it/sound.rs`, `sw_commands/tests/it/sound_card.rs` on
    eventfull's `FakeInput`; on the card's PC, `scopewright/tests/it/sound_card.rs` records the UMC202HD (ignored).
  - The backend: `eventfull_audio_wasapi` on Windows, `eventfull_audio_alsa` on Linux, in `with_sound`
    (`scopewright/src/session.rs`). Elsewhere eventfull's `NoBackend` (AUD-9) lists none and says why: macOS has no
    backend yet, and a browser opens no sound card (`NoDevices` under it on wasm32, `sw_devices/src/none.rs`).
  - The `sound` source on the Devices page: on with its backend, else off with the reason (`DeviceSources.sound`,
    `sw_devices_ui/src/sources.rs`). The cards of every backend sit in the *Sound cards* group, its notices above
    them; while none is listed, it says why and "Audio input…" opens the panel (`sw_devices_ui/src/sound.rs`). A
    Remote Desktop session says so too, above the cards: Windows gives it Remote Audio, not this PC's own (eventfull
    AUD-12). Tests: `sw_devices/tests/it/sound.rs`, `sw_commands/tests/it/sound_card.rs`,
    `sw_devices_ui/tests/it/sound.rs`, `scopewright/tests/it/devices.rs`.
  - A known root trait opens as the whole device (`sw_tree/src/walk.rs`).
- ✅ **DEV-20 Audio input panel**: the `audio-input` view, the dedicated view of `AudioInputApi`, draws one role's
  sound card as the design in `prj/P2482-scopewright/design/audio-input-ui/` does: header with phase and notices,
  then folds for the input, the probe (formats taken, rate notes, offers), the recording settings (format, period,
  device gain and mute, the hardware setup), the recording (Record and Stop, levels, clock fit, stream, continuity
  counters) and the notices, each with the system settings page to open (native only, for a card the session's own
  process serves, from a named thread). Everything comes from the card's API: the card reread every 2 s and on device
  changes, its readings every 250 ms while it records.
  - The model: `sw_audio_in` (`read.rs` card and readings, `act.rs` requests, `phase.rs`, `words.rs`).
  - The panel: `sw_audio_in_ui` (`panel.rs` feeds, `view.rs` draw, a module per fold, `system.rs` settings pages).
  - Connect on the Devices page opens the dedicated view of the root trait of the device's API, unless the layout has
    one on the role; a device's row offers the views of its API's crate beside Open API (`sw_devices_ui/src/model.rs`,
    `list.rs`). Test `scopewright/tests/it/audio_input.rs`: a fake card connected, its panel drawn, Record and Stop,
    the take's run on a track.
  - Tests: `sw_audio_in/tests/it/`; `sw_audio_in_ui/tests/it/main.rs` clicks on the fake card, `states.rs`
    snapshots the design's seven states; on the card's PC, `scopewright/tests/it/audio_panel.rs` records the
    UMC202HD at 96 kHz through the panel's calls (ignored).
  - The take: its size, number and strip of marks from the card's `take` (`sw_audio_in/src/take.rs`,
    `sw_audio_in_ui/src/take.rs`). The device's label and "Bind to another endpoint" go to the hub (`place.rs` in both).
  - No sound card listed: the panel says why (`Place::unlisted`), and Record and the bind menu are off with it. Test
    `sw_audio_in_ui/tests/it/no_backend.rs` with the reasons of Linux and the web build, and their snapshots.
  - Toasts: the main window follows every sound role's take (`sw_audio_in/src/watch.rs`,
    `sw_audio_in_ui/src/toasts.rs`), tells of gaps, gain changes and a recording that ended unasked, and leads to the
    panel (`scopewright/src/inputs.rs`, test `scopewright/tests/it/inputs.rs`).
- ✅ **DEV-31 Hub tests flake under load**: a first call through the hub opens the device and reads its API. On a loaded
  PC that takes longer than wire_weaver_client's default deadline of 1 s of real time.
  - `a_device_blinks_open_or_not` failed with `Hub(Unavailable(Timeout))`, `a_device_opens_through_the_hub_and_closes`
    got no firmware, and `a_stamped_item_stands_at_its_devices_time_…` got its items at their arrival.
  - A port to a hub of its own takes the deadline from its maker (`HubAt::Socket`, `sw_devices/src/ww_hub/mod.rs`). The
    tests give `ANSWER_MAX` of `sw_hub_testkit`, 25 s, which only finds a hang.
- 📋 **DEV-22 Show a hidden tab's panel from its toast**: "Show in audio0" opens a second panel when the role's panel is
  behind another tab of its tile. It needs a `Shell` call in vhrd_egui that brings a widget's tab forward
  (P2605#20dec-1756).
- ✅ **DEV-23 A quantity call refused by the B135B**: `can[0].set_termination(On(120 Ω))` failed with ArgsDesFailed.
  The form wrote the whole number as an `i32`, which the firmware was built without, while its bundle lists it
  (P2401#21dec-1117). wire_weaver INT-30 writes it in the narrowest type, `u8` first; SRV-105 says what a device's
  error means. Test: `sw_tree/tests/it/termination.rs` against the fake CAN bus (`sw_fake_device/src/can.rs`).
- ✅ **DEV-24 Values as Rust expressions**: arguments, property values, sink items, answers and stream items read
  and write as Rust: `Ok(Mode::Power)`, `Some(500)`, `q!(120 Ω)` (`sw_tree/src/value.rs`, wire_weaver CLT-103).
  JSON is gone: a view saved with it opens with Rust; Debug stays, the model's form with every number's type. A
  struct has an editor per field (`Field::Group`, `sw_tree/src/form.rs`, `sw_tree_ui/src/editor.rs`). Tests:
  `sw_tree/tests/it/termination.rs`, `model.rs`; `sw_tree_ui/tests/it/requests.rs`.
- ✅ **DEV-25 Effect badges**: each item shows its effects (wire_weaver API-58) as badges, their meaning on hover,
  a property's as those of its write; an item without any, as older firmware serves, says `undeclared`
  (`sw_tree_ui/src/effects.rs`). The fake's store has an item per effect (`sw_fake_device/src/store.rs`). Test:
  `sw_tree_ui/tests/it/effects.rs`.
- ✅ **DEV-27 Ask before dangerous calls**: in the view, a person's destructive or permanent call, or one with an
  effect the app doesn't know, asks first. So do reset and persist, unless the header switch turns them off. The
  question shows under the item's row and names the call, its arguments as Rust, and what may be lost. Cancel is
  the default (Enter, Escape). The question goes when the device or the view goes.
  - It uses the gate's policy (AI-3), with no second one. The default policy has a rule that asks the person about
    `PERSON_ASKED`; the switch edits that rule through `set_policy`.
  - A person's call is held only on a caller that shows the question (`Commands::asking`, `sw_panels::Asking`). A
    read or a stream open never asks. Undeclared effects run for a person; agents are unchanged.
  - Other callers (the palette, shortcuts, other panels) still run these calls without asking (P2482#21dec-1253).
  - Code: `sw_actors/src/ruling.rs`, `policy.rs`; `sw_commands/src/asking.rs`; `sw_tree_ui/src/question.rs`.
  - Tests: `sw_commands/tests/it/asking.rs`, `sw_tree_ui/tests/it/questions.rs`.
- ✅ **DEV-28 Expand and collapse all**: the header folds or unfolds the whole tree; a trait that holds traits does
  the same for itself and all below it. Each fold is kept by path, so traits not drawn yet fold too. The walk takes
  the array elements already read, asks the device nothing, and stops at 1,024 traits (`sw_tree_ui/src/folding.rs`).
  Test: `sw_tree_ui/tests/it/folding.rs`.
- ✅ **DEV-29 API docs**: each item's doc comment shows above it, a trait's definition docs too; the header's
  "Docs" switch hides them, saved with the view (`sw_tree_ui/src/docs.rs`). Test: `sw_tree_ui/tests/it/tree.rs`.
- ✅ **DEV-30 Stream controls**: a watched stream shows its rate over the last 2 s and the items lost when the view
  fell behind; Pause holds the items shown while counting on, Clear forgets items and counts
  (`sw_tree/src/watch.rs`, `sw_tree_ui/src/stream.rs`). Tests: `sw_tree_ui/tests/it/requests.rs`. Not yet:
  observing properties, sinks fed several items, keyed and batched streams in full (task P2482#21dec-1335).

## Power (`PWR`)

- 📋 **PWR-1 Power switches**: plug VBUS, header VBUS and the relay; power cycle with an off time.
- 📋 **PWR-2 Power meter**: voltage, current and power as live tracks; totals with reset; window and deadband.
- 📋 **PWR-3 Plug state**: data path, orientation, CC, SBU owner and level, hub state.
- 📋 **PWR-4 USB PD**: source offers, the contract in force, PD messages as a decoded track.

## Buses (`UART`, `I2C`, `GPIO`, `ADC`)

- ✅ **UART-1 Terminal**: received bytes as text with escape codes, send, line settings.
  - Done: the `uart-terminal` widget, the dedicated view of `ww_uart::Uart`, sets the line, each option the port
    lacks disabled with the reason, and sends text with a line ending, hex bytes or a break through the gate
    (`sw_uart_ui`, on `sw_uart/src/port.rs`).
  - Done: it opens the port's counted `rx` by path and draws what came as a terminal does, colours included, on
    alacritty_terminal; it answers the device's queries and counts lost bytes (`sw_uart_ui/src/receiving.rs`,
    `sw_uart/src/terminal.rs`).
- ✅ **UART-2 Bytes on the timeline**, split into chunks by time.
  - Done: a recorded `uart[i].rx` is a spans track; each chunk spans its first byte to its last, labelled by its text
    and coloured by its line errors (`sw_uart/src/chunks.rs`, `sw_uart/src/describe.rs`).
  - Done: the end is the chunk's measured `end`; without one the bytes are a character apart on the line the
    session's last `configure` set, else on the 115 200 8N1 default (`sw_commands/src/lines.rs`).
  - Done: such an end is flagged `END_ESTIMATED`; the tooltip and the inspector's `end_estimated` field say so.
- ✅ **I2C-1 Commander**: read, write and write-read transactions, saved per device.
  - Done: the `i2c-commander` widget, the dedicated view of `ww_i2c::I2c`, holds a row per transaction of one bus:
    name, chip address, kind, bytes and length. Send calls the bus through the gate and shows the bytes read, a NACK
    or the bus's error (`sw_i2c_ui`, on `sw_i2c/src/call.rs`).
  - Done: Save keeps the rows as the bus's list, by role and bus path, in `<data>/library/i2c/`, through
    `library.save_i2c_list`; `library.i2c_list` and `i2c_lists` read them back (`sw_commands/src/library.rs`,
    `sw_i2c/src/shelf.rs`). The web build has no files and answers these unavailable.
- ✅ **I2C-2 Transactions on the timeline**.
  - Done: each call the session sends to an I2C bus, from any panel or agent, is an `I2cCall` span on the bus's `I2C`
    track of the current tape, from the request to its answer (`sw_session/src/buses.rs`,
    `sw_commands/src/acting.rs`). A bench tape opens when none is current.
  - Done: `capture.tracks` lists it as `I2C i2c[0]`; its items read as `0x68 W 75 R 71` with the outcome in their
    fields. The timeline draws a span per call, coloured by outcome (`sw_i2c/src/describe.rs`).
- 📋 **I2C-3 Register editor in the commander**: a chip's registers by its register map, once `sw_regmap` models
  them (DEC-2).
- 📋 **GPIO-1 Pin table**: mode, level, pull and speed per pin, read and set.
- 📋 **GPIO-2 Edges on the timeline**.
- 📋 **ADC-1 Channels as tracks**.

## Timeline and decoding (`TL`, `DEC`)

- ✅ **TL-1 Timeline**: tracks of every source on one time axis, on eventfull's store and widgets.
  - Done: the Timeline widget draws the tracks of the session's store, following session time while it records
    (`sw_timeline_ui`): a lane per recorded stream and the lanes of the acts. The Timeline page always holds it
    (PLAT-2); while there is no track it says how tracks get there and offers the ways to start.
  - Done: a device's streams are found by walking its introspected API, each with its path and why it cannot be
    recorded, if so (`sw_devices/src/streams.rs`).
  - Done: `capture.record` opens the streams asked for, or every one that can be recorded, and writes each on a track
    of its own at the time its items arrive (`sw_commands/src/record.rs`, `sw_capture/src/record.rs`). A sample stream
    is recorded as points too: a device's API does not state its period.
  - Done: an item its device stamped (`ww_si::Timed`) stands at the device's time, where the device serves the
    standard `Clock`; every other item stands at its arrival (`sw_clock`, `sw_capture/src/stamp.rs`).
  - Done: `capture` reads the tracks of the session's tapes and the lanes of their acts: the list, a summary, pages of
    items with a filter, one item, the item in effect at a time, a measurement and the growth of a recording
    (`sw_commands/src/read/`, on `sw_reader/src/read.rs`, `value.rs`, `signal.rs`).
- 📋 **TL-2 Button and switch events** of a device on the timeline.
- ✅ **TL-3 Counted and reliable streams recorded**, on wire_weaver's positioned items.
  - Done: they are sources that can be recorded (`sw_devices/src/streams.rs`). `capture.record` takes their positioned
    items (`sw_commands/src/record.rs`); batched streams are TL-9.
  - Done: an item stands at its head time, from the device's boot where its clock was read and the item lands near
    its arrival, else from the first item's arrival; again at each new session or clock epoch
    (`sw_capture/src/head.rs`).
  - Done: a loss the live run reports is a gap on the track up to the next item (`sw_capture/src/record.rs`).
    Tests: `sw_commands/tests/it/record.rs`.
- 📋 **TL-4 Recording goes on when a device returns**: a stream that ends while it is recorded is opened again once its
  device is back, with a gap on its track.
- ✅ **TL-5 Record button**: start and stop a recording from the window, its sources picked from the Sources tree.
  - The Sources tool lists each device by role with its sources as check boxes; one that cannot be recorded is
    disabled with the reason. Record sends `capture.record` with the sources ticked, Stop sends `capture.stop`
    (`sw_session_ui`: `tree.rs`, `record.rs`).
  - While a tape records, the tab shows its length and marks the sources it writes, also for a recording an agent
    started. It follows `session.history.changes` (`model.rs`). Tests: `sw_session_ui/tests/it/record.rs`.
- ✅ **TL-275 Each source records on its own**: in the Sources tool a source starts or stops while others record;
  picking what to record is no longer one set fixed at Record.
  - Done: `capture.record` while a run records adds its sources to that run, each on a track of its own; a source
    recorded already is left as it is. `capture.stop` takes the sources to stop, `None` for all; the run ends with
    its last source. While a source records, its track shows open from where it joined; once it stops, up to the
    stop, so a reader tells the gap between two stretches of one run from a recording. `capture.recorded` lists the
    sources recording now. A recorder per stream (`sw_session/src/record.rs`, `sw_commands/src/record.rs`); a session's claims on
    streams go per start and are let go per stop (`sw_session_host/src/recorders.rs`).
  - Done: while a recording runs, a tick in the Sources tree starts its source and an untick stops it; a device's tick
    does so for all its sources, and Stop ends every source (`sw_session_ui/src/tree.rs`). The audio input panel's
    Stop stops its card alone (`sw_audio_in/src/act.rs`).
  - Tests: `sw_commands/tests/it/record.rs`, `sw_session_ui/tests/it/record.rs`, `sw_session_host/src/recorders.rs`.
- 📋 **TL-6 Device lanes show decoded values**: a lane shows its items as text or hex until eventfull's timeline takes
  a decoder that a device's own API description built. `capture.items` decodes them already.
- 📋 **TL-7 Reads of a closed tape**: a tape's run closes at a save or an open; its device tracks and lanes then leave
  `capture.tracks` and the reads, and a project does not store its device tracks yet.
- 🐛 **TL-8 Hub recording test times out under load**: `ww_hub.rs`'s stamped-item test failed once with `a tape:
  DeadlineExceeded(Timeout)` while four crates' tests ran at once. Its calls go to the test hub over a real socket
  under the wire_weaver client's real-time timeout, so a busy host can exceed it.
- ✅ **TL-9 Batched streams recorded**, entry by entry, on wire_weaver's by-path reading of batches (its CLT-89).
  - Done: they are sources that can be recorded (`sw_devices/src/streams.rs`). A timed entry stands at its own
    device time, placed as a head time is; the track keeps its value alone, of the stream's item type
    (`sw_capture/src/batched.rs`, `record.rs`). Tests: `sw_commands/tests/it/record.rs`, `sources.rs`.
  - Done: `follow` over MCP and the Device API view's watch show each entry with its time
    (`sw_mcp/src/streams.rs`, `sw_tree_ui/src/stream.rs`).
- ✅ **TL-10 Spectrogram lane** of a sound track, from eventfull's spectrogram producer, as a heat-map lane under it.
  - Done: `session.analyses.start` computes it as a job in batches, its run shown as it grows; FFT size, window, overlap
    and engine (rustfft by default, exact selectable) are its settings, and new ones are a new run in place of the
    old. `session.analyses.list`, `session.analyses.drop` and the `session.jobs` level for real
    (`sw_sound/src/spectrogram.rs`, `sw_jobs/src/spectrogram.rs`, `jobs.rs`). Tests:
    `sw_sound/tests/it/spectrogram.rs`, `sw_commands/tests/it/spectrogram.rs`.
  - Done: a sound lane's menu offers Analyse ▸ Spectrogram; the heat-map lane shows right under the sound, its menu
    holds the settings, ticked, and Remove; a change computes it again. Each entry is a session command through the
    gate (`sw_timeline_ui/src/analyse.rs`). Test: `sw_timeline_ui/tests/it/spectrogram.rs`.
- ✅ **TL-243 A second source's spectrogram landed on the first's lane**: computing a spectrogram of a second sound
  track put its result on the first's heat-map lane, a layer that hid the earlier one: eventfull's result track took
  one identity for every source. Fixed by eventfull's AX-27 (a result track's identity takes its input's), already in
  the eventfull 0.109 that 1b25c5b pinned. Test: `sw_commands/tests/it/spectrogram.rs`
  (`two_sound_tracks_spectrograms_land_on_lanes_of_their_own_and_a_rerun_touches_only_its_own`).
- ✅ **TL-11 Comment threads**: comments are eventfull's threads (its MRK-5): a first comment on any number of
  targets, replies, a resolve or a reopen, shown in the commentary lane under the ruler, as in Zyablik.
  - Done: the command API reads and writes them, so an agent over MCP posts, answers and resolves as a person does.
    `session.threads.comment` takes targets (none: the whole session), and a target names a run of items or a stretch of
    a track; `session.threads.list` lists them by state, author, tag or text; `reply`, `resolve`, `edit_comment` with
    the version read, `add_targets` and `remove_target` (`sw_session/src/items/posts.rs`, `threads.rs`,
    `sw_commands/src/session.rs`). Comments saved before read as threads: the stored items did not change.
  - Tests: `sw_session/src/items/thread_tests.rs`, `sw_commands/tests/it/threads.rs`.
  - Done: the timeline shows the commentary lane from the first frame. C on a selection opens the composer; a post,
    reply, resolve, edit, target change, delete or undo there is a session command, sent as the person at the window
    (`sw_timeline_ui/src/comments.rs`). Tests: `sw_timeline_ui/tests/it/comments.rs`.
- 📋 **TL-12 Comments on drawn shapes**: a comment on a shape drawn on the timeline keeps its outline (eventfull's
  drawings). The lane refuses one today, with the reason: the commands carry no outline yet.
- ✅ **TL-13 Spectrograms across a reopen**: a saved project lists its spectrograms again, so their lanes keep their
  settings and Remove.
  - Done: the spectrogram is one of the analyses, as bursts and rate are; its run's record names the sound and the
    settings, and an opened project's runs are read for them. `session.analyses.list` lists each with its time steps,
    its track known from the start and no job when found again; contract version 29 (`sw_jobs/src/spectrogram.rs`,
    `analysis.rs`). Test: `sw_commands/tests/it/spectrogram.rs`.
- 🐛 **TL-14 A spectrogram past the session's memory loses its first steps**: the session's store in memory
  (`sw_capture::STORE_MAX`, 256 MiB) drops its oldest pieces past its bound, as eventfull documents. The spectrogram
  of cube_18_water22.wav (45 s at 192 kHz) reaches it at close and then reads from step 253: the lane is blank for
  its first 1.4 s. In a store on file it reads from step 0. Fixed by spilling to disk instead of dropping.
- ✅ **TL-15 Bursts lane** of any series track (a sound, an ADC channel, a current, a vibration, an RF magnitude), from
  eventfull's burst detector (its AX-21), as an events lane under it: one span per burst with its peak, rise, energy
  and centroid.
  - Done: `session.analyses.start` finds them as a job, its run shown as it grows; the on and off levels and ratios in
    dB, the short and long windows, the gap, the longest burst, the centroid's FFT and the channel are its settings,
    and new ones are a new run in place of the old. `session.analyses.list` lists them, also those of a saved project
    opened again, and `drop_bursts` drops them (`sw_jobs/src/producer/bursts.rs`, `sw_jobs/src/bursts.rs`).
  - Done: the setting `bursts.presets` names presets of the settings, "Ice crackle" and "Clicks" by default, times
    and levels written with their unit ("250 us", "12 dB"); `session.analyses.presets` lists them, and a preset refused
    is a warning (`sw_settings/src/bursts.rs`, `Commands::use_bursts_presets`). Tests: `sw_commands/tests/it/bursts.rs`.
  - Done: a series lane's menu offers Analyse ▸ Bursts; the bursts lane's menu ticks the ratio's on and off, the
    short and long windows, the gap and the channel, applies a preset and removes it. An entry the session would
    refuse stays, off, saying why. A burst reads as its peak in dBFS and its centroid, its tooltip every feature
    (`sw_timeline_ui/src/bursts.rs`, `sw_jobs/src/describe.rs`). Tests: `sw_timeline_ui/tests/it/bursts.rs`.
- 📋 **TL-16 Bursts follow a recording**: the bursts of a series that still grows are found as it grows. The job ends
  once it has read what the series holds sealed.
- ✅ **TL-17 Rate lane** of any events track (bursts, decoded frames, edges, log lines), from eventfull's rate
  producer (its AX-23), as a series lane: the events that start in each window, of those whose field passes a
  filter. A recording that runs is counted as far as it is sealed when the rate begins, as bursts are (TL-16).
  - Done: `session.analyses.start` counts them as a job, its run shown over its series track from the first window; the
    window, the step and a filter on a numeric field (a burst's peak over 0.25) are its settings, and new ones are a
    new run in place of the old. `session.analyses.list` lists them, also those of a saved project opened again, and
    `drop_rate` drops them (`sw_jobs/src/producer/rate.rs`, `sw_jobs/src/rate.rs`). A field of a quantity type, such
    as a burst's peak, reads by the API snapshots the app embeds (`Commands::set_snapshots`, eventfull's TL-228).
    Tests: `sw_commands/tests/it/rate.rs`, `scopewright/tests/it/analysis.rs`.
  - Done: an events lane's menu offers Analyse ▸ Rate, also on a recording's lane; the rate lane's menu ticks the
    window and the step, says the filter, and removes it (`sw_timeline_ui/src/rate.rs`). Tests:
    `sw_timeline_ui/tests/it/rate.rs` on a bursts lane and a UART's `rx` lane.
- ✅ **TL-18 Event table** of any events track, from eventfull's table (its AX-1): a row per event with the fields its
  decoder gives, in a widget of the layout linked to the timeline. A click on a row selects its event, a
  double-click zooms to it, and hover marks both ways.
  - Done: an events lane's menu offers Analyse ▸ Table, which opens the widget with `layouts.open_widget` bound to
    the track; an agent opens it the same way. The table is read a share of rows per frame and again as the track
    grows. The timeline and every table and histogram share one view context per clock (`sw_timeline_ui/src/table.rs`,
    `linked.rs`). A burst's cells are its features, a UART chunk's its text, length and line errors, an I2C call's
    its facts (`burst.rs`, `uart.rs`, `i2c.rs`). Tests: `sw_timeline_ui/tests/it/views.rs` on a bursts lane and a
    UART's `rx` lane.
- ✅ **TL-19 Histogram** of any events track, from eventfull's histogram (its AX-2): the distribution of a number the
  events carry, of their durations or of the gaps between them, with log-log axes on a tick and a power-law fit.
  A drag across the bars highlights their events on the timeline.
  - Done: an events lane's menu offers Analyse ▸ Histogram, opened with `layouts.open_widget` bound to the track.
    The quantities offered are the numbers the track's first event lists, then duration and gap; the layout keeps
    the one chosen and the axes (`sw_timeline_ui/src/histogram.rs`). Tests: `sw_timeline_ui/tests/it/views.rs` on a
    bursts lane and a UART's `rx` lane.
- ✅ **TL-20 Widgets on a track**: a widget of the layout is bound to a track of the session, as one of a device's
  is bound to its source: the table and the histogram of an events track (TL-18, TL-19).
  - Done: `layouts.open_widget` takes a `WidgetSource`, a device's source or a track; a layout file keeps the track by
    its run and id, and one written before reads as before (`sw_api_types/src/view.rs`, `sw_layouts/src/layout.rs`,
    `sw_commands/src/layouts.rs`). A widget kind takes either (`sw_panels::WidgetKind`, `device_source`). Tests:
    `sw_layouts/src/layout.rs`, `sw_commands/tests/it/layouts.rs`.
- 🐛 **TL-229 A reopened recording has no lane**: the timeline gives a lane to the tracks of a put and of a run being
  written. A recording or bench run closes without a put (`sw_capture::Capture::close`), so a project saved with one
  and opened again draws no lane for it, while an opened sound file's run keeps its put (`sw_capture/src/shown.rs`).
  The timeline is not empty: `holds_none` counts the closed run. Fixed by putting a closed run on show.
- ✅ **TL-230 Derived tracks saved by setting**: a derived track (spectrogram, bursts, rate) keeps its recipe in the
  project, and its data is saved or not by a setting per analysis kind, `analysis.<kind>.save`: always, never or under
  a size. The spectrogram's default is never; an opened project computes such a track again as a job.
  - Done: a save writes each result's recipe as an item of the project: producer, settings, input, run and whether
    its data is whole (`sw_items/src/derived.rs`, `sw_session/src/recipes.rs`, `sw_jobs/src/recipes.rs`). An opened
    project computes again, as a job, each result whose job still ran at the save, and those reading one computed
    again, in the order of their inputs. Test: `sw_commands/tests/it/spectrogram.rs`.
  - Done: the setting `analysis.<kind>.save` (`sw_settings/src/analysis.rs`). A result whose setting is not
    `always`, or whose input is itself unsaved, is computed as an eventfull unsaved run: its lane head shows the
    hatched band, a save leaves its data out and writes its recipe as not saved, and an opened project, or a Save As
    copy of one, computes it again (`sw_jobs/src/analysis/keep.rs`, `storage`, `keep`; `sw_commands/src/saving.rs`). A
    save keeps an unsaved result whose setting now says so: `always`, or `under` and smaller. Its bytes count toward
    `session.memory_max` and its own bound, not toward `session.spill_bytes`; dropping it lets its RAM go
    (`sw_commands/src/memory.rs`, `sw_capture/src/shown.rs`). Test: `sw_commands/tests/it/derived.rs`.
  - Done: an untitled session's first Save As keeps an unsaved result its setting saves, or one the person kept
    (TL-242): once its store lies in the new folder, eventfull's `Store::save_run` saves it there and its recipe is
    stored again (`sw_commands/src/saving.rs`, `moved_to`). Test:
    `an_untitled_save_as_keeps_what_the_setting_or_the_person_keeps` in `sw_commands/tests/it/derived.rs`.
- ✅ **TL-231 An idle session followed its clock**: a fresh session's timeline opened in Follow, so the ruler
  scrolled with the session's clock and the overview strip's window box grew, though nothing recorded.
  - Done: follow is off at rest and turns on as a recording starts or a sound file plays, off as it stops. The
    overview strip has no run on an empty session, so it draws no box; otherwise the run's end moves only while the
    session records or the view follows (`sw_timeline_ui/src/lib.rs`, `Commands::records`). The window's head takes
    the session's name (`Commands::session_name`). Tests: `sw_timeline_ui/tests/it/idle.rs`, `sound.rs`.
- ✅ **TL-233 Only timeline's bar in the app bar**: while a window shows one timeline, its transport and cursor
  readout sit at the left of the app's bottom bar and its selection tools and view width at the right; its own bar is
  hidden and the lanes take its room. A timeline in a tab behind another is not shown. With two or more shown, each
  keeps its own.
  - Done: eventfull's bar parts (its TL-233, transport its TL-237) in three slots of vhrd_egui's bottom bar (its
    CHR-44): `Timeline transport`, `Timeline readout` and `Timeline tools` (`sw_timeline_ui/src/app_bar.rs`,
    `scopewright/src/window.rs`). A click there goes to the timeline. Tests: `scopewright/tests/it/timeline_bar.rs`.
- 🐛 **TL-234 A removed spectrogram keeps its RAM**: Remove or a change of settings hides the spectrogram's run, but
  a session in RAM keeps its bytes, and they count toward `session.spill_bytes`. On a 45 s sound file a spectrogram
  replaced once holds 410 MB.
  - Done: a result not saved with the project (TL-230), the spectrogram's default, is discarded on Remove and its
    RAM goes (`sw_capture/src/shown.rs`, `drop_run`). Test: `sw_commands/tests/it/derived.rs`.
  - Missing: a result saved with the project (`analysis.<kind>.save = "always"`) keeps its RAM, because an eventfull
    memory store cannot drop a run.
- 🚧 **TL-235 Compact spectrogram storage**: a spectrogram took 22.7 KB per step in the store, 774 MB for 3 min of
  192 kHz sound at the default settings, 8 times its sound. Most of it was eventfull's space overviews and per-block
  overhead, not the f32 values.
  - Done: eventfull 0.109 (its AX-26) stores cells as levels in 0.1 dB, fft/256 bins a tile, no space overviews; a
    spectrogram takes that form by default (`sw_jobs/src/spectrogram.rs`). A project saved before keeps its recipe.
  - Missing: the spectrogram settings offering the precision (f32 power, 0.01, 0.1 or 1 dB).
- ✅ **TL-236 Stepping-clock snapshots flake under load**: run with all the UI crates at once, `who_track`,
  `i2c_track` and `commentary_lane` of `sw_timeline_ui` sometimes draw the act one clock step (750 ms) late; alone
  they pass. Their clock moves on every read; likely another thread reads it during the act.
  - Done: confirmed the cause, a race rather than a wall-clock read: the test's `SteppingClock` advanced on every
    `.now()` regardless of caller, so a background job of the session's own `Threads` (a store-change reader, such
    as a forecast) reading the clock mid-act stole a step meant for the act, shifting every read after it. The
    clock now only advances for the thread its `drive` named, until the next `hold`; every other reader sees it as
    it stands (`sw_timeline_ui/tests/it/main.rs`).
- ✅ **TL-237 A short sound's heat map has no contrast**: since eventfull 0.109 (its AX-26, TL-223) the heat map of
  a spectrogram of 20 s at 8 kHz spanned eventfull's default -120 to 0 dB instead of its levels (-77 to -29 dB
  before), so its colours washed out.
  - Done: eventfull 0.109.1 takes the range from the cells; it spans -76 to -29 dB again (`sw_timeline_ui` snapshot
    `spectrogram_track`).
- ✅ **TL-242 Save or discard an unsaved result from its band**: the hatched band on the head of a result not saved
  with the project (TL-230) opens Save and Discard. Each goes through a session command, as every act does (AI-1).
  - Done: eventfull's band only reports the choice (`SaveAsked`, `DiscardAsked`). Discard drops the result with its
    command (`drop_spectrogram`, `drop_bursts`, `drop_rate`), so the session lists it no more, its job stops and its
    run goes. Save keeps it with `session.analyses.keep`, which saves its data into the project whatever its setting
    says; in an untitled session in RAM it is marked and its first Save As saves it (`sw_timeline_ui/src/analyse.rs`,
    `Analyses::unsaved`; `sw_jobs/src/analysis/keep.rs`, `keep_one`). Tests: `sw_timeline_ui/tests/it/spectrogram.rs`,
    `sw_commands/tests/it/derived.rs`.
- ✅ **TL-244 An analysis follows its lane**: a spectrogram, bursts or rate is of a lane, not of one run. It covers
  every run placed on its track, such as a file dropped onto it (FILE-4), a part per run over that run's own span, so
  the gap between two files stays a gap. All parts show on one result lane.
  - Done: a start on a lane begins the parts it lacks with the lane's settings, or every part anew with other
    settings; Remove drops every part (`sw_jobs/src/analysis/lane.rs`, `start`). A run placed later gets its part at
    once, or waits where the kind's setting `analysis.<kind>.added` is `wait` (`sw_settings/src/analysis.rs`); the
    result lane then offers Compute (`sw_jobs/src/offers.rs`, `compute_entry`). Removing a file's run drops its
    part (`lane::fill`, called by `sw_commands/src/reading.rs`, `onto.rs` and at a part's end). A part shows over
    its input's span (`sw_jobs/src/analysis/mod.rs`, `range_of`). The recipe names the lane by its input track, so
    an opened project computes the parts it lacks (`sw_jobs/src/recipes.rs`, `resume`). Contract v37.
  - The parts lie by where they are placed, then by the order they were begun, never by run id: eventfull orders
    the unsaved runs' layers so (CORE-188).
  - Tests: `sw_commands/tests/it/lanes.rs`, swept over process records so the runs' ids come in either order.
- ✅ **TL-249 A track takes an analysis several times**: a spectrogram, bursts or rate run again on a track that has
  one is a result lane of its own beside it, with its own settings, so two spectrograms of one sound compare side by
  side. Each lane's head names what sets it apart from its siblings ("FFT 1024 · Blackman-Harris"), or its number
  where nothing does.
  - Done: `ResultLane` numbers a track's lanes of a kind; `session.analyses.start` takes one (none: a new lane) and
    `drop` the one to drop; each info names its lane (`sw_session_api/src/analyses.rs`). The
    lane is eventfull's result instance (its AX-28), so each has a track of its own and its recipe brings it back on
    open (`sw_jobs/src/analysis/lane.rs`, `start`). Analyse ▸ stays on for a track that has one; the head text is
    `sw_jobs/src/heads.rs`, drawn through eventfull's head extras (`sw_timeline_ui/src/lib.rs`).
  - Tests: `sw_commands/tests/it/spectrogram.rs`, `sw_timeline_ui/tests/it/spectrogram.rs`, `sw_jobs/src/heads.rs`.
- 🚧 **TL-252 Spectrogram FFT up to 8M points**: a spectrogram's FFT takes up to 8 388 608 points (2^23), the
  menu's sizes from 256 up, each enabled; each size's hover gives its frame's length in time at the sound's rate
  ("Frames of 4096 samples, 85.3 ms at 48 kHz"). A sound shorter than one frame keeps its heat-map lane, which says
  why it is empty ("shorter than one frame: 1000 of 4096 samples").
  - Done: `FFT_MAX` (`sw_session_api/src/spectrogram.rs`); `FFT_SIZES`, `frame_words` and `rate_of`
    (`sw_jobs/src/spectrogram.rs`); `Spectrogram::finish` shows the empty track of a sound read whole
    (`sw_sound/src/spectrogram.rs`). Tests: `sw_jobs/src/spectrogram.rs`, `sw_sound/tests/it/spectrogram.rs`
    (`a_clip_shorter_than_one_frame_shows_an_empty_track_with_a_note`).
  - Missing: the eventfull pin. The 2^23 batch bound (eventfull AX-29) and the lane's note (eventfull AX-30) come
    with it; until then the producer refuses an FFT over 65 536 points and the build lacks `Producer::end`.
- ✅ **TL-253 Spectrogram corner tile**: at some zoom levels a heat-map lane drew a block of the wrong run's cells in
  one corner: eventfull kept a lane's cells per track, not per run, so a lane laid out from another run of its track
  drew the earlier run's. Fixed by eventfull's TL-252 (`strip.rs`), in the eventfull pin e2b4f027.
- ✅ **TL-254 A hidden run is dropped**: a run that a later run hid over its track could not be dropped: the store
  refused it as still shown. `Captures::unshow` now also takes back the puts a later put hides
  (`sw_capture/src/shown.rs`). Test: `sw_capture/tests/it/main.rs`.
- ✅ **TL-255 Analyse a span**: a right-click on a selection offers Analyse span with the analyses a track offers.
  The result is a new lane over that span alone, its head naming the span. Hovering its i icon dims the source lane
  outside the span, and the relation line has a colour of its own (eventfull's TL-260).
  - Done: `session.analyses.start_span` starts a new lane over a span of session time; each part reads and shows its
    run over the span alone, and a lane keeps its span through new settings (`sw_jobs/src/analysis/span.rs`,
    `lane.rs`). The producer's settings hold the span, so the run's record and the recipe keep it; each info names its
    span. A head names it, "10 ms – 30 ms" (`sw_jobs/src/heads.rs`, `words.rs`). The selection's menu offers Analyse
    span per track it covers, off where the span holds no run of it (`sw_jobs/src/offers.rs` `span_offers`,
    `sw_timeline_ui/src/analyse.rs` `span_actions`). Tests: `sw_commands/tests/it/span.rs`, `sw_jobs/src/heads.rs`,
    `words.rs`, `sw_timeline_ui/tests/it/span.rs` with the snapshot `span_spectrogram_hover`.
- ✅ **TL-256 Lane body menu**: a right click anywhere on a track's lane body opens the lane's menu, as on its head;
  over the selection the selection's menu opens instead. eventfull's TL-257 (`widget/heads.rs`). Test:
  `sw_timeline_ui/tests/it/spectrogram.rs` `a_right_click_on_a_spectrogram_opens_its_menu_with_colour_maps_not_a_colour`.
- ✅ **TL-257 Spectrogram colour maps**: a spectrogram lane's menu shows no lane colour, which a heat map does not
  draw; it offers colour maps instead (the theme's, magma, red-purple, viridis, inferno, plasma, cividis, grey), kept
  with the lane's settings in the layout. eventfull's TL-258 (`widget/lane_menu.rs`, `LaneDef::heat_map`). Test: the
  same, with the snapshots `spectrogram_lane_menu` and `spectrogram_viridis`.
- 📋 **TL-245 A waiting lane shows stale**: while a run on an analysed lane waits for its part (TL-244), the result
  lane's status light shows stale. Waits on eventfull's status light (its TL-243).
- ✅ **TL-246 The timeline meets its tile's edges**: the gap between tiles was gone, but the timeline sat 8 points
  inside its tile. Its frame is flush now: vhrd_egui's `FrameSpec::flush` (its FRM-24), set in
  `sw_timeline_ui/src/lib.rs` (`frame_spec`). Tests: `sw_timeline_ui/tests/it/main.rs`
  `the_timeline_fills_its_tile_to_the_edges`; the app's snapshots show it.
- ✅ **TL-248 A lane's info window has a compact header**: the i button on a lane opened a window with a large title.
  eventfull draws it with vhrd_egui's `ve_theme::window::Window` now (its TL-143, tested there by
  `an_info_window_has_the_compact_header`); it came with eventfull next 57cf2a6.
- ✅ **TL-247 A 3D mouse steers the timeline**: with spacenavd and a SpaceMouse, the puck slid along time pans it,
  across time scrolls the lanes, pushed or pulled zooms. The timeline under the pointer takes it, else the one that had
  the pointer last; only while the app has the focus. Without the device nothing moves.
  - Done: vhrd_egui's ve_spacemouse reads the socket (`scopewright/src/puck.rs`); the timeline moves by what the
    app gives it (`sw_timeline_ui/src/puck.rs`), the lanes by eventfull's `Timeline::scroll_lanes` (its TL-251).
  - Done: the axes, signs, dead zone and speeds are ve_spacemouse's shared `spacemouse.toml`, on the Settings
    window's 3D mouse page with Calibrate…; Linux and macOS only.
  - Tests: `sw_timeline_ui/tests/it/puck.rs`; `scopewright/src/puck.rs` drives the real client on a fake spacenavd.
- ✅ **TL-261 Every recording of a stream draws** (bug, fixed): a stream recorded twice in one session drew only its
  first recording, since no recording showed over its track. A stopped recording now shows over its tracks from its
  start to the stop (`sw_session/src/tapes.rs` `stop_recording`). Test: `sw_commands/tests/it/record.rs`.
- ✅ **TL-262 XY view**: a widget beside the timeline that draws two series channels of one run as x and y, on
  eventfull's `XyView`, linked to the timeline's cursor and selection; opened and closed by command.
  - Done: a series lane's menu offers Analyse ▸ XY with ▸ each other channel of its run, such as a stereo sound's
    right (`sw_jobs/src/xy.rs`). It opens the widget bound to `WidgetSource::Pair` with `layouts.open_widget`.
  - Done: the view reads tracks on the session's clock or a file's, placed on the session's. While the run records it
    reads each frame only the samples new since the last (eventfull TL-271), and refuses a channel of more than
    `SAMPLES_MAX` samples (`sw_timeline_ui/src/xy.rs`).
  - Tests: `sw_timeline_ui/tests/it/xy.rs` (a stereo clip draws a circle, a click moves the cursor),
    `sw_commands/tests/it/analyses.rs` and `layouts.rs`.
- ✅ **TL-263 Filter tracks**: a child events track of the events whose field passes a filter, such as CAN frames of an
  ID range, as a lane under its source.
  - Done: `session.analyses.start` filters an events track as a job with eventfull's filter producer (its AX-33): the
    events whose numeric field is in a range are copied whole to a track of the result's run, labelled as the settings
    say, shown once an event passes. A track takes several filters, a lane each. `session.analyses.list` lists them,
    also those of a saved project opened again, and `session.analyses.drop` drops them (`sw_jobs/src/filter.rs`,
    `sw_jobs/src/producer/filter.rs`). Rate and filter run through eventfull's `EventsProducer` in one wrapper
    (`sw_jobs/src/producer/follow.rs`) and share their jobs, recipes and refusals (`sw_jobs/src/follow.rs`).
  - Done: an events lane's menu shows Analyse ▸ Filter, off, saying that the command sets field and range; the filter
    lane's menu says what it passes, computes waiting runs and removes it (`sw_timeline_ui/src/analyse.rs`).
  - Tests: `sw_commands/tests/it/filter.rs`.
- ✅ **TL-264 ID heat map**: events per key bin per time window, such as CAN frames per ID, as a heat-map lane.
  - Done: `session.analyses.start` counts an events track per bin of a numeric field and per window as a job with
    eventfull's histogram producer (its AX-34): a grid track the timeline draws as a heat-map lane, labelled as the
    settings say. Bins are an origin, a width and a count at a power of ten. A track takes several heat maps, a lane
    each; `session.analyses.list` lists them, also those of a saved project opened again, and `session.analyses.drop`
    drops them (`sw_jobs/src/heat_map.rs`, `sw_jobs/src/producer/heat_map.rs`, `sw_session_api/src/heat_map.rs`).
  - Done: an events lane's menu shows Analyse ▸ Heat map, off, saying that the command sets field and bins; the heat
    map's lane menu says what it counts, computes waiting runs and removes it (`sw_timeline_ui/src/analyse.rs`).
  - Tests: `sw_commands/tests/it/heat_map.rs`.
- 📋 **TL-265 Filter from the menu**: Analyse ▸ Filter asks for the field and its range in the lane's menu, from the
  fields the events' type names, and starts the filter track (TL-263).
- ✅ **TL-266 Heat map low end on top**: a heat map's settings say whether its lane draws the lowest bin on top, as
  a list of identifiers reads (eventfull's TL-270).
  - Done: `HeatMapSettings::low_end_on_top`; the timeline sets the lane's axis falling as it first shows, and its
    menu turns it after that (`sw_timeline_ui/src/lib.rs`, `analyse.rs`). The demo project's ID heat map sets it.
  - Tests: `sw_commands/tests/it/demo.rs`, `sw_timeline_ui/tests/it/heat_map.rs`.
- ✅ **TL-267 Heat map direction kept**: a project opened again draws a heat map with its low end on top as it was
  made.
  - Done: eventfull's histogram settings keep `low_end_on_top` with the run (its AX-34), read back into the wire
    settings (`sw_jobs/src/heat_map.rs`); the demo's heat map sets it in its settings (`sw_demo/src/scene/can.rs`).
  - Tests: `sw_commands/tests/it/heat_map.rs` (`a_saved_project_opens_with_its_heat_maps_drawn_as_made`).
- ✅ **TL-272 Analysis views keep their project** (bug, fixed): a table, histogram or XY view said its track could not
  be read once another project came to the front, since it read the store of the project in front.
  - Done: a view reads the store of the open session that holds its run, its own first, then the one in front
    (`sw_commands/src/window.rs` `Commands::holding`, `sw_timeline_ui/src/linked.rs` `Follow`). That session is
    the owner of the view's tile (PLAT-68).
  - Tests: `scopewright/tests/it/analysis.rs` (`a_table_keeps_its_project_s_rows_when_another_project_comes_to_the_front`),
    `sw_commands/tests/it/windows.rs`.
- ✅ **TL-273 A later recording draws live** (bug, fixed): a stream recorded a second time in one session drew nothing
  while it recorded, then its whole chunk at Stop. The timeline reads a track's own run only where no put shows the
  track, and TL-261's put of the first recording showed it. TL-275's open put per track shows a stream's run from
  where it joined while it records; its stop bounds it (`sw_session/src/record.rs` `write`, `show_ended`).
  - Tests: `sw_commands/tests/it/record.rs` (`a_later_recording_shows_on_its_track_while_it_records`).
- ✅ **TL-276 Not recording between recordings**: every lane marks the time its source did not record with a quiet
  hatched band, named "not recording" where it fits: before its first recording, between two, and after a stopped
  last one up to now (eventfull's TL-277). The playhead and the live edge stay as they were.
  - Done: the panel gives the timeline the session's now while it is not empty (`TimelinePanel::follow` in
    `sw_timeline_ui/src/lib.rs`); `TimelinePanel::not_recording` reads a lane's marks.
  - Tests: `sw_timeline_ui/tests/it/not_recording.rs`; the snapshots `three_days_folded`, `rate_of_uart`,
    `table_of_uart`, `histogram_of_uart`.
- ✅ **TL-274 Recording keeps its device**: a device stream's track keeps which device it was recorded from, as the
  bench found it when the recording began: product, serial, label, firmware, where it was plugged in, the route.
  - Done: `DeviceOrigin` from the hub's last finding (`sw_commands/src/hub.rs`, `origin`), written beside the track
    with eventfull's track origin (its CORE-200; `sw_capture/src/origin.rs`, `Capture::add_device`). Not part of the
    track's identity: the same stream from another board stays on its track, each run with its own device.
  - Done: a lane's info window shows it as an Origin group, its head's tooltip in one line (eventfull's sheet).
  - Tests: `sw_commands/tests/it/record.rs` (`a_recorded_track_keeps_the_device_it_came_from`).
- ✅ **TL-280 The tile's light warns only while true** (bug, fixed): the Timeline tile's yellow light kept warning
  that the analyses could not be read after they were read again, and named a failed command of the project left.
  - Done: a failed read's warning ends with the next good read, a failed command's with the next good command or
    another store (`sw_timeline_ui/src/analyse.rs`, `Warning`, `Analyses::poll`).
  - Tests: `sw_timeline_ui/tests/it/warning.rs`.
- 📋 **DEC-1 Decoder host**: a decoder reads tracks and writes tracks; it runs in the app or in a worker process.
- 📋 **DEC-2 Register decoders** for I2C chips, starting with the TI BQ769x2 direct commands.
- 📋 **DEC-3 Remote decoder workers**: heavy decoding runs in a worker on another machine, over wire_weaver
  (`sw_link`). The session stays in the app's process.
- 📋 **DEC-4 Decoders in other languages**: a decoder written in another language runs as a wasm component in a
  sandbox, or as a worker process speaking `sw_decode_api` over wire_weaver. Built-in Rust decoders keep calling the
  typed API directly in process, so neither route slows them. `later`

## Later areas

- 📋 **CAN-1 CAN**: frames on the timeline, send, DBC. `later`
- ✅ **CAN-2 CAN frame track**: CAN frames as an events track with ID, flags and payload; the domain half of CAN-1.
  - Done: a received frame (`ww_can_bus::RxFrame`) is told as its identifier and data in hex, classed data, remote or
    FD; its fields are `id`, `extended`, `length`, `data` and `kind` (`crates/domain/sw_can/src/describe.rs`).
  - Done: a classic frame's length on the bus, its stuff bits counted, and its time at a bit rate
    (`crates/domain/sw_can/src/wire.rs`).
  - Done: the app-made frame track's shape: label `CAN`, a `bus` dimension, a span per frame, its items named by
    `ww_can_bus`'s version and API bundle. A run of `carrying_frames` carries that bundle, so a filter reads a frame's
    fields without the crate (`crates/domain/sw_can/src/track.rs`, `Captures::carrying` in `sw_capture`; unit test
    `a_frame_track_names_the_bundle_its_run_carries`).
- 📋 **FILE-1 Import**: CSV for CAN and I2C captures. `later`
- ✅ **FILE-2 Sound files**: a WAV or FLAC file opens as a run of tape 1, or of a tape of its own (PLAT-8), read in
  pure Rust: no FFmpeg, no C.
  - Done: `session.tapes.open_sound` reads the file through eventfull's symphonia reader and writes its samples as the
    file stores them, 16-bit, 32-bit or float, on a series track of a new run, from the time given or now. The store
    holds them, so a saved project keeps the sound and producers run on the track (`sw_sound/src/write.rs`,
    `sw_commands/src/sound.rs`). The file is written outside the tapes' lock; a recording goes on meanwhile
    (`sw_session/src/file.rs`). An agent's path reaches as far as `agents.read_anywhere` lets it (AI-9).
  - Done: such a track reads back as sound at its own rate, for the player (`sw_sound/src/track.rs`).
  - Done: the closed run is put over its track, so its lane shows though no writer holds it; removing the tape
    withdraws the put (`sw_capture/src/shown.rs`).
  - Done: the track draws as a waveform lane. Space plays the sound under the cursor through the sound device, the
    cursor following it; without a device the frame's light says so (`sw_timeline_ui/src/play.rs`).
  - Done: the file's track lists through `capture.tracks`, so an agent gets a `TrackRef` for `find_bursts` and the
    like (`sw_sound/src/track.rs`, `sw_commands/src/read/mod.rs`).
    Tests: `sw_sound/tests/it`, `sw_commands/tests/it/sound.rs`, `sw_timeline_ui/tests/it/sound.rs`.
  - Done: an opened file is read as a session job outside the tapes' lock, its progress in `session.jobs.list`;
    `session.jobs.cancel` stops it between blocks and drops its run (`sw_commands/src/reading.rs`).
  - Done: `session.tapes.open_file` takes `Spill`. A file whose samples take at least `session.import_spill_bytes`,
    opened into a session in RAM with a disk, answers `SpillAsked`; `First` spills the session before the samples go in,
    so RAM holds only the pieces in flight. Without a disk a file past `session.memory_max` is refused before reading
    with `NoRoom`, naming both sizes (`sw_commands/src/memory.rs`). Contract v26. Tests:
    `sw_commands/tests/it/import.rs`.
  - Done: the app asks on the bottom bar: Spill first, Keep in RAM or Don't open. The read shows among the bar's jobs
    with its progress; Cancel there cancels the job (`sw_session_ui/src/open`). Tests: `scopewright/tests/it/import.rs`.
- ✅ **FILE-3 Open any file**: one command opens a file by its extension; the app opens a file from the Timeline
  page's Open button, File, Open (Ctrl+O), the palette, and a drop on the window.
  - Done: `session.tapes.open_file(path, at, spill)` opens a project (`.wwt`) as `session.open` does, a sound (`.wav`,
    `.flac`) as `session.tapes.open_sound` does on the gathering tape, and refuses another extension with `NotOpenable`.
    A sound starts at `at`, else at the origination time of its Broadcast WAV `bext` chunk, else now
    (`sw_commands/src/file.rs`, `sw_sound/src/bext.rs`). An agent's path stays in the app's folders (AI-9). Contract
    v24. Tests: `sw_commands/tests/it/files.rs`, `sw_sound/tests/it`.
  - Done: with no track the Timeline page still draws the ruler, axis and lane area, with the start buttons inside the
    lane area (`sw_timeline_ui/src/hints.rs`). A drop anywhere on the window opens at the time under the pointer on
    the lanes, by its extension, whatever entry a path comes from.
    Tests: `scopewright/tests/it/open.rs`, `pages.rs`.
  - Done: File, Open (Ctrl+O), the Timeline page's Open a project button and the palette ask for a project only; File,
    Import has Audio… (the Timeline page's Import a file button does the same), and CSV…, pcap… and Device log…, off
    with the reason until their importer (FILE-1, NET-1) lands (`sw_session_ui/src/open`, native only: the web build
    has every entry off with the reason).
    Tests: `scopewright/tests/it/open.rs`, `pages.rs`, `sw_session_ui/src/open/native.rs`.
- ✅ **FILE-4 Files onto a track**: a sound file goes onto the track of an earlier one, so recordings of several
  experiments lie on one lane: after its end, at a time, or at the time the file says it was made. A new track stays
  a choice.
  - Done: `session.tapes.open_file_onto(path, track, start, spill)` joins the track's tape and writes under the earlier
    file's name, so the run lands on that track; it is shown over its own span, the runs below showing around it.
    `Append` starts where the last run on the track ends, `At` at a time, `FileTime` where the file says. Another
    channel count is refused with `OtherChannels`. Another sample type widens the track to hold both (FILE-10). Every
    file run keeps its file's name, saved with its tape (sw_items w1.7), which names its track
    (`sw_commands/src/onto.rs`, `sw_session/src/file.rs`, `sw_capture/src/shown.rs`).
  - Done: `session.tapes.file_time(path)` says when a file was made and from where: a Broadcast WAV `bext` chunk, a RIFF
    LIST INFO `ICRD`, a FLAC Vorbis comment `DATE`, else the file's modified time, which may be wrong
    (`sw_sound/src/made.rs`, `sw_sound/src/bext.rs`).
  - Done: `session.tapes.remove_file_run(run)` takes a file's run back, so a placed file can be placed again. Contract
    v33. Tests: `sw_commands/tests/it/onto.rs`, `sw_sound/tests/it`.
  - Done: a file dragged over a sound lane shows its zones: the lane's body places it at the time under the pointer,
    which a line names; at the lane's end Append, At file time (the time read, with its source and "may be wrong"
    for a modified time) and New track, each with a tooltip (`sw_timeline_ui/src/onto.rs`).
  - Done: the bottom bar's Placed choice moves the last drop's files to another of the four places, or Keep ends it;
    off with the reason while a file is still read (`sw_session_ui/src/open/placed.rs`).
  - Done: a lane holding several files' runs names them in its source badge and opener (eventfull TL-241,
    `Commands::file_of`). Tests: `scopewright/tests/it/onto.rs`, snapshot `onto_zones`.
- ✅ **FILE-5 Import asks where**: File, Import asks where the picked file goes before it reads it, with the places
  a drop on a lane offers (FILE-4).
  - Done: `session.tapes.onto_tracks(path)` lists the tracks that hold files of the file's kind (sound tracks today),
    each with its end and why it would refuse the file (`sw_commands/src/onto.rs`).
  - Done: a modal dialog (vhrd_egui's `ve_theme::Dialog`) asks Onto (each such track, or New track), Start (Append,
    At file time or At time, with a typed time) and Import or Don't import; Escape or a click outside imports
    nothing. A session without such a track imports at once (`sw_session_ui/src/open/import.rs`).
  - Done: once an imported file is read, the timeline glides to its run, zooming on a log scale (eventfull TL-60,
    `sw_timeline_ui/src/glide.rs`, `sw_session_ui/src/open/reads.rs`).
  - Done: the Audio dialog picks several files, all imported, up to `PICKED_MAX` (64): one answer places all of
    them, or Each file asks about one after the other (`sw_session_ui/src/open/native.rs`, `model.rs`).
    Tests: `sw_commands/tests/it/onto.rs`, `scopewright/tests/it/onto.rs`.
- ✅ **FILE-6 Sound file metadata**: a sound track keeps what its file said of itself, and its info shows the
  track as a sound, not a bare series.
  - Done: reading a sound file keeps its rate, channels, sample format, bits a sample, length, container, codec and
    tags (title, date, originator and the like from INFO, bext or Vorbis comments, eventfull TL-249) as a
    `sw_items::sound::SoundSource` (w1.8), the application item of the file run's record, so a saved project keeps it
    (`sw_sound/src/source.rs`, `sw_commands/src/reading.rs`, `sw_capture` `begin_holding`).
  - Done: the lane's card and info window name the track `sound · WAV · 48 kHz · 24-bit · 2 channels`, with File
    and Tags rows (eventfull TL-250, `sw_timeline_ui/src/notes.rs`). Tests: `sw_commands/tests/it/sound.rs`,
    `sw_timeline_ui/tests/it/sound.rs`.
- ✅ **FILE-7 Play across a lane of files**: Space plays the files' runs on a lane as one. Play starts at the cursor,
  is silent over a gap and goes on into the next file.
  - Done: `LaneSound` reads every shown run of a track as one sound at any shape (`sw_sound/src/lane.rs`). Where runs
    overlap, the one drawn on top plays. The timeline plays it (`sw_timeline_ui/src/play.rs`).
  - Done: the timeline's run reaches the end of the last run, also of a file placed past the session's time. Play from
    a cursor there no longer jumps to 0 (`Commands::runs_end`, `sw_timeline_ui/src/lib.rs`).
    Tests: `sw_timeline_ui/tests/it/runs.rs`, `sw_sound/tests/it/lane.rs`.
- ✅ **FILE-8 Dialogs open where the last pick was**: File, Open and File, Import open their dialog in the folder
  the last pick of their kind came from, projects and sound files apart, kept over a restart.
  - Done: `Folders` is shared by the app's windows and saved in the app's settings (`app.ron`)
    (`sw_session_ui/src/open/folders.rs`, `scopewright/src/app.rs`). Tests: `scopewright/tests/it/open.rs`.
- ✅ **FILE-9 Seek a playing lane from a linked view**: a cursor put in another timeline, a table or a histogram seeks
  the lane playing. Off the lane it lets the player go; it never snaps back to the playhead.
  - Done: `Playback::drive` takes in the linked view first (`sw_timeline_ui/src/play.rs`); the player syncs its view
    before it reads the cursor (eventfull 6b976725, TL-104). Tests: `sw_timeline_ui/tests/it/linked.rs`.
- ✅ **FILE-10 A file of another sample type joins a track whole**: a 32-bit file placed onto a 16-bit track hid the
  older run behind "holds samples of another shape". Its spectrogram showed in pieces. Now the file and the track go
  to the narrowest type that holds both without loss: 16 and 32-bit integers to 32-bit integers, 16-bit integers and
  32-bit floats to 32-bit floats, 32-bit integers and floats to 64-bit floats. No sample loses a bit.
  - Done: `sw_sound::Stored::holding` picks the type; `write_paced` widens a narrower file exactly, and `rewrite`
    writes a track's earlier runs anew as the wider type (`sw_sound/src/write.rs`, `widen.rs`). The read job writes
    the copies, then puts them in the places of the runs, each over its own span, together with the new run under
    one lock (`sw_commands/src/reading.rs`, `sw_session/src/file.rs` `replace_file_runs`). Each analysis lane
    computes its part over a copy anew. The bytes of a replaced run stay in the project file.
  - Done: `onto_tracks` says per track how the file widens it (`Widening`), and the import dialog shows it under the
    track before the import starts: "the track becomes 32-bit; its 2 earlier runs are rewritten (+4.0 MiB)"
    (`sw_session_ui/src/open/import.rs`). The spill ask counts the copies.
  - Tests: `sw_commands/tests/it/onto.rs` (32-bit onto 16-bit, float onto 32-bit, a ranged earlier run, a narrower
    file), `sw_commands/tests/it/lanes.rs` (a spectrogram part per file), `scopewright/tests/it/onto.rs` (the dialog,
    snapshot `import_dialog_widens`).
- 🐛 **FILE-11 A 64-bit float file loses bits**: a 64-bit float file is read and stored as 32-bit floats
  (`sw_sound::Stored::of`), because the file reader decodes no wider float. The store holds 64-bit floats (FILE-10).
- ✅ **FILE-12 File menu: Save as…, projects folder, Recent**: File, Save as… shows the system's save dialog (name and
  folder, filled with the suggested free name in the projects folder); File, Open projects folder shows that folder in
  the system's file manager; File, Recent lists the saved projects and the autosaved untitled ones (PLAT-20 spills),
  each marked which it is, newest first, a click opens one.
  - Done: `session.recent` and `session.open_projects_folder` (`sw_session_api`, `sw_commands/src/recent.rs`);
    `Picker::save` and the Save as… action (`sw_session_ui/src/projects/`, `open/native.rs`); the Recent submenu on
    vhrd_egui's dynamic menu entries (CHR-54, `Projects::menu`). Tests: `sw_commands/tests/it/recover.rs`,
    `scopewright/tests/it/projects.rs`.
- ✅ **FILE-14 Rename a project from its tab**: double-click on a project tab (or F2) edits its name in place, Enter
  keeps, Esc drops; the timeline's title shows the project's name. An untitled project just takes the name; a saved
  one is renamed on disk, refused with why when the name is taken, holds a path separator, the project is read-only,
  a comparison, or open in another session.
  - Done: `session.project.rename` (`sw_session_api`, `sw_commands/src/renaming.rs`); the tab's `renamable` edit
    (vhrd_egui CHR-59, `sw_session_ui/src/tabs/`); `Timeline` title follows `session_name`. Tests:
    `sw_commands/tests/it/rename.rs`, `scopewright/tests/it/projects.rs`.
- 🚧 **FILE-13 Dated and undated runs**: a run is dated, by its file or its device, or undated. Zero is not a time,
  so an undated run never lands decades away from dated ones.
  - Done: a time before 1981 is a clock nobody set (Unix or FAT zero, GPS epoch) and counts as no date, in a header
    and in a modified time alike (`sw_items::tape::DATED_FROM`, `sw_sound/src/made.rs`, `bext.rs`).
    `session.tapes.file_time` answers none for such a file, `FileTime` refuses it with `Undated`, and a drop on a
    lane shows "no date" (`sw_commands/src/onto.rs`, `sw_timeline_ui/src/onto.rs`). Tests: `sw_sound/tests/it`,
    `sw_commands/tests/it/onto.rs`. A device's run is dated by the host's clock, but not when that clock reads
    before 1981 (`sw_commands/src/session/mod.rs`; test: `sw_commands/tests/it/record.rs`).
  - Done: each file run counts on a clock of its own, set on UTC by an offset where the file starts; a move puts a
    new offset, so its analyses move with it, and a copy written anew (FILE-10) keeps its clock
    (`sw_capture/src/files.rs`, `sw_session/src/file.rs`). A run stands where the clock of its tracks does
    (`Captures::place_of`); a table or histogram reads a file's events onto the session's clock
    (`sw_timeline_ui/src/linked.rs`). Tests: `sw_commands/tests/it/moves.rs`, `lanes.rs`,
    `sw_timeline_ui/tests/it/runs.rs`, `views.rs`.
  - Done: File, Import gives a file without the date its place needs no default start in a session holding a dated
    run: after the last run, at the cursor or at a typed time, a date in UTC or a session time. When the choices date a
    file in a session of undated runs, it asks whether they are anchored to a date as one group or kept apart
    (`sw_session_ui/src/open/placing.rs`, `import/mod.rs`). `SessionInfo.zero` says where time 0 stands in UTC.
    Tests: `sw_session_ui/src/open/import/tests.rs`, `placing.rs`, `scopewright/tests/it/dated.rs`.
  - Done: a file run keeps what dated it: a `bext` chunk, a `LIST INFO` date, a FLAC tag or the modified time
    (`sw_items` `RunFile.dated`, w1.10; `sw_session/src/file.rs`). A time asked, now, or a move leaves it undated.
    `RunInfo.dated` says so, and a sound lane's info window has a Date row; a modified time may be wrong
    (`sw_commands/src/session/mod.rs`, `sw_timeline_ui/src/notes.rs`). Tests: `sw_session/src/file.rs`,
    `sw_commands/tests/it/files.rs`, `onto.rs`.
  - Done: the timeline of a session holding a dated run folds the gaps of at least `session.fold_from`, 10 min by
    default; one of undated runs shows true time. The gear's choice holds until that changes
    (`sw_timeline_ui/src/folds.rs`). Test: `sw_timeline_ui/tests/it/folds.rs`.
  - Done: a dated session's ruler reads UTC from the session's time 0 and shows the date at day changes; an undated
    one reads session time (`sw_timeline_ui/src/folds.rs`). Test: `sw_timeline_ui/tests/it/folds.rs`, with the
    snapshot `three_days_folded.png` of a recording a day over three days.
- 📋 **NET-1 Network packets**: pcap and pcapng import, dissectors written from the specifications, flows, a
  display filter. `later`
- 📋 **SCR-1 Scripting and a CLI** over the command API (AI-1). `later`

## Dropped and superseded

None yet.
