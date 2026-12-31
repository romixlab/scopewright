//! Opening and setting a serial port on Windows, which gives a port to one program at a time by itself.

use super::Levels;
use crate::fault::PortFault;
use serial2::{CharSize, FlowControl, KeepSettings, SerialPort, Settings};
use std::io;
use std::path::Path;
use ww_uart::{DataBits, Mode, Parity, StopBits, UartConfig};

/// The codes of a refused open: `ERROR_FILE_NOT_FOUND`, `ERROR_ACCESS_DENIED`, `ERROR_SHARING_VIOLATION`.
const FILE_NOT_FOUND: i32 = 2;
const ACCESS_DENIED: i32 = 5;
const SHARING_VIOLATION: i32 = 32;

/// `ERROR_INVALID_FUNCTION`, `ERROR_NOT_SUPPORTED` and `ERROR_INVALID_PARAMETER`: the driver has no such setting.
const INVALID_FUNCTION: i32 = 1;
const NOT_SUPPORTED: i32 = 50;
const INVALID_PARAMETER: i32 = 87;

/// Where the use of DTR and of RTS lies in the settings of a port, two bits each: `fDtrControl` and `fRtsControl`.
const DTR_CONTROL: u32 = 4;
const RTS_CONTROL: u32 = 12;

/// What those two bits say: held released, held asserted, moved by the driver for flow control.
const RELEASED: u32 = 0;
const ASSERTED: u32 = 1;
const HANDSHAKE: u32 = 2;

/// Opens the port at `path`.
pub(super) fn open(path: &Path) -> Result<SerialPort, PortFault> {
    SerialPort::open(path, KeepSettings).map_err(|error| match error.raw_os_error() {
        Some(ACCESS_DENIED | SHARING_VIOLATION) => PortFault::InUse(None),
        Some(FILE_NOT_FOUND) => PortFault::Unplugged,
        _ => PortFault::System(error),
    })
}

/// Windows ends the claim with the handle.
pub(super) const fn release(_port: &SerialPort) {}

/// Whether `error` says that the port has no such control line or setting.
pub(super) fn has_no_line(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(INVALID_FUNCTION | NOT_SUPPORTED | INVALID_PARAMETER))
}

/// Sets the line; the levels too, as Windows takes them with every setting.
pub(super) fn set(port: &SerialPort, config: &UartConfig, levels: Levels) -> Result<u32, PortFault> {
    let mut line = port.get_configuration()?;
    line.set_raw();
    line.set_baud_rate(crate::worker::baud_of(config).ok_or(PortFault::Unsupported)?)?;
    shape(&mut line, config)?;
    flow(&mut line, config.mode, levels);
    port.set_configuration(&line).map_err(|error| {
        if has_no_line(&error) {
            PortFault::Unsupported
        } else {
            error.into()
        }
    })?;
    Ok(port.get_configuration()?.get_baud_rate()?)
}

/// The bits of a character of `config`, in `line`.
fn shape(line: &mut Settings, config: &UartConfig) -> Result<(), PortFault> {
    line.set_char_size(match config.data_bits {
        DataBits::Five => CharSize::Bits5,
        DataBits::Six => CharSize::Bits6,
        DataBits::Seven => CharSize::Bits7,
        DataBits::Eight => CharSize::Bits8,
        DataBits::Nine | DataBits::Unknown(_) => return Err(PortFault::Unsupported),
    });
    line.set_parity(match config.parity {
        Parity::None => serial2::Parity::None,
        Parity::Even => serial2::Parity::Even,
        Parity::Odd => serial2::Parity::Odd,
        Parity::Unknown(_) => return Err(PortFault::Unsupported),
    });
    line.set_stop_bits(match config.stop_bits {
        StopBits::Stop1 => serial2::StopBits::One,
        StopBits::Stop2 => serial2::StopBits::Two,
    });
    Ok(())
}

/// The flow control of `mode` and who moves DTR and RTS, in `line`.
fn flow(line: &mut Settings, mode: Mode, levels: Levels) {
    line.set_flow_control(match mode {
        Mode::HardwareFlowControl => FlowControl::RtsCts,
        Mode::SoftwareFlowControl => FlowControl::XonXoff,
        _ => FlowControl::None,
    });
    let level = |is_asserted: bool| if is_asserted { ASSERTED } else { RELEASED };
    let rts = if mode == Mode::HardwareFlowControl {
        HANDSHAKE
    } else {
        level(levels.rts)
    };
    let bits = &mut line.as_raw_dbc_mut()._bitfield;
    for (at, use_of_line) in [(DTR_CONTROL, level(levels.dtr)), (RTS_CONTROL, rts)] {
        *bits = *bits & !(0b11 << at) | use_of_line << at;
    }
}
