//! Why a serial port did not do what it was asked.

use std::io;
use wire_weaver::call::Error;
use ww_api::ww_error::{DetailOwned, RawCommonErrorOwned};

/// Why a serial port did not do what it was asked.
#[derive(Debug)]
pub(crate) enum PortFault {
    /// Another program has the port, named where the system tells it.
    InUse(Option<String>),
    /// This user may not open the port, and what gives the right. Windows gives every user the ports.
    #[cfg(unix)]
    NoRights(String),
    /// The port is not plugged in, or was unplugged meanwhile.
    Unplugged,
    /// The port or its driver has no such setting.
    Unsupported,
    /// Not possible as the port is set now.
    WrongState(&'static str),
    /// Not done, though the port could.
    Refused(String),
    /// The device was disconnected before the port did it.
    Closed,
    /// The system refused.
    System(io::Error),
}

impl From<io::Error> for PortFault {
    fn from(error: io::Error) -> Self {
        Self::System(error)
    }
}

impl From<PortFault> for Error {
    fn from(fault: PortFault) -> Self {
        let text = DetailOwned::text;
        match fault {
            PortFault::InUse(by) => Self::common(RawCommonErrorOwned::InUse { by: text(by.as_deref().unwrap_or("another program")) }),
            #[cfg(unix)]
            PortFault::NoRights(why) => Self::common(RawCommonErrorOwned::Refused { reason: text(&why) }),
            PortFault::Refused(why) => Self::common(RawCommonErrorOwned::Refused { reason: text(&why) }),
            PortFault::Unsupported => Self::common(RawCommonErrorOwned::Unsupported),
            PortFault::WrongState(why) => Self::common(RawCommonErrorOwned::WrongState { reason: text(why) }),
            PortFault::Unplugged => Self::unavailable("the serial port is not plugged in"),
            PortFault::Closed => Self::unavailable("the serial port was closed"),
            PortFault::System(error) => Self::unavailable(error),
        }
    }
}
