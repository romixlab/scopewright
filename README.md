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
just install     # Linux: a new kept release in ~/.local/lib/scopewright, on PATH with its menu entry and icon
```

[BUILDING.md](BUILDING.md) describes the build on Windows and the tools it needs.
[docs/web.md](docs/web.md) describes the version that runs in a browser, and how to put it on a website or a device.
[docs/video.md](docs/video.md) describes how to make a video of a tile, of the window or of recorded data, and where it plays.
[docs/scripts-on-the-timeline.md](docs/scripts-on-the-timeline.md) describes how the timeline starts scripts, and what they are for.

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
