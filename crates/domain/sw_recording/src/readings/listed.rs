//! The inputs as `session.inputs.list` tells them: those of open devices, sound cards that are closed, and those whose
//! recording waits for its device.

use super::recording::{Kept, recording_of};
use super::{recording_session, stands};
use crate::host::RecordHost;
use crate::sources::{ClosedCard, device_key, readings_of, streaming};
use crate::state::waits::Away;
use crate::streaming::{SOUND_SOURCE, samples};
use std::sync::Arc;
use sw_api_types::SourceRefOwned;
use sw_devices::sharing;
use sw_session_api::{InputInfoOwned, InputMode, InputScaleOwned, InputState, WhenBack};
use sw_session_host::recorders::source_ref;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// What the inputs of the open devices tell. One that does not answer is logged and left out, so it hides no other.
pub(super) async fn open_inputs<H: RecordHost>(process: &Arc<H>, cx: &CallContext) -> Vec<(InputInfoOwned, Kept)> {
    let mut told = Vec::new();
    for device in streaming(&**process, cx).await {
        let when_back = process.inputs().when_back(&device_key(&**process, &device.role));
        for stream in &device.streams {
            let Some(readings) = readings_of(&**process, &device, stream) else {
                continue;
            };
            let kept = device.sound.as_ref().map_or(Kept::Tracks, |sound| Kept::Takes(Some(Arc::clone(sound))));
            match readings.info().await {
                Ok(info) => told.push((InputInfoOwned { when_back, ..info }, kept)),
                Err(error) => not_told(&device.role, &error),
            }
        }
    }
    told
}

/// The input under `role` is not told or read because of `error`.
pub(super) fn not_told(role: &str, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "input.not_told",
        "an input of {role} does not answer: {error}",
        role: str = role,
        error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
    );
}

/// An input whose device tells nothing now.
fn silent(source: SourceRefOwned, (state, scale): (InputState, InputScaleOwned), when_back: WhenBack) -> InputInfoOwned {
    InputInfoOwned {
        source,
        state,
        users: MaxLen::new(Vec::new()).expect("empty fits"),
        scale,
        format: None,
        choices: MaxLen::new(Vec::new()).expect("empty fits"),
        second: None,
        when_back,
        recording: None,
        listens_when_asked: false,
        mode: InputMode::Exclusive,
        sharing: None,
        asks_rates: false,
        missed: None,
        stuck: None,
    }
}

/// How the recordings of the sound card of `key` use it, as it was kept.
fn kept_mode<H: RecordHost>(process: &H, key: &str) -> InputMode {
    if process.keeper().of(key).is_shared {
        InputMode::Shared
    } else {
        InputMode::Exclusive
    }
}

/// The input of a sound card that is found but not open: its rates are told once it is, or once it is asked.
pub(super) fn closed_card<H: RecordHost>(process: &H, card: &ClosedCard) -> (InputInfoOwned, Kept) {
    let stands = (InputState::Closed, InputScaleOwned::FullScale);
    let info = silent(source_ref(&card.role, &samples()), stands, process.inputs().when_back(&card.key));
    // what the system's sound settings apply is asked of a connected card
    let sharing = card.endpoint.as_ref().and_then(|endpoint| sharing(endpoint, None));
    let is_only = sharing.as_ref().is_some_and(|sharing| sharing.is_only);
    let info = InputInfoOwned {
        listens_when_asked: true,
        mode: if is_only {
            InputMode::Shared
        } else {
            kept_mode(process, &card.key)
        },
        sharing,
        asks_rates: !is_only,
        ..info
    };
    (info, Kept::Takes(None))
}

/// The input `info`, one outside the devices: no tape holds its recordings by its source.
pub(super) fn outside<H: RecordHost>(process: &H, info: InputInfoOwned) -> (InputInfoOwned, Kept) {
    let when_back = process.inputs().when_back(info.source.role.0.as_str());
    (InputInfoOwned { when_back, ..info }, Kept::Tracks)
}

/// The input `away`, whose recording waits for its device.
pub(super) fn waiting_input<H: RecordHost>(process: &H, away: Away) -> (InputInfoOwned, Kept) {
    let source = away.info.source;
    let is_card = source.path.as_str() == SOUND_SOURCE;
    let (scale, kept) = if is_card {
        (InputScaleOwned::FullScale, Kept::Takes(None))
    } else {
        (InputScaleOwned::Open, Kept::Tracks)
    };
    let key = device_key(process, source.role.0.as_str());
    let info = silent(source, (InputState::Waiting, scale), process.inputs().when_back(&key));
    let info = InputInfoOwned {
        format: away.format,
        listens_when_asked: is_card,
        mode: kept_mode(process, &key),
        stuck: away.stuck,
        ..info
    };
    (info, kept)
}

/// `info` with its recording: the one that runs in any session, or the last one of `own`. Reads the store.
pub(super) fn with_recording<H: RecordHost>(process: &H, own: &Arc<H::Session>, (info, kept): (InputInfoOwned, Kept)) -> InputInfoOwned {
    let records = recording_session(process, &info.source);
    let state = stands(info.state, records.is_some(), false);
    let recording = recording_of(&**records.as_ref().unwrap_or(own), &info.source, &kept, records.is_some());
    InputInfoOwned { state, recording, ..info }
}
