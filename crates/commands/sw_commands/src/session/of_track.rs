//! What the project keeps for one of its tracks: the checks and the write that the levels of such settings share.

use super::Reply;
use crate::process::Process;
use crate::project;
use std::sync::Arc;
use sw_api_types::{LookupError, TrackId};
use sw_capture::eventfull_store::LaneTrack;
use sw_data_api::{Data as _, DataError, SETTING_KEY_MAX, SETTING_VALUE_MAX};
use sw_data_commands::DataArea;
use sw_session_api::SessionError;
use sw_session_host::calls::wrong_state;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// Refuses a track that the session of the caller of `cx` does not have.
pub(super) fn check(process: &Process, cx: &CallContext, track: TrackId) -> Reply<()> {
    let session = process.session(cx)?;
    let captures = session.tapes().captures().clone();
    let tracks = captures.lanes().map_err(|why| project::io("read", &why))?;
    let found = tracks.get(LaneTrack::of(track)).map(|_| ());
    found.ok_or(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTrack }))
}

/// Has the project of the caller of `cx` keep `value` at `key`, a key of `sw_data::track_settings`; `None` takes away what it keeps.
/// One undo takes the change back.
pub(super) async fn keep(
    process: &Arc<Process>,
    cx: &CallContext,
    key: String,
    value: Option<MaxLen<String, SETTING_VALUE_MAX>>,
) -> Reply<()> {
    let key = MaxLen::<_, SETTING_KEY_MAX>::new(key).expect("the key of a track's setting is short");
    let made = DataArea::new(process).set_setting(cx, key, value).await;
    made.map_err(|error| match error.into_api() {
        Ok(DataError::Conflict) => CallError::Api(SessionError::Conflict),
        Ok(other) => wrong_state(&other.to_string()),
        Err(common) => common.into(),
    })
}
