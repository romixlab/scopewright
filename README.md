<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/trigger/wordmark-dark.svg">
    <img alt="Scopewright" src="assets/logo/trigger/wordmark.svg" height="64">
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

## What works

Scopewright treats every source the same way: as tracks of timed events or samples on one timeline. You can do this
with it today:

- **Record devices:** UART traffic, calls to an I2C bus, frames of a CAN bus, edges of pins, analog channels, and any
  other stream that a device offers.
- **Record sound:** the inputs of a sound card, with a level that says whether a recording will be too loud or too quiet.
- **Use serial ports:** a terminal opens any serial port of the computer, and the port records like any other source.
- **Control devices:** switch and meter power, act as a USB Power Delivery source, set pins, edit registers, send CAN
  frames, and call every command that a device describes.
- **Open files:** sound files, network captures (`.pcap` and `.pcapng`), logs of CAN buses, and tables in text files.
- **Decode:** CAN frames into signals by a DBC file, which describes the messages of a bus, and network packets layer
  by layer up to the connections between two hosts.
- **Analyse:** event rates, filters, heat maps, spectrograms, spectra, histograms, and XY views, each linked to the
  timeline.
- **Compare and annotate:** lay several projects on one timeline, place markers, and write comments on what you see.
- **Keep results:** tables with units, plots, and files belong to the project, beside its recordings.
- **Automate:** write scripts in the app, read projects in Python, and export, chart, and check from the command line.
- **Work with an AI agent:** Claude Code, Codex, or Gemini runs in a tile or connects over the Model Context Protocol
  (MCP). It uses the same commands as you do, and what acts on hardware can wait for your approval.
- **Export:** recordings, tables, pictures, and videos in formats that other programs open.

Some of these have parts that are still missing. The [feature list](FEATURES.md) links to a page for each feature, which
says what is done and what is left.

## Devices

Scopewright talks to hardware through [WireWeaver](https://github.com/vhrdtech/wire_weaver), a wire format and
device interface for small microcontrollers. A WireWeaver device describes its own interface, so Scopewright can
show any such device without knowing it in advance. For the interfaces it knows, it adds dedicated panels.

The first supported device is [Portwright](https://github.com/vhrdtech/portwright), a USB Type-C dongle. It
has a hub, UART, I2C, GPIO, an analog-to-digital converter, a power switch and a power meter. You can try every panel of
it without hardware: choose "Try the demo" on the empty timeline, which connects a simulated Portwright.

A serial port and a sound card need no WireWeaver: Scopewright lists those of the computer as devices.

## Status

Scopewright is in daily development and has no version 1.0 yet. It runs on Linux and Windows, and a smaller version runs
in a browser. These things do not work yet:

- Recording an SPI bus.
- Capturing packets from a live network link.
- Holding a session without a window, for example on a test server.

[FEATURES.md](FEATURES.md) lists what works and what is planned, and [CHANGELOG.md](CHANGELOG.md) records each
change.

## Run

```sh
cargo run
just install     # Linux: a new kept release in ~/.local/lib/scopewright, on PATH with its menu entry and icon
```

[BUILDING.md](BUILDING.md) describes the build on Windows and the tools it needs.
[docs/web.md](docs/web.md) describes the version that runs in a browser, and how to put it on a website or a device.
[docs/video.md](docs/video.md) describes how to make a video of a tile, of the window or of recorded data, and where it plays.
[docs/scripts-on-the-timeline.md](docs/scripts-on-the-timeline.md) describes how the timeline starts scripts, and what they are for.

[skills/scopewright](skills/scopewright/SKILL.md) is a skill for AI agents: it says which command, script or package does which
work, and how to ask the installed app what it can do.

## Architecture

[ARCHITECTURE.md](ARCHITECTURE.md) explains how data flows from a device to the screen, which layer may
depend on which, and what each crate holds.

## Development

[AGENTS.md](AGENTS.md) holds the rules for contributors and agents. `just lint` runs
[spirit_level](https://github.com/romixlab/spirit_level), and `just test` runs the unit tests and the headless
UI tests.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- the MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Claude, Codex and Gemini are products of their owners; Scopewright is not made or endorsed by them.
