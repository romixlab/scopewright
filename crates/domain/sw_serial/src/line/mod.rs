//! An open serial port of the system. serial2 opens, reads and writes it; the line settings go through `set` of each
//! system, as serial2's own wait until everything was sent, which flow control may put off for ever.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use crate::fault::PortFault;
use serial2::SerialPort;
use std::io;
use std::path::Path;
use std::time::Duration;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
use windows as os;
use ww_uart::{Mode, UartConfig};

/// How long one write waits for room before its caller looks whether the port is to close.
const WRITE_WAIT: Duration = Duration::from_millis(100);

/// The levels of the control lines, `true` for asserted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Levels {
    pub(crate) dtr: bool,
    pub(crate) rts: bool,
}

/// One of the control lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ControlLine {
    Dtr,
    Rts,
}

/// An open port, claimed for this app where the system can do that.
#[derive(Debug)]
pub(crate) struct Line {
    port: SerialPort,
}

impl Line {
    /// Opens the port at `path` with its line at `config`; the port and the baud rate the driver settled on.
    ///
    /// # Errors
    ///
    /// [PortFault::InUse], [PortFault::NoRights], [PortFault::Unplugged] or [PortFault::Unsupported], else the system's
    /// error. The port is closed then.
    pub(crate) fn open(path: &Path, config: &UartConfig, levels: Levels) -> Result<(Self, u32), PortFault> {
        let mut port = os::open(path)?;
        port.set_write_timeout(WRITE_WAIT)?;
        let line = Self { port };
        let baud = line.set(config, levels)?;
        // the system asserted both as it opened the port
        for (control, is_kept) in [
            (ControlLine::Dtr, levels.dtr),
            (ControlLine::Rts, levels.rts || config.mode == Mode::HardwareFlowControl),
        ] {
            if !is_kept {
                line.set_if_there(control, false)?;
            }
        }
        Ok((line, baud))
    }

    /// Sets the line; the baud rate the driver settled on.
    ///
    /// # Errors
    ///
    /// [PortFault::Unsupported] when the driver does not take a setting: the line is as it was then.
    pub(crate) fn set(&self, config: &UartConfig, levels: Levels) -> Result<u32, PortFault> {
        os::set(&self.port, config, levels)
    }

    /// Sets one of the control lines.
    ///
    /// # Errors
    ///
    /// [PortFault::Unsupported] for a port without it.
    pub(crate) fn set_control(&self, line: ControlLine, is_asserted: bool) -> Result<(), PortFault> {
        let done = match line {
            ControlLine::Dtr => self.port.set_dtr(is_asserted),
            ControlLine::Rts => self.port.set_rts(is_asserted),
        };
        done.map_err(|error| {
            if os::has_no_line(&error) {
                PortFault::Unsupported
            } else {
                error.into()
            }
        })
    }

    /// [Self::set_control] on a port that may lack the line: there is nothing to set then.
    pub(crate) fn set_if_there(&self, line: ControlLine, is_asserted: bool) -> Result<(), PortFault> {
        match self.set_control(line, is_asserted) {
            Err(PortFault::Unsupported) => Ok(()),
            set => set,
        }
    }

    /// Another handle of the port, to read it on another thread.
    pub(crate) fn reader(&self) -> io::Result<SerialPort> {
        self.port.try_clone()
    }

    /// Writes the start of `bytes`; how many. 0 when there was no room for a while.
    pub(crate) fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        match self.port.write(bytes) {
            Err(error) if matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => Ok(0),
            written => written,
        }
    }

    /// Holds TX low for `time`, after what was written unless flow control may hold that back.
    pub(crate) fn send_break(&self, time: Duration, mode: Mode) -> io::Result<()> {
        if mode == Mode::Asynchronous {
            self.port.flush()?;
        }
        self.port.set_break(true)?;
        std::thread::sleep(time);
        self.port.set_break(false)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        os::release(&self.port);
    }
}
