//! The inputs a device lists and does not have: it answered so when one was opened. The answer holds for that
//! connection of the device alone, as the next may be of another firmware.

use super::source_ref;
use crate::host::RecordHost;
use crate::streaming::Connection;
use sw_api_types::SourceRefOwned;
use sw_devices::DeviceStream;
use sw_session_api::{ChangeKind, RecordBlock, SourceInfoOwned, SourceTakesOwned};
use wire_weaver::call::{Error, ErrorKind};

/// Notes what opening `source` on `connection` came to: `error`, or none for one that opened.
pub(crate) fn opened<H: RecordHost>(process: &H, source: &SourceRefOwned, connection: Option<&Connection>, error: Option<&Error>) {
    // a device that is busy or gone says nothing about what it has
    let has = match error.map(Error::kind) {
        None => true,
        Some(ErrorKind::Unimplemented) => false,
        Some(_) => return,
    };
    if connection.is_some_and(|connection| process.inputs().lacking.note(source, connection, has)) {
        process.note(ChangeKind::Sources);
    }
}

/// `stream` of `device`, as `session.sources.list` lists it, `takes` telling how its channels are recorded.
pub fn listed<H: RecordHost>(
    process: &H,
    device: &super::Streaming,
    stream: &DeviceStream,
    takes: Option<SourceTakesOwned>,
) -> SourceInfoOwned {
    let mut info = super::source_info(&device.role, stream, takes);
    let connection = device.connection();
    let lacks = |connection: &Connection| process.inputs().lacking.holds(&source_ref(&device.role, stream), connection);
    if info.blocked.is_none() && connection.as_ref().is_some_and(lacks) {
        info.blocked = Some(RecordBlock::NotOnDevice);
    }
    info
}
