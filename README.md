<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/trigger/wordmark-dark.svg">
    <img alt="Scopewright" src="assets/logo/trigger/wordmark.svg" height="64">
  </picture>
</h1>

[![CI](https://github.com/romixlab/scopewright/actions/workflows/ci.yml/badge.svg)](https://github.com/romixlab/scopewright/actions/workflows/ci.yml)
[![spirit level](.github/spl-badge.svg)](https://spl.vhrd.tech/tiers/big/)

Scopewright is a protocol analyzer and test bench for embedded and networked systems, a desktop program for Linux and Windows.
It puts signals, bus traffic, packets, and sound on one timeline, decodes them, and sends commands back to the hardware.

<img alt="The demo project in Scopewright: logic signals, CAN frames, and PWM outputs as lanes on one timeline, and an XY view of two signals beside them" src="crates/product/scopewright/tests/snapshots/readme_demo.png">

**Linux** (x86_64 and ARM64), into your home folder and without root rights:

```sh
curl -sSfL https://github.com/romixlab/scopewright/releases/latest/download/install.sh | sh
```

**Windows 11** (x86_64): download `Scopewright-VERSION-setup.exe` from the
[latest release](https://github.com/romixlab/scopewright/releases/latest) and run it. It needs no administrator.

Then start Scopewright and choose **Try the demo** on the empty timeline. The demo needs no hardware: it opens the project in
the picture and connects a simulated device.

Scopewright is young. It has no version 1.0, it changes daily, and some parts are unfinished. This page keeps the finished parts
apart from [the unfinished ones](#what-is-unfinished).

## Why one timeline

Debugging a system often means watching several things at once, such as a serial port, a supply voltage, and a network link.
Each usually has its own tool and its own clock. On one time axis you can see that a current spike came just after a
certain I2C write, or which packet came before a reset.

Every source becomes a track, which is a row of timed events or samples. The same views, filters, comments, and exports
then work on all of them. A project keeps its recordings in one file, `NAME.wwt`, and a folder beside it.

## What works without special hardware

A PC is enough for everything in this section.

### Recording

- **Sound cards:** record any input. [A level meter](features/rec/REC-3-level-verdict.md) says whether the signal is too loud or too quiet.
- **Serial ports:** open any port of the PC in [a terminal](features/uart/UART-5-terminal-tile.md), and record what it
  receives.

If a device is unplugged while it records, [the recording goes on](features/rec/REC-19-resume-after-unplug.md) when it returns,
and the missing time is marked.

### Opening files

| Kind | Formats |
|---|---|
| [Sound](features/file/FILE-2-sound-files.md) | WAV, FLAC, Ogg Vorbis, Opus, and, [more recently](features/file/FILE-22-more-sound-formats.md), MP3, M4A, AIFF, CAF, and others |
| [Network and USB captures](features/net/NET-2-capture-files.md) | pcap and pcapng, also with [USB packets](features/net/NET-9-usb-packets.md) from Linux or Windows |
| [Logs of a CAN bus](features/can/CAN-8-can-log-import.md) (Controller Area Network) | candump, Vector ASC, and pcapng |
| [Waveforms](features/file/FILE-38-waveform-files.md) of a simulator or a logic analyzer | Value change dump (VCD), in testing |
| [Robotics recordings](features/file/FILE-28-mcap-files.md) | MCAP, as Foxglove and ROS 2 write it, in testing |

### Looking and measuring

- **Charts beside the timeline:** [a spectrum](features/tl/TL-291-spectrum-view.md), [a histogram](features/tl/TL-19-histogram.md),
  [an XY view](features/tl/TL-262-xy-view.md), and [a table of events](features/tl/TL-18-event-table.md). A selection in one shows in
  the others.
- **Lanes made from other lanes:** spectrograms, event rates, filters, and heat maps. They follow a recording while it runs.
- **Comparison:** lay [several projects](features/plat/PLAT-32-comparison-of-projects.md) on one timeline.
- **Notes:** place markers, and write [comments](features/tl/TL-11-comment-threads.md) that others can answer.

### Taking results out

[Exports](features/file/FILE-15-exports.md) write CSV, Excel, JSON, NumPy, WAV, FLAC, VCD, and CAN logs, among others. The app can also
[film](docs/video.md) a tile, a lane, or the window as an MP4 file.

[A Python package](features/scr/SCR-11-python-reads-projects.md) reads projects without the app, as NumPy arrays and tables.
It is built from this repository and is not on PyPI.

### Working with an AI agent

An agent, such as Claude Code, can use the running app over the [Model Context Protocol](features/ai/AI-2-mcp.md) (MCP). It calls the
same commands as the buttons of the app. This line connects Claude Code:

```sh
claude mcp add scopewright -- scopewright mcp
```

[Rules](features/ai/AI-3-policies-by-effect.md) decide which commands an agent may run, which ones wait for your approval, and which
ones are refused.

## What works with a Portwright

[Portwright](https://github.com/vhrdtech/portwright) is a USB Type-C dongle for the workbench, with UART, I2C, GPIO, an
analog-to-digital converter, a power switch, and a power meter. The simulated device of the demo is a Portwright, so you can
try its panels before you have one.

- **I2C:** [turn a bus on and scan it](features/i2c/I2C-4-bus-tile.md), send transactions, and edit
  [registers by name](features/i2c/I2C-3-register-editor-in-the.md). Each transaction is on the timeline.
- **UART:** use [the terminal](features/uart/UART-1-terminal.md), with the received bytes on the timeline.
- **Every command of the device:** [one view](features/dev/DEV-5-generic-device-view.md) lists them all, with their documentation. It
  asks before a dangerous one.
- **Several devices:** their [clocks are aligned](features/dev/DEV-6-device-clock.md), so their tracks fit together. A
  [farm view](features/dev/DEV-35-farm.md) shows many dongles and switches their power.

The panels for power, USB Power Delivery, GPIO, and analog channels work in part, as the next section says.

Portwright speaks [WireWeaver](https://github.com/vhrdtech/wire_weaver), an interface for small microcontrollers. A WireWeaver
device describes its own commands and streams, so Scopewright can also show one that it has never seen.

## What is unfinished

You can use the parts below today, but each has gaps. The linked page says what is done and what is left.

| Part | What to know |
|---|---|
| [CSV tables](features/data/DATA-6-import-tables.md) | The import shows its guesses, and you can correct them. A table cannot become a track yet. |
| [Live network and USB capture](features/net/NET-8-live-capture.md) | Linux only. An administrator installs [a small helper](crates/product/sw_capture_helper/README.md) by hand. |
| [Network decoding](features/net/NET-1-network-packets.md) | From Ethernet up to TCP and UDP. DNS, HTTP, and TLS are not decoded. |
| [CAN signals](features/can/CAN-6-dbc-signals.md) | A DBC file, which describes the messages of a bus, turns frames into named values. |
| [Cameras](features/cam/CAM-4-record-a-camera.md) | Linux only, and only cameras that send JPEG or H.264 pictures. |
| [Protocol charts](features/tl/TL-375-charts-of-tracks.md) | Message ladders, bus load, and eye diagrams, among others. |
| [Scripts](features/scr/SCR-1-scripting-and-a-cli.md) | Scripts in the Rhai language use the same commands as the app. |
| [Agents inside the app](features/ai/AI-25-agent-tile.md) | Claude, Codex, or Gemini runs in a terminal beside the timeline. |
| [Power switches](features/pwr/PWR-1-power-switches.md), [power meter](features/pwr/PWR-2-power-meter.md), [USB Power Delivery](features/pwr/PWR-4-usb-pd.md), [GPIO](features/gpio/GPIO-1-pin-table.md), and [analog channels](features/adc/ADC-1-channels-as-tracks.md) | Panels and tracks for a Portwright. |
| [Logic analyzers](features/la/LA-1-capture.md) | Needs a WireWeaver device that has one. |

The [feature list](FEATURES.md) has the state of every feature, planned ones included.

## Where it runs

| System | State |
|---|---|
| Linux, x86_64 and ARM64 | [Packages](features/plat/PLAT-51-linux-install.md) for every release. Each x86_64 package is first installed and started on Ubuntu 24.04 and on Arch Linux. |
| Windows 11, x86_64 | [The app](features/plat/PLAT-43-windows-build.md) works. [The installer](features/plat/PLAT-52-windows-installer-and-scopewright.md) is younger: automatic tests cover it, and a check by hand is open. |
| Browser | [A smaller version](features/plat/PLAT-6-web-build.md), unfinished and not on a public website yet. It has no sound cards, USB devices, scripts, or agents. [docs/web.md](docs/web.md) explains how to build and serve it. |
| macOS | No package. |

## Installing, updating, and removing

The Linux script downloads the package of its release, compares it with its checksum, and adds a menu entry. If a shared library is
missing, the script names it and stops.

[Updates](features/plat/PLAT-48-updates-in-the-app.md) happen inside the app. It looks for a newer release at its start and once a day, downloads it, and
offers a restart. The version number in the top bar opens a menu that checks at once or goes back to an earlier release. The
setting `updates.mode` can limit this to a notice (`notify`) or switch it off (`off`).

The setting `updates.channel` selects the releases you get:

| Channel | What you get |
|---|---|
| `stable` | Finished releases. This is the default. |
| `beta` | The next release, before its full tests are complete. |
| `nightly` | [The newest work](features/plat/PLAT-84-nightly-channel.md), which may break. This channel is itself new. |

You can change the channel at any time, also back to an older version. All versions are on the
[releases page](https://github.com/romixlab/scopewright/releases), and [CHANGELOG.md](CHANGELOG.md) says what changed.

To remove the app on Linux, run `scopewright self uninstall`. On Windows, use the list of installed apps in the system settings.
Your projects stay in the folder `Scopewright` of your home folder.

To build the app from source, follow [BUILDING.md](BUILDING.md).

## Getting help and reporting a bug

Ask a question or report a bug as [an issue on GitHub](https://github.com/romixlab/scopewright/issues).

The app can fill in a report for you: choose **Help**, then **Report a bug…**. The window shows
[every part of the report](features/plat/PLAT-80-bug-report.md), such as the picture and the last log lines, and you can take each one
out. Nothing leaves your PC until you send it, as a public issue or as a private message. This window is also unfinished.

## Working on Scopewright

- [ARCHITECTURE.md](ARCHITECTURE.md) explains how data flows from a device to the screen, and what each crate holds.
- [AGENTS.md](AGENTS.md) holds the rules for contributors and for AI agents.
- [docs/scripts-on-the-timeline.md](docs/scripts-on-the-timeline.md) describes scripts that start from the timeline.
- [skills/scopewright](skills/scopewright/SKILL.md) teaches an AI agent which command, script, or package does which work.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- the MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Claude, Codex and Gemini are products of their owners; Scopewright is not made or endorsed by them.
