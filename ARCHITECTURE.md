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
| `domain` | devices, capture, the decoder host, one crate per bus or device; no user interface | the layers above, `domain` |
| `decoders` | one small crate per chip or protocol | `contracts`, `foundation`, `decoders` |
| `ui` | egui panels over the domain crates | all but `decoders`, `product`, `tests` |
| `product` | the app and the decoder worker | all but `tests` |
| `tests` | a fake device and the headless UI harness, for tests only | all but `product` |

A feature comes in pairs: a model crate without a user interface, then a `_ui` crate with its panels. The I2C
commander, for example, is `sw_i2c` (transactions, saved command lists) and `sw_i2c_ui` (the window that sends
them). A command-line tool, the worker and the tests use the model crate and never pull in egui.

## Where decoders run

A decoder sees only the contracts and the register maps. It never sees the domain crates or egui. The same decoder
crate therefore runs inside the app, or in `sw_worker`, a separate process. A worker keeps a malformed packet from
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
| [`sw_actions`](crates/contracts/sw_actions) | contracts | What one feature asks of another (show this item, open this device, send these bytes), so features never depend on each other |
| [`sw_decode_api`](crates/contracts/sw_decode_api) | contracts | The decoder contract: the tracks a decoder reads and writes, its parameters, and the messages between a decoder host and a worker |
| [`sw_items`](crates/contracts/sw_items) | contracts | Item types on tracks that no ww_stdlib crate owns: power readings, USB Power Delivery messages, register accesses, decoded fields |
| [`sw_paths`](crates/foundation/sw_paths) | foundation | Config, data and cache folders per release channel |
| [`sw_regmap`](crates/foundation/sw_regmap) | foundation | Register maps of chips as data: registers, bit fields, enumerations and scaling, read by decoders and by the register editor |
| [`sw_settings`](crates/foundation/sw_settings) | foundation | Typed app settings, saved and loaded so that old files keep loading |
| [`sw_adc`](crates/domain/sw_adc) | domain | Analog-to-digital converter channels as series tracks |
| [`sw_can`](crates/domain/sw_can) | domain | CAN buses: frames on a track, send, periodic messages |
| [`sw_capture`](crates/domain/sw_capture) | domain | A capture: the eventfull run, its tracks, and the writers that turn device streams and observed properties into items |
| [`sw_clock`](crates/domain/sw_clock) | domain | Device time mapped onto the host clock, so tracks of several devices align |
| [`sw_decode`](crates/domain/sw_decode) | domain | The decoder host: the registry of decoders, attaching one to tracks, running it in the app or in a worker |
| [`sw_devices`](crates/domain/sw_devices) | domain | Devices found through the WireWeaver hub: the list, labels, identity, firmware and board info, connection state |
| [`sw_dfu`](crates/domain/sw_dfu) | domain | Firmware update over a device's own update interface, with the image checked before anything is written |
| [`sw_gpio`](crates/domain/sw_gpio) | domain | GPIO banks: mode, level, pull and speed per pin, edges on a track |
| [`sw_i2c`](crates/domain/sw_i2c) | domain | I2C buses: read, write and write-read transactions, saved command lists, transactions on a track |
| [`sw_import_csv`](crates/domain/sw_import_csv) | domain | Captures from CSV files: column mapping with a preview, rows written as items |
| [`sw_log`](crates/domain/sw_log) | domain | Device logs as a text track, defmt frames decoded with the firmware's table |
| [`sw_net`](crates/domain/sw_net) | domain | Network traffic over dissected layers: flows by their 5-tuple, reassembly, display filters |
| [`sw_pcap`](crates/domain/sw_pcap) | domain | pcap and pcapng files read into a track of frames |
| [`sw_portwright`](crates/domain/sw_portwright) | domain | Portwright's own functions: power switches and power cycle, the meter, plug, SBU and hub state, button and switch events, USB Power Delivery offers |
| [`sw_tree`](crates/domain/sw_tree) | domain | A device's interface tree from introspection: call any method, read and write any property, watch any stream |
| [`sw_uart`](crates/domain/sw_uart) | domain | UART ports: line settings, send, received bytes as chunks on a track |
| [`sw_decode_bq769x2`](crates/decoders/sw_decode_bq769x2) | decoders | Texas Instruments BQ769x2 battery monitors: direct commands and subcommands decoded from I2C transactions |
| [`sw_decode_dbc`](crates/decoders/sw_decode_dbc) | decoders | CAN signals decoded from frames with a DBC file |
| [`sw_decode_usb_pd`](crates/decoders/sw_decode_usb_pd) | decoders | USB Power Delivery: messages and their data objects decoded from raw frames |
| [`sw_can_ui`](crates/ui/sw_can_ui) | ui | CAN panels: the frame table, send and periodic messages |
| [`sw_decode_ui`](crates/ui/sw_decode_ui) | ui | Decoders attached to tracks, their parameters, and decoded items as tables |
| [`sw_devices_ui`](crates/ui/sw_devices_ui) | ui | The device list with identify, the info panel, the settings editor and firmware update |
| [`sw_gpio_ui`](crates/ui/sw_gpio_ui) | ui | The GPIO pin table: mode, level, pull and speed per pin, read and set |
| [`sw_i2c_ui`](crates/ui/sw_i2c_ui) | ui | The I2C commander: transactions to send, saved per device, with the register editor |
| [`sw_import_ui`](crates/ui/sw_import_ui) | ui | The import windows: file choice, column mapping, preview |
| [`sw_log_ui`](crates/ui/sw_log_ui) | ui | The device log view: lines with level and source, filters, jump to the timeline |
| [`sw_net_ui`](crates/ui/sw_net_ui) | ui | Network panels: the packet list, the detail tree, flows |
| [`sw_portwright_ui`](crates/ui/sw_portwright_ui) | ui | Portwright's panels: power switches, the meter, plug state, USB Power Delivery offers |
| [`sw_regmap_ui`](crates/ui/sw_regmap_ui) | ui | The register and bit-field editor over a register map |
| [`sw_timeline_ui`](crates/ui/sw_timeline_ui) | ui | The timeline panel: tracks of every source on one time axis, on eventfull's widgets |
| [`sw_tree_ui`](crates/ui/sw_tree_ui) | ui | The generic device view: the interface tree with calls, property editors and stream watchers |
| [`sw_uart_ui`](crates/ui/sw_uart_ui) | ui | The UART terminal: received text with escape codes, send, line settings |
| [`scopewright`](crates/product/scopewright) | product | The Scopewright app: a protocol analyzer and test bench that shows buses, signals, power and packets on one timeline |
| [`sw_worker`](crates/product/sw_worker) | product | The decoder worker: a process that runs decoders outside the app, so a bad packet ends one worker and not the session |
| [`sw_fake_device`](crates/tests/sw_fake_device) | tests | A fake device in memory that serves the Portwright interface with a fixed clock, for tests without hardware |
| [`sw_ui_testkit`](crates/tests/sw_ui_testkit) | tests | The headless UI harness: a window with the app's theme, fixed build info, image snapshots |
<!-- /spirit-level:crates -->
