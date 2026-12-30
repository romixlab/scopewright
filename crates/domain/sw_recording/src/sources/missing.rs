//! The devices under a role, and the parts of them, that have no sources, each with why: `session.sources.missing`.

use super::{api_hash, channels, sound_of};
use crate::host::RecordHost;
use core::error::Error as _;
use sw_actors::clipped;
use sw_api_types::{RoleOwned, SOURCE_PATH_MAX};
use sw_devices::{StreamsError, device_streams};
use sw_session_api::{MISSING_MAX, MISSING_WHY_MAX, MissingCause, MissingSourcesOwned};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// What [streaming](super::streaming) leaves out and why, at most [MISSING_MAX].
pub async fn missing<H: RecordHost>(process: &H, cx: &CallContext) -> Vec<MissingSourcesOwned> {
    let mut all = Vec::new();
    let waiting = process.inputs().waiting();
    for (role, device) in process.devices().mounted() {
        let Some(hash) = api_hash(&device) else {
            // a source that waits for its device is listed
            if waiting.iter().any(|source| source.role.0.as_str() == role) {
                continue;
            }
            all.push(told(&role, None, MissingCause::NotConnected, "the device is not connected"));
            continue;
        };
        if sound_of(process, &role).is_some() {
            continue;
        }
        all.extend(super::modules::missing(process, cx, &role).await);
        match device_streams(&*device, cx).await {
            Err(e) => all.push(unread(&role, None, &e)),
            Ok(found) if !found.gaps.is_empty() => {
                all.extend(found.gaps.iter().map(|gap| unread(&role, Some(&gap.name), &gap.why)));
            }
            Ok(found) => {
                let nothing = found.streams.is_empty()
                    && channels(process, cx, &role, device.clone(), &hash, &found.api, found.clock).await.is_none();
                if nothing {
                    let why = "the device's API has no stream and no property that tells its changes";
                    all.push(told(&role, None, MissingCause::Nothing, why));
                }
            }
        }
    }
    all.truncate(MISSING_MAX);
    all
}

/// The device under `role`, or its part at `path`, whose streams were not read because of `error` and its causes.
pub(super) fn unread(role: &str, path: Option<&str>, error: &StreamsError) -> MissingSourcesOwned {
    let causes = core::iter::successors(error.source(), |&cause| cause.source());
    let why = causes.fold(error.to_string(), |why, cause| format!("{why}: {cause}"));
    let cause = match error {
        StreamsError::Undefined(_) => MissingCause::Undefined,
        _ => MissingCause::Unread,
    };
    told(role, path, cause, &why)
}

pub(super) fn told(role: &str, path: Option<&str>, cause: MissingCause, why: &str) -> MissingSourcesOwned {
    MissingSourcesOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).expect("a mounted role is valid")),
        path: path.map(|path| MaxLen::new(clipped(path, SOURCE_PATH_MAX)).expect("clipped to SOURCE_PATH_MAX")),
        cause,
        why: MaxLen::new(clipped(why, MISSING_WHY_MAX)).expect("clipped to MISSING_WHY_MAX"),
    }
}
