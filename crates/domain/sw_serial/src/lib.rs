//! Serial ports of this PC as devices (UART-4): COM ports, `/dev/ttyUSB0`, `/dev/ttyACM0`, `/dev/cu.*`.
//!
//! - [SerialPorts]: another port to the devices with the serial ports beside. Each is listed by the name its USB device
//!   tells, its serial number and the system's name; the list follows plugging in and out.
//! - [SerialPortApi]: what a mounted serial port serves: a `ww_uart::Uart`, its DTR and RTS lines, and the clock its
//!   received chunks are timed on.
//! - [PortSystem]: how the ports of a PC are found; [ThisPc] looks at the one it runs on.
//!
//! Listing opens no port, and mounting one opens none either: it is opened by the first call that needs it
//! (`configure`, `rx`, `tx`, `send_break`) and closed when the device is closed. While open it is claimed for this app
//! alone, where the system can do that.
//!
//! Two threads serve an open port: one takes the calls in their order, one reads. Received bytes wait in a queue with a
//! limit; what does not fit is told as a gap.
//!
//! A browser page has no serial ports, so on the web only [SerialPortApi] is there.

mod api;
#[cfg(not(target_arch = "wasm32"))]
mod chunks;
#[cfg(not(target_arch = "wasm32"))]
mod fault;
#[cfg(not(target_arch = "wasm32"))]
mod keys;
#[cfg(not(target_arch = "wasm32"))]
mod line;
#[cfg(not(target_arch = "wasm32"))]
mod list;
#[cfg(not(target_arch = "wasm32"))]
mod lock;
#[cfg(not(target_arch = "wasm32"))]
mod marked;
#[cfg(not(target_arch = "wasm32"))]
mod marks;
#[cfg(not(target_arch = "wasm32"))]
mod model;
#[cfg(not(target_arch = "wasm32"))]
mod port;
#[cfg(not(target_arch = "wasm32"))]
mod queue;
#[cfg(not(target_arch = "wasm32"))]
mod reader;
#[cfg(not(target_arch = "wasm32"))]
mod serve;
#[cfg(unix)]
mod users;
#[cfg(not(target_arch = "wasm32"))]
mod worker;

pub use api::{ControlLines, SerialPortApi};
#[cfg(not(target_arch = "wasm32"))]
pub use list::{PcPort, PortSystem, ThisPc, UsbPort};
#[cfg(not(target_arch = "wasm32"))]
pub use port::{SERIAL_PORTS_MAX, SerialPorts};
#[cfg(not(target_arch = "wasm32"))]
pub use queue::{RECEIVED_BYTES_MAX, RECEIVED_CHUNKS_MAX};
