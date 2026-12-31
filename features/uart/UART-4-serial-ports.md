---
id: UART-4
title: Serial ports of the PC
status: done
summary: COM ports, /dev/ttyUSB0, /dev/ttyACM0 and /dev/cu.* are listed as devices and serve ww_uart::Uart.
code:
  - crates/domain/sw_serial/src/port.rs
  - crates/domain/sw_serial/src/serve.rs
  - crates/domain/sw_serial/src/worker.rs
  - crates/domain/sw_serial/src/queue.rs
  - crates/domain/sw_serial/src/line/mod.rs
  - crates/domain/sw_serial/src/list/mod.rs
  - crates/domain/sw_devices/src/beside.rs
  - crates/product/scopewright/src/session.rs
  - crates/ui/sw_devices_ui/src/sources.rs
tests:
  - crates/domain/sw_serial/tests/it/line.rs
  - crates/domain/sw_serial/tests/it/plugging.rs
  - crates/tests/sw_commands_tests/tests/it/serial.rs
related: [UART-1, DEV-19, REC-19]
agents:
  area: buses
  can: "Use a serial port of the PC as a device: line settings, DTR, RTS, terminal and recording."
  reach: [hub.devices, hub.connect]
  words: [COM port, ttyUSB, ttyACM, USB serial adapter]
---

A serial port of the PC is listed beside the hub's devices and opened as a mount of `SerialPortApi`: `uart`, a
`ww_uart::Uart`, `lines` with DTR and RTS, and the `clock` its chunks are timed on. So the terminal, the Record panel,
recordings, agents and scripts use it as any UART of a device.

- The list: maker, product and serial number of the USB device and the system's name, looked at every second. A port of
  a WireWeaver device in the list says "part of" it. Its key is the USB serial number, else the place it is plugged into.
- Listing and connecting open nothing. The first `configure`, `rx`, `tx` or `send_break` opens the port, a disconnect
  closes it. Opening may move DTR and RTS and reset a board: Linux and macOS assert both for a moment whatever is set.
- An open port is claimed (`TIOCEXCL` and `flock`; Windows does it by itself). One in use names the program where Linux
  tells it; one without rights names the missing group (`uucp`, `dialout`) or udev rule.
- The driver decides which line settings it takes, any baud rate among them: the line is read back, and a refused
  setting is `Unsupported` and leaves the line as it was.
- Received chunks wait in a queue of 1 MiB and 16384 chunks. What does not fit is a gap of exactly the bytes lost. What
  came in the last 0.5 s before `rx` was opened is kept.
- After an unplug the port comes back under its role with its settings, and a recording goes on (REC-19).
- Systems: Linux by `/sys/class/tty`, Windows by the registry and nusb, macOS by `/dev/cu.*` and nusb; opened with
  `serial2`. The web lists none and says why.
- Not told: bytes the driver itself lost, and on Windows parity and framing errors; `serial2` does not read them.
- Not kept over a restart of the app: line settings and the levels of DTR and RTS.
