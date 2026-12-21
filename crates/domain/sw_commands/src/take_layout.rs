//! How a source's next recording is laid out on tracks (TL-296), as the session's commands set and tell it: the
//! choices are held by the key of the source's device ([sw_devices::TakeLayouts]), so they follow it to another role.

use crate::process::Process;
use sw_api_types::LimitError;
use sw_devices::{SoundInput, TAKE_LAYOUTS_MAX, TakeLayoutsError};
use sw_session_api::{SessionError, SourceTakesOwned, TakeLayoutOwned};
use wire_weaver::call::{CallError, Error};

/// The layout of the source under `role`: the default until one is set.
pub(crate) fn of(process: &Process, role: &str) -> TakeLayoutOwned {
    process.devices.key_of(role).map(|key| process.take_layouts.of(&key)).unwrap_or_default()
}

/// What `session.sources.list` tells of `input`, the source under `role`.
pub(crate) fn source(process: &Process, role: &str, input: &dyn SoundInput) -> SourceTakesOwned {
    SourceTakesOwned {
        channels: input.format().map(|format| format.channels),
        layout: of(process, role),
    }
}

/// Lays out the next recordings of `input`, the source under `role`, as `layout`.
///
/// # Errors
///
/// [SessionError::NoChannelOn] when `layout` leaves out every channel of the format set, [SessionError::Limit] past
/// [TAKE_LAYOUTS_MAX] sources, and [Error::unavailable] when the choice holds but is not kept over a restart.
pub(crate) fn set(process: &Process, role: &str, input: &dyn SoundInput, layout: TakeLayoutOwned) -> Result<(), CallError<SessionError>> {
    let channels = input.format().map(|format| format.channels.get());
    if channels.is_some_and(|count| (0..count).all(|channel| layout.off.iter().any(|off| off.get() == channel))) {
        return Err(CallError::Api(SessionError::NoChannelOn));
    }
    let key = process.devices.key_of(role).ok_or(CallError::Api(SessionError::NoChannels))?;
    process.take_layouts.set(&key, layout).map_err(|error| match error {
        TakeLayoutsError::TooMany => CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max: TAKE_LAYOUTS_MAX } }),
        error => Error::unavailable(format!("set until the app closes, not kept: {error}")).into(),
    })
}
