# Architecture

Scopewright is a Cargo workspace of small crates in declared layers. This page explains how data travels from a
device to the screen, which layer may depend on which, and what each crate holds.

## How data reaches the timeline

A capture starts at a device and ends as tracks on one time axis. Each step is owned by one crate or one kind of
crate:

1. A device presents its own interface through [WireWeaver](https://github.com/vhrdtech/wire_weaver). `sw_devices`
   finds it, and `sw_tree` can show any part of that interface without knowing the device in advance.
2. A bus or device crate (`sw_uart`, `sw_i2c`, `sw_gpio`, `sw_adc`, `sw_log`, `sw_portwright`) subscribes to the
   device's streams and watches its properties.
3. `sw_capture` writes what arrives as items on [eventfull](https://github.com/vhrdtech/eventfull) tracks.
   `sw_clock` maps each device's clock onto the host's, so tracks from several devices line up.
4. `sw_decode` runs decoders. A decoder reads tracks and writes new ones. For example, `sw_decode_bq769x2` reads the
   track of I2C transactions and writes a track of battery-monitor register reads with their meaning.
5. The `_ui` crates draw the panels, and `sw_timeline_ui` draws every track on the shared axis.

## Layers

The folders under `crates/` are the layers, from the bottom up. A crate may depend only on the layers its own layer
allows. [crates.toml](crates.toml), the crate map, lists every crate with its layer and the workspace crates it may
depend on. [spirit_level](https://github.com/romixlab/spirit_level) checks the real dependency graph against it.

| Layer | Holds | May depend on |
|---|---|---|
| `contracts` | types stored on tracks or sent between processes | `contracts` |
| `foundation` | paths, typed settings, register maps of chips | `contracts`, `foundation` |
| `formats` | files of other programs, one reader per format; it knows no capture and no session | `contracts`, `foundation`, `formats` |
| `domain` | devices, capture, the decoder host, one crate per bus or device; no user interface | the layers above, `domain` |
| `commands` | what the commands of the app do, one crate per area of the command API; no user interface | the layers above, `commands` |
| `decoders` | one small crate per chip or protocol | `contracts`, `foundation`, `decoders` |
| `ui` | egui panels over the domain crates | all but `decoders`, `product`, `tests` |
| `faces` | ways in from outside the window: the MCP face and the headless host | `contracts`, `foundation`, `formats`, `domain`, `commands`, `faces` |
| `product` | the app and the decoder worker | all but `tests` |
| `tests` | a fake device and the headless UI harness, for tests only | all but `product` |

A feature comes in pairs: a model crate without a user interface, then a `_ui` crate with its panels. The tile of an
I2C bus, for example, is `sw_i2c` (transactions, what is kept of a bus) and `sw_i2c_ui` (the tile that sends them). A command-line tool, the worker and the tests use the model crate and never pull in egui.

## Commands, agents and MCP

Every action is a command of one [wire_weaver](https://github.com/vhrdtech/wire_weaver) API, `sw_api`. It has one
part per area (session, capture, devices, view, layouts, library, actors), each in its own `_api` crate. A command
has a typed input, a typed result and an effect: read, edit, actuate, reset, destructive. Each device in the session
is mounted under its role with its own API, so a Portwright's power switch is a command too.

```mermaid
flowchart LR
    panels[Panels, palette, shortcuts] --> api
    cli[Command line] --> api
    agent[Agent over MCP] --> mcp[sw_mcp] --> api
    api[sw_api] --> commands[sw_commands]
    commands -- policy by effect --> actors[sw_actors]
    commands --> domain[Session, capture, decoders]
    commands --> devices[Devices, each under its role]
```

- The panels, the palette, the shortcuts, the command line and MCP all call the same API. What a person can do, an
  agent can do.
- `sw_commands` implements the API. It checks each call against the caller's policy (`sw_actors`): by actor, device
  and effect, a command runs, waits for a person's approval, or is refused. Full auto is a policy too.
- `sw_mcp` turns the API into MCP tools through wire_weaver's JSON codec and schema. JSON exists only at that edge.
- `sw_serve` holds a session without a window, for benches and CI. The app links it to serve MCP and the
  command API on two sockets while it runs; `sw_client` connects a program to the second.
- Actions on hardware land on the Who track with their actor, next to what they caused.

## Where decoders run

A decoder sees only the contracts and the register maps. It never sees the domain crates or egui. The same decoder
crate therefore runs inside the app, or in `sw_worker`, a separate process on this PC or on another machine
(`sw_link`). A worker keeps a malformed packet from
taking down the whole session: the worker ends, the app reports it, and the capture goes on.

The contracts, `sw_regmap` and every decoder build without the standard library (`no_std`, with `core` and
`alloc`). They can also run in firmware, or as sandboxed WebAssembly plugins.

## Native first, web second

The native app is the main tool. Native code uses threads, files, processes and async runtimes wherever they help.
The web build runs a subset of the same app in the browser. Every crate except the native binary, the worker and
the test support must compile for WebAssembly. A part that needs the operating system is left out there, and the
web app shows that function as unavailable.

## Outside projects

Scopewright builds on sibling projects, taken by git:

- [vhrd_egui](https://github.com/vhrdtech/vhrd_egui): the app shell, theme and widgets on [egui](https://github.com/emilk/egui).
- [eventfull](https://github.com/vhrdtech/eventfull): track storage and the timeline widgets.
- [wire_weaver](https://github.com/vhrdtech/wire_weaver): the device interface and the client that talks to devices.

## Crates

<!-- spirit-level:crates -->
| Crate | Layer | Description |
|---|---|---|
| [`sw_actors_api`](crates/contracts/sw_actors_api) | contracts | Actors, policies by effect, grants and approvals: who may do what without asking |
| [`sw_analyses_api`](crates/contracts/sw_analyses_api) | contracts | Analysis commands: spectrograms, bursts, rates, filters, heat maps, operators, scripts, programs and packet lanes over the tracks of a session |
| [`sw_api`](crates/contracts/sw_api) | contracts | The command API root: every action a person, an agent or a script can take, one wire_weaver trait per area, each with its effect |
| [`sw_api_types`](crates/contracts/sw_api_types) | contracts | Types every area of the command API shares: ids, session time, targets, selection, actors, policies, approvals, errors |
| [`sw_areas_api`](crates/contracts/sw_areas_api) | contracts | Area commands: what the person drew around in a window, listed, looked at, given to an agent and let go |
| [`sw_camera_api`](crates/contracts/sw_camera_api) | contracts | Camera commands: the frame of a recorded camera at a time, the steps from frame to frame, the Camera view, an agent's leave to see frames, and the cameras of this PC as inputs |
| [`sw_can_items`](crates/contracts/sw_can_items) | contracts | What a signal file makes of the frames of a CAN bus as items on tracks: messages with their signals, and the value of one signal |
| [`sw_capture_api`](crates/contracts/sw_capture_api) | contracts | Capture commands: record, stop, and bounded reads of tracks: summaries, items over a range, measurements |
| [`sw_charts_api`](crates/contracts/sw_charts_api) | contracts | Chart commands: a chart of numbers from its description as JSON, read or written to an SVG, PDF or PNG file |
| [`sw_data_api`](crates/contracts/sw_data_api) | contracts | Data commands: what a project keeps beside its recordings, tables, grids, files, scripts and settings, listed, read, made and taken out |
| [`sw_decode_api`](crates/contracts/sw_decode_api) | contracts | The decoder contract: the tracks a decoder reads and writes, its parameters, and the messages between a decoder host and a worker |
| [`sw_devices_api`](crates/contracts/sw_devices_api) | contracts | Hub commands: the devices found and where, roles bound to them, label, connect, identify, move; each device's own API is mounted at the root under its role |
| [`sw_exports_api`](crates/contracts/sw_exports_api) | contracts | Export commands: the formats and their modules, what of a track or a table goes into which, a look at a file before, and its writing as a job |
| [`sw_firmware_api`](crates/contracts/sw_firmware_api) | contracts | Firmware commands: the latest release for the devices, what each of them records or drives, and their update one after another |
| [`sw_items`](crates/contracts/sw_items) | contracts | Item types on tracks that no ww_stdlib crate owns: power readings, USB Power Delivery messages, register accesses, decoded fields, acts on the Who track, the I2C transactions the app sent |
| [`sw_layouts_api`](crates/contracts/sw_layouts_api) | contracts | Layout commands and the layout file: windows, tabs, tiles and widget state, sources named by role |
| [`sw_library_api`](crates/contracts/sw_library_api) | contracts | Library commands: decoders, register maps, DBC files and command lists the app knows |
| [`sw_net_api`](crates/contracts/sw_net_api) | contracts | Network commands: the packets of a capture by a display filter, one packet in full, and the fields a filter names |
| [`sw_net_items`](crates/contracts/sw_net_items) | contracts | The frames of a network capture as items on tracks, the headers of their layers, the connections they make up and what is wrong with them |
| [`sw_panels_api`](crates/contracts/sw_panels_api) | contracts | Panel file commands: the panels of a project, what is wrong with one, what its parts show now, and a value set or a call made by the part |
| [`sw_picture_api`](crates/contracts/sw_picture_api) | contracts | Picture commands: the tiles on screen, and pictures of a lane, a tile, a window and an area the person drew, each told in text; films of what the app shows and of recorded time |
| [`sw_poses_api`](crates/contracts/sw_poses_api) | contracts | Pose set commands: which track moves which joint of a robot kept in the project, and the pose at a time |
| [`sw_report_api`](crates/contracts/sw_report_api) | contracts | Report commands: a bug report about the app, filled in for the person and sent by the person alone |
| [`sw_script_api`](crates/contracts/sw_script_api) | contracts | Script commands: the scripts of a project, their check, their runs and what a run printed |
| [`sw_session_api`](crates/contracts/sw_session_api) | contracts | Session commands: open, save and close projects, tapes and sources, decoders, comments, undo, jobs and the change feed |
| [`sw_share_api`](crates/contracts/sw_share_api) | contracts | Share commands: a link to a saved project started, answered and ended, and the link of another PC opened |
| [`sw_share_guest_api`](crates/contracts/sw_share_guest_api) | contracts | All that a guest of a shared project may call at the other end of a link: say its name, list the files, read ranges |
| [`sw_traffic_api`](crates/contracts/sw_traffic_api) | contracts | Live traffic commands: the network cards and USB buses of this PC, what a capture of them needs, and its start |
| [`sw_updates_api`](crates/contracts/sw_updates_api) | contracts | Update commands: the running and kept releases, check, download, pause, switch, follow and restart |
| [`sw_usb_items`](crates/contracts/sw_usb_items) | contracts | The packets of a USB capture as items on tracks: who sent them, their transfer, their request and how it ended |
| [`sw_view_api`](crates/contracts/sw_view_api) | contracts | The shared view: selection, cursors, visible range, markers and pointers, the same for a person and an agent |
| [`sw_address`](crates/foundation/sw_address) | foundation | The link to a place in a recording as text: project, track, time, item and layout, written and read, and which path in one may be opened |
| [`sw_client`](crates/foundation/sw_client) | foundation | Connects a program outside the app to its command API: finds the running app's window, says who the program is, shows the token of its tile |
| [`sw_compute`](crates/foundation/sw_compute) | foundation | The one pool all analysis work runs on: as many cores as the machine has or a setting says, at low priority, in turns between the jobs |
| [`sw_dbc`](crates/foundation/sw_dbc) | foundation | DBC files: the messages and signals of a CAN bus as data, read as far as a file goes, and a frame's bits turned into numbers with units |
| [`sw_describe`](crates/foundation/sw_describe) | foundation | What a person and an agent read of an item: its line, label, class, rows and fields, told once per item type |
| [`sw_dissect`](crates/foundation/sw_dissect) | foundation | Dissectors of network packets, written from the standards: one module per protocol behind one contract, for the layer tracks, the filter and the detail tree |
| [`sw_filter`](crates/foundation/sw_filter) | foundation | The core of every filter of items: tests of the named fields of an item, joined by and, or, not, answered in one walk over it |
| [`sw_guide`](crates/foundation/sw_guide) | foundation | What an agent is told of Scopewright: the start text, worked calls by topic, what the app can do and the search over it |
| [`sw_item_text`](crates/foundation/sw_item_text) | foundation | The items of tracks told as text, the same wherever a person or an agent reads them: acts of the Who track, I2C transactions, USB PD messages |
| [`sw_layouts`](crates/foundation/sw_layouts) | foundation | Layout files: save, load, export; roles bound to sources, pinned to a device where the person chooses |
| [`sw_lines`](crates/foundation/sw_lines) | foundation | Logic lines as a decoder reads them: levels as changes in time, the filter of short pulses before every decoder of lines, and what says how good the input was |
| [`sw_mesh`](crates/foundation/sw_mesh) | foundation | Meshes out of files: STL, glTF, OBJ, 3MF and COLLADA read in plain Rust within limits, with parts, colours, unit and up axis, and a coarse copy for small pictures |
| [`sw_os_traffic`](crates/foundation/sw_os_traffic) | foundation | Live traffic of this PC: which sources the system has, why one can't be used, and the closed list of what the capture helper is asked for |
| [`sw_packet_socket`](crates/foundation/sw_packet_socket) | foundation | What a capture needs of a Linux packet socket and no safe crate has: the ring of packets shared with the kernel, packets for other PCs, VLAN tags and losses |
| [`sw_paths`](crates/foundation/sw_paths) | foundation | Config, data and cache folders per release channel |
| [`sw_pcb`](crates/foundation/sw_pcb) | foundation | Pictures of circuit boards: a board snapshot from KiCad and the small file that names its parts, pins and nets, read into one picture in millimetres |
| [`sw_process`](crates/foundation/sw_process) | foundation | Starts a program of ours over its standard input and output, limits its memory, confines it and ends it |
| [`sw_regmap`](crates/foundation/sw_regmap) | foundation | Register maps of chips as data: registers, bit fields, enumerations and scaling, read by decoders and by the register editor |
| [`sw_robot`](crates/foundation/sw_robot) | foundation | The tree of a robot: its parts, joints, limits and shapes, and the place of every part from the values of the joints |
| [`sw_script_engine`](crates/foundation/sw_script_engine) | foundation | The engine a script runs in: Rhai compiled to bytecode, with limits on its steps, values and text, and its errors as faults |
| [`sw_settings`](crates/foundation/sw_settings) | foundation | Typed app settings, saved and loaded so that old files keep loading |
| [`sw_import_labspec`](crates/formats/sw_import_labspec) | formats | Spectra from the .ngs files of LabSpec: the curve with its axes, the settings it was measured with and the steps it went through |
| [`sw_ogg`](crates/formats/sw_ogg) | formats | Sound in Ogg files, Opus and Vorbis, read in pure Rust: pages checked, samples placed by the file's own positions, damage counted |
| [`sw_pcap`](crates/formats/sw_pcap) | formats | pcap and pcapng files read into a track of frames |
| [`sw_sound_files`](crates/formats/sw_sound_files) | formats | Sound files opened from any source of bytes, whatever their format: one head, one kind of block, and what was left out |
| [`sw_sound_reader`](crates/formats/sw_sound_reader) | formats | The readers of sound files, WAV, FLAC, MP3, M4A and more, and of raw samples, as a module behind the reader contract |
| [`sw_waves`](crates/formats/sw_waves) | formats | The waveforms of simulations and logic analyzers: VCD, FST and GHW files read into a bank of their signals, and how their items are told |
| [`sw_actors`](crates/domain/sw_actors) | domain | Actors and their policies by effect: ask, allow or refuse, grants per device, approvals, full auto, the stop switch, what is always allowed on this PC |
| [`sw_adc`](crates/domain/sw_adc) | domain | Analog-to-digital converter channels as series tracks |
| [`sw_agent`](crates/domain/sw_agent) | domain | Agents that run in a tile: which programs, how each starts, the token that ties one to its tile, and its life |
| [`sw_agent_skill`](crates/domain/sw_agent_skill) | domain | Puts the skill for coding agents of an installed release into the folders those agents read, renews it and takes it away, and leaves what it did not make |
| [`sw_areas`](crates/domain/sw_areas) | domain | The areas a person drew around in a window: their pictures, who holds and who may see one, and what a comment on one keeps of it |
| [`sw_attach`](crates/domain/sw_attach) | domain | Decoders attached to the sources of a session: attaching, detaching, how fast they decode, and their tracks as sources |
| [`sw_audio_in`](crates/domain/sw_audio_in) | domain | A sound card's input as the Record panel sees it: its card and readings over the API, what the panel asks of it |
| [`sw_burst_maths`](crates/domain/sw_burst_maths) | domain | The mathematics of bursts: how one decays, whether it rings, its shape, and the groups of bursts that are alike, with the same bits on every PC |
| [`sw_camera`](crates/domain/sw_camera) | domain | Recorded cameras: which track is one, the frame at a time and the ones beside it, where frames are missing, how its packets are told |
| [`sw_camera_in`](crates/domain/sw_camera_in) | domain | The cameras of this PC as inputs: listed without opening one, opened by a leave alone, previewed, set up and recorded beside the signals |
| [`sw_camera_take`](crates/domain/sw_camera_take) | domain | A camera's frames recorded onto a run as the camera sent them: a packet track, with each frame's time, number and flags beside it |
| [`sw_can`](crates/domain/sw_can) | domain | CAN buses: frames on a track, send, periodic messages |
| [`sw_capture`](crates/domain/sw_capture) | domain | A capture: the eventfull run, its tracks, and the writers that turn device streams and observed properties into items |
| [`sw_captures`](crates/domain/sw_captures) | domain | The captures of other logic analyzers: sigrok session files and the exports of Saleae Logic 2, read into a bank of their digital channels and curves in volts |
| [`sw_chart_board`](crates/domain/sw_chart_board) | domain | The open chart tiles of the app: what each shows, and what a command wants it to show |
| [`sw_chart_tables`](crates/domain/sw_chart_tables) | domain | Charts of the sciences from tables: which kinds a table's columns fit, their first roles, and the reading of a project's table for a chart |
| [`sw_chart_tracks`](crates/domain/sw_chart_tracks) | domain | Charts of recorded tracks: which chart fits a track, the saved description of one, its reading and computing off the UI thread |
| [`sw_clock`](crates/domain/sw_clock) | domain | Device time mapped onto the host clock, so tracks of several devices align |
| [`sw_compare`](crates/domain/sw_compare) | domain | The projects a comparison attaches: where each lies in time, how they line up, and what of theirs shows |
| [`sw_data`](crates/domain/sw_data) | domain | What a project keeps beside its recordings: files, tables, scripts and settings by path, taken in, read, made, kept on this PC and taken out |
| [`sw_data_jobs`](crates/domain/sw_data_jobs) | domain | Work on tables run as a job of a session, its answer kept for whoever began it, with a limit for each caller |
| [`sw_decode`](crates/domain/sw_decode) | domain | The decoder host: the registry of decoders, attaching one to tracks, running it in the app, in a worker process or on another machine |
| [`sw_delay`](crates/domain/sw_delay) | domain | How far the drawn data of each source is behind its device, and in which part of the way, from samples of its items |
| [`sw_demo`](crates/domain/sw_demo) | domain | The start page's demo loop, whose signals draw the word SCOPEWRIGHT, written into a store of its own; and the robot demo's made arm |
| [`sw_demo_dongle`](crates/domain/sw_demo_dongle) | domain | The pretend dongle of the demo: Portwright's own mock in this process, mounted as a device, and the script that makes it live; empty on the web |
| [`sw_derived`](crates/domain/sw_derived) | domain | Tables made from a span of a recorded track: its events, its samples, a histogram or a spectrum, as a job that names its source |
| [`sw_describers`](crates/domain/sw_describers) | domain | The describers of every item type the app knows, for whoever reads a project: the app, an agent, a program |
| [`sw_device_capture`](crates/domain/sw_device_capture) | domain | The streams of devices as tracks: what a device stream is on a track, and the recorder that writes its items |
| [`sw_devices`](crates/domain/sw_devices) | domain | Devices found through the WireWeaver hub and directly: the list, labels, identity, firmware and board info, connection state, moves |
| [`sw_dfu`](crates/domain/sw_dfu) | domain | Firmware update: what a device says of its firmware, the steps of an update and what each left behind, the updates of a session |
| [`sw_entries`](crates/domain/sw_entries) | domain | The entries of a project as its commands tell them: listed by path, searched and sorted, each with its size and its state |
| [`sw_export`](crates/domain/sw_export) | domain | The session's data and the project's tables as files of other programs: what can be exported to which format, the settings in force, a preview, and the sources |
| [`sw_export_programs`](crates/domain/sw_export_programs) | domain | The export modules in use and the export programs of this PC: the folders they lie in, which the person allowed, the start and end of one for an export |
| [`sw_gpio`](crates/domain/sw_gpio) | domain | GPIO banks: mode, level, pull and speed per pin, edges on a track |
| [`sw_i2c`](crates/domain/sw_i2c) | domain | I2C buses: read, write and write-read transactions, saved command lists, transactions on a track |
| [`sw_import_csv`](crates/domain/sw_import_csv) | domain | Tables and captures from CSV files: what a file looks like is guessed with a reason, shown and corrected, then read in columns |
| [`sw_imports`](crates/domain/sw_imports) | domain | The imports of a session: a file opened once, looked at by its readers and taken into the project's tables as a job |
| [`sw_jobs`](crates/domain/sw_jobs) | domain | A session's jobs: long commands run in the background, their progress and limits, and the analyses of tracks run as jobs |
| [`sw_keeps`](crates/domain/sw_keeps) | domain | The keep rules of recorded tracks at work: which track has which, the decoders that data waits for, and what these found |
| [`sw_lane_filter`](crates/domain/sw_lane_filter) | domain | The filters of lanes at work: what each kind of track offers a filter, and the items of a lane judged on a thread of its own while it is recorded |
| [`sw_lane_split`](crates/domain/sw_lane_split) | domain | How a track of a value of any type splits into lanes: a state per enum and bool, a graph per number, the fields of a variant, an option and a short array; and how the lanes are arranged |
| [`sw_link`](crates/domain/sw_link) | domain | Connections between Scopewright processes over wire_weaver byte streams: decoder workers here or on another machine, later a session served elsewhere |
| [`sw_live`](crates/domain/sw_live) | domain | The values the open panels follow now, on tracks of a store in memory that forgets, so a panel draws them as the timeline does |
| [`sw_log`](crates/domain/sw_log) | domain | Device logs as a text track, defmt frames decoded with the firmware's table |
| [`sw_logic`](crates/domain/sw_logic) | domain | Logic analyzers: what one is asked for and what fits it, its raw words and transitions as levels, and a capture as digital lanes with the place of its trigger |
| [`sw_looks`](crates/domain/sw_looks) | domain | The looks of the open projects at work: scripts that show the items of tracks, each on a thread of its own, their answers kept |
| [`sw_mcap`](crates/domain/sw_mcap) | domain | MCAP files: the container, the export format and the reader that makes tracks of its messages |
| [`sw_module_entries`](crates/domain/sw_module_entries) | domain | The entries that the modules in use put into the app's menus: what each fits, what it runs, and why it is off |
| [`sw_modules`](crates/domain/sw_modules) | domain | The modules in use, of every contract: what each offers, and how one is started, the app's own or a program |
| [`sw_net`](crates/domain/sw_net) | domain | Network traffic: the packets of a capture page by page, display filters over their fields, one packet as a tree, and how its items are told |
| [`sw_own_tracks`](crates/domain/sw_own_tracks) | domain | Values of a program outside the app on tracks of its own: a queue any thread fills, sent over the command API, dropped and counted or waited for while the app is away |
| [`sw_panel_files`](crates/domain/sw_panel_files) | domain | Panels as KDL files of a project: the last good text, what each part is bound to, whether it fits the device, and the list of what it may set |
| [`sw_pipelines`](crates/domain/sw_pipelines) | domain | A decoder or an analysis of a program run on one track of a session: what it takes, its settings, the job that runs it and the run it writes |
| [`sw_places`](crates/domain/sw_places) | domain | The places of data outside a project: what this PC keeps for every project, the folders and projects attached, and copies to and from a project |
| [`sw_portwright`](crates/domain/sw_portwright) | domain | Portwright's own functions: power switches and power cycle, the meter, plug, SBU and hub state, button and switch events, USB Power Delivery offers |
| [`sw_portwright_farm`](crates/domain/sw_portwright_farm) | domain | Many Portwright dongles at a glance: which there are, how each stands, and what one button did to several |
| [`sw_portwright_update`](crates/domain/sw_portwright_update) | domain | Updates the firmware of a Portwright over USB with Portwright's own update code; empty on the web |
| [`sw_poses`](crates/domain/sw_poses) | domain | Pose sets: the joints of a robot of the project bound to tracks, their text, and the pose at a time |
| [`sw_producers`](crates/domain/sw_producers) | domain | The eventfull producers run over a track of the store, such as the bursts of a series and the rate of an events track, each writing its result as a run of its own |
| [`sw_programs`](crates/domain/sw_programs) | domain | The module programs of this PC for every contract: the folders they lie in, which of them the person allowed and what for, the start and end of one |
| [`sw_project_file`](crates/domain/sw_project_file) | domain | A project on disk: its file and its folder of files, found, measured and removed together |
| [`sw_project_reader`](crates/domain/sw_project_reader) | domain | A project read without the app: its runs and tracks by name, samples into given buffers, events and tables as columns, nothing written |
| [`sw_questions`](crates/domain/sw_questions) | domain | The answers of capture.ask as an agent can afford them: evenly spaced rows as columns, tones over time, a size limit with a cursor, rounded numbers |
| [`sw_reader`](crates/domain/sw_reader) | domain | Reads a capture's tracks: items in time order, their values as fields and text, a series as a signal |
| [`sw_readers`](crates/domain/sw_readers) | domain | The readers of files that come with the app: CSV and LabSpec .ngs, each behind the reader contract |
| [`sw_recipes`](crates/domain/sw_recipes) | domain | Recipes of steps on tables: kept at a path, checked, run as a chain on a table in memory, and what their results say of how they came to be |
| [`sw_recording`](crates/domain/sw_recording) | domain | The devices under the roles and what is recorded of them: the hub area, sources, inputs and their readings, recordings, sound takes, and going on once a device is back |
| [`sw_report`](crates/domain/sw_report) | domain | The parts of a bug report about the app: its versions, its log lines with home, user and host replaced, what an area holds |
| [`sw_script`](crates/domain/sw_script) | domain | Scripts without their language: the table of commands a script names, the rules of the check, the runs with their limits and output, and the host a script calls |
| [`sw_script_process`](crates/domain/sw_script_process) | domain | A process per run of a script: the app's side, which starts it and trusts nothing it says, and the side of the process, which runs any language |
| [`sw_script_rhai`](crates/domain/sw_script_rhai) | domain | Scripts in Rhai, compiled to bytecode: programs, analyses, decoders and looks; the only crate that knows the language |
| [`sw_serial`](crates/domain/sw_serial) | domain | Serial ports of this PC as devices: listed by their USB names, opened when used, each served as ww_uart::Uart beside the hub's devices |
| [`sw_session`](crates/domain/sw_session) | domain | Projects, tapes and sessions: the sources of a session, the shared view, the Who track, the saved project file |
| [`sw_session_clock`](crates/domain/sw_session_clock) | domain | The clocks of a project's sessions: each session's own, anchored to UTC, and where the runs of earlier sessions sit on it |
| [`sw_session_host`](crates/domain/sw_session_host) | domain | The process side of the open sessions: their clock and background work, which are open and bound to whom, which records each stream, how fast each store fills |
| [`sw_sound`](crates/domain/sw_sound) | domain | Sound files of any format written onto a series track of a tape, and such a track read back as sound to play |
| [`sw_sound_take`](crates/domain/sw_sound_take) | domain | A sound card's capture stream recorded onto a run of its own, on a thread of its own |
| [`sw_spi`](crates/domain/sw_spi) | domain | SPI buses: the frames a monitor saw and the transfers of a track, told as text |
| [`sw_step_run`](crates/domain/sw_step_run) | domain | A step of any module run on tables in memory, with its progress, a stop and a limit of memory |
| [`sw_step_tries`](crates/domain/sw_step_tries) | domain | A step tried on a table given with a call: the steps there are, the checks of what was given, the run and its answer |
| [`sw_steps`](crates/domain/sw_steps) | domain | The steps on curves that come with the app: spikes, baseline, smoothing, ripple, scale, range, spacing, a fit of bands, the decay of bursts and their groups, each behind the step contract |
| [`sw_take`](crates/domain/sw_take) | domain | What every take on a thread of its own shares, a sound card's, a camera's or live traffic's: its stop and its end, the notices it keeps, the pauses between tries |
| [`sw_tiling`](crates/domain/sw_tiling) | domain | The tiles of the app's windows as the commands know them: what each window tells, what an arrangement makes of a desk, whether the person is asked, what undoes it |
| [`sw_track_defs`](crates/domain/sw_track_defs) | domain | Definitions of tracks that a capture adds: the root of their keys, and banks of digital signals with names, widths and scopes |
| [`sw_track_reads`](crates/domain/sw_track_reads) | domain | The reads of a session's tracks: what each is, pages of its items, its numbers, its samples, how it grows |
| [`sw_traffic`](crates/domain/sw_traffic) | domain | Live traffic of this PC in a recording: what can be captured and why not, the helper with rights as what a module's source reads, and the capture that runs |
| [`sw_traffic_source`](crates/domain/sw_traffic_source) | domain | Live traffic of this PC as the source of a module: packets as the items that a capture file gives, with its settings and its filter |
| [`sw_tree`](crates/domain/sw_tree) | domain | A device's interface tree from introspection: call any method, read and write any property, watch any stream |
| [`sw_tree_form`](crates/domain/sw_tree_form) | domain | What a person fills in for a value of a model: its fields, shaped by their types, with names, units and ranges |
| [`sw_turns`](crates/domain/sw_turns) | domain | How a track says an orientation, and how its thing stands at a time |
| [`sw_uart`](crates/domain/sw_uart) | domain | UART ports: line settings, send, received bytes as chunks on a track |
| [`sw_video`](crates/domain/sw_video) | domain | Films of the app and of recorded time: the clips and who may see one, their files, the sound that was heard, the voice, single frames and sheets |
| [`sw_calls`](crates/commands/sw_calls) | commands | What the gate and the commands behind it share about a call: its arguments as text, who makes it, and what let it run |
| [`sw_charts`](crates/commands/sw_charts) | commands | A chart from its description as JSON: what is read from its numbers, and its picture as SVG, PDF or PNG |
| [`sw_clip`](crates/commands/sw_clip) | commands | The clip of a time span: what of a session's tracks goes in, and its copy onto a run of its own |
| [`sw_commands`](crates/commands/sw_commands) | commands | Implements the command API: checks each call against the caller's policy, dispatches to the domain crates, logs edits per actor |
| [`sw_data_commands`](crates/commands/sw_data_commands) | commands | The data area of the command API: the entries, tables, files, imports, steps, recipes, settings and places of a project, and which of its calls ask the person |
| [`sw_demo_commands`](crates/commands/sw_demo_commands) | commands | The demos of the command API: the project session.demo fills, its pretend dongle, a script tried on one, and the stage a start page plays on |
| [`sw_layout_commands`](crates/commands/sw_layout_commands) | commands | The layouts area of the command API: saved layouts, the widgets and tiles of the windows, XY views and panel lanes, and what a tour of scripts changes of them |
| [`sw_library`](crates/commands/sw_library) | commands | The library as the commands serve it: the decoders and register maps the app knows, the pictures of boards, and the I2C lists saved per bus |
| [`sw_links`](crates/commands/sw_links) | commands | The links of the sessions: what each leads to and whether it is there, what a caller means by one, and the hand-over of a stretch to an agent |
| [`sw_logic_commands`](crates/commands/sw_logic_commands) | commands | The logic analyzer over the command API: a capture as a job, from arming the device to its lanes on the timeline |
| [`sw_panel_commands`](crates/commands/sw_panel_commands) | commands | The panels area of the command API: lists and checks the panel files of a project, reads what their parts show, and sets or calls by a part |
| [`sw_pictures`](crates/commands/sw_pictures) | commands | Pictures and films of what the app shows, as the commands serve them: who may see what, the films being made, their voice and the sound of the lanes |
| [`sw_pose_commands`](crates/commands/sw_pose_commands) | commands | Robots and orientations over the command API: pose sets and the pose at a time, and how the numbers of a track say an orientation |
| [`sw_script_track`](crates/commands/sw_script_track) | commands | The scripts tied to places of a project's timeline: when play starts each, what the person agreed to, and how each went |
| [`sw_scripts`](crates/commands/sw_scripts) | commands | The scripts of the open projects as the commands serve them: their texts, checks and runs, what the person typed, and what they leave on at their end |
| [`sw_sound_commands`](crates/commands/sw_sound_commands) | commands | Sound files taken into a session: found by path, read as a job onto a tape of their own or an earlier file's track, dated, and taken out again |
| [`sw_spi_commands`](crates/commands/sw_spi_commands) | commands | SPI buses over the command API: a bus watched as a job, and transfers sent |
| [`sw_decode_bq769x2`](crates/decoders/sw_decode_bq769x2) | decoders | Texas Instruments BQ769x2 battery monitors: direct commands and subcommands decoded from I2C transactions |
| [`sw_decode_dbc`](crates/decoders/sw_decode_dbc) | decoders | CAN signals decoded from frames with a DBC file |
| [`sw_decode_i2c_lines`](crates/decoders/sw_decode_i2c_lines) | decoders | I2C transactions decoded from logic lines: starts and stops, addresses, bytes and who acknowledged |
| [`sw_decode_net`](crates/decoders/sw_decode_net) | decoders | Network packets: the headers of each layer, the connections and what is wrong, decoded from captured frames |
| [`sw_decode_spi`](crates/decoders/sw_decode_spi) | decoders | SPI transfers decoded from logic lines: chip select, clock and data in every mode and word size |
| [`sw_decode_uart_lines`](crates/decoders/sw_decode_uart_lines) | decoders | UART characters decoded from logic lines: each bit by a majority around its middle |
| [`sw_decode_usb_pd`](crates/decoders/sw_decode_usb_pd) | decoders | USB Power Delivery: messages and their data objects decoded from raw frames |
| [`sw_across`](crates/ui/sw_across) | ui | What all OS windows of the app show alike: one value per type, the windows that show it, and one clock |
| [`sw_actors_ui`](crates/ui/sw_actors_ui) | ui | The Agents panel: connected agents, their commands, pending approvals, grants and the stop button |
| [`sw_agent_ui`](crates/ui/sw_agent_ui) | ui | The agent tile: an agent's program in a terminal, its start and end, the approvals it waits for |
| [`sw_areas_ui`](crates/ui/sw_areas_ui) | ui | Select anything: the drawing tools of a window, the menu beside a drawing, the comment on an area |
| [`sw_audio_in_ui`](crates/ui/sw_audio_in_ui) | ui | What a sound card adds to the Record panel: its gain, set-up, technical details and trouble, and the toasts of its takes |
| [`sw_camera_in_ui`](crates/ui/sw_camera_in_ui) | ui | What a camera adds to the Record panel: its set-up, preview, size an hour and trouble, and the bottom bar's entry that closes it |
| [`sw_camera_ui`](crates/ui/sw_camera_ui) | ui | The Camera view: the frame at the playhead, its number and time, and the steps from frame to frame |
| [`sw_can_ui`](crates/ui/sw_can_ui) | ui | CAN panels: the frame table, send and periodic messages |
| [`sw_chart_ui`](crates/ui/sw_chart_ui) | ui | The chart tile: one tile for every kind of chart of recorded tracks, linked to the timeline |
| [`sw_data_ui`](crates/ui/sw_data_ui) | ui | The Data page: what a project keeps beside its recordings, listed, taken in and shown |
| [`sw_decode_ui`](crates/ui/sw_decode_ui) | ui | Decoders attached to tracks, their parameters, and decoded items as tables |
| [`sw_device_panels`](crates/ui/sw_device_panels) | ui | What the panels of a device share: the panel itself, its role, its questions, its live feed |
| [`sw_devices_ui`](crates/ui/sw_devices_ui) | ui | The device list with identify, the info panel, the settings editor and firmware update |
| [`sw_export_ui`](crates/ui/sw_export_ui) | ui | The export window: what is exported, the format, its settings, a preview, and the file it goes to |
| [`sw_field_views_ui`](crates/ui/sw_field_views_ui) | ui | Fields of tracks in the views of the timeline: the lanes a track's parts split into, lanes of dragged fields, and the paths of an XY view |
| [`sw_fields_ui`](crates/ui/sw_fields_ui) | ui | A field dragged by its name: picked up from any widget, its menu, the views it can be dropped on, and the command a drop sends |
| [`sw_filter_ui`](crates/ui/sw_filter_ui) | ui | The line a filter is typed in: what is wrong marked, the names that fit at the cursor offered |
| [`sw_gpio_ui`](crates/ui/sw_gpio_ui) | ui | The GPIO pin table: mode, level, pull and speed per pin, read and set |
| [`sw_i2c_ui`](crates/ui/sw_i2c_ui) | ui | The tile of an I2C bus: its power, chips, registers and transactions |
| [`sw_import_ui`](crates/ui/sw_import_ui) | ui | The import windows: file choice, column mapping, preview |
| [`sw_inspector_ui`](crates/ui/sw_inspector_ui) | ui | The inspector of the selection, driven by the shared view, and the value of every track at the playhead |
| [`sw_keep_rules_ui`](crates/ui/sw_keep_rules_ui) | ui | The keep rules of the tracks: the dialog that sets one, its entry in a lane's menu, and the sign on a lane's head |
| [`sw_lane_ui`](crates/ui/sw_lane_ui) | ui | Small lanes in a panel: a device's value over the last seconds, drawn as the timeline draws it, with its menu and its click |
| [`sw_linked_ui`](crates/ui/sw_linked_ui) | ui | What the views of a project's tracks share: one view context, the project each follows, the names of lanes, and what a view offers the export window |
| [`sw_log_ui`](crates/ui/sw_log_ui) | ui | The device log view: lines with level and source, filters, jump to the timeline |
| [`sw_logic_ui`](crates/ui/sw_logic_ui) | ui | The logic analyzer panel: channels, rate, depth, trigger, and the state of the capture |
| [`sw_models_ui`](crates/ui/sw_models_ui) | ui | The models of tracks that say an orientation: a mesh file of the project, read once for all windows, for the lanes and the large view |
| [`sw_module_form`](crates/ui/sw_module_form) | ui | The settings of a module as a form, made from the model the module gives: a module the app has never seen gets the same rows as one of its own |
| [`sw_module_menus`](crates/ui/sw_module_menus) | ui | The entries of modules as the menus of the app show them: on a lane, a selection, a table and a device, and in the menu of modules |
| [`sw_net_ui`](crates/ui/sw_net_ui) | ui | The Packets panel: a capture's packets by a filter, one of them as a tree and as bytes |
| [`sw_orient_ui`](crates/ui/sw_orient_ui) | ui | The Orientation view: the model of a track that says an orientation, large, with its convention, its numbers and their age |
| [`sw_panel_files_ui`](crates/ui/sw_panel_files_ui) | ui | A panel file of a project drawn with the widgets of the device panels, beside its text |
| [`sw_panels`](crates/ui/sw_panels) | ui | What every panel shares: the session's commands, and the window a widget is in |
| [`sw_pcb_ui`](crates/ui/sw_pcb_ui) | ui | A board's picture as a panel draws it: its parts with outline, line work and pins, each pin in the colour of what it carries |
| [`sw_plot_curves`](crates/ui/sw_plot_curves) | ui | The curves of other tables in a plot, the scale and the shift of each curve, and the plot as a layout keeps it |
| [`sw_plot_ui`](crates/ui/sw_plot_ui) | ui | The plots of a project's tables: columns over each other, families, maps and the charts of the sciences |
| [`sw_portwright_ui`](crates/ui/sw_portwright_ui) | ui | Portwright's panels: power switches, the meter, plug state, USB Power Delivery offers, the farm of many dongles |
| [`sw_poses_ui`](crates/ui/sw_poses_ui) | ui | The Robot view: a robot in the pose of the playhead, its joints and the tracks that move them, and the import of a robot or a mesh |
| [`sw_recipe_ui`](crates/ui/sw_recipe_ui) | ui | The panel of a recipe: its steps in order, each on or off with its settings and findings, and the menu of the steps in use |
| [`sw_record_ui`](crates/ui/sw_record_ui) | ui | The Record panel: every input with its live level, its own record button, its set-up and its trouble |
| [`sw_regmap_ui`](crates/ui/sw_regmap_ui) | ui | The register and bit-field editor over a register map |
| [`sw_script_track_ui`](crates/ui/sw_script_track_ui) | ui | The scripts tied to places of the timeline: their lane, their menus, and the card that asks before their first play |
| [`sw_script_ui`](crates/ui/sw_script_ui) | ui | The script tile: the editor, the list of what a script does before it runs, its output, and Run, Pause and Stop |
| [`sw_session_ui`](crates/ui/sw_session_ui) | ui | The session's tabs, its size, saving and recovery, and the dialogs that open files |
| [`sw_share_ui`](crates/ui/sw_share_ui) | ui | The Share panel: start a link, answer who asks to look, end it, and open the link of another PC |
| [`sw_spectrum_ui`](crates/ui/sw_spectrum_ui) | ui | The Spectrum view: the level of a series against frequency over the selection or live, with its tones, cursors, limits and export |
| [`sw_spi_ui`](crates/ui/sw_spi_ui) | ui | The panel of an SPI bus: its transfers, and one to send |
| [`sw_step_ui`](crates/ui/sw_step_ui) | ui | Steps on the tables of a project in tiles: one with its settings and its result in the plot, or a recipe of several |
| [`sw_terminal_ask`](crates/ui/sw_terminal_ask) | ui | The way to a terminal from any panel: what a control asks for, the tile that takes it up, and the tile of a shell on this PC |
| [`sw_timeline_ui`](crates/ui/sw_timeline_ui) | ui | The timeline panel: tracks of every source on one time axis, and an events track's table and histogram |
| [`sw_traffic_ui`](crates/ui/sw_traffic_ui) | ui | The Live traffic panel: the network cards and USB buses of this PC, what a capture of them sees and where it goes, and its start |
| [`sw_tree_ui`](crates/ui/sw_tree_ui) | ui | The generic device view: the interface tree with calls, property editors and stream watchers |
| [`sw_uart_ui`](crates/ui/sw_uart_ui) | ui | Terminals on serial ports: a list of every port and a shell, received text with escape codes, send, line settings |
| [`sw_video_ui`](crates/ui/sw_video_ui) | ui | Films from the window: the video tool with its menu and microphone, the outline and the chip of a recording, the note of a clip that is ready |
| [`sw_mcp`](crates/faces/sw_mcp) | faces | The MCP face: list, describe, execute and batch over the command API, follow its streams and feed its sinks, JSON only at this edge |
| [`sw_py`](crates/faces/sw_py) | faces | The Python package scopewright: a project read without the app, as numpy arrays and Arrow columns, and values of a program on the timeline of the running app |
| [`sw_serve`](crates/faces/sw_serve) | faces | The app's ways in on this PC: the sockets for agents over MCP and for programs on the command API, the bridge from stdio, later a session without a window |
| [`sw_share`](crates/faces/sw_share) | faces | Sharing by link: the share with its gate, guests and limits, the files it serves, and the project of another PC read through a link |
| [`scopewright`](crates/product/scopewright) | product | The Scopewright app: a protocol analyzer and test bench that shows buses, signals, power and packets on one timeline |
| [`sw_capture_helper`](crates/product/sw_capture_helper) | product | The one program with a right to capture: opens network cards and USB buses, gives the right up and writes their packets one way as pcapng |
| [`sw_capture_module`](crates/product/sw_capture_module) | product | Live traffic of this PC as a module program: the source of sw_traffic_source, started by the app |
| [`sw_labspec_reader`](crates/product/sw_labspec_reader) | product | The reader of LabSpec files as a module program: the same reader the app has, in a process of its own |
| [`sw_launch`](crates/product/sw_launch) | product | The launcher of an installed Scopewright: starts the current release of the install, falling back to the last good one |
| [`sw_raman`](crates/product/sw_raman) | product | Steps for Raman spectra as a module program: names of bands, the ratio D/G, tube diameters, a check against silicon, wavelength to shift |
| [`sw_scene_ui`](crates/product/sw_scene_ui) | product | What the windows of the app show: their tiles, what each tells of itself, and the pictures and films made of them |
| [`sw_script_cli`](crates/product/sw_script_cli) | product | The command `scopewright script`: checks a script and tries it on the demo dongle, in a session of its own without a window |
| [`sw_site_cli`](crates/product/sw_site_cli) | product | Builds the website's static pages from site/, holds them to the feature files, their links and their size, and serves them to look at |
| [`sw_web`](crates/product/sw_web) | product | The web build's entry: starts the app in a browser page, on the device the page is about |
| [`sw_web_cli`](crates/product/sw_web_cli) | product | Makes the folder of the web build, with a manifest of its files, and serves it to browsers on a local network |
| [`sw_worker`](crates/product/sw_worker) | product | The decoder worker: a process here or on another machine that runs decoders, so a bad packet ends one worker, not the session |
| [`sw_agent_jobs`](crates/tests/sw_agent_jobs) | tests | Jobs a stranger's agent does on a bench of made-up devices over MCP, counted: done, calls, refusals, tokens, wrong claims |
| [`sw_app_testkit`](crates/tests/sw_app_testkit) | tests | The app's command API on a socket in a folder of its own, without a window, for the tests of programs that connect to it |
| [`sw_benchmarks`](crates/tests/sw_benchmarks) | tests | Benchmarks of the session's commands beside a window that draws |
| [`sw_commands_tests`](crates/tests/sw_commands_tests) | tests | The integration tests of the command API: every area of sw_commands through its gate, against fakes, and the export program they start |
| [`sw_fake_agent`](crates/tests/sw_fake_agent) | tests | A program that behaves like an agent in a tile: prints a recorded screen, tells its status and calls one MCP tool |
| [`sw_fake_box`](crates/tests/sw_fake_box) | tests | A fake device with mount slots and the module a test loads in them, in two versions, for tests without hardware |
| [`sw_fake_can_bus`](crates/tests/sw_fake_can_bus) | tests | A fake CAN adapter in memory with two buses a test feeds with frames, losses and errors, for tests without hardware |
| [`sw_fake_device`](crates/tests/sw_fake_device) | tests | A fake device in memory that serves the Portwright interface with a fixed clock, for tests without hardware |
| [`sw_fake_logic`](crates/tests/sw_fake_logic) | tests | A fake probe in memory with a logic analyzer, two SPI buses and a clock, whose signal and answers a test sets, for tests without hardware |
| [`sw_fake_streams`](crates/tests/sw_fake_streams) | tests | The streams of the fake devices: each sends what a test feeds it, plain or with positions and losses |
| [`sw_fake_supply`](crates/tests/sw_fake_supply) | tests | A fake bench supply in memory with a part for each control of a panel, whose readings a test sets, for tests without hardware |
| [`sw_hub_testkit`](crates/tests/sw_hub_testkit) | tests | A real WireWeaver hub in a directory of its own with one device behind it, for the tests of the code that reaches the hub |
| [`sw_hub_testkit_api`](crates/tests/sw_hub_testkit_api) | tests | The API of the test hub's device: wire_weaver generates its server only outside the crate that declares it |
| [`sw_late_testkit`](crates/tests/sw_late_testkit) | tests | An events track of a store in memory with items that came late to it, for the tests of what reads a track |
| [`sw_live_testkit`](crates/tests/sw_live_testkit) | tests | A power meter's readings on a live track, pushed by a test with their times and gaps, for the tests of the small lanes |
| [`sw_mock_portwright`](crates/tests/sw_mock_portwright) | tests | Portwright's own mock in the test's process, mounted as a device, with what the mock does not serve fed by the test |
| [`sw_own_types_testkit`](crates/tests/sw_own_types_testkit) | tests | A made item type with an enum, an option, a result, arrays and nested structs, and items of it, for the tests of what splits a track into lanes |
| [`sw_panel_testkit`](crates/tests/sw_panel_testkit) | tests | Portwright's mock in a session and a panel opened on it by its kind, for the tests of the device panels |
| [`sw_program_testkit`](crates/tests/sw_program_testkit) | tests | An honest analysis as a program would hold it, with a setting, samples and items, for the tests of programs over tracks |
| [`sw_py_testkit`](crates/tests/sw_py_testkit) | tests | Small made projects written to a folder, whole, damaged and unfinished, for the tests of what reads a project without the app |
| [`sw_record_testkit`](crates/tests/sw_record_testkit) | tests | A session with a sound card, a power meter and a bus, all fakes a test feeds, for the tests of the inputs and the Record panel |
| [`sw_sound_import_testkit`](crates/tests/sw_sound_import_testkit) | tests | Sound files on a track of a store, taken in as the app takes them, for the tests of what reads a sound track back |
| [`sw_sound_testkit`](crates/tests/sw_sound_testkit) | tests | Short sound clips, written as WAV and FLAC files or encoded in Ogg files, for the tests of the code that opens and plays sound files |
| [`sw_traffic_tests`](crates/tests/sw_traffic_tests) | tests | The end-to-end tests of live traffic: the module program, a made helper, the gate and the panel together |
| [`sw_ui_testkit`](crates/tests/sw_ui_testkit) | tests | The headless UI harness: a window with the app's theme, fixed build info, image snapshots |
| [`sw_web_testkit`](crates/tests/sw_web_testkit) | tests | The web build's harness in headless browsers: a stand-in of a device's start page, and what watches the app's canvas |
| [`sw_window_tests`](crates/tests/sw_window_tests) | tests | The tests of the app in several OS windows: how often each draws, in a headless compositor |
<!-- /spirit-level:crates -->
