<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/scopewright-wordmark-dark.svg">
    <img alt="Scopewright" src=".github/scopewright-wordmark.svg" height="64">
  </picture>
</h1>

[![CI](https://github.com/romixlab/scopewright/actions/workflows/ci.yml/badge.svg)](https://github.com/romixlab/scopewright/actions/workflows/ci.yml)

[![spirit level](.github/spl-badge.svg)](https://spl.vhrd.tech/tiers/big/)

Scopewright is a protocol analyzer and test bench for embedded and networked systems. It records what happens on
the wires of a system and shows everything on one timeline. It decodes the traffic into readable events and lets
you send commands back.

## What it is for

Debugging a system often means watching several things at once: a serial bus, a power rail, a log, a network
link. Each usually has its own tool and its own clock. Scopewright puts them on one time axis. You can then
see that a current spike came just after a certain I2C write, or which packet preceded a reset.

It is built for these kinds of work:

- **Debugging and bring-up:** watch buses, pins and power while the firmware runs, and poke the device by hand.
- **Reverse engineering:** capture unknown traffic, try decodings, and name what you find.
- **Observation and history:** record for hours, then search and compare what happened.
- **Control:** send transactions, switch power, set pins, from the same window that shows the result.

## What it records

Scopewright treats every source the same way: as tracks of timed events or samples.

- **Serial buses:** I2C, UART, SPI, CAN.
- **Signals:** GPIO edges, analog channels, voltage, current and power.
- **USB Power Delivery:** offers, contracts and messages.
- **Network packets:** captures from files or live links.
- **Logs:** device logs and text streams.
- **Imported captures:** files from other tools, placed on the same timeline.

Decoders turn raw tracks into higher-level ones: bytes into frames, transactions into named register accesses,
packets into flows. A decoder is a small crate, so adding a chip or a protocol does not touch the rest.

## Devices

Scopewright talks to hardware through [WireWeaver](https://github.com/vhrdtech/wire_weaver), a wire format and
device interface for small microcontrollers. A WireWeaver device describes its own interface, so Scopewright can
show any such device without knowing it in advance. For the interfaces it knows, it adds dedicated panels.

The first supported device is [Portwright](https://github.com/vhrdtech/portwright), a USB Type-C dongle. It
has a hub, UART, I2C, GPIO, an analog-to-digital converter, a power switch and a power meter. Other adapters and
importers follow.

## Status

The project is at its start. The window opens, and nothing in the lists above works yet.
[FEATURES.md](FEATURES.md) lists what works and what is planned, and [CHANGELOG.md](CHANGELOG.md) records each
change.

## Run

```sh
cargo run
just install     # scopewright on PATH
just launcher    # desktop launcher entry and icon
```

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

## Development

[AGENTS.md](AGENTS.md) holds the rules for contributors and agents. `just lint` runs
[spirit_level](https://github.com/romixlab/spirit_level), and `just test` runs the unit tests and the headless
UI tests.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- the MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
