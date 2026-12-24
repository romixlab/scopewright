//! The sound cards that have a role and are found, but not open: listed among the sources, and opened by their first
//! reader or recording.

use super::{samples, source_info, streaming_under};
use crate::hub::HubArea;
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::RoleOwned;
use sw_devices::SOUND_KEY_PREFIX;
use sw_devices_api::{DeviceState, Hub as _};
use sw_session_api::{SourceInfoOwned, SourceTakesOwned};
use wire_weaver::CallContext;
use wire_weaver::call::Error;

/// A sound card that has a role and is found, but not open.
pub(crate) struct ClosedCard {
    pub(crate) role: String,
    /// The hub's key of it.
    pub(crate) key: String,
}

/// The sound cards that have a role and are found, but not open, as the hub finds them now; none without a hub and
/// while it does not answer, which `hub.sources` tells.
pub(crate) async fn closed_cards(process: &Arc<Process>, cx: &CallContext) -> Vec<ClosedCard> {
    let Ok(devices) = HubArea::new(process).devices(cx).await else {
        return Vec::new();
    };
    let closed = devices.into_inner().into_iter().filter(|device| device.state == DeviceState::Present);
    let cards = closed.filter(|device| device.key.0.starts_with(SOUND_KEY_PREFIX));
    cards
        .filter_map(|device| {
            let role = device.role?.0.into_inner();
            Some(ClosedCard { role, key: device.key.0.into_inner() })
        })
        .collect()
}

/// Opens the sound card under `role` if it is found but closed; does nothing for any other device.
///
/// # Errors
///
/// What `hub.connect` answers, as text where it refuses.
pub(crate) async fn connect_closed(process: &Arc<Process>, cx: &CallContext, role: &RoleOwned) -> Result<(), Error> {
    let name = role.0.as_str();
    if !streaming_under(process, cx, name).await.is_empty() || !closed_cards(process, cx).await.iter().any(|card| card.role == name) {
        return Ok(());
    }
    let connected = HubArea::new(process).connect(cx, role.clone()).await;
    connected.map_err(|error| match error.into_api() {
        Ok(hub) => Error::unavailable(hub),
        Err(error) => error,
    })
}

/// The sources of [closed_cards], as `session.sources.list` lists them: not live, their channels not known yet.
pub(crate) async fn closed_sound(process: &Arc<Process>, cx: &CallContext) -> Vec<SourceInfoOwned> {
    let listed = |card: ClosedCard| {
        let takes = SourceTakesOwned { channels: None, layout: process.take_layouts.of(&card.key) };
        SourceInfoOwned { live: false, ..source_info(&card.role, &samples(), Some(takes)) }
    };
    closed_cards(process, cx).await.into_iter().map(listed).collect()
}
