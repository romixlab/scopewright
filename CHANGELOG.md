# Changelog

All notable changes to Scopewright. The format follows [Keep a Changelog](https://keepachangelog.com/), versions
follow [Semantic Versioning](https://semver.org/). Feature IDs refer to [features/](features), indexed in
[FEATURES.md](FEATURES.md).

## [Unreleased]

### Added

- `picture.save` to a path that ends in `.svg` writes a tile, a lane or a view as an SVG (FILE-41).
- `picture.save_window` writes the whole window to an SVG or PNG file, after a question each time (FILE-41).
- Tiles, lanes and controls of an SVG are groups with names, for tooltips on a page (FILE-41).
- File, "Export a tile as a picture…" writes a tile or the whole window as SVG or PNG (FILE-41).
- `picture.take` draws the whole timeline or lanes chosen from it over any span, as `Timeline` (AI-33).
- Pictures of lanes, XY views and robots take a light or dark `theme`, whatever the app shows (AI-33).
- The speed menu and Shift+J play recordings without sound slower than real time, to 1 ns per second (TL-390).
- `session.lanes` orders, sizes, hides and pins the lanes of the timeline, also of one that is open (TL-389).
- `session.lanes.place` puts the lane of a logic recording above, below or between the other lanes (TL-389).
- `view.show` and `view.glide` answer whether the timeline goes there, and why not when nothing moves (AI-5).
- Edit, Undo history lists every step with its author and time; a click goes back or forward to yours (DATA-12).
- `session.history.steps` lists the steps of a project; `go_to` undoes or redoes the caller's own up to one (DATA-12).
- `just site` makes the website's pages from `site/`, and refuses untrue claims, dead links and oversized pages (WEB-1).
- A recording not resumed after a replug tells when and why on its lane and in Sources (TL-4).
- "Record on" there tries again to go on with such a recording, onto the same tracks (TL-4).
- `session.inputs.record_on` tries such a recording again; `stuck` in `session.inputs.list` says why it stopped (TL-4).
- An input's row names the rate and bits its card lost; Set up keeps those in use (REC-22).
- `session.inputs.list` tells in `missed` the rate and bits an input was asked for and cannot give (REC-22).
- The Device panel shows the USB path of a Portwright, and Clear forgets its crash record after a question (DEV-2).
- The Log panel finds the firmware file by build id: in `WW_ELF_PATH`, ww's `[elf] dirs` and the ww cache (LOG-1).
- "Get it from the release" in the Log panel fetches a Portwright's released firmware file and checks its signature (LOG-1).
- `log.fetch_firmware_files`, off by default, fetches the released firmware file without a click (LOG-1).
- A browser page opens a firmware file in the Log panel (LOG-1).
- The Log panel says where the firmware file was found, and keeps an opened one for the next time (LOG-1).
- Operators in a lane's menu makes a track of two series: sum, difference, product or ratio, with its unit (TL-283).
- Operators makes a track scaled and offset, absolute, derived per second or integrated, of any series (TL-283).
- `session.analyses.sum`, `difference`, `product`, `ratio`, `scale`, `absolute`, `derivative` and `integral` do the same for an agent (TL-283).
- `scopewright call COMMAND [JSON]` makes one call to the running app from a shell and prints the JSON result (AI-49).
- `scopewright call --list` and `--help COMMAND` show the running app's commands and what one takes (AI-49).
- Settings, Agents shows how full the list of scripts by other PCs' agents is; a person can clear it (AI-32).
- `analysis.threads` sets how many threads the analyses share, all by default; a change needs no restart (PLAT-88).
- A Settings row shows, sets and removes the project's value where it may have one, and says which holds (DATA-11).
- `scopewright config show --project PATH|NAME` prints what holds in a project and where each value comes from (DATA-11).
- "When an item matches…" in a lane's menu marks it, tells you, stops the recording or runs a script (SCR-15).
- A lane's head shows whether its scripts for an item are armed, how often they fired, and their switch (SCR-15).
- `scripts.entries.put` takes `OnItem`: a recording's items that match a filter start the script, within a limit (SCR-15).
- A mean shows its uncertainty as `1.204 ± 0.003 V` in the Inspector; the tooltip names the source (TL-387).
- `capture.values_at` and `value_at` tell the uncertainty of a value and its source (TL-387).
- `average(input, from, to)` in an analysis script adds a mean with the spread of its samples (TL-387).
- An export of means has a column with their uncertainty (TL-387).
- `session.bands.get` and `show` tell where a track's uncertainty band comes from, and turn it on or off (TL-387).
- "Keep rule..." in a lane's menu holds only a recorded track's newest data, and all of it around errors (REC-27).
- A keep rule can hold the data around warnings too; its dialog says what counts as an error (REC-27).
- Shift+K keeps what just happened on tracks under a keep rule; the command palette has "Keep the selection" (REC-27).
- A lane shows kept stretches as bars: a click goes to the error, a right click lets one go (REC-27).
- A lane's head tells what its keep rule holds, what went and which decoder holds data back (REC-27).
- A keep rule works in a project file too: what goes is deleted from the disk (REC-27).
- An older Scopewright refuses a project file recorded under a keep rule (REC-27).
- A shared link gives guests the tracks recorded under a keep rule (SHR-1).
- The dialog of a keep rule says what the disk holds and the most room the track takes (REC-27).
- A full disk loses nothing at save, close or quit: the project stays open and says what is missing (REC-27).
- A close or quit on a full disk offers to try again, or to lose a named amount (REC-27).
- `session.project.give_up_unwritten` gives up what the disk refuses; only the person calls it (REC-27).
- The lane draws a thin overview of data a keep rule let go, and says it is no data (REC-27).
- `session.keep_rules.list`, `set`, `clear` and `keep` read, change and use the keep rules of tracks (REC-27).
- `session.keep_rules.keep_recent` keeps what just happened, `kept` lists kept stretches and `let_go` lets one go (REC-27).
- The edge timing and the bathtub of one signal of a bank; the channel names the signal (TL-375).
- A clip of a span copies banks of signals, with each signal's value at the clip's start (SCR-1).
- A program run on a part of a track takes banks of signals too (DEC-7).
- Captures stored as banks of signals share one lane with the names, triggers and menu of bits (LA-4).
- `session.logic.name_row` names the rows of a bank of one-wire signals without scopes (LA-4).
- `capture.*` reads a bank of signals as the changes of its signals, with each signal's name and value (AI-2).
- A bank of signals exports as levels, one line per wire, to VCD and tables, and as items (GPIO-3).
- Analyse ▸ Filter in an events lane's menu asks for a field and its range, then makes the filter track (TL-265).
- `session.orientations.get`, `set` and `clear` tell and change what a track's numbers mean as an orientation (TL-384).
- `session.orientations.set_model` chooses the mesh that turns as a track says (TL-385).
- A robot's joint binds to a track of a file, such as an MCAP log, converted by its unit (FILE-31).
- `poses.bind` refuses a track of another dimension with the reason; the Robot view shows it disabled (FILE-31).
- Turns and turns a second are known units in MCAP and DBC files (FILE-28).
- The owner and the guests of a link see each other's named cursor and selection on the timeline (SHR-3).
- A click on a name over the lanes follows that person's view until an own scroll, zoom or Esc (SHR-3).
- Switches hide the cursors of others, stop sending the own one, and keep the guests of a link apart (SHR-3).
- "Layout as text" shows the windows, splits, tabs and tiles as one text to edit, apply and undo (PLAT-9).
- Commands `layouts.text.get`, `check`, `set`, `undo` and `back` read and set the layout as KDL (PLAT-9).
- A KDL file in a project's `panels` folder draws values, controls and charts of devices as a panel (DEV-41).
- Commands `panels.list`, `check`, `open`, `read`, `set` and `press` give agents and scripts the panel files of a project (DEV-41).
- `panels.check` tells each faulty part of a panel with its line, and what its parts find (DEV-41).
- The parts of a panel file can stand on a `grid` or in a `free` area in points (DEV-42).
- "Arrange" on a panel moves and resizes its parts by hand or keyboard, and writes the file (DEV-42).
- An unlocked panel lists the parts that fit each item of a device; a click adds one (DEV-43).
- An item dragged from the tree of a device onto an unlocked panel becomes a part there (DEV-43).
- Delete, a part's menu or a button removes a part of a panel; one undo brings it back (DEV-43).
- "Arrange inside" arranges a grid, free area or section inside a part of another by hand (DEV-43).
- "Make a panel" in a device's view makes a panel file from the ticked items and opens it unlocked (DEV-43).
- "Orientation" in a lane's menu draws quaternions, angles or matrices as small turned models, kept with the project (TL-384).
- "Show large" opens the model of such a track: at the pointer, playhead or live, with the age (TL-385).
- "Find from the data" ranks what an orientation's numbers mean by the accelerometer and gyroscope, each with its error (TL-386).
- Three motions, held level, tilted forward and turned left, say how a sensor sits on its thing (TL-386).
- `session.orientations.find` and `find_mounting` give agents the same answers, and set nothing (TL-386).
- A mesh file of the project can be that model, on the lane and large (TL-385).
- The robot demo records a tumbling orientation sensor on the arm's hand, with a gap (PLAT-87).
- A project opened by a link asks for exactly the bytes a view needs, many parts in one request (SHR-2).
- "Try the robot demo" opens a made arm whose elbow encoder loses a step, seen in lanes and model (PLAT-87).
- `session.demo` takes which demo to open, and the web page's address `?demo=arm` opens the robot demo (PLAT-87).
- Captures of sigrok and PulseView (`.sr`) open on the timeline: digital channels as a lane, analog ones as curves (FILE-39).
- Binary and CSV exports of Saleae Logic 2 import as captures; a `.sal` file says which export works (FILE-39).
- Imported captures keep each digital change at its exact time, and show an unknown level as not known (FILE-39).
- Rows of an imported capture bear the names of its channels, also beyond 32 channels (LA-4).
- An import says when lanes of an earlier import of the same file stay beside it (FILE-38, FILE-39).
- VCD, FST, GHW files open as one bank: tens of thousands of signals, up to 65,535 bits (FILE-38, FILE-40).
- A VCD file of a simulation or logic analyzer opens on the timeline, and its scopes can be picked (FILE-38).
- A simulation with steps of 1 fs longer than 2 h 34 min is refused, with the limit named (FILE-38).
- FST files of GTKWave, Verilator and other simulators open on the timeline, and their scopes can be picked (FILE-40).
- GHW files of GHDL open on the timeline, with enumerations as states and records as separate signals (FILE-40).
- The Robot view shows forces and torques as arrows, with a scale, a legend and their values (FILE-37).
- The Robot view colours parts by one quantity, such as a temperature, and tells each value as text (FILE-37).
- The Robot view draws the path of a point, such as the gripper, over the last seconds (FILE-37).
- A number dropped on a robot's part binds as a joint, an arrow or a colour, by unit (FILE-37).
- Commands `poses.bind_arrow`, `poses.bind_colour`, `poses.bind_trace` bind them; `poses.arrows`, `poses.colours`, `poses.trace` read them (FILE-37).
- `picture.take` and `picture.video.render` draw a robot at recorded times, also with a lane below it (FILE-36).
- "Export…" in the Robot view writes a picture, a video or the joints' data (FILE-36).
- "Row" in the Robot view shows the robot on the timeline as a row of small pictures (FILE-36).
- `scopewright self skill install` or a click puts the skill for agents into their folders; updates keep it current (AI-47).
- The Robot view finds a joint's track, sign, ratio and zero from a hand move, shown as ghost (FILE-33).
- `poses.find` proposes the bindings that explain a move of a joint, and says how sure each is (FILE-33).
- The guide has a topic `robots`: joints bound to tracks, found from a move, and the pose (FILE-33).
- A camera on Linux records beside the signals from the Record panel, its frames untouched, with times and losses (CAM-4).
- The Record panel previews a camera, sets its size, rate and exposure, and tells its size an hour (CAM-4).
- An agent or a script that opens a camera asks the person each time, whatever the rules allow (CAM-4).
- The bottom bar names each open camera and closes it (CAM-4).
- A camera's preview is blank in every picture, film, area and report an agent gets or makes (CAM-4).
- A full disk stops a camera before the signals (CAM-4).
- The Robot view draws a robot in the pose of the playhead, with ages, clock error and missing joints (FILE-32).
- The Robot view binds joints: pick a track or drag a field, then unit, ratio, direction, zero (FILE-32).
- File, Import, Robot or mesh… and drops take in URDF, SDF, MJCF and mesh files after a look (FILE-32).
- A part of a robot and the lanes that move it light up together; a click selects, across windows (FILE-34).
- The Robot view draws setpoints or another recording as a see-through robot, with legend and worst joint (FILE-35).
- Buttons in the Robot view put the playhead to the largest error of the shown or marked range (FILE-35).
- `just agent-jobs` measures how well an agent does jobs with Scopewright, on made-up devices (AI-44).
- Share a saved project by a link, answer each newcomer, and end a guest or the link at once (SHR-1).
- Look at a project of another PC by its link: File, Open link… shows it as it is recorded (SHR-2).
- Entries that a module in use names stand in the menus of lanes, selections, tables, devices and modules (DATA-25).
- `data.module_entries` lists the entries of modules in the app's menus, with the reason where one is off (DATA-25).
- A menu entry of a module can call it about a lane, selection, table or device; a toast answers (DATA-26).
- A module's call that may send or lose something asks the person each time, whoever makes it (DATA-26).
- `data.call_module` calls a module by its menu entry; `data.module_called` answers what came of a longer call (DATA-26).
- The agents' tool `guide` finds what the app can do by the words of a job or by `area` (AI-31).
- A project keeps its attached decoders with settings and inputs, and opens with them attached, decoding nothing anew (DEC-12).
- Undo takes back attaching and detaching a decoder (DEC-12).
- A decoder script in another person's project stands as off until its first Run (DEC-12).
- A decoder can read the output of another: I2C calls read off lines feed the decoder of a chip (DEC-11).
- Lost samples and unreadable items are a gap on a decoder's tracks; the next decoder joins nothing over it (DEC-11).
- Outputs of decoders saved with a project are sources for decoders once it is opened again (DEC-11).
- The agents' tool `guide` finds what the app can do by a job's words, `find`, or by `area` (AI-31).
- `scopewright guide` tells in a shell what the app can do, without the running app (AI-31).
- `skills/scopewright` is a skill for agents: which command, script or package to use for a job (AI-46).
- `examples/` has a script that tests a supply, and Python programs that read a project and log values (AI-46).
- The agents' guide has topics on CAN, the other buses, power, projects and modules (AI-31).
- Drag a field onto a lane of its unit, or past the last lane for a new one (TL-383).
- Drag a field, also a value of a device, onto the X or Y axis of an XY view (TL-383).
- Fields are dragged from the Inspector, pinned cards, event table heads, device trees and small lanes of panels (TL-383).
- While a field is dragged, places that take it light up; the others say why not (TL-383).
- Menus of fields offer Show as a lane, Put on the X axis and Put on the Y axis (TL-383).
- `session.fields` lists a track's fields and shows them in lanes or on XY axes; each is one undo (TL-383).
- A track of video packets shows as a camera's lane: frames, key frames by colour, gaps empty (CAM-1).
- `camera.step` and `camera.jump` move the playhead between frames; `camera.frame` tells the frame at a time (CAM-1).
- The Camera view tells the frame at the playhead, stepped by buttons and keys; pictures are not decoded yet (CAM-2).
- Cameras are blank in an agent's pictures and films until the person allows `camera.see_frames`, once for each project (CAM-3).
- Without that leave an agent gets no camera frames from `capture.item`, exports, derived tables, scripts or programs (CAM-3).
- `session.logic.stream` records a logic analyzer until stopped; lost data is a gap, never a held level (LA-2).
- Programs named `scopewright-NAME` on PATH are listed as modules; none is started before it is allowed (DATA-24).
- The setting `exports.path_programs` switches the search for modules on PATH off (DATA-24).
- The Python package puts values of a program on the timeline of the running app, by name (SCR-3).
- While the app is away, `sw.live` drops and counts values, `sw.record` waits up to a limit (SCR-3).
- Python logs structs, arrays, lines and its logging as tracks, and reconnects when the app is back (SCR-3).
- `session.now` tells the session's time (SCR-3).
- `poses` binds the joints of a URDF or MJCF robot in the project to tracks; each change is undone (FILE-31).
- `poses.pose` tells every joint at a time, with age, clock error and what is beyond a limit (FILE-31).
- `poses.text` and `poses.write` give and take a pose set as KDL text (FILE-31).
- Tracks with a time export as MCAP, which Foxglove, Rerun and ROS 2 tools open (FILE-27).
- MCAP files open on the timeline: numbers, states, log lines and CAN frames, a group for each topic (FILE-28).
- The Record panel shows how far each input is behind its device, "12 ms behind", the parts on hover (REC-26).
- An input that falls behind steadily warns in the Record panel that the PC does not keep up (REC-26).
- The delay of a recorded input can be recorded as a track, from its row or by `capture.record` (REC-26).
- `session.sources.delays` tells how far each source is behind, with its parts and the clock's error (REC-26).
- `capture.values_at` tells what many tracks say at one time, or why one says nothing, page by page (TL-382).
- The Inspector lists every track's value at the playhead: age, filter, change since the selection's start, copy as table (TL-382).
- Copy link, in the menus of selections and lanes, copies a link that later sessions find too (PLAT-86).
- `scopewright LINK` and File, Open link… open a recording at a place, and new files only after a question (PLAT-86).
- The web build shows the place of a link after `#`; `?project=` opens its own server's file (PLAT-86).
- The Linux and Windows installs open `scopewright:` links with Scopewright; macOS has a script for it (PLAT-86).
- `examples/rerun_bridge.py` moves the playheads of Scopewright and the Rerun viewer together (SCR-14).
- `examples/to_rerun.py` sends numbers, states, logs and orientations of a project to the Rerun viewer (SCR-14).
- Module programs signed by Scopewright are allowed without a question; the page Module programs turns them off (DATA-23).
- `just module-sign PROGRAM` signs a module program with the release key (DATA-23).
- A module program that Scopewright withdrew no longer starts; the page says why and asks again (DATA-23).
- The update check brings the signed list of withdrawn module programs; the page says when it last did (DATA-23).
- `just module-withdraw` signs the list of withdrawn module programs; `just withdrawn-send` publishes it (DATA-23).
- A right click on an entry of the Data page offers everything that can be done with it (DATA-1).
- A 3D mouse pans and zooms charts too: plots, maps, histograms, spectra and chart tiles, the one used last (TL-247).
- A line along the top shows which chart or timeline a 3D mouse moves, where several are open (TL-247).
- File, Import has Any file… and every importer there is, those of modules in use too (FILE-26).
- A file that only an importer reads opens its import window when dropped on the timeline (FILE-26).
- `data.importers` lists the importers, `data.import` takes a file in with one by its id (FILE-26).
- File, Import has Picture…, Note… and Text…, which keep a file in the project as it is (FILE-26).
- "Signals of a DBC file…" in the menu of a CAN lane opens the CAN panel without a device (CAN-6).
- "Filter..." in a lane's menu dims what does not match and counts matches; Alt+] and Alt+[ go through them (TL-380).
- Lanes of CAN frames filter by identifier, data and the signals of their DBC file, as `EngineSpeed > 3000` (TL-380).
- Filters of lanes take calculations and calls too, such as `data[0] == 1`; the head marks them as slower (TL-380).
- `session.lane_filters` sets, reads and clears the filter of a lane (TL-380).
- "Signals of a DBC file…" in a CAN lane's menu opens the CAN panel, without a device (CAN-6).
- The CAN panel shows the frames of an imported log; sending and timers say why they are off (CAN-5).
- A DBC file dropped or picked together with a CAN log is offered for its buses (CAN-8).
- A DBC file dropped on a lane of CAN frames names its signals; elsewhere it goes into the project (CAN-6).
- The signals of a DBC file list messages with frames first, with their counts, and are found by identifier (CAN-6).
- Serial ports of the PC are listed as devices: terminal, recordings, agents and scripts use them as any UART (UART-4).
- A serial port sets any baud rate its driver takes, flow control, break, DTR and RTS (UART-4).
- A serial port in use names the program that has it; one without rights names the missing group (UART-4).
- A serial port plugged in again comes back under its role, and its recording goes on (UART-4).
- A Terminal tile lists a shell and every serial port; a click opens one, and typing goes to it (UART-5).
- The command palette has an entry per serial port, and device cards and trees have "Open terminal" (UART-5).
- A terminal goes on by itself, its text kept, once an unplugged device is back (UART-5).
- The baud rate changes and recording starts from a terminal's head; the text shown stays (UART-5).
- Line settings that worked and terminal options are kept per serial port on this PC (UART-6).
- Terminals send a chosen line ending, echo what is typed, stamp lines, show hex and wait between lines (UART-6).
- `session.logic` captures channels of a logic analyzer as a job: rate, depth and trigger, then digital lanes (LA-1).
- `session.sources.attach_lines` puts a decoder on chosen channels of digital lanes, of one source or several (DEC-8).
- `session.spi.buses` lists the SPI buses of the devices (SPI-2).
- `session.spi.watch` records each transfer that the monitor of an SPI bus sees, until its job is cancelled (SPI-2).
- Transfers sent on a device's SPI bus stand on its SPI track, with what came back or the error (SPI-3).
- An SPI bus has a panel: its transfers, bytes to send in hex, a watch and the bus's configuration (SPI-4).
- A panel for logic analyzers: channels, rate, depth, trigger, and Capture and Cancel with progress (LA-3).
- Rows of a captured digital lane bear their channels' names, and a line shows where the capture triggered (LA-4).
- A row of a digital lane can be renamed from the lane's menu; the name stays with the project (LA-4).
- UART characters are decoded from a logic line, with parity, framing and break errors (DEC-9).
- I2C transactions are decoded from two channels of a logic analyzer's lane, with 7 and 10 bit addresses (DEC-9).
- A decoder of lines says when its filter is no longer than a sample, so it takes nothing out (DEC-8).
- The Decoders panel gives a decoder of lines its channels and shows every decoder's parameters as a form (DEC-10).
- An SPI decoder reads transfers from logic lines: every mode, words of 1 to 32 bits, missing lines, noise (SPI-1).
- Decoders of logic lines take out short pulses first, count them and tell when the capture was too slow (DEC-8).
- Packets a pcapng capture lost are told in the comment of the next packet and in the import's notice (NET-2).
- The Live traffic view records the packets of network cards and USB buses of a Linux PC, until Stop (NET-8).
- View and bottom bar say what a capture sees and where it goes, the view before the start (NET-8).
- `traffic.sources` and `traffic.record` do the same for agents; the person is asked for each capture (NET-8).
- A module may ask for the live traffic of this PC, its own permission on the Modules page (NET-8).
- The module `sw_capture_module` takes a capture filter as text, such as `tcp port 443` (NET-8).
- The program `scopewright-capture` captures network cards and USB buses on Linux; administrators install it (NET-8).
- `scopewright-capture` records a full gigabit of the smallest packets without loss, through a ring shared with the kernel (NET-10).
- USB captures of Linux (usbmon) and Windows (USBPcap) open as packets with device, transfer, request and status (NET-9).
- Names and comments of pcapng interfaces and packets show in the packet and on a track of interfaces (NET-2).
- Packet filters compare texts in quotes, as `frame.interface_name == "eth0"` or `frame.comment contains "retry"` (NET-5).
- VLAN tags and ARP packets of a capture are read into fields and tracks of their own (NET-3).
- IPv6 with its extension headers, ICMP and ICMPv6 of a capture are read into fields and tracks (NET-3).
- TCP headers are read into fields and a track of their own, with flags, options and data length (NET-3).
- TCP connections show who opened them and whether they are opening, open, closing, closed or reset (NET-4).
- Packet filters take `and`, `or`, `not`, parentheses, addresses, networks, bytes and sets (NET-5).
- The Packets panel reads on while scrolling, completes filter names and copies a field as a filter (NET-6).
- The fields of a packet and its bytes mark each other in the Packets panel (NET-6).
- The packets that pass a filter become a lane under their capture, saved with the project (NET-7).
- "Make a lane" in the Packets panel puts the packets of its filter on a lane (NET-7).
- "Packets..." and "Lane of a filter..." in the menu of a capture's lane open the Packets panel (NET-6).
- "Packets of this connection" on a connection, or its row in a table, opens the panel on its packets (NET-6).
- `net.open` opens the Packets panel by a filter; `net.connection` gives the filter of a connection (NET-6).
- The packet selected in the Packets panel and the item selected on the timeline follow each other (NET-6).
- Packet filters take `tcp.stream` and `udp.stream`, the numbers of connections (NET-5).
- DBC files: extended multiplexing, float signals, comments, cycle times and value tables are read (CAN-6).
- A CAN signal turns unknown when its message misses three cycles or sends a float that is no number (CAN-6).
- A CAN bus shows the signals its project keeps by themselves once it is recorded (CAN-6).
- `session.can.send_every` sends a CAN frame on a timer until stopped, or its caller, project or device goes (CAN-7).
- CAN frames sent once or on a timer show on the Who track, with sender and outcome (CAN-7).
- The state of a CAN bus and its error counters are recorded, where the device offers them to observers (CAN-9).
- The CAN table sorts and filters identifiers, and a fold opens the signals of a DBC file (CAN-5).
- The CAN panel sends frames on a timer, lists those of the bus, and stops its own on closing (CAN-7).
- The CAN panel saves frames in the project, to name, send, remove and put back (CAN-7).
- The CAN panel takes a DBC file, tells its mistakes and puts ticked signals on the timeline (CAN-6).
- DBC files: more units are known, as mph, bar, m/s² and `meters/sec`, and temperatures show in °C (CAN-6).
- The CAN panel shows the state, error counters and bit rate of the bus (CAN-5).
- CAN logs of candump, Vector ASC and pcapng open as frame tracks, a bus each, with bus errors (CAN-8).
- The CAN panel folds timers, saved frames and signals under counted heads and keeps which are open (CAN-7).
- CAN frames as they came hold still while scrolled up, and a button goes back to the end (CAN-5).
- Capture packets without a time at the start stand at the file's first time (NET-2).
- Sections of an unknown pcapng version are passed over and told (NET-2).
- `session.can.attach_dbc` turns a bus's frames into the messages and signals of a DBC file, some as curves (CAN-6).
- `session.can.dbc` lists the signals of a DBC file of the project and each line with a mistake (CAN-6).
- `session.can.send` sends one CAN frame; one that no bus carries is refused with the reason (CAN-7).
- A CAN panel shows a bus's frames as they came or per identifier, and sends a frame (CAN-5).
- Errors on a CAN bus are recorded and read as text (CAN-9).
- A pcap or pcapng file opens as packets on the timeline: File, Import, a drop, or `session.tapes.open_file` (NET-2).
- Ethernet, IPv4 and UDP headers are decoded onto tracks of their own; damaged packets say what is wrong (NET-3).
- Each UDP connection has a row on the timeline with its packets and bytes (NET-4).
- `net.packets` lists packets by a filter such as `udp.port == 53`; `net.packet` gives one in full (NET-5).
- The Packets panel shows the packets of a capture, and one of them as a tree and as bytes (NET-6).
- The module program "Raman spectra" names bands and gives D/G, tube diameters and the offset from silicon (DATA-22).
- "Bands table" at Fit bands gives the bands with their errors as a table, for the next step (DATA-16).
- `data.create_whole` makes a table or grid with all its cells in one call (DATA-4).
- Recorded samples, real or complex, go out as SigMF: two files named once, with the gaps kept (FILE-25).
- Recorded samples go out as raw IQ in one file; what the file leaves out is told before (FILE-25).
- Programs that decode or analyse tracks are listed in Settings with what they read, give and ask for (DEC-7).
- An allowed program analyses a lane or a selection, from the menu or by command, and gives lanes (DEC-7).
- The device view shows each mount slot: empty, or the name, version and controls of its module (DEV-40).
- A module that goes or changes updates only its part of the view; its calls end with a reason (DEV-40).
- Commands, scripts and agents reach a loaded module as `devices.<role>.<slot>`, with the permissions of its device (DEV-40).
- The streams of a loaded module are recorded and plotted; its tracks name the module and version (DEV-40).
- The Settings page "Storage" lists files taken off the timeline and deletes them for good, after one question (FILE-24).
- `session.project.off_timeline` tells what such files take; `session.project.delete_off_timeline` deletes them and makes the project smaller (FILE-24).
- "Send privately" in the bug report window sends the report to the developers and shows a receipt number (PLAT-80).
- When a private send fails, the window says why, what to do and whether the report may have arrived (PLAT-80).
- `reports.send` gives you the receipt number, or why there is none (PLAT-80).
- One undo takes an imported sound file and what came with it off the timeline; redo brings it back (FILE-2).
- Undo brings back the recordings that a wider file replaced on its track (FILE-10).
- A `.raw` or `.pcm` file goes in through the data import, by its rate, channels and number format (FILE-23).
- Bands, regions and places of a recipe's step are drawn in the plot of what the step gets (DATA-20).
- `data.recipes.run_each` runs a recipe on many tables and makes one table with a row for each (DATA-20).
- The summary of many tables has each band with its errors, ratios to one band, and notes (DATA-20).
- Pick tables on the Data page and choose "Run a recipe on each": one progress, a stop, one summary (DATA-20).
- "Open its recipe" at a summary of many tables opens that run again, to repeat or change it (DATA-20).
- `data.run_recipe_on_each` in a script runs a recipe on many tables and waits for the summary (DATA-20).
- "Add a curve of another table" draws columns of other tables in a plot, with their legend (DATA-5).
- Each curve of a plot takes a scale and a shift for looks; the card shows the true value (DATA-5).
- "Same height", "Stack" and "Reset" scale or shift all curves of a plot at once (DATA-5).
- A layout keeps the plot of a table: its curves, axes, scales and shifts (DATA-4, DATA-5).
- Pick many data files at once: one window takes them all in as one undo step (DATA-15).
- Drop a folder on the Data page to import the files in it that a reader knows (DATA-15).
- An import of many files marks each that differs or fails, and a stop keeps those already read (DATA-15).
- Several dropped files can be imported together, up to 1000 instead of 64 (DATA-1, DATA-15).
- The code page chosen for a LabSpec file is kept on this PC and proposed for the next (DATA-13).
- LabSpec files find their code page by which letters make words, and say why (DATA-13).
- `fields` picks the columns of an answer of `capture.ask`, `bytes` limits its size, and `cursor` goes on (AI-36).
- `capture.ask` answers `tones`: per step of time the strongest tone and the level in a few bands (AI-36).
- The update channel `nightly` offers builds of the newest work, started by hand, once a build carries its key (PLAT-84).
- Leaving or choosing `nightly` moves the app at once, also to an older version; no update does (PLAT-84).
- `just nightly` builds, signs and publishes the branch `nightly` by hand, `just nightly COMMIT` a chosen commit (PLAT-84).
- `just nightly` says when the newest commit brings back one the channel went back from (PLAT-84).
- The app leaves `nightly` only when a readable settings file names another channel; the badge says why it stays (PLAT-84).
- Reset of `updates.channel` in the Settings window writes `stable` into the file (PLAT-84).
- `just release-sign` refuses on a PC that follows the channel `nightly` or keeps a nightly release (PLAT-84).
- `deploy/nightly-signing.sh` stores the nightly key only once its branch, pull requests, runs and environment are checked (PLAT-84).
- `install.sh` fetches from the tag of its own release, so a nightly's installs that nightly (PLAT-84).
- The Power panel counts down when the plug goes off by itself; Renew and a menu set the time (PWR-1).
- The Power panel and the timeline say when a plug is off because its set time ran out (PWR-1).
- All sound tracks play together, mixed; M and S on their heads mute and solo them, like `view.solo` (FILE-19).
- Scripts run over a span of the timeline: they start as play enters it and end as it leaves (SCR-13).
- Scripts on the timeline show captions, wait for Next, and put the tiles back after their stretch (SCR-13).
- Run the scripts of a selected span on the bench, with a new recording and each step's lateness (SCR-13).
- Check a selected span of a track against limits; the lane shows the result, a report exports it (SCR-13).
- `scopewright check FILE` runs a project's checks, exits with 0 or 1, and writes JSON or a report page (SCR-13).
- Entries set to "while recording" start their scripts with a recording; scripts and agents show short notices (SCR-13).
- A script's menu on the timeline sets it to run in play, while recording, or as a check (SCR-13).
- What a script or agent tells the person shows as a toast with its name, never over a terminal (SCR-13).
- A check can sit on a lane that an analysis made, runs again with it and survives its removal (SCR-13).
- The timeline's menus say why a script, a check or a bench run cannot be used there now (SCR-13).
- The flag of a script that recordings start says what it waits for, and how often it fired (SCR-13).
- The setting `start.script_tour` opens the demo with its tour as scripts, to read, change and copy (SCR-13).
- `scripts.entries.here` also tells a script the playhead, whether the timeline plays and how fast, at rest too (SCR-13).
- Scripts and agents write generated tracks in blocks: levels of digital lines, single-precision numbers, CAN frames (SCR-13).
- Scripts make noise, PWM levels, filtered numbers, filled outlines and paths in blocks, the same every run (SCR-13).
- With `start.script_tour` on, a script makes the demo's tracks, as a job with progress (SCR-13).
- `evenly` gives a script times, `rows_of` a list of maps, `next_column` a noise from a drawing (SCR-13).
- Scripts give long lists of numbers to a command many times faster (SCR-13).
- With `start.script_tour` on, the demo opens several times faster: its scenes are made side by side (SCR-13).
- "Design my start page" opens a copy of the shipped start page as a script, to read and change (SCR-13).
- With `start.script_tour` on, the shipped start page plays as a script in place of the built-in loop (SCR-13).
- **Reset the demo** in a project tab's menu brings the demo's shipped scripts and their places back (SCR-13).
- Example scripts for the timeline, a guide topic for agents, and a page about entries, benches, checks and triggers (SCR-13).
- The agent cards start Claude, Codex, Gemini or a shell on any PC of the ssh settings too (AI-32).
- A value that stays the same is drawn on up to now while its device is connected (REC-25).
- Panels draw a device's value over the last seconds; a click shows a recorded moment on the timeline (TL-379).
- Panels keep the values they follow for about 2 minutes in memory, with gaps where nothing was measured (REC-25).
- Agents list the small lanes of panels, change their span and scale, and open a recorded moment (TL-379).
- Values that open panels and the farm follow are live tracks, with a gap where nothing was followed (REC-25).
- The Record panel's set-up shows each channel's average over time as a small lane, with its unit (REC-25).
- The I2C tile draws the bus as wires, turns it on, scans it and says why it fails (I2C-4).
- The I2C tile names, checks and adds chips, and takes register maps of the project and this PC (I2C-4, I2C-5).
- The I2C tile sends one transaction without a row, and lists the last and the saved ones (I2C-4).
- An I2C chip without a register map shows its bytes as a grid; named bytes become a map (I2C-5).
- Register maps are read from and written to TOML files; a mistake is refused with its line (I2C-5).
- An I2C register read on a timer records its values as a lane and shows them as a chart (I2C-6).
- The I2C tile shows a chip's registers by name, from any register map of the app, project or PC (I2C-3).
- A filter finds registers by name or address; groups nothing was read of are folded (I2C-3).
- The I2C tile takes chips at 10-bit and reserved addresses, with their registers by name (I2C-3, I2C-4).
- `library.chips_at` answers which chips may sit at an I2C address (I2C-4).
- `library.regmap` tells a register's width, byte order, scale and group, and how the chip is recognized (I2C-5).
- `library.regmaps` says whether a register map comes from the app, the project or this PC (I2C-5).
- `library.boards`, `library.board` and `library.board_pins` tell a circuit board's parts and pins, read from its snapshot (DEV-39).
- The setting `live.memory` bounds the RAM of the open panels' live values, 32 MiB by default (REC-25).
- A device's card shows what it did last to protect itself, when and why, and who holds its outputs (DEV-38).
- A device's card shows levels that a program arms through `ww_arming::Arming`: who has each and how it ended (DEV-38).
- A device's card unfolds an armed level's safe values, and says when the firmware leaves out who has it (DEV-38).
- A device's card marks outputs without a safe state declared, and firmware too old to say (DEV-38).
- A person sets how long a device waits for a program, and whether a level goes on without one (DEV-38).
- An agent sets how long a device waits for a program, as grants allow, not whether outputs stay on (DEV-38).
- "Export…" in a table's tile and on the Data page writes the table to a file (DATA-4, FILE-15).
- A table's plot or chart goes out as a picture with the conditions and the recipe (DATA-5, DATA-21, FILE-15).
- `session.exports` writes a table of the project to CSV, Excel or JSON with its conditions (DATA-4, FILE-15).
- A table that a recipe made goes out with the recipe, its settings and its findings (DATA-20, FILE-15).
- `session.exports` writes the bands, figures and limits of a result as a table, a row a number (DATA-20, FILE-15).
- A script makes a table with `data.table(name, columns)` and `row(..)`: units checked, finished however the script ends (DATA-9).
- A script reads a column with `data.column`, lists tables with `data.tables`, and plots a table (DATA-9).
- `data.run_recipe` in a script runs a recipe, waits, and gives the paths of its results (DATA-20).
- An example script measures power over supply into a table (DATA-9).
- "Put in example data" on the Data page has a script make two small tables (DATA-1).
- The agents' guide has a topic `data`: make, fill and read tables (DATA-9).
- "Runs on" picks another PC for the cards of Claude, Codex, Gemini and Shell; missing programs say so (AI-32, AI-38).
- `data.derive` makes a table of a track's events or samples, a histogram or a spectrum, over any span (DATA-7).
- A table made from a track names its span, and says when the track shows another recording (DATA-7).
- A right-click on a timeline selection makes a table of its events, samples, histogram or spectrum (DATA-7).
- Rows picked in a table with a time column move the timeline's cursor, or select their stretch (DATA-7).
- The Data page shows a derived table's span on the timeline, and makes a stale table again (DATA-7).
- A step of a recipe takes further tables of the project, such as repeated scans to combine (DATA-20).
- A recipe opens in a tile: its steps move by a drag, switch on or off, and show findings (DATA-20).
- The menu Steps at a table offers the steps of every module in use, under its name (DATA-17).
- A result whose module is gone or another one says that it cannot be made again, and stays (DATA-20).
- A step tells of what it did not find the most that can be there (DATA-17, DATA-20).
- Ctrl+click or Shift+click picks several entries on the Data page; "Run a step" takes them all (DATA-1, DATA-17).
- A step runs on several tables, added and taken out in its tile, so scans of separate files combine (DATA-17).
- "Run a step" at a table opens a tile that tries a step and keeps its result (DATA-17).
- `data.recipes` keeps steps in their order, tries them and runs them on any table, as one undo step (DATA-20).
- A table made by a recipe names it, the versions, settings and findings, and says when it is stale (DATA-20).
- The Firmware panel and the farm write Portwright's latest release over USB; the app needs no other program (DEV-4).
- `firmware.status`, `check`, `uses` and `update` do the same for agents; an update asks the person each time (DEV-4).
- An update says first what the dongle records and drives, and after a failure what gets it back (DEV-4).
- A script can say how a track's items look: label, colour, row, value and card (SCR-12).
- A lane's menu, under Look, chooses the script that shows it, or the plain fields (SCR-12).
- `session.looks.choose`, `clear` and `list` do the same for agents and tell a look's error (SCR-12).
- A file dropped on the Data page opens its import window; several wait on one card (DATA-1).
- Ctrl+V on the Data page takes in a table, a text, a picture or copied files (DATA-1).
- A large file, or one that nearly fills the drive, asks first with its size and what is left (DATA-2).
- The Data page keeps any file, takes a file out, and opens one in another program (DATA-2).
- The Data page keeps entries on this PC for every project and copies them into a project (DATA-8).
- The Data page attaches a folder or another project's data, to read and copy from (DATA-8).
- The person renames, moves and removes what this PC keeps; a removal asks first, as nothing brings it back (DATA-8).
- What this PC keeps, and what is attached, opens in a tile without being copied into the project (DATA-8).
- `data.places`, `attach`, `detach`, `keep_on_pc` and `take_from_pc` do the same for agents and scripts (DATA-8).
- The Data page renames, moves and removes scripts, also into folders; one undo takes it back (SCR-1, DATA-1).
- "Bring them in" on the Data page puts the scripts of an older version where they run (SCR-1).
- Export as Arrow: samples as stored with scale and unit, events with typed columns, runs and gaps told (FILE-20).
- `scopewright export` writes a track of a project file or an open project to a file or a pipe (FILE-21).
- A Python package reads projects without the app: samples as numpy arrays, events and tables as Arrow, files (SCR-11).
- An agent on another PC asks before it reads a file outside the app's folders, and names it (AI-32).
- A script with text of an agent on another PC asks before it reads a file elsewhere (AI-32).
- The list before a script's first run names the commands that read a file of this PC (SCR-1).
- The timeline's menus or the key M place a marker: pick its kind, type its name in place (TL-377).
- A marker's own menu renames it, changes its kind or removes it; one undo takes each back (TL-377).
- The setting `timeline.marker_key` names the key that places a marker (TL-377).
- `session.threads.set_marker_kind` changes the kind of a marker and keeps its name, place and author (TL-377).
- The Record panel lists recordings a crash or a full disk left on no tape; a button gives one (REC-24).
- `session.tapes.on_no_tape` lists recordings on no tape; `session.tapes.adopt` puts one on a tape of its source (REC-24).
- A sound take plays while it still records: play waits at the newest sample and goes on behind it (TL-376).
- The timeline says when sound plays while a sound card records, which a microphone may hear (TL-376).
- Play sounds every channel track of a recording together, each on its side (FILE-19).
- `view.silence` leaves tracks out of the timeline's sound; `view.silenced` lists them (FILE-19).
- Programs outside the app call its commands over a socket of each window, `api_N.sock`, and ask like agents (SCR-3).
- `sw_client` connects a Rust program to the running app: calls, live tracks, the window by project or last focus (SCR-3).
- The Record panel shows an input its device does not have as not on this device, until connected again (REC-1).
- A new project draws recorded numbers as graphs, a lane per number of a struct, with its unit (TL-378).
- A lane's menu, Numbers as, picks items, graphs or both; Zero in range takes zero into the scale (TL-378).
- An enum or a bool in a recorded track has a lane with its state, by the variant's name (TL-381).
- Fields of a variant, options, results and short arrays have lanes, empty where an item has none (TL-381).
- Split into lanes, in a lane's menu, picks which parts of a track's items have a lane (TL-381).
- `session.splits.read` tells the parts of a track's items, `session.splits.choose` picks those with a lane (TL-381).
- The Video tool films a tile, lane, area or the window as an MP4 file, with the data's sound (PLAT-82).
- An outline and a chip with time, size and Stop stay in sight while a film runs (PLAT-82).
- A note at a film's end plays it, shows its folder, copies it for sending or deletes it (PLAT-82).
- A film can carry your voice from a sound card; the microphone is off until you switch it on (PLAT-82).
- Agents film the tiles they may see with `picture.video.start`; other tiles, window and microphone ask you (PLAT-82).
- `picture.video.frame` and `sheet` show agents single frames and contact sheets of a film with their times (PLAT-82).
- The agents' guide has a topic `film` (PLAT-82).
- A film that a crash cut off is finished at the next start (PLAT-82).
- The export window makes a video of a lane or an XY view: speed, sound, a following view (PLAT-83).
- `picture.video.render` draws a lane or an XY view over a stretch of recorded time, off screen (PLAT-83).
- A table's tile shows charts of the sciences: fit, calibration, spectra, chromatogram, voltammogram, impedance, decay, diffraction (DATA-21).
- A chart of a table takes columns of other tables too, to compare runs (DATA-21).
- `charts.open`, `charts.set` and `charts.tiles` serve charts of the project's tables too (DATA-21).
- `charts.read` and `charts.draw` take a table of the project: `"data":{"table":"data/..."}` (AI-43).
- An import can keep any file as it is, byte for byte, in the window and by `data.import` (DATA-2).
- `data.open_outside` opens a read-only copy of a file in another program, for the person alone; never a script (DATA-2).
- Edit, Undo and Redo name their change; Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y run them (DATA-12).
- Settings, Editing: undo can step over changes of settings, data, scripts, notes or the timeline (DATA-12).
- A refused undo names the later change in the way; agents get it as `ChangedSince` (DATA-12).
- A project keeps settings of its own, for everyone who opens it: Settings, This project (DATA-11).
- `data.settings` and `data.set_setting` read and change a project's settings; the Data page lists them (DATA-11).
- If Scopewright dies while a script runs, the device sets its own declared safe values, not the script's (SCR-10).
- A person who disarms a level on the hub stops the script, with that reason (SCR-10).
- A script's output says which levels no device guards, and why, such as firmware that arms nothing (SCR-10).
- "Unguard outputs" beside Stop lets a person keep a script's outputs on without the app (SCR-10).
- The spectrum names tones and harmonics, lists them with distortion and noise figures, and draws the noise floor (TL-291).
- Spectrum cursors show their difference; limits say where and by how much they are passed (TL-291).
- Live shows the spectrum of the newest samples while recording, with average and highest hold (TL-291).
- A spectrum can be compared with a kept trace; its 0 dB reference is a choice (TL-291).
- The frequency under the pointer is marked on spectrogram and spectrum alike (TL-291).
- A histogram shows the mean, the standard deviation and named percentiles over its bars (TL-19).
- A histogram can stand beside the trace of its values, on one value axis (TL-19).
- Events another view points at, selects or marks light their bars in a histogram (TL-19).
- A map has lines of equal value at a button, and Shift and a drag zoom to a box (DATA-10).
- In plots and maps the arrow keys read the marks; P pins a card (DATA-5, DATA-10).
- A chart tile: message ladder, answer times and bus load of a lane, linked to the timeline (TL-375).
- Edge timing, eye with mask and bathtub of a signal's samples or edges, in the chart tile (TL-375).
- Constellation, spectrum against a mask and waterfall of a lane of samples, in the chart tile (TL-375).
- S-parameters and Smith chart of a Touchstone file, in the chart tile (TL-375).
- A table with columns such as `S21 (dB)` and `S21 (°)` shows as S-parameters or a Smith chart (TL-375).
- Analyse ▸ Charts on a lane opens them; `charts.open`, `charts.set` and `charts.tiles` do the same for agents (TL-375).
- Agents draw charts of numbers as SVG, PDF or PNG and read their values: `charts.kinds`, `describe`, `read`, `draw` (AI-43).
- `scopewright chart FILE -o figure.svg` draws a chart without the app; `--about` tells the kinds (AI-43).
- The Data page renames, moves, notes and removes entries, and makes a typed table or note (DATA-1).
- The Data page and `data.list` show the files a project keeps; a double click opens one (DATA-1, DATA-2).
- The Data page tells a table's conditions, columns with ranges, origin and note, and goes back to older versions (DATA-1).
- `data.describe`, `data.versions` and `data.go_back` tell an entry in full and make an older version current (DATA-1).
- The step Combine repeated scans makes one curve with an error at each point, and leaves out cosmic rays (DATA-16).
- The step Band at a known place gives a band's height, or the greatest height that can hide there (DATA-16).
- An agent's question can be answered "Always on this PC": kept across projects and restarts, listed in Settings, Agents (AI-42).
- Guide topic `sound` for agents: presets for clicks, burst statistics, samples, export (AI-31).
- `search` of `capture.ask` takes `gap`, the least time between two rows: one click is one row (AI-31).
- Blocks of `capture.samples` carry the exact rate, such as 48000/1; `after` goes on from the last one (AI-11).
- Commands that take a bare track id take the whole track reference from an agent too (AI-40).
- Double click or Enter on the Data page opens a table as plot and rows, a grid as map (DATA-1).
- The Data page lists the project's tables and grids as they are written, and picks an imported one (DATA-1).
- `data.list` finds tables, grids and scripts by path, column, unit, condition and note, sorted and paged (DATA-1).
- File, Import, Data file… takes the tables of a file into the project, as a stoppable job (DATA-6, DATA-15).
- `data.preview_import` and `data.import` take a text in as a table (DATA-6).
- The Data page shows places, search, groups, bar and starts even when empty; scripts open from it (DATA-1).
- The row under the pointer in a plot has a card with its values, beside its column (DATA-5).
- Plots and histograms have fine lines between the numbers; a button turns them off and stays so (DATA-5, TL-19).
- A histogram has a card for the pointed bar, and the wheel zooms and moves its value axis (TL-19).
- Settings › Module programs shows how many other versions of a program stay allowed, and takes them back (DATA-14).
- A baseline's width is set in the axis' unit; steps warn of bands too wide or too narrow (DATA-16).
- A fit gives its ratios over one band, the highest or a chosen one (DATA-16).
- An optional number in a module's settings has a slider once it is set (DATA-19).
- `data.create`, `append` and `finish` make tables and grids in a project; `rows` and `cells` read them (DATA-4).
- Agents list steps and readers and try a step on a table, keeping nothing (AI-41).
- A step can be tried on a table: its settings, result, rest, bands and figures beside the table's plot (DATA-17).
- Places, regions and bands are drawn in a plot by handles, fields or keys, with their own undo (DATA-18).
- Numbers in a module's settings have a slider that the result follows (DATA-19).
- The import can read a file with any reader; one that fails or hangs ends that import alone (DATA-15).
- Nine steps on curves: spikes, cut, resample, smooth, baseline, ripple, normalise, find and fit bands (DATA-16).
- CSV files are read behind the contract of a reader; every guess is a setting and a note (DATA-15).
- LabSpec .ngs files have a reader: settings become conditions, history becomes notes (DATA-13).
- The settings of any module are one form, with units, ranges and a reset per value (DATA-19).
- A step of a module runs on a table in memory, with progress and a stop (DATA-16).
- A table of any length shows its rows; rows are picked, copied and followed as they come (DATA-4).
- Tables plot any column against others: zoom, log axes, a second axis, error bars, rows picked by a box (DATA-5).
- A grid shows as a map of colours with a scale, zoom and cuts plotted beneath it (DATA-10).
- Tables that differ in conditions share one plot, or show as differences to a chosen reference (DATA-10).
- A table's limits show as lines in its plot, marks on rows and a count (DATA-10).
- Viewers for pictures, text, Markdown and bytes; large pictures wait for a click, nothing loads from the web (DATA-3).
- The import window shows how a text is read and why; columns, names and conditions can be corrected (DATA-6).
- The Data page takes the empty Library page's place; it lists what a project keeps beside its recordings (DATA-1).
- `data.put_file` and `read_file` put any file into a project and read it, part by part (DATA-2).
- `data.set` moves entries and folders, `data.remove` removes them; one undo takes either back (DATA-2).
- `data.take_out` writes files of a project to disk; a file there stays unless the call says `replace` (DATA-2).
- `data`: commands for a project's files, tables and settings; those not built say so (DATA-1, DATA-9).
- A table takes no rows that would leave less than `data.keep_free` on the project's drive (DATA-12).
- Settings `data.paths_max` and `undo.step_over`, which nothing reads yet (DATA-12).
- A file above `data.ask_above` is asked for once; none goes into a project past `data.keep_free` (DATA-12).
- `agents.data_asks`: an agent asks before it removes a person's data, takes data out or reads a file (DATA-9).
- Agents and scripts take no data out to hidden files, over a project or among the person's own files (DATA-9).
- A script declares safe values with `safe(#{ .. })`; the app sets those it wrote at any end (SCR-9).
- The card before a run and `script check` show the declared safe values (SCR-9).
- `layouts.open_widget` takes an entry of a project's data as a widget's source (DATA-1).
- Set up of a sound card offers Shared: it records beside other programs, for voice notes, not for measurements (REC-23).
- `session.inputs.set_mode` and `ask_rates` set how a card is recorded and ask for its rates (REC-23).
- `sw_import_labspec` reads spectra from LabSpec's `.ngs` files as tables with conditions; no window uses it yet (DATA-13).
- A widget that does not read after an update keeps its place and data, and can be started afresh (PLAT-81).
- A setting, panel or bar whose saved value does not read falls back alone; one message names it (PLAT-81).
- What a newer version saved survives a save by an older one (PLAT-81).
- A lane's menu, under "Run a script here", puts a script at a time; play starts it there (SCR-13).
- The first play over such scripts waits for a card that lists what they do on this PC (SCR-13).
- The Scripts lane shows how each went, moves, switches off and stops them (SCR-13).
- `scripts.entries` lists, puts, changes, removes and runs the scripts of the timeline for agents (SCR-13).
- The start page's menu opens it as a script, and chooses your own, the shipped or the plain page (SCR-13).
- A script's tile tries the text as a start page and marks what one may not call, and why (SCR-13).
- The setting `start.page` chooses the start page; `start.demo_loop = false` still turns the demo off (SCR-13).
- `view.play`, `pause`, `glide` play the timeline from a place, to a place, and move its window (SCR-13).
- MP3, M4A, MP4, AIFF, CAF, Wave64 and RF64 sound files open like WAV and FLAC (FILE-22).
- MP3 and M4A sound starts and ends where it should, without the silence its encoder added (FILE-22).
- Opus and Vorbis sound files (`.ogg`, `.oga`, `.opus`) open like WAV and FLAC (FILE-2).
- A damaged or cut Ogg sound file opens with its good part, and the notice says what is missing (FILE-2).

- Takes wire_weaver 0.27.0, ww_stdlib 0.29.0 and exact_units 0.3.1; older projects open as before (DEV-1).

- Each large farm tile draws its dongle's current as a small lane with its lowest and highest value (DEV-35).
- The GPIO panel draws each pin's level as a small lane, with a gap while the pin is off (GPIO-1).
- Works with Portwright's next firmware, API 0.13.3; firmware 0.38.1 still connects (PWR-1, DEV-36).
- The Pins panel says what is on the plug's CC line, and no longer names a side (DEV-2).
- Takes wire_weaver 0.26.0 and ww_stdlib 0.28.0; older projects open as before (DEV-1).
- Scripts on the timeline start on their time: play makes them ready up to 2 s ahead (SCR-13).
- The I2C tile took the place of the I2C commander; its saved lists and saved layouts still open (I2C-1).
- The I2C tile folds the settings of a running bus to one line and shows each chip once (I2C-4).
- The register editor takes any register map, shows bits as cells and opens with no register picked (I2C-3).
- The board in the Pins and Device panels and the dips of the Power panel grow with their tile (DEV-2).
- The Portwright's picture is drawn from its KiCad file; a chip's pad lights with what it carries (DEV-39).
- Scripts of an older project run only once brought in; each then asks as new (SCR-1).
- Scripts and agents are refused what weakens a protection of a device; the person is asked first (AI-3).
- Setting a VBUS limit keeps the delay before the guard trips that the dongle has (PWR-1).
- **Breaking:** `capture.record` answers `RecordStarted` with the sources refused; its error is `RecordError` (REC-1).
- On Windows a module program can be allowed without accepting that it reaches all files (DATA-14).
- An approval of a data command says in a sentence what it asks: names, size, version, target path (DATA-9).
- An agent's file or import that would use the room of `data.keep_free` asks once, no longer refused (DATA-2).
- One connection puts in at most 8 files at once; others never keep a person out (DATA-2).
- A `scopewright.toml` inside the app's own folder is not read as project settings unless `--config` names it (PLAT-18).
- Export settings of an older project apply once brought in, on the Data page or by `data.bring_in_old` (DATA-11).
- A box drawn on the spectrum zooms; the right or middle button pans, the timeline's wheel keys zoom (TL-291).
- Plots of tables and maps look like every other chart: its colours, symbols and numbers (DATA-5, DATA-10).
- `is_from_outside` of an entry is unknown where the project does not say; it said no before (DATA-1).
- An agent saves a new layout, a picture, or a project it made itself without asking (AI-3).
- An agent measures an input, compares projects, opens the projects folder and checks for updates without asking (AI-3).
- An agent asks again before it saves once the disk has less left than `data.keep_free` keeps (AI-3).
- No kept yes covers a picture of the window or a private tile, or a switch of release (AI-42).
- Stopping an agent says how many yeses kept on this PC still count for the next one (AI-42).
- A list of kept yeses that belongs to another user, or lay in an open folder, never counts (AI-42).
- A list of allowed module programs that other users could change is put aside, and Settings says so (DATA-14).
- An agent started on another PC by a command the person typed gets no yes for always (AI-42).
- The timeline's zoom key and the wheel zoom plots and maps; a plain turn scrolls the page (DATA-5, DATA-10).
- Numbers in plots have one prefix per axis and raised powers of ten: "8 kHz", never "8e3" (DATA-5, TL-19).
- A new plot puts a frequency on a log axis, which has numbers inside a decade too (DATA-5).
- An agent or a script cancels its own jobs alone; a person cancels any (AI-41).
- An agent on another PC may do the same as one on this PC, with the same questions (AI-32, AI-9).
- An export whose program was given more while the call waited for its answer asks again (FILE-15).
- An agent does not join under the name of a script that ended (AI-27).
- The Settings page Module programs lists and allows programs of every kind: exports, readers and steps (DATA-14).
- Older versions do not open a project this version has written to; projects of older versions still open (PLAT-46).
- The Record panel listens to a sound card only while its Preview is on or while it records (REC-13).
- Preview shares a sound card with other programs where the system offers it, instead of taking it from them (REC-23).
- `session.inputs.list` tells per input whether it is listened to only when asked: `listens_when_asked` (REC-16).
- WAV files whose sound is stored as A-law or µ-law open (FILE-22).
- Newer firmware lets the wait for a program and what happens without one be set separately (DEV-38).
- A device's card shows since when a level is armed, and how long ago the last arming ended (DEV-38).
- The card tells apart a program without a ping in time, a lost one, and one a person disarmed (DEV-38).
- A step before the safe values that failed or took too long asks for a look on the card (DEV-38).
- Before a script switches anything on, its output names each safe value its device would not set by itself (SCR-10).
- "Follow" in the row of an agent or program under Edit, Agents lets it move the playhead and view (AI-5).
- The timeline says whom it follows; moving it by hand pauses that, one click goes on or ends it (AI-5).
- `view.following` tells whom the person follows, `view.pause_follow` pauses it as a hand on the timeline does (AI-5).
- The step "Decay of bursts" gives each burst's decay time with its error, ring frequency and fit quality (DATA-27).
- The step "Groups of bursts" puts bursts alike in size or shape into groups, as asked or proposed (DATA-27).
- A bursts lane's menu offers "Groups of bursts": a lane with each burst's decay and ring, coloured by group (TL-388).
- `session.analyses.start` takes `BurstGroups`, with what bursts are compared by and how many groups (TL-388).
- The settings `analysis.burst_groups.save` and `added` say whether groups of bursts are saved and computed by themselves (TL-388).
- A file days from the rest of a project stays there; the bottom bar offers to move it near (FILE-13).
- The info window of a file's lane says when the file was made, also after a move (FILE-13).
- `session.tapes.far_files` lists files days from the rest; `session.tapes.list` gives each run's `own_date` (FILE-13).

### Changed

- The demo's XY view has a grid of dots, so the word no longer sticks out of the scope's divisions (PLAT-59).
- The web app's start page is at `/run/`; the address `/` is the website's and forwards devices (PLAT-6).
- The terminal, I2C tile, sound-card set-up and Devices list ask before a dangerous call, at their own place (DEV-27).
- A project of many series draws its timeline faster: only an open lane menu lists the other series (TL-283).
- When neither WebGPU nor WebGL2 starts, the web page names each reason and the browsers that work (PLAT-6).
- Analyses, filters, charts, decoders and imports share one pool of threads in turns, so short jobs finish early (PLAT-88).
- Analyses use every core at low priority on Linux and macOS, so the window and recordings stay responsive (PLAT-88).
- `sw-web` completes in bash, zsh and fish, takes `--color`, and its `--version` names the commit (PLAT-6).
- The README shows the demo, how to install, what works with and without a Portwright, and what is unfinished (PLAT-60).
- Captures and streams of a logic analyzer store only where the channels change, so quiet lines take little room (LA-1).
- A filter track of `id >= 256` is named "id from 256", not by the number just below it (TL-263).
- The start text of agents tells what each tool does, how to ask `guide`, and the areas (AI-31).
- Agents read first what Scopewright is and to call `guide`; the project in front comes last (AI-31).
- An agent or program refused for moving the view is told where the person switches "Follow" on (AI-5).
- One slim bar of pictures stands over every plot, map and chart; what is off says why (DATA-5).
- The name of an axis opens its menu, and "+ Right axis" adds a second one (DATA-5).
- The legend lies in the chart where no curve runs, or becomes one button (DATA-5).
- Three buttons show the chart and the rows, the chart alone or the rows alone (DATA-4).
- The tables of a family are ticked in the legend of their plot (DATA-10).
- The menus of a map stand at its axes and its colour bar, the sliders under it (DATA-10).
- The numbers of a band or a region stand under the chart, and Remove all in the list (DATA-18).
- Samples outside a plot's range show as arrowheads at its edge, no longer as part of the curve (DATA-5).
- Settings with a few choices, such as the update channel, are buttons that say on hover what each does (PLAT-18).
- The details of an entry picked on the Data page show in the Inspector; the page is wider (DATA-1).
- Takes wire_weaver 0.30.0 and ww_stdlib 0.32.0; older projects open as before (DEV-1).
- A project file with a damaged index opens without loss, and deleting files on the Storage page repairs it (FILE-24).
- A step gets the columns named as it asks for them, also those it can do without (DATA-16).
- A request built for another device or firmware is refused before the device sees it (DEV-5, DEV-40).
- The device view reads the API anew when the firmware changed, and never repeats the refused write by itself (DEV-5).
- A script reads a device's commands anew before its next call once the firmware changed (SCR-3).
- A program built with an older wire_weaver is refused at a device, with a text to update it (SCR-3).
- An unsaved project that is saved gets a file in one piece, which no longer repeats every definition (PLAT-8).
- The app is built on egui 0.38.1: texts look slightly different, and a flick keeps scrolling (PLAT-1).
- The first start after this update resets the main window's place, scroll positions, open headers and panel widths (PLAT-81).
- In a browser the window of a data file adds a sound too, and the page keeps drawing meanwhile (FILE-23).
- Sound files are read in a process of their own without files or network, not in the app (FILE-23).
- Removing a file from the timeline can be undone, so its bytes stay in the project file (FILE-4).
- The summary of many tables counts spikes per row, and has the notes beside each table's name (DATA-20).
- A table of samples opens as points over their names, no longer as a line along a condition (DATA-5, DATA-20).
- The top bar shows the version alone; commit, channel and build type are on the card a click opens (PLAT-1).
- "Import a file" on the empty timeline takes several files: sounds become tracks, tables project data (FILE-3).
- The menus of tables are as high as the window allows; a plot's has a search field (DATA-5).
- The timeline stays at its first lane while further lanes come in (CAP-1).
- The guide topic `sound` leads with the bursts, then tones, and names the Python package for the rest (AI-31).
- `describe` names a command's errors only with `full` (AI-40).
- MCP answers write recorded numbers with six significant digits; whole numbers, times and settings stay exact (AI-2).
- `capture.questions` tells each question in one line; the question `questions` tells one in full (AI-36).
- `capture.ask` gives buckets, samples and bands as columns, with one start and exact step per stretch (AI-36).
- Undo takes back a file's move along the timeline, and the run is dated by its file again (FILE-13).

### Fixed

- A lane's head says its unit, rate or source, never a type name like `f64`, also while zooming (TL-320).
- Lanes of one name, such as two I2C buses, begin their second line with what tells them apart (TL-320).
- The lane of a DBC signal names the signal and its unit under `value` (TL-320, CAN-6).
- An SPI transfer on a narrow span shows as many bytes as fit, not only how many (SPI-1, SPI-2).
- A UART chunk on a narrow span shows as much of its text as fits, not only its length (UART-2).
- The timeline follows `view.show` in a window without the focus too, after a save or another project's opening (AI-5).
- `view.show` of the range shown last brings back a timeline that follows a recording (AI-5).
- A click on a group of registers counts also while its tile still loads (I2C-3).
- No control of the Share panel is cut at the left panel's usual width (SHR-1).
- A late click on "1 call waits" opens the Agents window: the entry keeps its place for 10 s (PLAT-72).
- Clear in the message list takes away the line of a call that was approved, refused or expired (AI-3).
- A CAN panel opened by a log's file and bus shows its frames instead of "No device is connected" (CAN-5).
- A change made just before a project closes is asked about; "Close failed" does not show for it (PLAT-8).
- A change made while a saved project closes is not lost: the close is refused and the project stays open (PLAT-8).
- A panel stays in Arrange while its file is rewritten; a shown file never mixes two versions (DEV-43).
- A saved project whose file does not open again is shown open to read, and the save says so (REC-27).
- A shared project opens at a guest also where one read asks for more than 256 KiB of it (SHR-1).
- The trigger line and the rename field stand at the rows of a capture stored as a bank (LA-4).
- `describe` with `full` answers for the largest commands too: it names the types it leaves out, `types` gives them. (AI-40)
- Closing a project, removing a tape or taking a device never cuts a recording that just began: ask again (PLAT-8).
- A log of an earlier file format goes whole once logs of its age are no longer kept (PLAT-15).
- Scripts, checks and bench runs on the timeline start only while the caller who asked for them is connected (SCR-13).
- A film begins and goes on only while the caller who asked for it is connected (PLAT-82).
- `reports.draft` and `reports.outcome` reach a draft only for the caller who wrote it (PLAT-80).
- Two orientation tracks with the same label no longer share a model on their lanes (TL-385).
- The items and tables of a bank of signals begin with the level each signal has at its start (LA-4).
- Edge timing counts the first edge of a signal of a bank (TL-375).
- A new area of commands no longer stops a saved script with a variable or function of that name (SCR-1).
- "Save failed" in the list of messages ends, with its "Save as…", once a later save works (PLAT-8).
- "The page's device did not open" ends once the device is connected on the Devices page (PLAT-6).
- A check that did not run says why: switched off, stopped, without a result, or not asked for yet (SCR-13).
- MCP `follow` answers as soon as `limit` items came, instead of waiting for one more or for `wait_ms` (AI-11).
- The export window asks before it writes over a file that came after the system's dialog (FILE-15).
- `layouts.close_widget` from an agent or a script closes widgets of its call's project alone (PLAT-9).
- Readers of `session.history.changes` from agents and scripts never end the feed of a panel (AI-10).
- A picked choice stays readable under the pointer, and shows its icon while it is disabled (PLAT-1).
- A screen reader tells the cursors and selections of others over a link (SHR-3).
- Advice on the three motions of a sensor reaches an agent whole; the answer scrolls into view (TL-386).
- `session.project.suggest_path` gives agents and scripts a path that `save_as` takes from them as it is (PLAT-8).
- An analysis of a recording with late events shows how far it got, and a filter lane counts them (TL-300).
- Bytes an agent, a script or the device tree sends to a UART no longer end with their length (AI-45).
- A layout's window that is off every monitor comes back to the nearest one (PLAT-9).
- How a track says an orientation is no damaged entry and no unreadable setting of its project (TL-384).
- The sliders under a map get shorter where there are many, so that they stay in the tile (DATA-10).
- The button of a folded legend counts the tables that the plot cannot hold: "32 of 40 tables" (DATA-10).
- The tooltip of an axis shows its whole name and what a click does, also for a cut name (DATA-5).
- A field filter by a hex number, such as the identifier 0x101 of a CAN frame, finds its items (AI-20).
- The start page's script keeps moving its timeline after a click or a scroll there (SCR-13).
- The start page no longer shows the bar that offers to stop following its own script (SCR-13).
- A lane of a field ends with the recording; its last value ran on to the window's edge (TL-381).
- A joint of a robot can be bound to numbers of tracks on a clock of their own (FILE-32).
- A filtered lane's head shows its count at any width, and the filter's line takes typing at once (TL-380).
- An area drawn over the Live traffic view names that view, no longer an unknown terminal (NET-8).
- A link to a track without a lane, such as the acts of a closed run, finds it (PLAT-86).
- The button that takes a field off an XY view's axis draws its cross (TL-383).
- A call's error tells its whole text, such as where to switch following on; 17 lost their end (AI-5).
- A lane split from a track or of a field ends with the recording, not at the window's edge (TL-381).
- A filtered lane's head shows its count at the first width, and the filter's line takes typing at once (TL-380).
- An area over the Live traffic view tells what the view is, no longer an unknown terminal (NET-8).
- A link to a track without a lane, such as acts of a closed run, finds it by name (PLAT-86).
- The button that takes a field off an axis of an XY view draws its cross (TL-383).
- An error of a call tells its whole text, such as where to switch following on; 17 were cut (AI-5).
- Each example of a packet filter works, and an error points at where its expression begins (TL-380).
- Of two recordings of a robot over one time, the top one on the timeline gives the pose (FILE-31).
- `poses.find` counts no recording that ended before the move as looked at (FILE-33).
- A joint of a robot can be bound to a track on a clock of its own (FILE-32).
- Stop also stops an input that is still opening; it began a new recording (REC-1).
- The buttons of the Camera view keep their place over a gap, so repeated clicks hit them (CAM-2).
- A screen reader tells the Preview buttons apart: each says the name of its input (REC-13).
- A camera's recording keeps its time where the PC's clock was set forward since Scopewright started (CAM-4).
- The Record panel offers the recording of a camera again that a crash left on no tape (REC-24).
- The Record panel lists a camera that is plugged in while the panel is open (CAM-4).
- The agents' topic `modules` names the pages of eventfull that show how a module is written (AI-31).
- `scopewright-capture` goes on when a card is turned off and on again; it said that the card was gone (NET-8).
- The agents' guide no longer names `data.plot` and `data.open`, which this version refuses (AI-31).
- Items lost right after a device resumes no longer end its recording; what the device kept is recorded (TL-4).
- The Data page is empty after the last project closes; it no longer lists what went with it (DATA-1).
- Pointing at a plot in a narrow tile no longer makes the panel beside it jump (DATA-5).
- Importing a picture or a text says what it becomes, no longer "No reader takes this file" (FILE-26, DATA-3).
- DBC files whose identifiers above 0x7FF lack the 29-bit mark are read, and the panel says so once (CAN-6).
- A DBC signal named twice or past its message's end is kept, and values may lack their semicolon (CAN-6).
- The `deg` of a temperature in a DBC file is no angle any more (CAN-6).
- Stop also holds for an input that is still opening; it no longer starts a recording of its own (REC-21).
- Packets between 96 KiB and 256 KiB are decoded instead of showing as a gap (NET-2).
- The import of a capture says when packets or texts were cut, left out or stand late (NET-2).
- A call approved for one device and refused since another took its place shows on the Who track (AI-4).
- `capture.tracks` tells which tracks a decoder's track was computed from; hovering its lane points there (DEC-1).
- Closing one of two equal panels closes that one alone (PLAT-9).
- A recorded stream that goes on in another session of its device shows a gap, not silence (TL-3).
- A recording goes on in memory when the disk has no room for it, and can be moved later (PLAT-39).
- An axis that a recipe's step turns into another quantity has its new name, not the old one (DATA-20).
- Undo by an agent or script right after a project opens no longer says there is nothing (SCR-8).
- Grids being filled in one project hold at most 256 MiB of memory together (DATA-4).
- New table saves in one call: closing the page no longer leaves a half-made table (DATA-1).
- A table on the Data page counts its rows from 1, as plots and messages do (DATA-4).
- Undo and redo go on after a save; Ctrl+Z did nothing until the project was opened again (SCR-8).
- Tracks made by a script or agent can be undone and redone after a save and a reopening (SCR-8).
- "Analyse › Bursts" and the like in tooltips and empty tiles show their sign instead of a box (TL-10).
- The equation of a power fit and powers of ten in a chart show no box (DATA-5).
- A screen reader says what the list of hosts from the ssh settings is (AI-32).
- The Firmware panel shows the new version after an update, also after a very short absence of the dongle (DEV-4).
- An import that a crash cut off leaves nothing: the next opening of the project takes it back (FILE-2).
- On the Data page, Rename or move scrolls to its form and puts the cursor in it (DATA-1).
- A project opened from the command line no longer shows that keeping a tab on the empty one failed (PLAT-8).
- Notices about a project's tab say "session 1", no longer "session session 1" (PLAT-8).
- The summary of many tables gives a ratio of bands fitted together its right error: it was too small (DATA-20).
- Notes in the summary of many tables say why a ratio has no error, also in its CSV (DATA-20).
- The summary of many tables has each ratio once: the step's own column goes where it says no more (DATA-20).
- The summary of many tables leaves out a step's ratio given upside down; figures call bands by their names (DATA-20).
- A project that was closed on another PC opens with the last bytes of its recordings (PLAT-8).
- A logout or an ended display server is not told as a crash; the next start says it plainly (PLAT-85).
- What the next start says of an ended desktop stays until read, and offers to open what was open (PLAT-85).
- A file dialog opens in the nearest folder left when its last is gone; a failed one is told (FILE-8).
- A click into the search field of a recipe's table menu no longer closes the menu (DATA-20).
- The buttons and fields that draw in a plot stay in place when a curve is added (DATA-5, DATA-18).
- File, Recent also lists projects opened from outside the projects folder, such as from the command line (FILE-12).
- A project of a newer Scopewright says so and offers the update, not "not a Scopewright project" (PLAT-8).
- A damaged project says it is damaged, not that it is another file (PLAT-8).
- A fit of bands goes on when a band falls to height 0, instead of giving up (DATA-16).
- The curve names of a plot wrap in a narrow tile, so its axes need no sideways scroll (DATA-5).
- A damaged or cut WAV or FLAC file opens with its good part; the notice says what is missing (FILE-22).
- An RF64 file, a WAV past 4 GiB, opens instead of being refused (FILE-22).
- A sound card's set-up changed and changed back at once keeps the last answer, not the first (REC-10).
- `capture.ask` with buckets, aligned comparisons and times such as `+1s` work on a track still being recorded (AI-36).
- An agent's relative path to a sound is also found in the projects folder (AI-9).
- An agent's `batch` stops at a command that answers an error, not only at one not run (AI-2).
- Logged items that a crash left in the live log alone are kept when the recording goes on (PLAT-20).
- A start page of one's own can move the view of its page and filter CAN frames by identifier (SCR-13).
- `scopewright check` no longer says of a check that starts or ends just then that it did not run (SCR-13).
- A check asked for again just as it starts runs once more, with its newest settings (SCR-13).
- A check keeps its result when its entry or its lane comes just as the results are read (SCR-13).
- The start page's menu stays open, and takes its click, while the page's lanes come (SCR-13).
- The Meter panel's lanes keep their values over a dongle restart, start empty and draw back flow below zero (PWR-2).
- A timeline that comes back into view shows one play bar from its first frame, not two (TL-233).
- An input whose stream ends and opens again keeps its state and place in the Record panel (REC-16).
- Muting, soloing or starting a recording while sound plays leaves no gap, and the recording keeps its start (FILE-19).
- Loading a layout leaves the playhead, play and sound as they are; only tiles, sizes and zoom change (PLAT-9, SCR-13).
- The registers of an I2C bus start with no chip: the person chooses it, and no BQ76952 is assumed (I2C-3).
- One unreadable value of a bursts preset falls back alone and is named; the other presets stay (TL-15).
- An agent's picture or video of an area hides link cards and menus of tiles it may not see (PLAT-82).
- The button that stops a video stays in the bottom bar of a narrow window (PLAT-82).
- Each view button of the device list opens its view, also a dongle's; one the firmware lacks is off (DEV-1).
- The Meter panel's charts keep 8 s while the meter is recorded, and start empty (PWR-2).
- The Meter panel says in a fixed place who feeds whom, and draws back flow under the zero line (PWR-2).
- A click in the pin table changes no light; a request shows as asked after 0.3 s (GPIO-1).
- The Device panel's picture and fields, and the bars of the other Portwright panels, grow with the tile (DEV-2).
- A device's stream is opened once: the terminal, the Record panel, recordings and agents each get every byte (DEV-37).
- Why receiving stopped stays in the terminal until the stream is open again for 2 s; nothing moves (UART-1).
- The rows of the Record panel keep their height while an input is not connected (REC-2).
- One input that does not open no longer stops a recording; the notice names it in plain words (REC-1).
- Recorded ADC channels show their values with their unit, not as bytes, in older projects too (ADC-1).
- On Windows scripts, imports, script decoders and module programs run without files, network or other programs (SCR-1).
- Scopewright says what Windows still leaves open to a script or a module program (SCR-1).
- `data.put_file` takes the `whole` size of a file with its first part, and holds the file to it (DATA-9).
- A yes to replace, change or take out an entry holds for what lies there as it was asked (DATA-9).
- A result or recipe refused for a name in use names the box to tick, not a parameter (DATA-17, DATA-20).
- The name offered for a result follows the table, in recipes, series and steps; a typed one stays (DATA-20).
- A recipe run asks about the tables it replaces beside its result; a yes holds for them as shown (DATA-20).
- `data.recipes.put` and `run` hold to that too, also where the recipe runs a program with the network (DATA-20).
- A yes to `data.keep_on_pc` or `data.take_from_pc` counts for what was shown; changed entries are refused (DATA-9).
- Names stand in quotes in what a call on data asks (DATA-9).
- A yes to `data.take_out` or `data.remove` counts for the entries as shown; changed ones are refused (DATA-9).
- Every part of `data.put_file` says the same for `replace`, or is refused (DATA-2).
- `data.ask_above` counts decoded bytes, and those of files begun and not finished (DATA-9).
- `data.take_out` never writes to the app's own folders or a `scopewright.toml` for an agent (DATA-9).
- `session.exports.set_project_settings` asks an agent as `data.set_setting` does (DATA-9).
- A grid replaces an entry only as that was shown, also when its cells take long (DATA-9).
- `data.take_out` looks at the target drive's room, and its result is an act (DATA-2).
- Names of entries, columns and units with characters that are not seen are refused, or cleaned in an import (DATA-2).
- `data.list` narrowed to files or pictures lists the files a project keeps; narrowed to tables it does not (DATA-1).
- The scripts' help gives whole examples for deeply nested arguments, such as those of `data.steps.try_step` (SCR-1).
- Views and analyses find a series, such as a sound, while it is still being recorded (TL-291).
- An untitled project that holds only tables or grids is kept at a quit like any other (DATA-4).
- A session that drops its oldest data takes no table until it is spilled to disk (DATA-4).
- Saving a project under another name ends a table being filled, with the rows it has (DATA-4).
- Tables of long texts are read in smaller replies; a grid refuses infinite cells (DATA-4).
- `capture.samples` over MCP gives any range whole; an item too large for a reply is told, not dropped (AI-11).
- `scopewright mcp` ends with an error when stdin closes before the agent spoke or the connection is lost (AI-12).
- `describe` names `follow` for a stream and `send` for a sink (AI-40).
- A project open only to read refuses changes of its data at once, not at the write (PLAT-8, DATA-1).
- A units line cell of empty brackets no longer fails a CSV file (DATA-15).
- A module program that is not used no longer blocks another one with the same id (DATA-14).
- Module programs: Forget follows the list, and a change that failed stays told (DATA-14).
- Module programs: an answer to an outdated question no longer restores what another Scopewright took back (DATA-14).
- A lane whose device is unplugged says "waiting", for which device and since when, a sound card's too (TL-362).
- A click on a timeline's header or tab makes it the one that takes the keys and the transport (TL-316).
- Results of several inputs say which input each is of, in their lanes, menus and the XY view (TL-262).
- An agent tile's name from a project file shows its control characters and is cut at 64 characters (AI-25).
- A comment, marker or folded group stays with its recording when another recording's clock has the same key (TL-11).
- A comment on a recording taken again meanwhile is refused with the reason in plain words (TL-11).
- "Go on with" in the Agent panel opens the agent's own tile, also when another window has it (AI-38).
- The API of a Portwright with firmware 0.38.1 is known whole; ten warnings called its parts unknown (PLAT-77).
- Agents in no tile share one wait after a refusal; Silence and Stop hold after a reconnect (AI-3).
- A question that its caller takes back is put at most once in 10 s (AI-3).
- A script takes back what its run did also where its agent may ask nothing; a refusal still holds (SCR-1).
- A stopped agent's script also takes back a call that the device had not answered yet (SCR-1).
- An agent asks before it closes a project where a person's script runs (SCR-1).
- The check refuses a script text with too many constants, names or cases, as a run does (SCR-1).
- A sound card stays closed after Disconnect; the Record panel connected it again (REC-13).
- On Linux a connected sound card is no longer opened again whenever a program starts or stops to play (DEV-19).
- Unknown parts of a device's API are one line that unfolds; Record and the inputs stay in reach (REC-1).
- A saved state file that was cut short no longer resets everything (PLAT-81).
- A device connected without a hub, as in the browser, has its clock steered, so `clock.time_map` has points (PLAT-6).
- The device list no longer shows an older state when two changes come at the same moment (PLAT-10, DEV-19).
- A decoder reads items that came late in their place, or tells them as lost when past them (DEC-1).
- The CAN panel shows frames that came late to a recording in their place (CAN-6).
- The SPI panel lists transfers that came late to a recorded lane (SPI-4).
- A capture told late names the channels of a decoder's lines (DEC-10).
- Packets that came late open and select with their connection (NET-6).
- Markers and links lead to items that came late to a lane (TL-377, AI-28).
- A lasting link to an item that came late leads to its time, not to another item (PLAT-86).
- A comparison aligns by events that came late too (PLAT-32).
- A script's check counts bad places that came late (SCR-13).
- A network capture adds lanes only for the protocol layers its packets have, not for every layer there is (NET-3).
- Numbers of an MCAP or DBC file draw as curves in a project with an older layout too (TL-378).
- A panel file shows a field of a struct and charts it, as `meter.reading.current` (DEV-41).
- A chart of a panel file draws a number that the device does not let be observed (DEV-41).
- `layouts.text.set` and a saved layout take a role whose device tells no product (PLAT-9).
- The robot view takes the names that `session.sources.list` gives a file's tracks, and `poses.find` tells them (FILE-31).
- A decoder output that holds nothing keeps its name in the list of tracks, such as `Network (output=vlan)` (NET-3).

### Removed

- File, Import no longer has CSV… and Device log…, which never worked; Data file… reads CSV as tables (FILE-26).

## [0.37.0-beta.2] - 2026-12-25

### Changed

- A project with many recordings opens faster, and its window stays usable while they load (FILE-3).
- 0.37.0-beta.1 has no packages; this beta is the first of 0.37 to install and holds all of it (PLAT-5).
- The web build may be up to 32 MiB compressed (PLAT-6).

## [0.37.0-beta.1] - 2026-12-25

### Added

- The build badge shows an update's download speed and time left, with Pause and Resume (PLAT-48).
- The badge's menu says what happens to the newest release, with Download now (PLAT-48).
- A stopped or broken update download goes on where it was, after a restart too (PLAT-48).
- `updates.pause`, `resume` and `follow`; `updates.status` tells the newest release, a held one, speed and time left (PLAT-48).
- `updates.download` starts the newest release's download before its planned time (PLAT-48).
- Agents work in every open project: a call names its `project`, and the answer says which it was (AI-27).
- The card of an agent's light lists the projects the agent worked in (AI-30).
- An agent is asked about what all projects share only while another project records, once per program (AI-3).
- `just release-sign` also publishes the web app to its site; `just web-publish VERSION` does that alone, or goes back (PLAT-6).
- `just web-publish` takes only a release signed with a release key (PLAT-6).
- The web app's own site starts only in a tab of its own, not inside another page (PLAT-6).
- `just web` writes `.br` and `.gz` files beside the app's files and names the locked `portwright_api` (PLAT-6).
- Help, Report a bug: a window shows everything the report has; you open an issue or save a file (PLAT-80).
- A drawn area starts a bug report with its picture; terminals stay blank until you switch them on (PLAT-80).
- An agent opens a bug report filled in; its text is marked and only you can send it (PLAT-80).
- The notice of a crash starts a bug report with the crash note in it (PLAT-80).
- `scopewright FILE` opens a project, a sound file or a saved bug report (PLAT-80).
- Draw around anything in a window to comment, ask an agent, report a bug or copy its picture (PLAT-79).
- A comment on something away from the timeline proposes its time, and keeps the picture and what lay there (TL-364).
- The time of such a comment shows as a pin; a click on a ruler or lane picks another (TL-364).
- The card of such a comment brings its tile to the front, or opens it again (TL-364).
- A comment on a shape drawn on the timeline keeps its outline (TL-12).
- A drawn area tells what its tiles hold: title, kind, source, rows and columns (AI-37).
- `areas`: agents list, look at and drop what the person drew around and gave them; only people give one (PLAT-79).
- Scripts and agents make sampled series with a period and channels, for the XY view, spectrum and spectrogram (SCR-1).
- `capture.fields` lists the fields of a track that a filter, heat map and rate can read (TL-263, TL-264, TL-17).
- The bottom bar names the script or agent that fills tracks, while it does (SCR-1, AI-3).
- The `guide` topic `tracks` tells agents how to make, fill, analyse and finish tracks (SCR-1, AI-1).
- A script that waits for an approval says so in its state, naming the command (SCR-1).
- A script check finds a call that no text has, such as `text.remove(0)` (SCR-1).
- `sw_import_csv` guesses how a CSV file reads, previews it and reads it in columns; no window uses it yet (DATA-6).
- `sw_import_csv` reads UTF-16 and Windows-1252; bytes that are no text are counted and shown (DATA-6).
- `sw_import_csv` reads grouped digits, AM/PM times and Unix times, and finds columns of errors (DATA-6).
- Each guess about a CSV file says how sure it is, and the other reading where two fit (DATA-6).
- `layouts.tiles`: agents read where the tiles are and how large, move, resize, enlarge and pop them out (PLAT-9, AI-28).
- A notice names the agent that arranged the tiles; its Undo puts them back (PLAT-9, AI-28).
- `layouts.open_widget` opens at any tile of the project, left or above too, over a share of its room (AI-28).
- The agents' guide has a topic for arranging the tiles (AI-31).
- A click on an agent's link moves the playhead to a moment, shows the timeline and lights the target (AI-28).
- An agent's link is now a button with an icon, and works while the agent's program takes the mouse (AI-28).
- The message of a call that waits has Answer, which opens the Agents window at that call (AI-3).
- A lane's menu has Export…: the window lists what of the lane a file can hold, and why not (FILE-15).
- One Export… window for lanes, the Spectrum and the XY view: picture, samples, items, frames, levels, spectrum, spectrogram (FILE-15).
- Export a spectrogram's levels by time and frequency, as a table, JSON or a NumPy array (FILE-15).
- The export preview shows what the file will be: its first lines, its waveform, its shape or the picture (FILE-15).
- An export takes runs picked from a list, several in a row, or two times typed (FILE-15).
- Any lane exports as a picture over any span, at any size, also outside what is on screen (TL-61).
- `picture.take` draws any lane over a span, or an XY view at a time; the person's views stay (AI-33).
- Export any numeric series to CSV, Excel or tab-separated text, exactly (FILE-16).
- Export a series as WAV, FLAC or NumPy's NPY, with its rate, scale and names (FILE-16).
- Export the items of any track as a table or JSON, a column per field (FILE-17).
- Export CAN frames as a candump log, Vector ASC or pcapng for Wireshark (CAN-3).
- Export pin levels as VCD for GTKWave, Surfer and PulseView (GPIO-3).
- The timeline, the Spectrum view and the XY view export a picture as PNG or SVG (TL-61).
- Export programs add formats; the Settings window lists them and asks before one starts (FILE-15).
- The setting `exports.answer_max` limits how long an export program may take to answer (FILE-15).
- `exports.groups` settings: separator, decimal sign, units, times and digits of exports; a project can keep its own (FILE-15).
- The export window names every file that is there already before it writes over them (FILE-15).
- `session.exports` lists modules and formats, previews, copies and writes an export as a job, for agents too (FILE-15, AI-1).
- `scripts`: agents write, check and run Rhai scripts, with their own permissions and limits on steps and memory (SCR-1).
- `scripts.confirm` and `scripts.at_end` set what is asked before a script runs and what follows its end (SCR-1).
- Closing the app or a project first ends its scripts with their `on_end` and tells what stays on (SCR-1, PLAT-8).
- Text typed into a script outlives its tile, counts as unsaved work and saves with the project (SCR-1).
- What a script left on stays listed over later runs, until it is off or you choose Leave on (SCR-1).
- An error in a script goes to the agent you choose (SCR-1, AI-29).
- An analysis script ends when its variables and the tracks it makes hold more than 256 MB together (SCR-4).
- Scripts cut, search and read bytes, and compute checksums, any CRC, COBS, SLIP and hex (SCR-1, DEC-6).
- Script completion offers commands, argument names, units and variants; help shows effects and an example line (SCR-1).
- Agents and scripts create tracks and append values; the tracks save with the project and undo (SCR-1).
- Agents, scripts and their analyses add at most `session.added_max` to a session, 4 GiB by default (SCR-1).
- A stopped analysis says what used the limit and which setting raises it (SCR-1).
- Saving a span refuses items of one time that take over 256 MiB of memory (SCR-1).
- Scripts multiply and divide quantities, and a wrong argument says what it takes and what came (SCR-1).
- A script check tells wrong units, arguments and names, and lists every command a script can reach (SCR-1).
- The check of a script takes a bounded time and leaves the rest of the app running meanwhile (SCR-1).
- Scripts have a memory limit, put properties back, find new devices, wait for items and errors, keep long output (SCR-1).
- A script tile: write, check, run, pause and stop scripts, see their output, make, rename and remove them (SCR-1).
- Allowing a script counts for the list the card showed; a list that changed meanwhile is shown again (SCR-1).
- Names of files, projects, scripts and agents stay on one line in questions, with hidden characters written out (SCR-1, AI-3).
- `scopewright script check` and `script test` check a script and run it on the demo dongle, without a window (SCR-1).
- Scripts are saved with the project; before a first run a card lists what a script will do (SCR-1).
- A script can decode a UART or an I2C bus; the Decoders panel shows how fast each decoder decodes (DEC-6).
- Scripts and agents save a span of time as its own tape and wait for the next matching item (SCR-1).
- Saving a project under another name ends a run a script still fills; saving in place does not (SCR-1).
- Answers and errors that hold texts of devices or files are marked for agents as data, not instructions (AI-31).
- Scripts come with a page of syntax, and agents get a guide topic for writing, running and stopping them (SCR-1).
- A script can be an analysis: its tracks follow the lane, even during recording, its settings and its text (SCR-4).
- An XY view says how much of a long path it has read and drawn (TL-367).
- `timeline.xy_samples_max` limits the samples an XY view draws; it says when a run has more (TL-367).

### Changed

- Agent and shell tiles belong to the app: closing or switching a project leaves them in place, running (AI-25).
- An agent's light says "Connected to Scopewright" instead of naming one project (AI-30).
- A call without `project` never moves to another project when its default closed: it is refused, naming those open (AI-27).
- Grants and waiting calls belong to their project and end with it, not with an agent's move (AI-3).
- Send a drawn area to an agent from its menu, or start one and it waits for the prompt (PLAT-79).
- The drawing tools are one set in the window's bottom bar, no longer one per timeline (PLAT-79).
- `capture.create_tracks` takes kind `Series` only with a period and channels; values with times are Points or State (SCR-1).
- A view opened on tracks that are gone, or that it cannot show, is refused with what they lack (SCR-1).
- `layouts.open_widget` answers the number of the new tile beside its widget (AI-28).
- `view.link` answers with the name, `sw:12/the-reset`; written whole, the button shows it whole (AI-28).
- The bottom bar counts only warnings and errors not on screen yet; its list says how many are left (PLAT-2).
- An export starts with the format that suits the track, WAV for a sound, or the one last chosen (FILE-15).
- Picture… is a kind of the Export… window, no longer a button of its own (TL-61).
- Export settings kept in a project by 0.36 no longer apply; set them again (FILE-15).
- The export window shows every setting of any export module, with its unit, range, default and layer (FILE-15).
- An export replaces only the files named for it; the export window names every file it writes (FILE-15).
- Extensions that open as programs are refused as export formats (FILE-15).
- An export fails, naming the file, when its format would write one that was not listed (FILE-15).
- Files from export programs are marked as downloaded on Windows (FILE-15).
- A change of allowed programs waits two seconds for another Scopewright, then says so (FILE-15).
- An agent or a script asks each time before it writes a file agents follow, such as `CLAUDE.md` (AI-9).
- Files that agents and scripts write have their format's extension, and no path part begins with a dot (AI-9).
- The card before a script's run says which commands write a file and in which folder (SCR-1).
- A decoder that takes too much memory ends its own process and says so; it opens no files (SCR-1).
- A script that takes too much memory or crashes ends only its own process; the app puts properties back (SCR-1).
- A script's process gets nothing the app has open but its own input and output, on Linux and macOS (SCR-1).
- Where Windows or macOS closes less to a script than Linux does, its tile and each run say so (SCR-1).
- `just install` on Windows and macOS installs the worker too, which scripts need (SCR-1).
- `next` and `wait_error` answer "Ended" when a stream is over, `()` only for a timeout (SCR-1).
- `q.number` gives a quantity's number in its own unit; `q.value()` without a unit is gone (SCR-1).

### Fixed

- A switch to a kept release during an update's download takes effect at once, and no update undoes it (PLAT-48).
- A save, recording, decoder, script start or wait ends with its project, never going on in the next (AI-27).
- An agent on another PC reads file names without their folders on this PC (AI-32).
- While another project records, agents rename or pin a device or set up an input only after a yes (AI-3).
- A click on an agent's link opens the project the link was made in, whichever is in front (AI-28).
- The XY view, spectrum, table and histogram say when their tracks were removed, and offer Remove (TL-368).
- An agent gets a drawn area with other agents' terminals blank, and nothing about them (PLAT-79).
- The notice of a crash fits the top bar: its buttons no longer wrap out of sight (PLAT-80).
- Tracks a script makes lie on the timeline as lanes while they fill and after (SCR-1).
- An analysis over tracks a script fills stays when their run ends, and can be kept (SCR-1, TL-242).
- An analysis that leaves nothing says why instead of ending as done (SCR-1).
- Fit all and the playhead reach a made track's last item, open or finished, and no further (SCR-1, TL-139).
- Filters, heat maps and rates take the field names `capture.items` shows; a refusal lists the fields (TL-263, TL-264, TL-17).
- Appends to made tracks run several times faster, at the live end as much as in the past (SCR-1, AI-3).
- A command whose one argument is a map with one key takes that map from a script (SCR-1).
- Example scripts in the guide name the app's version, so a copied one checks without a warning (SCR-1).
- `layouts.close_widget` closes the widget's tile, which stayed open and in `picture.tiles` before (PLAT-9).
- A floating terminal is as black as one in a tile (AI-27).
- The warning of a waiting call ends with the call and says how: approved, refused, expired or withdrawn (AI-3).
- The warnings that agents cannot connect and of a bursts preset end once a changed setting solves them (PLAT-2).
- An agent can export several files, or over one that is there, in the projects folder (FILE-15).
- A device view's calls with several arguments wrap at the view's edge instead of widening the view (DEV-5).
- A project with more tracks or offers than a result or lane may have opens without a crash (SCR-4).
- Devices show all their items on a PC without the shared API files or a network (PLAT-77).
- A script stays on the project of its starter's tile for as long as it runs (AI-32, SCR-1).
- A slow decoder is no longer ended for the time of a whole batch; it answers after each second (DEC-6).
- Silence on a script's call silences the agent that started it, so its next script asks nothing either (AI-3).
- A refusal makes the person's own script wait for nothing; Resume ends a wait (AI-3).
- Resume on a script lets the agent that started it ask again (AI-3).
- An agent's scripts end with its program; those of another PC's agent stay in the app's folders (AI-32, AI-9).
- A script asks before it ends a recording, and leaves a place for the person's projects (AI-3, AI-27).
- An XY view draws a long sound right, such as a film of thousands of pictures (TL-367).

## [0.36.1] - 2026-12-25

### Changed

- 0.36.0 has no packages; this version is the first of 0.36 to install and holds all of it (PLAT-5).

## [0.36.0] - 2026-12-25

### Added

- The left rail's Agent icon opens a panel that starts Claude, Codex, Gemini or a shell in a tile (AI-38).
- The Agent panel shows each agent with its sign, and goes on with the last one (AI-38).
- An agent tile's tab shows the sign of its program (AI-25).
- A Portwright's power reading is an input of the Record panel, with its volts and amperes as levels (REC-21).
- Settings, Timeline: the spotlight on or off, its animation, the light's width and the card's update time (TL-365).
- Agents read every track of a saved or opened project: recordings, sound files, spectrograms and bursts (TL-7).
- `capture.find` gives agents the tracks, time and items behind the selection, a link or a lane's name (AI-35).
- `capture.ask` answers agents' questions over the project: statistics, histogram, spectrum, search, comparison, what a result was made from (AI-36).
- Agents see which commands this version does not have yet, and what works today instead (AI-39).
- Agents start with a map of what the app can do and how to tell when it cannot (AI-31).
- Agents read a command's arguments, result and errors in short, several at once; an error says what it means (AI-40).
- `capture.samples` streams a track's numbers in blocks, with their times, unit and losses (SCR-1).
- `capture.tracks` tells each track's tape, whether it still records and whether the timeline shows it (TL-7).
- `capture.tracks` lists every lane, unsaved results too, with its file and what it was computed from (TL-7).
- `scopewright --data FOLDER` keeps the window's state, logs and unsaved projects apart, such as for a preview (PLAT-78).
- Farm: many dongles as tiles by computer, with cut, cycle and update for all or the picked ones (DEV-35).
- Try the demo also connects a pretend Portwright with a charging phone, to try every device panel without hardware (PLAT-10).
- `session.adc_read_every_ms` sets how often a device's ADC channel is read while it records, 100 ms at first (ADC-1).
- The XY view's Phosphor switch draws the path as light on a CRT, saved with the view (TL-262).
- The XY view glows in the colour and for the time of real CRT tubes, from P1 to P39 (TL-262).
- The XY view draws grids under the path: lines, dots, a scope's graticule, polar and constellations, at any strength (TL-262).
- The XY view draws its path on a real tube's screen or on black, with a rounded, shaded glass (TL-262).
- The XY view's Selection switch hides the outline of the selected stretch; the selection stays (TL-262).
- `layouts.set_xy_tube` and `layouts.set_xy_grid` choose an XY view's tube and grid, for agents too (TL-262, AI-1).
- `layouts.set_xy_screen` and `layouts.set_xy_selection` choose its screen, glass and outline, for agents too (TL-262, AI-1).
- The demo's XY views open as a P31 oscilloscope: blue filter, glass, graticule, light kept for ever (PLAT-59, PLAT-60).
- A stale result's lane offers Compute again in its light's card and its menu, stale inputs first (TL-330).
- `session.analyses.recompute` computes a stale result again, for agents too (TL-330, AI-1).
- An old result shows until its recomputed one does; one refused stays, and a toast says why (TL-330).
- An SPI monitor's frames read as their bytes out and in, on the timeline and for agents (AI-20).
- The Agent tile runs a program in a terminal inside the app, bound to its tile's project (AI-25, AI-27).
- Agent tile: start Claude, Codex, Gemini, a shell or a command from its page (AI-26).
- Agents start with their server and conversation, found in the installers' folders, with the login shell's environment (AI-26).
- Agent tile: the title says working, waiting, done or failed; Resume and Start again after the end (AI-25).
- Closing a tile, a project or the app asks once before agents that work or wait end (AI-25).
- A tile's agent keeps to its own project, and its connections end when the program or project does (AI-27).
- Agent tile: a line says whether the agent is connected, to which project, or why not (AI-30).
- Agent tile: start an agent on another PC over ssh; it works on the tile's project through the tailnet (AI-32).
- `mcp.remote_port` sets the port that agents of other PCs connect to, open only while one runs (AI-32).
- Agents learn Scopewright at the start of their session, and a `guide` tool gives worked calls by topic (AI-31).
- A new conversation of Claude or Codex greets with the open project's name; `mcp.greet` turns it off (AI-30).
- `layouts.open_widget` takes a place, and an agent of a tile opens views beside its own (AI-28).
- `view.link` gives an agent a short text that leads to a target, and `view.linked` tells where (AI-28).
- A link in an agent's terminal is a chip with a card; a click shows the target (AI-28).
- `layouts.reveal` brings an open widget to the front of its page and project, for agents too (AI-28, AI-1).
- Ask an agent about a lane or a span, from its menu or by a drag onto the tile (AI-29).
- UART terminal: keys typed on the screen go to the port as typed; bytes not sent are reported (UART-1).
- An agent's waiting call shows above its terminal, with Approve once, Grant for this session and Refuse (AI-29).
- Agents take pictures of a tile, a lane or the window, with the text of what is on them (AI-33).
- `picture.window` and tiles of other projects or terminals ask the person first; passwords are blanked (AI-33).
- Lasso for an agent, `Ctrl+Shift+L`: draw around anything, and its link lands on an agent's prompt (AI-34).
- The inspector shows the definition of units, ww_stdlib types and the app's own items a file only names (PLAT-77).
- A second play button, Shift+Space, plays to the end of a recording and pauses there (TL-356).
- Two jump buttons, Shift+[ and Shift+], go to the previous or next start or end of a recording (TL-356).
- Shift+click on a jump, or Ctrl+Shift+[ or ], goes to any lane's nearest start or end (TL-356).
- `view.play_stretch` and `view.jump_stretch` play and jump the same way, for agents too (TL-356, AI-1).
- Play, Space, pauses at a recording's end; a second play button, Shift+Space, plays on to the project's end (TL-356).
- Scopewright runs in a browser: `just web` builds it, for a website or a device's start page (PLAT-6).
- In a browser, a project opens from a picked file and saves as a download (PLAT-6).
- In a browser, the bottom bar names what the page draws with, WebGL2 or WebGPU, and opens its setting (PLAT-6).
- Spectrum: Export… writes the frequencies and every channel's level as CSV or Excel, Copy to the clipboard (FILE-15).
- The export window shows the first rows and what a format cannot hold exactly, before writing (FILE-15).
- `exports.*` settings: separator, decimal sign, units, times and digits of exports; a project can keep its own (FILE-15).
- `session.exports` lists formats, previews, copies and writes an export as a job, for agents too (FILE-15, AI-1).
- A result over a span offers Compute the whole track, Compute the selection and Show it (TL-361).
- `session.analyses.set_span` gives a result's lane another span or the whole track, for agents too (TL-361, AI-1).
- Outside its span, a result's lane says "Not computed", and its card names the span it covers (TL-361).
- The Record panel lists every input by device, with a tick, a button, its state, format, length and size (REC-1).
- Every input shows its level before and during a recording, on a scale with its unit (REC-2).
- A line under the level says whether it is fine, too loud or too quiet, and what to do (REC-3).
- Set up of an input holds its name, rate and bits, size a minute, tracks and technical details (REC-4, REC-5).
- An input in trouble shows a line with what was lost and the button that helps (REC-6).
- With no input the Record panel says what to plug in, or which privacy setting is in the way (REC-7).
- From 720 points on the Record panel shows a large level and the set-up of the selected input (REC-8).
- The Record panel sets a sound card's gain, mute, knob, input kind, +48 V, pad and note (REC-9, REC-10).
- A sound card has its technical details, and lines for what harms a recording (REC-11, REC-12).
- A sound card shows its level before a recording while the panel is open (REC-13).
- `record.default_rate`: a sound card nobody has set records at 48 kHz or the nearest rate, with most bits (REC-14).
- `session.inputs` gives agents each input's state, scale and rates, and its level without a recording (REC-15, REC-16, REC-17).
- An input unplugged while it records goes on by itself on the same tracks when it comes back (REC-19).
- A device on another port is offered as the input that is missing (REC-19).
- A sound card on another port goes on with its tracks; with another format it gets new ones (REC-19).
- Record an input, Record again on a track, Ctrl+R and a sound card's Record open the Record panel (REC-20).
- Name, tick, format, tracks and set-up of an input stay with its device over restarts and projects (REC-22).
- On a device's page, the browser's tab says "Scopewright" before the page's title and shows the app's icon (PLAT-6).
- `session.sources.missing` tells which devices and parts have no sources, and why (AI-7).

### Changed

- The light of an agent's tab says if it is connected; the "connected" line above its terminal is gone (AI-30).
- A call to approve shows at the bottom of an agent's tile; the terminal's first line stays in place (AI-29).
- Agents and shells start in the project's folder, or where the app keeps projects, never in the home folder (AI-38).
- Spectrograms start at their noise floor by default: noise is dark, also while recording; levels you set stay (TL-304).
- The light on the item pointed at and its card show at once, without an animation (TL-365).
- Lists, menus, pictures, links and exports call a track by the name on its lane (TL-7).
- Web: Chromium on https or localhost saves to the chosen file again; elsewhere Save as asks for a name (PLAT-6).
- **Breaking:** devices need firmware with link w2 (wire_weaver 0.20.0); older firmware does not connect (DEV-1).
- Save, Save as and Save policy are plain buttons, no longer filled red (PLAT-8, AI-3).
- The brackets of an array in the device API view are grey: red is for trouble (DEV-5).
- The demo's XY view opens as a tile beside the timeline, which stays in front (PLAT-59, PLAT-60).
- Each open project keeps its own tabs, splits and panels when switched, closed and reopened, or restarted (PLAT-8).
- Loading a layout lays out the project in front and leaves the other projects' tiles (PLAT-9).
- An item's tooltip is titled by what it is, with its main facts first, each once, in steady digits (AI-20).
- Tiles open at the last exit of 0.35 are not restored; projects and saved layouts keep theirs (PLAT-8).
- Closing the window of a popped-out tile closes the tile, as its menu does; it no longer docks back (PLAT-8).
- Controls of panels and bars show one card on hover, and live numbers keep their places when they change (PLAT-76).
- The UART terminal shows its cursor and draws with the terminal the agents use (UART-1).
- A focused terminal gets all keys but Ctrl+Shift ones; on macOS all but those with ⌘ (AI-25, UART-1).
- Rewind is the jump back: repeat it, or click with Ctrl, to reach the session's start (TL-356, TL-286).
- In a window under 1200 px the transport shows the playhead's time alone; its tooltip tells the length (TL-356).
- What a person allows a role is for its one device; another device in the role asks again (AI-3).
- An approval names its project; the call runs there or not at all (AI-3).
- An approval shows the whole call, long ones under a fold; one too big can only be refused (AI-3).
- A result's head names its span as the ruler reads, by the time of day or the session's time (TL-361).
- The Record panel replaces Sources and the audio input panel; saved layouts open it in their place (REC-21).
- On Wayland a busy or hidden OS window no longer slows the others: each runs on its own thread (PLAT-8).
- A board whose API declares no short name gets its number as role: `b135b`, the second `b135b_2` (DEV-10).
- A role may contain `_` (DEV-10).
- With a device connected, the start page names it and offers to open it (PLAT-6).

### Fixed

- While recording, a loud moment no longer blackens a spectrogram's quieter parts (TL-304).
- A lane no longer says "live: being recorded" after Stop until the project is saved (TL-362).
- An agent's or shell's tile draws Nerd Font icons, prompt signs and emoji, not boxes; not on the web (AI-25).
- Markers show on the timeline, its ruler and its overview, with kind, name and author; a click goes there (TL-366).
- Agents ask first before an input's wait ends or its format changes, as other projects may use it (AI-3).
- A sound recording that ends in an error keeps what came before on its tape (DEV-19).
- Settings of one device that do not read no longer hide those of the others (REC-22).
- A waiting input reads as waiting, not recording, once a device is back on another port (REC-19).
- An input's settings that could not be written once are written with the next change or at quit (REC-22).
- A popped-out XY view plays smoothly while the timeline's window is hidden (PLAT-8, TL-262).
- What an agent plays, selects or shows reaches a hidden timeline and its linked views too (AI-28).
- An XY view, table or histogram in its own window follows a recording smoothly, without mouse movement (PLAT-8, TL-262).
- A part of a device this app has no definition of no longer hides the device's other sources (DEV-5).
- The Record panel and the API view name such a part and what helps (DEV-5).
- A page's device that does not open is explained in full on the Devices page (PLAT-6).
- The Devices panel no longer draws the product over the firmware of a device without a serial number (DEV-1).
- A device whose firmware and this app do not match says so, with both versions and what to update (DEV-36).
- In a browser, a WebGPU or WebGL2 that does not start leaves the other; a toast says why (PLAT-6).
- Recordings of a device show values, such as 605 mA or the port's contract, instead of raw bytes (TL-1).
- A lane with several recordings is named after the file put on it first, not any of them (TL-255).
- A later recording on a track no longer marks the results of earlier ones stale (TL-330).
- Agents that speak MCP 2026-07-28, such as Claude Code 2.1.357, can call again: they send no `initialize` (AI-27).
- The UART terminal keeps receiving in a hidden tab, reopens a stopped stream, and sends Break after earlier keys (UART-1).
- An agent or client that leaves goes out of the list of who is present (AI-5).
- Every run the app writes holds the definitions of its item types, units and settings (PLAT-77).
- On Hyprland a popped-out tile or a hidden tab no longer freezes the main window (PLAT-8).
- Follow at rest stays with the recording; it ran after the session's clock, past the project's end (TL-231).
- The start page's demo no longer stands still for seconds, and no frame of it takes over 50 ms (PLAT-56).
- Your own tiles come back when the demo project closes (PLAT-60).
- A project opens on its recordings' span, its tiles, lane heights and head texts right from the first frame (PLAT-8).
- A project opened from its file shows all of its recordings, not the window it was saved with (PLAT-8, TL-316).
- Try the demo opens on its scenes at once instead of gliding there (PLAT-60).
- The bands for time not recorded stop at an opened project's last recording while a result is computed (TL-276).
- The lane of a result that follows a recording shows how much of it is computed, not "not known" (TL-300).
- A logout, a shutdown or Ctrl-C closes the open projects properly and keeps a recording that runs (PLAT-8).
- A recording discarded from a saved project no longer shows on its timeline when the project opens again (PLAT-8).
- Quitting keeps a recording nobody saved on its tape, so it shows when the project opens again (PLAT-8).
- A reopened project gets its second timeline back while another project is open (PLAT-8).
- A Restart cancelled in the save question no longer restarts into the update at the next quit (PLAT-48).
- The demo's CAN lanes no longer say stale; its heat map shows only once the lanes fold into it (PLAT-61).
- On Wayland, moving a window to another workspace no longer freezes the app's other windows (PLAT-8).
- Play goes on past the end of a sound lane to the project's end, backwards past its start too (FILE-7).
- Play starts again wherever it stopped; at the project's end it begins at the start (FILE-7).
- The view no longer jumps when a sound starts to play; it moves to the playhead smoothly (FILE-7).
- A name handed to an agent leaves out every character that does not show (AI-29).
- Closing an agent's tile also ends the background jobs of its shell (AI-25).
- A lane whose span is out of view shows that its new result is computed, and then done (TL-361).
- A run whose log project cannot be read logs beside it; the bottom bar names folder and reason (PLAT-15).
- An agent on another PC uses only files in the app's folders, whatever `agents.*` says (AI-32, AI-9).
- An agent on another PC asks the person before it opens or compares projects (AI-32).
- An agent in a tile keeps a tab on its tile's project alone (AI-27).
- An agent's grants and tabs end with its program; a new agent under its name starts with none (AI-32).
- One tile's agent has at most 8 connections; agents of other PCs take no places of this PC's (AI-32).
- An agent on another PC connects with its token whatever other connections came from its address (AI-32).
- App and agent on another PC prove their token to each other and never send it (AI-32).
- The token of an agent on another PC holds for the address that used it first (AI-32).
- An agent of another PC sees its own project alone and stops only itself (AI-32).
- A saved project names an agent of another PC without that PC (AI-32).
- The notice about text an agent copied shows its start and names the agent's PC if another (AI-25).
- Starting an agent on another PC ends what still runs there of its tile, or says it cannot (AI-32).
- An agent asks before it ends a recording: another project's, or its own by closing it (AI-3).
- Agents leave room for the person's projects; one in a tile asks before it changes what all projects share (AI-27).
- Agents leave at least one project of `session.open_max` to the person, however few it allows (AI-27).
- On another PC, an installed Scopewright connects the agent only where its help says that it proves the token (AI-32).
- A start on another PC ends earlier runs of its tile by plain files in the user's own folders (AI-32).
- Ending a recording, opening a project or changing what all share asks each time, whatever was granted (AI-3).
- The Grant for this session button says which device, effects and calls it covers (AI-3).
- A question the person refused waits before an agent may put it again, longer each time (AI-3).
- Silence on a waiting call lets an agent ask nothing more, until Let it ask (AI-3).
- Restarting the app or deleting a recovered project asks each time, whatever was granted (AI-3).
- Deleting a tape or closing a project unsaved asks each time, unless only the caller made and changed it (AI-3).
- A comment, marker, analysis or colour put in from another project's tab counts as an act on its project (AI-3).
- Closing a project or deleting a tape runs in the project it was asked for, or not at all (AI-3).
- A refusal makes no other tile's agent wait; Resume ends a wait (AI-3).
- A comparison stays quick after a project it compares closes (PLAT-32).

### Removed

- The "Audio input…" button on the Devices page; a sound card's Record leads to the Record panel (REC-20).

## [0.35.0] - 2026-12-23

### Added

- The Meter panel of a Portwright: current, VBUS and power live, totals with reset, averaging window and deadband (PWR-2).
- A device's panel opens with its colour, role and kind; its foot says what the last request came to (PLAT-75).
- The device list offers a Portwright's panels by name (PLAT-75).
- Every device panel asks before a call that loses data, is permanent or restarts the device (DEV-34).
- Device panel for a Portwright: board with its picture, firmware, last reset, name, notes and serial (DEV-2).
- Power panel: switch plug VBUS, header VBUS and the relay, set limits, cycle and pulse power (PWR-1).
- Pins panel: what each pin and the copper carry, who holds the pins; set the signal level (PWR-3).
- USB PD panel: start the source, set its offer, see the contract and the messages with the device (PWR-4).
- Inputs panel: button, switch, USB hub and SWD session; choose what a press does, reset the hub (TL-2).
- GPIO panel: set mode, pull, level and edge speed per pin; recorded edges read as text (GPIO-1, GPIO-2).
- Settings panel: what the dongle does at power-on, its button, plug UART and VBUS limits (DEV-3).
- Firmware panel: the running version and an update step by step; no updater is linked yet (DEV-4).
- Log panel: a device's defmt log as text, read with the firmware's ELF file, and what was lost (LOG-1).
- The I2C commander reads and writes a BQ76952 battery monitor by register name and bit (I2C-3).
- Decoders panel: attach decoders to sources; they decode recordings and follow live ones (DEC-1).
- I2C transactions with a BQ76952 are decoded into named registers and subcommands (DEC-2).
- USB PD messages of a device's log are decoded: offers, requests, vendor messages, and why a frame is unreadable (DEC-5).
- Record the channels of a device's ADC as tracks in volts, and the edges of its GPIO pins (ADC-1).
- A recording goes on when its device returns, with a gap, and follows the drift of its clock (TL-4, DEV-6).
- A state's value is unknown while its device is away (TL-4).
- Properties a device sends at each change can be recorded: numbers as series, others as states (DEV-33).
- The device view watches such a property: its value now and at each change (DEV-33).

### Fixed

- A control whose followed value the firmware does not serve is off with the reason, not waiting forever (PLAT-75).
- A Portwright takes the meter's window and deadband, levels, limits and PD offers: they go as whole numbers (PWR-2).
- A voltage, current, power or time the dongle cannot read is not sent; the panel says why (PWR-2).
- A write the device refuses shows its reason in the device view, over MCP and on the Who track (DEV-5).
- Bursts of a running recording show as soon as they end, not up to 5.5 s later (TL-300).
- The tracks split from a recording are kept in whole chunks, not one for each block read (TL-283).

## [0.34.0] - 2026-12-22

### Added

- The bursts table's column heads say on hover what each column measures and in which unit (TL-18).
- A click selects timeline lanes, a drag on their heads reorders or regroups them; the project keeps the order (PLAT-8).
- Spectrum, spectrogram, bursts and XY take a series of any number type, not only sounds (TL-307).
- XY with offers every channel on the lane's clock, those of other runs and tracks included (TL-262).
- An XY view that cannot show its pair says why and has a Remove button (TL-262).
- The spectrogram of a track with several channels switches its channel in its lane's head (TL-284).
- The setting `timeline.spectrogram_levels` picks the levels spectrograms show; a lane's menu overrides it (TL-304).
- The settings `timeline.fold_lanes` and `timeline.folded_height` say whether lanes fold and how high they are (TL-318).
- Each lane's head says what the lane holds or how it was made, with an explanation on hover (TL-320).
- Several timelines of a project each keep their own window, zoom, playhead and scroll; the project keeps them (TL-316).
- Lanes fold to one line, and their heads step to names or icons only (eventfull TL-313, TL-314).

### Changed

- Every lane's head has its icon, name, light and scale in the same places (eventfull TL-312).
- Keys, the SpaceMouse, jumps and the bottom bar go to the active timeline alone; only one timeline sounds (TL-316).
- A click in another timeline no longer seeks the one that plays (FILE-9).
- A lane's menu is one panel: analyses are tiles, a result's settings are sliders and choices without submenus (TL-317).
- Every lane ends where the project does, in a torn edge, with a quiet outside past it (eventfull TL-311).
- The XY view draws the runs that the selection covers; a cleared selection keeps the last (TL-262).
- Breaking: an XY pair names a run per side; views saved by earlier versions ask to be removed (TL-307).
- A lane's Analyse and Operators menus list every entry, grey with a reason where its kind does not fit (TL-305).
- Spectrograms show every level by default, not 90 dB below their top (TL-304).
- Opening a project, also from Recent, or making a new one replaces an untitled project nobody touched (PLAT-73).
- Devices connect through the code of wire_weaver 0.17; the API schema and saved data stay the same (PLAT-53).
- Button groups in the timeline, device tree, spectrum and UART terminal are one segmented control each (PLAT-74).
- The bottom bar's transport shows the playhead on a strip along the session, green while it plays (PLAT-74).
- The record button is a light without a word, red while a session records (PLAT-74).
- The UART terminal picks text or hex with one click (PLAT-74).

### Fixed

- Opening a project finds every recording its file holds, also in projects with hundreds of them (eventfull CORE-165).
- A spectrogram of a live recording shows its lane at once and keeps up with the newest sample (TL-315).
- A spectrogram that does not start or fails marks its lane with the reason (TL-315).
- The Spectrum view follows the selection to later runs and other tracks, not only the first recording (TL-291).
- A layout with a widget source it cannot read opens the rest instead of failing (PLAT-9).
- A spectrogram keeps its picture steady while a file plays (eventfull TL-299).
- Closing a project closes its tables, histograms and other tiles instead of leaving them with an error (PLAT-73).
- A tile whose project is not open says so (PLAT-73).
- An empty session with several timelines plays one demo, and its start card stays inside the lanes (PLAT-56).
- Sources keeps what recorded picked after a stop, so Record is ready for the next recording (TL-275).
- Recording a sound card no longer says that other programs hold the endpoint when only Scopewright does (DEV-20).
- "Not recording" bands of a sound card show between its recordings without moving the mouse (TL-276).
- "Not recording" bands after a stopped source grow only while another source records (TL-276).
- A short recording of a sound card no longer reads as long as another recording on its track (TL-296).
- A burst's energy reads in FS²·s, not seconds, in the table, histogram and tooltip (TL-15, TL-18).
- Quitting ends the recordings and closes every open project's file properly, not as after a crash (PLAT-8).
- Quitting asks to save every open project with unsaved changes, one by one, not only the one shown (PLAT-8).

## [0.33.0] - 2026-12-22

### Added

- A sound card's channels record onto one track or a track each, and unwanted channels are left out (TL-296).
- A new recording of a sound card continues its last tracks or starts new ones, as set per source (TL-296).
- The events lane of a sound card's recording says what happened in words, not bytes (TL-299).
- Operators ▸ Split channels makes a saved track of each channel of any series; the tracks grow with a recording (TL-283).
- A Spectrum view plots a sound's level against frequency over the selected span, with zoom, pan and hover (TL-291).
- A spectrogram of a stereo or multichannel sound reads the channel chosen in its lane's Channel menu (TL-284).
- Lanes mark the time before, between and after their source's recordings as "not recording" (TL-276).
- A recorded device track keeps its device's serial, firmware and board; track info and tooltip show it (TL-274).
- A watched stream in the device API view shows its rate and lost items, with Pause and Clear (DEV-30).
- The device API view shows each item's doc comments, with a switch to hide them (DEV-29).
- The device API view expands or collapses the whole tree, or one trait with everything below it (DEV-28).
- The device API view asks before a destructive, permanent, reset or persist call; Cancel is the default (DEV-27).
- Record, play, stop, rewind, loop, speed and the playhead's time sit in the bottom bar on every page (TL-286).
- Playback runs while the session records, and goes on while another page shows (TL-286).
- The Edit menu has Agents, a window sized to its content, and Settings (PLAT-72).
- A header switch in the device API view turns off asking before reset and persist (DEV-27).
- The device API view shows each item's effects as badges, their meaning on hover, or that none are declared (DEV-25).

### Changed

- The blocks lane of a sound card's recording starts hidden; a lane's menu shows it (TL-298, eventfull TRK-25).
- The Sources button left the left panel's rail; the bottom bar's record button opens and closes Sources (TL-286).
- The audio input panel's level bars move at the screen's frame rate, not 4 times a second (TL-301).
- The Agents button left the left panel's rail; the bottom bar counts waiting calls, a click opens the window (PLAT-72).
- eventfull 0.126.0: lane Channels menu, 90 dB heat-map span, a recording's wave reaches its end (TL-290, TL-292, TL-294).
- eventfull 0.127.0: series operator, lane jumps, moving selection, channel routing, 20 ms levels (AX-35, TL-297, TL-295, AUD-13, AUD-8).
- FEATURES.md became features/, one Markdown file per feature, with FEATURES.md as the generated index (PLAT-70).
- vhrd_egui 0.78.0: launcher starts on dead handles, tile lights explained, tools dock off the rail (CHR-50, WID-14, CHR-37).
- The device API view reads and writes values as Rust expressions, quantities as q!(120 Ω), not JSON (DEV-24).
- A struct argument in the device API view gets an editor per field (DEV-24).
- A remote session's Sound cards group says Windows gives it Remote Audio, not this PC's own (DEV-19, eventfull AUD-12).
- In the Sources tool, each source starts or stops on its own while others record; Stop still ends all (TL-275).
- `capture.record` adds sources to the running recording; `capture.stop` takes the sources to stop (TL-275).
- The audio input panel's Stop stops its card alone; the session's other sources go on recording (TL-275).

### Fixed

- Play from a place before a sound file plays the file once the playhead reaches it (TL-286).
- Windows: Restart after an update starts the new release; from 0.31 and 0.32 it still fails once (PLAT-48).
- Windows: an update also replaces the launcher `Scopewright.exe`, once the new release has drawn its window (PLAT-48).
- A stream recorded again in one session draws its events live, not only after Stop (TL-273).
- The demo's zooms show the span each step names again, not a spot the glide lagged behind on (PLAT-57).
- An opened project's timeline shows all its recordings at once, not the first 10 s of session time (PLAT-8).
- A comparison opens on the recordings of the projects it compares (PLAT-32).
- Fit all and a double-click fit the recordings, not all the time the session was open (eventfull TL-139).
- The Timeline tile's yellow light goes out once the analyses are read again or another project opens (TL-280).
- A quantity's whole number goes in the narrowest type, so the B135B accepts set_termination(On(120 Ω)) (DEV-23).
- A device's error says what it means, e.g. that it could not read the arguments (DEV-23).
- A sound card's lane stands at the session's time while it records, so follow shows its newest sample (TL-279).
- A sound card's second take in a session draws while it records, and the first stays visible (TL-281).
- Save As, and the first save of a folder project, keep computed analyses instead of computing them again (TL-278).
- A project closed and opened again in the same app is writable: its spectrograms draw and new ones compute (TL-278).
- A choice in a lane's Analyse menu that starts nothing now says so (TL-278).
- A spectrogram or another analysis of a recording track follows it to its end, after a settings change too (TL-300).

## [0.32.0] - 2026-12-21

### Added

- `just coverage` measures the nextest suite with cargo-llvm-cov: lcov file, HTML report, line coverage per crate (PLAT-66).
- CI puts the line coverage per crate in the run's summary and keeps the lcov file as an artifact (PLAT-66).
- A saved project keeps its tabs, tiles and own window, and opens with them beside the other projects' (PLAT-8).
- A layout keeps the main window's tiles and widgets beside the project windows (PLAT-9).
- With tiles of several projects open, each tile head carries a band in its project's colour (PLAT-68).

### Changed

- eventfull 0.123.0: Fit all in the width menu, jumps glide, heat maps fill by columns (TL-139, TL-60, TL-231).
- Save of an untitled session asks the save dialog, which opens in the projects folder (PLAT-67).
- The Devices page lists every backend's sound cards in the Sound cards group, ALSA's too (DEV-19).
- Release packages carry the version: `scopewright-VERSION-TARGET.tar.gz` or `.zip`; the old names are gone (PLAT-45).
- `install.sh` fetches the package of its own release, by version (PLAT-51).
- While the demo loop plays, the project is named Demo and the start card says Demo playing (PLAT-56).
- New project or Close ends the demo loop for the run and leaves an empty untitled project (PLAT-56).

### Fixed

- A session reopened from an autosave stays untitled: Save no longer writes into the untitled folder (PLAT-67).
- Starting a second Scopewright no longer deletes the autosave of the one already running (PLAT-69).
- A table, histogram or XY view keeps reading its own project when another project comes to the front (TL-272).

### Fixed

- Connecting a sound card opens its audio input panel, and its row offers the panel beside Open API (DEV-20).

## [0.31.0] - 2026-12-21

### Added

- The Devices page shows the `sound` source everywhere, off with the reason where no backend lists sound cards (DEV-19).
- The audio input panel opens on Linux and the web, saying why no sound card is listed (DEV-20).
- Linux lists its sound cards' capture devices through ALSA `hw:`, the card taken from PipeWire while a take runs (DEV-19).
- The audio input panel says which program holds a card's reservation (DEV-20).

### Changed

- A click, key or scroll pauses the demo loop where it is; Play goes on from there (PLAT-56).
- The demo loop's Stop puts it back to its start; Play then replays it (PLAT-56).
- The demo loop keeps the newest time at 80% of the view, under a playhead (PLAT-56).
- A fresh layout starts with the left panel on its rail and the right panel hidden (PLAT-2).
- An XY view of a recording run follows it each frame and reads only the new samples (TL-262).

### Fixed

- Try the demo glides the timeline to its scenes, not the session's first 10 s (PLAT-60).
- While the demo loop is on, the app starts on the Timeline page, so it plays after a restart (PLAT-56).
- Closing the demo project names the untitled project that follows untitled again, not Demo (PLAT-60).
- The demo's sound and filtered PWM lanes keep one value axis each, with no widening marks (PLAT-63).
- The demo loop's lanes stop where the scene stopped recording, not at the scene's time (PLAT-64).
- UI tests wait for the session's saves, spills, reads and analyses each frame, so a slow runner passes (PLAT-62).
- The audio input panel's tests wait for the session's work each frame and for the fake card's events (PLAT-65).
- A growing spectrogram or heat map draws each new time step as a whole column (eventfull TL-231).
- A growing series lane fits the same value range whenever it was opened (eventfull TL-45).

## [0.30.0] - 2026-12-21

### Added

- A USB device without a serial number opens directly, found by its port (DEV-9).
- A sound card's input records with the session: its take joins the recording's tape as its own run (DEV-19).
- On Windows the Devices page lists sound cards' inputs, opened in WASAPI exclusive mode (DEV-19).
- A sound card view shows the card's notices and sets its format and the setup of its inputs (DEV-19).
- The empty Timeline page plays a demo loop: bit lanes draw SCOPEWRIGHT; any input stops it (PLAT-56).
- `start.demo_loop` setting turns the start page's demo loop off (PLAT-56).
- The demo loop zooms into one pixel of the word: the word again, twice, down to samples (PLAT-57).
- The demo loop records a sound whose spectrogram paints the wordmark (PLAT-58).
- `layouts.open_widget` binds a widget to two series channels of one run, and a layout keeps both (TL-262).
- Analyse ▸ XY with opens the XY view: two channels drawn against each other, linked to the cursor (TL-262).
- The demo loop records two filtered PWM outputs whose XY view traces the wordmark (PLAT-59).
- A CAN bus's received frames read as identifier and data, with fields to filter and count (CAN-2).
- A CAN bus's frame track carries its frames' type, so a filter reads their fields (CAN-2).
- The audio input panel: a card's probe, settings, gain and mute, live readings, notices, Record and Stop (DEV-20).
- A sound card serves its levels, counters and clock while it records, and probes again on system changes (DEV-19).
- `session.analyses.start` copies the events whose field is in a range to a labelled lane of their own (TL-263).
- `session.analyses.start` counts events per bin of a field and per window as a heat-map lane (TL-264).
- The demo loop records CAN frames through 8 filter lanes, then folds them into an ID heat map (PLAT-61).
- A role's takes are numbered, kept with the take, and the card serves its take's size and marks (DEV-20).
- The audio input panel shows the take's size and number, and a strip of its gaps and gain changes (DEV-20).
- The audio input panel labels the role's device and binds the role to another endpoint (DEV-20).
- Toasts tell of gaps, gain changes and a lost device while a sound card records (DEV-20).
- *Try the demo* opens every scene as an untitled project, a tape each, with its analyses (PLAT-60).
- `session.demo` opens the demo project in a new session and binds the caller (PLAT-60).
- A heat map's settings put its lowest bin on top; its lane first shows so (TL-266).
- A project opened again keeps its heat maps' lowest bin on top (TL-267).

### Changed

- Timeline lanes grow in and shrink out as tracks come and go (eventfull TL-269).
- Spectrograms compute on one kept thread pool, shared by all of them (eventfull AX-19).

## [0.29.0] - 2026-12-20

### Added

- `session.threads`: workers of the session runtime that serves the window's calls; disk work runs on its blocking pool (PLAT-53).
- `calls.*` settings: calls in flight, retries of reads, slow-call and slow-frame thresholds; `calls.slow_frame = "off"` (PLAT-53).
- A project of a folder of pieces joins into one file at its first save, the folder trashed (PLAT-54).

### Changed

- Every panel call runs as a promise off the window's thread; a frame never waits on the session (PLAT-53).
- A project saves as one file `name.wwt`, with `name.files/` beside it, not a folder of pieces (PLAT-54).
- An untitled session spills to one file `untitled/<record>-<n>.wwt` (PLAT-54).

### Fixed

- A new memory store no longer reserves an eighth of its bound at once (eventfull 0.113.0).
- A published release's notes no longer say it is a draft with an unsigned manifest.

## [0.28.2] - 2026-12-20

### Changed

- Updates live in the top bar's version badge; the bottom bar's update bar is gone (PLAT-48).

### Fixed

- A spectrogram while computing: no pale block, no staircase of empty tiles, no top right notch (eventfull 0.112.2).
- The beta channel before its first release offers stable releases, not "update failed" (vhrd_egui 0.71.0).

## [0.28.1] - 2026-12-19

### Fixed

- The empty comment lane shows its hint again, from eventfull 0.112.1.
- CI installs ALSA, so its tests, docs and MSRV build pass; a release needs that green run.

## [0.28.0] - 2026-12-19

### Added

- Double-click on a project tab renames it; a saved project's file is renamed too (FILE-14).
- The timeline's title shows the project's name (FILE-14).
- A release tag builds Linux and Windows packages with launcher, checksums, attestations and a draft release (PLAT-45).
- A Windows installer, per user, with Start menu entry, PATH and uninstall, tested on each release (PLAT-52).
- `scopewright self install`, `self releases` and `self switch` keep and switch the installed releases (PLAT-52).
- `scopewright --self-check` says which release of which install runs and checks its files (PLAT-52).
- `install.sh` installs the Linux package into the home folder after checking its SHA-256 (PLAT-51).
- `scopewright self uninstall` removes the Linux install, its launcher, menu entry and icon; settings stay (PLAT-51).
- `session.analyses.start_span` analyses a span of a track alone, as a new lane whose head names the span (TL-255).
- A selection's menu offers Analyse span: a spectrogram, bursts or rate of the selected span alone (TL-255).
- A right click on a track's lane body opens its menu, as on its head (TL-256).
- A spectrogram lane's menu picks a colour map, such as viridis or grey, instead of a lane colour (TL-257).
- `just release-sign VERSION` verifies a draft's attestations and hashes, signs its manifest and publishes it (PLAT-50).
- File, Open projects folder shows the projects folder in the file manager (FILE-12).
- File, Recent lists saved and autosaved projects, newest first, each marked; `session.recent` reads it (FILE-12).
- The `[updates]` settings, and the commands `updates.status`, `check`, `download`, `switch` and `restart` (PLAT-48).
- The update bar in the bottom bar: versions, check, download, Restart, and "Updated to" after a restart (PLAT-48).
- The Settings window has an Updates page for the `[updates]` settings (PLAT-48).
- A file run keeps what dated it; its lane's info says so, and a modified time may be wrong (FILE-13).
- The timeline's cursor is the session view's playhead, which panels and agents read (AI-5).
- A session's info says where its time 0 stands in UTC (FILE-13).
- Import puts undated files in a dated session after the last run, at the cursor or a typed date (FILE-13).
- File, Import asks whether a session's undated runs anchor to a date when the first file is dated (FILE-13).
- Setting `session.fold_from`, 10 min by default: a dated session's timeline folds gaps at least that long (FILE-13).
- A dated session's ruler shows the date and time in UTC, the date at day changes (FILE-13).

### Changed

- The launcher runs the app as its child, restarts it on request and notes a crash (PLAT-45).
- Projects and untitled spills live in `~/Scopewright`, moved there once from the data folder, with a notice (PLAT-46).
- File, Save as new becomes Save as…: it shows the save dialog for a name and folder (FILE-12).
- Calls held for a person, device calls and MCP tool calls are async spans, not plain events (PLAT-16).
- `just install` on Linux installs a kept release in `~/.local/lib/scopewright`, no longer through binkeep (PLAT-48).
- Each file run counts on a clock of its own, set on the session's; its analyses move with it (FILE-13).
- A session without a dated run shows its timeline in true time, its gaps not folded (FILE-13).

### Fixed

- A stream recorded more than once in a session draws every recording, not only the first (TL-261).
- A file time before 1981, an unset clock, counts as no date; At file time refuses it (FILE-13).

## [0.27.0] - 2026-12-19

### Added

- Once File, Import has read a file, the timeline glides to it (FILE-5).
- A spectrogram of a sound shorter than one frame shows its lane, saying why it is empty (TL-252).
- BUILDING.md describes the Windows build; `just install` and the other recipes run on Windows (PLAT-43).
- Discover on the Devices panel, and `hub.discover`, start the search of the local network (DEV-18).

### Changed

- File, Import asks where a file goes in a modal dialog, no longer on the bottom bar (FILE-5).
- A spectrogram's FFT takes up to 8M points; each size's hover gives its frame's length in time (TL-252).
- On Windows the app opens no network socket before Discover; the firewall asks then, not at start (DEV-18).

### Fixed

- A spectrogram lane no longer draws another run's cells in a corner at some zoom levels (TL-253).
- A build in a new Cargo home found no wire_weaver checkout: the lock names its commit (PLAT-43).
- A run hidden by a later run over its track can be dropped; the store no longer refuses it (TL-254).
- A file of another sample type widens its track losslessly; the import dialog says so first (FILE-10).

## [0.26.0] - 2026-12-18

### Added

- File, Import asks on the bottom bar which track and start a sound file takes before reading it (FILE-5).
- `session.tapes.onto_tracks` lists the tracks a file can be placed onto, with why each would refuse it (FILE-5).
- File, Open and File, Import open their dialog in the folder last picked from, per kind (FILE-8).
- A track takes an analysis again as a lane of its own settings; heads name what differs (TL-249).
- A 3D mouse (SpaceMouse) pans, zooms and scrolls the timeline; its axes and speeds on Settings' 3D mouse page (TL-247).
- A sound track keeps its file's rate, format, channels, codec and tags, and a saved project keeps them (FILE-6).
- A sound track's card and info read as sound, `WAV · 48 kHz · 24-bit`, with its file's rows and tags (FILE-6).

### Changed

- `session.analyses.start` and `drop` take a result lane; each analysis info names its own (TL-249).
- Job commands moved to the `session.jobs` level: `list`, `one`, `cancel` (AI-22).
- `undo`, `redo`, `revert` and the `changes` feed moved to the `session.history` level (AI-22).
- Save, spill and close moved to `session.project`; the RAM state left `SessionInfo` for `session.project.storage` (AI-22).
- Tape and file commands moved to `session.tapes`: `list`, `rename`, `extract`, `remove`, the opens (AI-22).
- Sources and decoder attachments moved to `session.sources`: `list`, `attach_decoder`, `detach_decoder` (AI-22).
- Comment and marker commands moved to `session.threads`; `edit_comment` is now `threads.edit` (AI-22).
- Analyses moved to `session.analyses`: one `start` by kind, `list`, `drop`, `keep`, `offers`, `presets` (AI-22).
- The MCP `list` names each area and level with its summary before its commands (AI-22).
- The timeline meets its tile's edges: no inset around it (TL-246).
- A lane's info window has the compact header of vhrd_egui's windows instead of a large title (TL-248).

### Fixed

- File, Import imports every selected sound file, placed by one answer for all or one each (FILE-5).
- An analysis lane's parts lie by where they are placed, no longer by run id (TL-244).
- Play on a lane of several files starts at the cursor, plays silence over gaps and goes on (FILE-7).
- A click in another timeline while a lane plays seeks it instead of snapping back to the playhead (FILE-9).

## [0.25.0] - 2026-12-18

### Added

- A saved project keeps each analysis' recipe; one still computing at the save is computed again on open (TL-230).
- File, Import: Audio… imports a sound file; CSV…, pcap… and Device log… are off with the reason (FILE-3).
- A window's only timeline shows its transport, cursor readout, tools and width in the app's bottom bar (TL-233).
- Each project has its own colour from the host's palette, defaulted and changed by `session.set_colour`; contract version 30 (PLAT-8).
- A project's colour bands its tab; the tab's menu picks it (PLAT-8).
- A project's colour also bands its lane heads and source badge in a comparison (PLAT-8, TRK-22).
- A spill to the untitled folder says when and why in a notice, the bottom bar and the log (PLAT-8).
- `capture.analyses` answers the entries a track's lane menu offers to analyse; contract version 32 (AI-21).
- Commands `session.open_file_onto`, `file_time` and `remove_file_run` place a sound onto an earlier file's track; contract 33 (FILE-4).
- A sound file dragged over a sound lane shows drop zones: drop time, append, file time, new track (FILE-4).
- The bottom bar's Placed choice moves a drop's files to another place afterwards (FILE-4).
- A lane holding several files names each file's run in its source badge and layer list (FILE-4).
- `session.memory_full` drop_oldest keeps a recording going at the RAM limit, dropping the oldest data as holes (PLAT-39).
- A notice and the bottom bar tell when the RAM limit is due, with Save and Spill (`session.memory_warn`, PLAT-39).
- Setting `analysis.<kind>.save` (always, never, under a size) decides whether a save keeps an analysis' data (TL-230).
- An analysis a save leaves out shows a hatched band on its lane head and counts toward `session.memory_max` (TL-230).
- Discard on an unsaved analysis' hatched band removes the analysis and stops its job (TL-242).
- `session.keep_derived` keeps an analysis with the project whatever its setting; the band's Save calls it; contract version 35 (TL-242).
- A file placed onto an analysed track gets its own spectrogram, bursts or rate part; removing it drops it (TL-244).
- Setting `analysis.<kind>.added` (compute, wait) decides whether a run placed later is analysed at once (TL-244).
- A result lane offers Compute for the runs waiting for their part (TL-244).
- An untitled session's first Save As keeps the analyses its setting saves or the person kept (TL-230).
- `just test-against LIB REV` runs the full tests with a library moved to a commit (PLAT-42).

### Changed

- A project's colour is a palette entry: JSON gives `session.set_colour` `3 entry`; contract version 36 (PLAT-8).
- `session.spectrogram`, `find_bursts`, `count_rate` and their drops cover the track's whole lane; contract version 37 (TL-244).
- A spectrogram stores its cells as 0.1 dB levels, about a tenth of the bytes before (TL-235).
- `session.spectrograms` lists each spectrogram's time steps and track from the start; contract version 29 (TL-13).
- `session.current` tells when and why a session spilled (`SpillNote`); contract version 31 (PLAT-8).
- `session.spill_bytes` and `session.spill_idle` are off by default; a session spills only when asked (PLAT-8).
- `session.current` tells what happens at the RAM limit, what was dropped, when the limit is due; contract 34 (PLAT-39).
- The bottom bar's RAM readout shows how full the limit is and what happens there (PLAT-39).
- A save shows in the bottom bar's Jobs with its progress and no Cancel; the separate readout is gone (PLAT-8).
- Timeline tooltips and `capture.items` tell an item from one description: the tooltip's title is the item's line (AI-20).
- A UART chunk's tooltip is titled by its text, a burst's by its peak and centroid (AI-20).
- `capture.items` gives a UART chunk's text, length and line errors as its fields (AI-20).
- File, Open and the Timeline page's Open button now ask for a project only; import moved to File, Import (FILE-3).
- Contract versions move once per release: sessions write `schema/unreleased.json`, `just release-files` numbers it (PLAT-41).

### Fixed

- A short sound's spectrogram spans its own levels again, not -120 to 0 dB (TL-237).
- A removed spectrogram that is not saved with the project lets its RAM go (TL-234).
- A second source's spectrogram no longer lands on the first's lane and hides it: eventfull's AX-27 (TL-243).
- A saved project lists its spectrograms again on open, their lanes keeping settings and Remove (TL-13).
- An idle session's timeline holds still: follow turns on while a recording runs or a sound file plays (TL-231).
- An empty session's overview strip draws no window box; the timeline's head names the session (TL-231).

## [0.24.0] - 2026-12-18

### Added

- Command `session.compare` shows several projects on one timeline in a `.compare.wwt` comparison, lanes per project (PLAT-32).
- Commands `session.align`, `compared` and `set_layout` line up a comparison and keep its layout; contract version 27 (PLAT-32).
- A marker or comment on one compared project's tracks lands in that project's session (PLAT-32).
- A similar project opens compared on one timeline under `projects.similar_opens = "compare"`, its tab tagged (PLAT-32).
- The timeline draws a comparison's lanes per project and keeps its layout in the comparison (PLAT-32).
- `session.open_file` opens a project or sound file by its extension; a Broadcast WAV starts at its own time (FILE-3).
- Setting `session.import_spill_bytes`: a larger file opened into a session in RAM asks to spill first (FILE-2).
- `session.open_file` takes `Spill`: a large sound asks first, spills the session first, or reads into RAM (FILE-2).
- A session without a disk refuses a sound file past `session.memory_max` before reading, naming both sizes (FILE-2).
- A large file opened asks on the bottom bar: Spill first, Keep in RAM or Don't open (FILE-2).
- An opened sound file's read shows among the bottom bar's jobs with its progress; Cancel there drops it (FILE-2).
- Open a sound file or project from the Timeline button, File, Open (Ctrl+O) or a drop (FILE-3).
- `layouts.open_widget` binds a widget to a track of the session; a layout keeps it (TL-20).
- Command `session.count_rate` counts an events track's events per window, optionally filtered on a field (TL-17).
- Commands `session.rates` and `drop_rate` list and drop the rate results, also of a reopened project (TL-17).
- Analyse ▸ Rate on any events lane; the rate lane's menu sets window and step and removes it (TL-17).
- A burst, a UART chunk and an I2C call list their fields as cells and numbers for tables, histograms (TL-18).
- Analyse ▸ Table opens an events lane's events as a table linked to the timeline: selection and hover (TL-18).
- A project tab moves to an OS window of its own with its pages and panels, and back (PLAT-8).
- A layout keeps which projects are in windows of their own and opens them there again (PLAT-9).
- Analyse ▸ Histogram opens a field's, duration's or gap's distribution, log-log optional; a drag highlights events (TL-19).
- Settings `agents.read_anywhere` (on) and `agents.write_anywhere` (off) say where agents open and save files (AI-9).
- The bottom bar shows a running save's progress; closing the window waits for the save to end (PLAT-8).
- A spilled untitled project is offered back on the bottom bar after a quit or crash: Open or Discard (PLAT-20).
- Setting `session.untitled_keep_days`: days an unopened untitled project is kept before removal, 14 by default (PLAT-20).

### Changed

- An empty Timeline page draws the real ruler and lane area, with its start buttons inside the lanes (FILE-3).
- A sound file opened reads as a job: `session.jobs` shows its progress, `cancel_job` drops its run (FILE-2).
- `OpenedFile` names the read's job, run and bytes in place of its tape; contract version 26 (FILE-2).
- The command contract is version 25: `session.tab`, `similar`, `SessionInfo.read_only`, a feed following its connection (PLAT-8).
- An agent opens projects, sound files and layouts anywhere the user can read, unless `agents.read_anywhere` is off (AI-9).
- Sessions open at once up to the setting `session.open_max`, default 16, under the contract's own bound (PLAT-8).
- The command contract is version 28: `session.untitled`, `discard_untitled` (PLAT-20).

### Fixed

- A sound file's track lists through `capture.tracks`, so an agent can find it (FILE-2).
- Without `agents.read_anywhere`, an agent's project referring to projects outside the projects folder is refused (AI-9).
- A save runs as a session job off the window's thread: the window and a recording go on (PLAT-8).
- A spill to the untitled folder no longer stalls the window while it copies the session's data (PLAT-30).
- A link to nothing inside an app folder no longer leads an agent's write out of it (AI-9).
- Opening a path that is itself the untitled scratch folder no longer gets a forced file extension (PLAT-20).
- A session closed after a save no longer goes on untitled on the saved project's clock (PLAT-35).
- A comparison's lanes keep the same order every time instead of flipping at random (PLAT-36).

## [0.23.0] - 2026-12-18

### Added

- `session.new`, `attach`, `list` and `current` act: up to 16 sessions, each call on its connection's session (PLAT-8).
- An agent starts on the session focused when it connected; `session.attach` moves it to another (PLAT-8).
- A device stream records in one session at a time; another session asking is refused, naming the first (PLAT-8).
- Command `session.find_bursts` finds the bursts of a series track as a job, an events lane of spans (TL-15).
- Commands `session.bursts`, `drop_bursts` and `bursts_presets` list, drop and preset the bursts results (TL-15).
- Setting `bursts.presets` names threshold presets for bursts, "Ice crackle" and "Clicks" by default (TL-15).
- Analyse ▸ Bursts on a series lane; the bursts lane's menu sets thresholds, applies presets and removes it (TL-15).
- A burst on the timeline reads as its peak in dBFS and centroid; its tooltip lists every feature (TL-15).
- `session.extract_tape` moves whole runs to a new tape as one entry that `session.undo` takes back (PLAT-8).
- Setting `session.new_tape_offer_bytes`: a larger opened file comes back offered a tape of its own (PLAT-8).
- `capture.record` with `RecordOnto::Own` records a heavy source onto a tape of its own from its start (PLAT-8).
- Settings `session.spill_bytes`, `spill_idle` and `memory_max`: when a session in RAM moves to disk (PLAT-8).
- A new session keeps its data in RAM, spilling to the untitled folder past a size or idle time (PLAT-8).
- `session.spill` moves the data to disk now; `session.current` tells its size and where it lies (PLAT-8).
- `session.suggest_path` names a free project file after the first opened file or role, and the date (PLAT-8).
- The bottom bar shows the session's size and place: RAM, untitled folder or saved; spilled, it offers Save as (PLAT-8).
- File menu Save, Save as new and Close session; closing with unsaved changes asks Save, Discard or Cancel (PLAT-8).
- Without a disk a recording stops at the RAM limit `session.memory_max`, said in the session's storage (PLAT-8).
- A project another process writes opens read-only, follows the file and refuses every change (PLAT-8).
- `session.tab` keeps an empty session open in its tab while the person looks at another (PLAT-8).
- `session.similar` lists open sessions with the same device and file tracks, Who tracks aside (PLAT-8).
- A change feed follows its connection to another session; `ChangeKind::Sessions` tells the list changed (PLAT-8).
- A tab per open session at the top of the window; the panels follow the focused tab (PLAT-8).
- Setting `projects.similar_opens`: a project like an open one opens in a tab, or compared later (PLAT-8).

### Changed

- `session.open` opens a project in a session of its own, or attaches to the session that has it (PLAT-8).
- `session.close` ends the caller's session; the only session starts an untitled project instead (PLAT-8).
- Changes of devices, roles, actors and grants reach the feed of every session (PLAT-8).
- Each session records on a clock of its own, anchored to UTC in the project (PLAT-19).
- Tapes and acts of an earlier session lie at their wall time, before the tapes recorded now (PLAT-19).
- A project saved by 0.22 or earlier is placed by its file's time, marked `TapeInfo.estimated` (PLAT-19).
- A tape is a named group of runs; recordings, acts and opened files join tape 1 by default (PLAT-8).
- `session.open_sound` puts a sound file on tape 1 unless `own_tape` asks for a tape of its own (FILE-2).
- Projects of the old tape line open, each old tape as a tape of one run (PLAT-8).
- A save keeps a recording going into the project; a save as of a new session writes a folder (PLAT-8).
- An untitled project lies in the untitled folder only once it spills or its session ends with data (PLAT-8).
- A disabled Save names what enables it: the desktop app and a free name in the projects folder (PLAT-8).

- The command contract is version 18: `CaptureError::Taken` names the session that records a stream (PLAT-8).
- The command contract is version 19: the bursts commands and `SessionError::NotSeries` (TL-15).
- The command contract is version 20: `TapeInfo.estimated` flags a tape placed by its file's time (PLAT-19).
- The command contract is version 21: a track names its run, a tape lists its runs (PLAT-8).
- The command contract is version 22: `session.spill`, `suggest_path`, `SessionInfo.storage`, `ChangeKind::Storage` (PLAT-8).

## [0.22.0] - 2026-12-17

### Added

- `session.threads`, `reply`, `resolve`, `edit_comment`, `add_targets` and `remove_target` work comment threads (TL-11).
- A target names a run of items or a stretch of a track (TL-11).
- The timeline shows the commentary lane under the ruler; C posts a thread as the person (TL-11).
- Command `session.spectrogram` computes a sound track's spectrogram as a job; it shows as it grows (TL-10).
- Commands `session.jobs`, `job` and `cancel_job` list and stop the session's background jobs (TL-10).
- A sound lane's menu offers Analyse ▸ Spectrogram; the spectrogram lane's own menu holds its settings (TL-10).

### Changed

- The command contract is version 17, the shared types version 3; `session.comment` takes a list of targets (TL-11).
- `session.user_items` lists each item's targets and a comment's thread state (TL-11).
- Comments saved before open as threads unchanged; the command API has no outside users, so it changed freely (TL-11).
- Sources and Agents are tools at the rail's foot, opened in the left panel, pressed while open (PLAT-21).
- The Agents tool shows the Agents panel itself, not a button that opens it in the centre (PLAT-21).
- Stored items are wire `w1.3`: they take eventfull core `w4.10`, which adds the Burst item (TL-10).
- The command contract is version 16: `session.spectrogram`, `spectrograms`, `drop_spectrogram` and the `Jobs` change (TL-10).

## [0.21.0] - 2026-12-17

### Added

- Command `session.open_sound` opens a WAV or FLAC file as a tape, its samples on a series track (FILE-2).
- Projects store tapes of opened files; the stored items are version 6, wire `w1.2` (FILE-2).
- An opened sound file draws as a waveform lane; Space plays it through the sound device (FILE-2).

### Changed

- The command contract is version 15: `session.open_sound`, and `SessionError::NotSound` (FILE-2).

### Fixed

- Open API connects the device itself; it no longer shows "No device connected" until Reconnect was clicked (DEV-17).

## [0.20.0] - 2026-12-15

### Added

- Recordings take batched streams entry by entry, each timed entry at its own device time (TL-9).
- The device list finds devices on USB, the LAN and in-app without a hub, and names its sources (DEV-8).
- A connected device moves between direct and the hub from its card; a refusal names the other programs (DEV-9).
- Commands `hub.sources` and `hub.move_to`; the command contract is version 14 (DEV-9).

### Changed

- `follow` and the Device API view's watch give a batched stream's entries one by one with their times (TL-9).
- API v13: `RecordBlock` no longer has `Batched`; batched streams are recordable (TL-9).
- API JSON writes an item's `nth` and a revision's `seq` as counts with their unit; plain numbers still read (TL-9).
- Devices are named from the short name their API declares: `pw0` for a Portwright (DEV-10).

## [0.19.0] - 2026-12-15

### Changed

- The four pages are icons on the left panel's rail above Sources and Agents; the Pages tab is gone (PLAT-2).
- The Devices page always shows the device list; its empty state and "Open the device list" are gone (PLAT-2).
- The Session page is the Timeline page: it always shows the timeline, which offers the ways to start (PLAT-2).
- The device list follows the hub live: devices plugged in or out and a lost hub show at once (DEV-12).

### Fixed

- The Device API view waits for its device and opens it once connected, keeping its open places (DEV-14).
- The Device API view's rows wrap, so Unroll after many calls no longer leaves it blank (DEV-15).

## [0.18.0] - 2026-12-14

### Added

- Recordings take counted and reliable streams, each item at its device time, a loss as a gap (TL-3).
- Received UART chunks are spans on the rx track, labelled by text; an estimated end is marked (UART-2).

## [0.17.0] - 2026-12-14

### Added

- The Sources tab lists each device's sources; Record and Stop record the sources ticked there (TL-5).
- MCP `follow` takes a stream's items and resumes counted or reliable ones from a cursor (AI-11).
- MCP `send` writes items into a sink through the gate, each item under the policy (AI-11).
- Library commands save, read and list I2C transaction lists per bus; command API version 11 (I2C-1).
- The I2C commander sends read, write and write-read transactions to a bus and saves them (I2C-1).
- Each I2C transaction the app sends shows as a span on its bus's I2C track, coloured by outcome (I2C-2).
- A UART terminal shows what a port receives in colour, sends text, hex or a break, sets the line (UART-1).

### Fixed

- A second send into a sink no longer takes the act start of the first send's items (AI-4).

## [0.16.0] - 2026-12-14

### Added

- `layouts.widgets` lists the widgets of the current layout; the API's contract is version 9 (PLAT-9).
- The app opens a tab for each widget a command adds to the current layout (PLAT-9).
- The generic device view: call any method, read and write any property, watch any stream (DEV-5).
- Open API on a device's card opens its generic view in a tab (DEV-5).
- The generic view opens a trait's dedicated view, one place or every place at once (DEV-5).
- `session.sources` lists every stream of the devices under a role, with why one cannot be recorded (TL-1).
- `capture.record` records streams of devices onto a tape, those named or every one that can be recorded (TL-1).
- A recorded item its device stamped stands at the device's own time (TL-1, DEV-6).
- `capture` lists tracks, pages and filters their items, sums up, measures and follows them while they record (TL-1).
- `session.changes` tells when the sources change: a device under a role comes, goes or changes its API (AI-10).
- The timeline draws a lane for each recorded stream, and says how tracks get there while there is none (TL-1).

### Changed

- The command API's contract is version 10: sources say why they cannot be recorded, items have a place (TL-1).
- The Session page starts with the timeline open (TL-1).

## [0.15.0] - 2026-12-14

### Added

- `session.comment`, `edit_items` and `delete_items` put, change and delete comments and markers of the project (PLAT-8).
- `session.undo` and `redo` take back and restore the caller's own edits; `session.revert` takes back anyone's (PLAT-8).
- `session.user_items` lists the comments and markers with their author, place and text (PLAT-8).
- `view.mark` puts a named marker on a time, a range, a track or an item (AI-5).
- `view.follow` lets an agent move the shared view; only a person may call it (AI-5).

### Changed

- The marker kinds of `view.mark` are note, bookmark, issue and flag; question is gone (AI-5).
- Discarding a saved project takes back the comments and markers made since its last save (PLAT-8).
- An untitled project with comments or markers stays on disk after a quit, to be recovered (PLAT-8).
- `just install` puts the launcher entry and icon with the binary; `just launcher` is gone (PLAT-1).
- Device and Agents panels show placeholder rows while reading, and an empty state for no device (DEV-1, AI-13).
- Keep role is ve_theme's check box; a layered setting's on/off is ve_theme's switch (DEV-1, PLAT-18).
- The Devices and Agents panels' buttons are ve_theme's action buttons; a disabled one is hatched (DEV-1, AI-13).
- A role's Remove asks in place with ve_theme's confirm button: Escape cancels, the focus lands on Cancel (DEV-11).
- A device's role and label fields are ve_theme's text fields, a draft kept while the list refreshes (DEV-1).
- Settings rows are vhrd_egui's ve_settings: ve_theme text fields, found by their variable name too (PLAT-18).

### Fixed

- Hovering an actor in the Agents panel outlines its places once, in the accent colour, not twice (AI-3).

## [0.14.0] - 2026-12-14

### Added

- `session.save_as`, `save` and `open` keep a session's tapes in a project file and open it again (PLAT-8).
- `session.close` and `discard_and_close` start a new untitled project; unsaved changes hold a close (PLAT-8).
- An agent opens and saves projects only inside the data folder's `projects` folder (AI-9).

### Changed

- A session writes to an untitled project file in the data folder from its start (PLAT-8).

### Fixed

- Turning agents off waits until the socket is closed (AI-12).

## [0.13.0] - 2026-12-13

### Added

- A saved layout keeps the roles a person named or pinned; loading it takes them back (PLAT-9).
- The app keeps its saved layouts in its data folder, so its commands can save and load them (PLAT-9).

### Changed

- The API's contract is version 6: layouts can be saved and loaded (PLAT-9).
- The Agents panel shows calls, grants and agents as they change, and no longer reads twice a second (AI-13).

## [0.12.0] - 2026-12-13

### Added

- A Remove button, with confirm, takes a role without a device out of the session (DEV-11).
- Settings load from system, user and project `scopewright.toml`, `SCOPEWRIGHT_*` variables and `--set KEY=VALUE` (PLAT-18).
- `scopewright config show --origin` names where each value came from; `config schema` prints the JSON Schema (PLAT-18).
- `scopewright check` refuses unknown keys, bad values and unreadable settings files (PLAT-18).
- Settings > Agents shows each setting with its origin and saves a change into the user file (PLAT-18).
- `session.changes` streams what changed in every area of the session, and resumes from a cursor (AI-10).

### Changed

- A bad value in a settings file is left out at the start and named in the bottom bar (PLAT-18).

## [0.11.0] - 2026-12-13

### Added

- `scopewright mcp` connects an agent such as Claude Code to the running app (AI-12).
- Each window takes agents on a local socket that only its own user can open (AI-12).
- `--help`, and completion in bash, zsh and fish (AI-12).

### Changed

- The MCP `list` gives up to 1000 commands a page and `batch` runs up to 256 calls, both adjustable (AI-2).

## [0.10.0] - 2026-12-13

### Added

- The Devices page lists the devices of the running WireWeaver hub, with role, label, firmware, state and route (DEV-1).
- The Devices panel connects, disconnects, identifies, names and labels a device (DEV-1).
- A device gets a role as it arrives: its pinned one, else its product's name with a number: `portwright0` (DEV-1).
- `hub.devices` tells each device's firmware, its route, direct or through the hub, and the program that holds it (DEV-1).

### Changed

- Commands accept durations as clock text such as `0:01:30`; the API's contract is version 4 (AI-1).
- Selection, focus and the main button are red, vhrd_egui's new brand accent, instead of teal (PLAT-1).

### Fixed

- A role bound to another device no longer reaches the one it had before (DEV-1).

## [0.9.0] - 2026-12-13

### Added

- The app keeps its own log in `logs/scopewright` under its data folder, with a span per frame (PLAT-15).
- The log times the gate's rulings, held calls, device calls, MCP calls and tape writes, never their arguments (PLAT-15).

### Changed

- The timeline's bottom bar holds eventfull's selection tools (TL-1).
- Stored acts move to wire line w1.1 (AI-8).

## [0.8.0] - 2026-12-11

### Changed

- Tapes store acts of the Who track as their own type on stable wire line w1.0 (AI-8).

## [0.7.0] - 2026-12-09

### Added

- Layout files: save, load, rename, delete, export and import layouts; an agent's files stay in the layouts folder (PLAT-9, AI-9).
- The `hub` commands: devices the WireWeaver hub finds, bound to roles, pinned, labelled, connected and blinked (DEV-1, AI-7).
- The `session` and `capture` commands: list, rename and remove tapes, the recording state, jobs (PLAT-8, AI-7).
- The `view` commands: agents read the shared view, point, and follow the presence of actors (AI-5, AI-7).

## [0.6.0] - 2026-12-09

### Added

- The window holds a session: the command API behind its gate, with the logged-in person as its first actor (PLAT-8).
- Acts are spans in the session's eventfull store, one Who track per actor, the actor named there (AI-8).
- A Timeline widget draws the session's tracks; each act shows as a span on its actor's Who lane (TL-1, AI-8).
- The Agents panel: answer waiting calls, grant for the session, stop agents, revoke grants, edit the policy (AI-3).
- A call waiting for an answer counts and blinks on the Agents tab and shows in the bottom bar (AI-3).

### Fixed

- A policy can no longer lock the person out of answering, granting, editing it, or anyone out of stopping (AI-3).

## [0.5.0] - 2026-12-09

### Added

- MCP face: agents list, describe, query, execute and batch commands by path, each call through the gate (AI-2).

## [0.4.0] - 2026-12-09

### Added

- Policies by effect, grants, approvals held up to five minutes and a stop switch for agents (AI-3).
- Every command call passes a gate; an agent's asked call waits for a person and runs as the approver (AI-3).
- Devices mount by role as `devices.<role>` in the command API (AI-1).
- Acts on hardware land on the Who track with actor, approver and outcome, on a bench tape outside recordings (AI-4).

## [0.3.0] - 2026-12-09

### Added

- Command API: seven areas of typed commands with effects, and the JSON Schema of every command (AI-1).

## [0.2.0] - 2026-12-09

### Added

- App window with a top bar, build info, saved settings, a startup crash guard and `--version` (PLAT-1).
- Scopewright logo: a rising edge with trigger arrows as window and launcher icon, and a README header (PLAT-7).
- App shell with four pages, Pages and Sources tabs on the left and the Inspector on the right (PLAT-2).
- Empty pages say what will appear; the session offers connect, open and demo, disabled with reasons (PLAT-2).
