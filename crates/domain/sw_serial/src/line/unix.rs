//! Opening, claiming and setting a serial port on Linux and macOS.

use super::Levels;
use crate::fault::PortFault;
use crate::users;
use rustix::fs::{FlockOperation, flock};
use rustix::io::Errno;
use rustix::termios::{ControlModes, InputModes, OptionalActions, SpecialCodeIndex, Termios, tcgetattr, tcsetattr};
use serial2::{KeepSettings, SerialPort};
use std::io;
use std::path::Path;
use ww_uart::{DataBits, Mode, Parity, StopBits, UartConfig};

/// Opens the port at `path` and claims it: programs of other users and of this one cannot open it meanwhile.
pub(super) fn open(path: &Path) -> Result<SerialPort, PortFault> {
    // looked up first: opening alone moves DTR and RTS under the program that has the port
    if let Some(program) = users::user_of(path) {
        return Err(PortFault::InUse(Some(program)));
    }
    let port = SerialPort::open(path, KeepSettings).map_err(|error| refused(path, error))?;
    flock(&port, FlockOperation::NonBlockingLockExclusive).map_err(|error| match error {
        Errno::WOULDBLOCK => PortFault::InUse(None),
        error => PortFault::System(error.into()),
    })?;
    rustix::termios::ioctl_tiocexcl(&port).map_err(io::Error::from)?;
    Ok(port)
}

/// Why the system did not open the port at `path`.
fn refused(path: &Path, error: io::Error) -> PortFault {
    match Errno::from_io_error(&error) {
        Some(Errno::BUSY) => PortFault::InUse(None),
        Some(Errno::ACCESS | Errno::PERM) => PortFault::NoRights(users::missing_rights(path)),
        Some(Errno::NOENT | Errno::NODEV | Errno::NXIO | Errno::IO) => PortFault::Unplugged,
        _ => PortFault::System(error),
    }
}

/// Lets other programs open the port again.
pub(super) fn release(port: &SerialPort) {
    // the claim ends with the last handle anyway; a port that is gone has none
    rustix::termios::ioctl_tiocnxcl(port).ok();
}

/// Whether `error` says that the port has no control lines.
pub(super) fn has_no_line(error: &io::Error) -> bool {
    matches!(Errno::from_io_error(error), Some(Errno::NOTTY | Errno::INVAL))
}

/// Sets the line at once, without waiting for what is still to be sent.
pub(super) fn set(port: &SerialPort, config: &UartConfig, _levels: Levels) -> Result<u32, PortFault> {
    let before = tcgetattr(port).map_err(io::Error::from)?;
    let baud = crate::worker::baud_of(config).ok_or(PortFault::Unsupported)?;
    let mut asked = before.clone();
    asked.make_raw();
    shape(&mut asked, config)?;
    let taken = apply(port, asked.clone(), baud).and_then(|()| Ok(tcgetattr(port)?));
    let is_taken = |now: &Termios| {
        let shape = ControlModes::CSIZE | ControlModes::PARENB | ControlModes::PARODD | ControlModes::CSTOPB | ControlModes::CRTSCTS;
        now.control_modes & shape == asked.control_modes & shape
    };
    match taken {
        Ok(now) if is_taken(&now) => settled(port, &now),
        taken => {
            // a port that is gone takes nothing back
            tcsetattr(port, OptionalActions::Now, &before).ok();
            Err(match taken {
                Err(error) if Errno::from_io_error(&error) != Some(Errno::INVAL) => error.into(),
                _ => PortFault::Unsupported,
            })
        }
    }
}

/// The settings of `config` but its baud rate, in `line`.
fn shape(line: &mut Termios, config: &UartConfig) -> Result<(), PortFault> {
    let control = &mut line.control_modes;
    control.remove(ControlModes::CSIZE | ControlModes::PARENB | ControlModes::PARODD | ControlModes::CSTOPB | ControlModes::CRTSCTS);
    // CLOCAL: the port works without a carrier
    control.insert(ControlModes::CREAD | ControlModes::CLOCAL);
    control.insert(match config.data_bits {
        DataBits::Five => ControlModes::CS5,
        DataBits::Six => ControlModes::CS6,
        DataBits::Seven => ControlModes::CS7,
        DataBits::Eight => ControlModes::CS8,
        DataBits::Nine | DataBits::Unknown(_) => return Err(PortFault::Unsupported),
    });
    control.insert(match config.parity {
        Parity::None => ControlModes::empty(),
        Parity::Even => ControlModes::PARENB,
        Parity::Odd => ControlModes::PARENB | ControlModes::PARODD,
        Parity::Unknown(_) => return Err(PortFault::Unsupported),
    });
    control.set(ControlModes::CSTOPB, config.stop_bits == StopBits::Stop2);
    control.set(ControlModes::CRTSCTS, config.mode == Mode::HardwareFlowControl);
    let input = &mut line.input_modes;
    input.remove(InputModes::IGNPAR | InputModes::IGNBRK | InputModes::BRKINT | InputModes::IXANY);
    // line errors arrive as marks between the bytes
    input.insert(InputModes::PARMRK | InputModes::INPCK);
    input.set(InputModes::IXON | InputModes::IXOFF, config.mode == Mode::SoftwareFlowControl);
    line.special_codes[SpecialCodeIndex::VMIN] = 1;
    line.special_codes[SpecialCodeIndex::VTIME] = 0;
    Ok(())
}

/// Gives the port `line` at `baud`.
#[cfg(target_os = "linux")]
fn apply(port: &SerialPort, mut line: Termios, baud: u32) -> io::Result<()> {
    line.set_speed(baud)?;
    Ok(tcsetattr(port, OptionalActions::Now, &line)?)
}

/// Gives the port `line`, then `baud` through serial2, which knows how macOS takes a rate of no fixed list. That one waits
/// until everything was sent, so what flow control may hold back is dropped before.
#[cfg(not(target_os = "linux"))]
fn apply(port: &SerialPort, line: Termios, baud: u32) -> io::Result<()> {
    tcsetattr(port, OptionalActions::Now, &line)?;
    if line.control_modes.contains(ControlModes::CRTSCTS) || line.input_modes.contains(InputModes::IXON) {
        port.discard_output_buffer()?;
    }
    let mut settings = port.get_configuration()?;
    settings.set_baud_rate(baud)?;
    port.set_configuration(&settings)
}

/// The baud rate the driver settled on.
#[cfg(target_os = "linux")]
#[expect(clippy::unnecessary_wraps, reason = "the other systems have to ask the port")]
fn settled(_port: &SerialPort, now: &Termios) -> Result<u32, PortFault> {
    Ok(now.output_speed())
}

/// The baud rate the driver settled on.
#[cfg(not(target_os = "linux"))]
fn settled(port: &SerialPort, _now: &Termios) -> Result<u32, PortFault> {
    Ok(port.get_configuration()?.get_baud_rate()?)
}
