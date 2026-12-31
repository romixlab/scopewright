//! The serial ports of a PC and what is known of each, found without opening one.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
// what Windows and macOS tell in names is read by plain functions, tested on every system
#[cfg(any(not(target_os = "linux"), test))]
mod names;

#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
use macos as os;
use std::io;
use std::path::PathBuf;
#[cfg(windows)]
use windows as os;

/// A serial port of a PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcPort {
    /// The system's name: `ttyUSB0`, `COM5`, `cu.usbserial-A1`.
    pub name: String,
    /// What opens it.
    pub path: PathBuf,
    /// The USB device it belongs to, `None` for a built-in port and one the system tells nothing of.
    pub usb: Option<UsbPort>,
    /// The driver, where the system names it.
    pub driver: Option<String>,
}

/// The USB device of a serial port, as it describes itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbPort {
    /// Its vendor id.
    // spirit-level: allow(exact-units-plain-number) an identifier, not an amount
    pub vid: u16,
    /// Its product id.
    // spirit-level: allow(exact-units-plain-number) an identifier, not an amount
    pub pid: u16,
    /// Who made it.
    pub maker: Option<String>,
    /// What it is.
    pub product: Option<String>,
    /// Its serial number; many cheap adapters have none.
    pub serial: Option<String>,
    /// Where it is plugged in, as bus and ports: `3-1.2`.
    pub place: String,
    /// The number of its interface the port is, which tells the ports of one adapter apart.
    // spirit-level: allow(exact-units-plain-number) an identifier, not an amount
    pub interface: Option<u8>,
}

/// Finds the serial ports of a PC. It opens none of them.
pub trait PortSystem: Send + 'static {
    /// The ports there are now.
    ///
    /// # Errors
    ///
    /// The system's error when it does not tell its ports.
    fn ports(&mut self) -> io::Result<Vec<PcPort>>;
}

/// The serial ports of the PC the app runs on.
#[derive(Debug, Default)]
pub struct ThisPc(os::Ports);

impl PortSystem for ThisPc {
    fn ports(&mut self) -> io::Result<Vec<PcPort>> {
        self.0.ports()
    }
}

/// `text` without space around it, `None` when nothing is left.
fn told(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}
