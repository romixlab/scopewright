//! The inputs a device lists and does not have: it answered so when one was opened. The answer holds for that
//! connection of the device alone, as the next may be of another firmware.

use super::source_ref;
use crate::host::RecordHost;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::SourceRefOwned;
use sw_devices::DeviceStream;
use sw_session_api::{ChangeKind, RecordBlock, SOURCES_MAX, SourceInfoOwned, SourceTakesOwned};
use sw_session_host::lock::locked;
use wire_weaver::call::{Error, ErrorKind};
use wire_weaver::slot::MountBackend;

/// The connection of a device; weak, so that an old one closes.
pub(crate) type Connection = Weak<dyn MountBackend>;

/// The inputs that are not on their devices, each with the connection that answered so. Past [SOURCES_MAX], what a
/// session lists, the oldest is forgotten and asked again.
#[derive(Default)]
pub(crate) struct Lacking(Mutex<Vec<(SourceRefOwned, Connection)>>);

impl Lacking {
    /// Notes whether the device of `source` `has` it, as it answered on `connection`; whether that is news.
    fn note(&self, source: &SourceRefOwned, connection: &Connection, has: bool) -> bool {
        let mut lacking = locked(&self.0);
        lacking.retain(|(_, connection)| connection.strong_count() > 0);
        let known = lacking.iter().position(|(lacked, _)| lacked == source);
        let was = known.map(|at| lacking.remove(at));
        if has {
            return was.is_some();
        }
        if lacking.len() >= SOURCES_MAX {
            lacking.remove(0);
        }
        lacking.push((source.clone(), Weak::clone(connection)));
        was.is_none_or(|(_, before)| !Weak::ptr_eq(&before, connection))
    }

    /// Whether the device answered on `connection` that it does not have `source`.
    fn holds(&self, source: &SourceRefOwned, connection: &Connection) -> bool {
        let lacking = locked(&self.0);
        lacking.iter().any(|(lacked, on)| lacked == source && Weak::ptr_eq(on, connection))
    }
}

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

impl super::Streaming {
    /// The connection of the device now; `None` for one that left.
    pub(crate) fn connection(&self) -> Option<Connection> {
        self.mount.backend().map(|backend| Arc::downgrade(&backend))
    }
}
