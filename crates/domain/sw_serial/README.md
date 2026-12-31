# sw_serial

The serial ports of the PC as devices (UART-4): COM ports, `/dev/ttyUSB0`, `/dev/ttyACM0`, `/dev/cu.*`.

Layer `domain`, no egui. On the web only the API is there: a browser page has no serial ports.

- `SerialPorts` wraps a `sw_devices::HubPort` and adds the ports to its list, each under the key
  `serial:<vid>:<pid>:<serial number>`, `serial:usb-<place>` or `serial:<name>`.
- `PortSystem` finds the ports; `ThisPc` asks the system. The tests give it pseudo-terminals instead.
- `SerialPortApi` is what a mounted port serves: `uart` (`ww_uart::Uart`), `lines` (DTR and RTS) and `clock`.
- `serial2` opens, reads and writes the ports. The line settings on Linux and macOS go through `rustix`, as `serial2`
  waits until everything was sent before it sets them, which flow control may put off for ever.

The tests never list or open a serial port of the PC they run on.
