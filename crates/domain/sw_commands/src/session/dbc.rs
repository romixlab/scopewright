//! A DBC file of the project as `session.can` reads it: its bytes, what it says in pages, and the decoder it makes (CAN-6).

use super::Reply;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::DataPathOwned;
use sw_data_api::{DataError, PathError};
use sw_dbc::{Database, FILE_MAX, Problem, lane_name};
use sw_decode::{DecodeFile, DecoderKind};
use sw_session_api::{DBC_FAULT_MAX, DBC_FAULTS_MAX, DBC_PAGE_MAX, DbcFaultOwned, DbcPageOwned, DbcSignalOwned, SessionError};
use sw_session_host::calls::{cut, invalid};
use sw_session_host::host::blocking;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Index};

/// The name of the work that reads a file.
const TASK: &str = "sw-can-dbc";

/// The bytes of the file `path` of the project `session` has open.
///
/// # Errors
///
/// [SessionError::NotFound] when there is none, and when it is longer than [FILE_MAX] or does not read.
pub(super) async fn file(session: &Arc<Session>, path: &DataPathOwned) -> Reply<Vec<u8>> {
    let store = Arc::clone(session.tapes().captures().store());
    let path = path.clone();
    let read = move || {
        let blob = sw_data::files::find(&store, path.0.as_str()).map_err(|error| match error {
            DataError::Path { why: PathError::NothingThere } => CallError::Api(SessionError::NotFound),
            other => invalid(0, &other.to_string()),
        })?;
        if blob.len > FILE_MAX as u64 {
            return Err(invalid(0, "a DBC file has at most 16 MiB"));
        }
        let mut bytes = Vec::new();
        while (bytes.len() as u64) < blob.len {
            let part = store
                .blob_at(&blob, Bytes::new(bytes.len() as u64))
                .map_err(|error| Error::internal(error.to_string()))?;
            if part.is_empty() {
                return Err(Error::internal("the file ends before its length").into());
            }
            bytes.extend(part);
        }
        Ok(bytes)
    };
    blocking(&*Arc::clone(&session.tasks), TASK, read).await?
}

/// The decoder that the file `path` with `bytes` makes, each of `lanes` on a track of its own.
///
/// # Errors
///
/// When the app has no decoder for files of its name, nothing in it reads, or it lacks one of `lanes`.
pub(super) fn decoder(path: &DataPathOwned, bytes: &[u8], lanes: &[&str]) -> Reply<DecoderKind> {
    let name = path.0.rsplit('/').next().unwrap_or_default();
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    let format = sw_decode::file_decoder(extension).ok_or(CallError::Api(SessionError::UnknownDecoder))?;
    (format.make)(&DecodeFile { name, bytes, lanes }).map_err(|bad| match bad {
        sw_decode::BadFile::Nothing => invalid(1, &bad.to_string()),
        sw_decode::BadFile::NoLane(_) | sw_decode::BadFile::TooManyLanes(_) => invalid(2, &bad.to_string()),
    })
}

/// What `database` says, its signals from the one numbered `from` on.
pub(super) fn page(database: &Database, from: Index<Item, u32>) -> Reply<DbcPageOwned> {
    let from = usize::try_from(from.get()).unwrap_or(usize::MAX);
    let all = database
        .messages
        .iter()
        .flat_map(|(id, message)| message.signals.iter().map(move |signal| (*id, message, signal)));
    let mut rest = all.skip(from);
    let mut signals = Vec::new();
    for (message, of, signal) in rest.by_ref().take(DBC_PAGE_MAX) {
        signals.push(DbcSignalOwned {
            message,
            name: text(&lane_name(of, signal))?,
            unit: text(&signal.unit)?,
            has_names: !signal.labels.is_empty(),
        });
    }
    let next = rest.next().and_then(|_| u32::try_from(from + DBC_PAGE_MAX).ok()).map(Index::new);
    let faults = database.problems.iter().take(DBC_FAULTS_MAX).map(fault).collect::<Reply<Vec<_>>>()?;
    let told = u32::try_from(database.problems.len()).unwrap_or(u32::MAX);
    Ok(DbcPageOwned {
        messages: Count::new(u32::try_from(database.messages.len()).unwrap_or(u32::MAX)),
        signals: MaxLen::new(signals).map_err(|_more| Error::internal("a page holds more than it may"))?,
        next,
        faults: MaxLen::new(faults).map_err(|_more| Error::internal("a page holds more than it may"))?,
        faulty: Count::new(told.saturating_add(database.more_problems.get())),
    })
}

fn fault(problem: &Problem) -> Reply<DbcFaultOwned> {
    Ok(DbcFaultOwned {
        line: problem.line,
        why: text(cut(&problem.fault.to_string(), DBC_FAULT_MAX))?,
    })
}

/// `text`, which the reader of the file keeps within `MAX` bytes.
fn text<const MAX: usize>(text: &str) -> Reply<MaxLen<String, MAX>> {
    Ok(MaxLen::new(cut(text, MAX).to_owned()).map_err(|_long| Error::internal("a name is longer than it may"))?)
}
