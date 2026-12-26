//! The sound cards that have a role and are found, but not open: listed among the sources, and opened by their first
//! reader or recording.

use super::{away, samples, streaming_under};
use crate::hub::HubArea;
use crate::record_needs::RecordHost;
use eventfull_audio_in::EndpointOwned;
use futures_channel::oneshot;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_api_types::RoleOwned;
use sw_devices::SOUND_KEY_PREFIX;
use sw_devices_api::{DeviceState, Hub as _};
use sw_session_api::{SourceInfoOwned, SourceTakesOwned};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::Error;
use ww_si::Count;
use ww_si::units::Channel;

/// A sound card that has a role and is found, but not open.
pub(crate) struct ClosedCard {
    pub(crate) role: String,
    /// The hub's key of it.
    pub(crate) key: String,
    /// The endpoint as the system lists it; `None` for one it does not list any more.
    pub(crate) endpoint: Option<EndpointOwned>,
}

/// The sound cards that have a role and are found, but not open, as the hub finds them now; none without a hub and
/// while it does not answer, which `hub.sources` tells.
pub(crate) async fn closed_cards<H: RecordHost>(process: &Arc<H>, cx: &CallContext) -> Vec<ClosedCard> {
    let Ok(devices) = HubArea::new(process).devices(cx).await else {
        return Vec::new();
    };
    let closed = devices.into_inner().into_iter().filter(|device| device.state == DeviceState::Present);
    let cards = closed.filter(|device| device.key.0.starts_with(SOUND_KEY_PREFIX));
    let port = locked(process.hub()).clone();
    let endpoints = port.map(|port| port.sound_endpoints()).unwrap_or_default();
    cards
        .filter_map(|device| {
            let (role, key) = (device.role?.0.into_inner(), device.key.0.into_inner());
            let id = key.strip_prefix(SOUND_KEY_PREFIX)?;
            let endpoint = endpoints.iter().find(|endpoint| endpoint.id == id).cloned();
            Some(ClosedCard { role, key, endpoint })
        })
        .collect()
}

/// The roles whose card is being opened, each with the callers that wait for it: a second open of a card would put a new
/// connection in the place of the one the first caller reads.
#[derive(Default)]
pub(crate) struct Opening(Mutex<BTreeMap<String, Vec<oneshot::Sender<()>>>>);

/// The one caller that may open the card under `role`, until this drops.
struct Turn<'a> {
    opening: &'a Opening,
    role: &'a str,
}

impl Opening {
    /// Waits until no other caller opens the card under `role`.
    async fn turn<'a>(&'a self, role: &'a str) -> Turn<'a> {
        loop {
            let ended = {
                let mut roles = locked(&self.0);
                let Some(waiting) = roles.get_mut(role) else {
                    roles.insert(role.to_owned(), Vec::new());
                    return Turn { opening: self, role };
                };
                let (ends, ended) = oneshot::channel();
                waiting.push(ends);
                ended
            };
            // nothing is sent: the sender drops as the turn ends
            ended.await.ok();
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        // outside the lock: the callers woken look at it
        let waiting = locked(&self.opening.0).remove(self.role);
        drop(waiting);
    }
}

/// Opens the sound card under `role` if it is found but closed; does nothing for any other device. Of callers at once
/// one opens it, and the others find it open.
///
/// # Errors
///
/// What `hub.connect` answers, as text where it refuses.
pub(crate) async fn connect_closed<H: RecordHost>(process: &Arc<H>, cx: &CallContext, role: &RoleOwned) -> Result<(), Error> {
    let name = role.0.as_str();
    let _turn = process.inputs().opening.turn(name).await;
    if !streaming_under(&**process, cx, name).await.is_empty() || !closed_cards(process, cx).await.iter().any(|card| card.role == name) {
        return Ok(());
    }
    let connected = HubArea::new(process).connect(cx, role.clone()).await;
    connected.map_err(|error| match error.into_api() {
        Ok(hub) => Error::unavailable(hub),
        Err(error) => error,
    })
}

/// The sources of [closed_cards], as `session.sources.list` lists them: not live, their channels not known yet.
pub(crate) async fn closed_sound<H: RecordHost>(process: &Arc<H>, cx: &CallContext) -> Vec<SourceInfoOwned> {
    closed_cards(process, cx)
        .await
        .iter()
        .map(|card| away_sound(&**process, &card.role, &card.key, None))
        .collect()
}

/// The source of the sound card of `key` under `role` while it is not open, with its `channels` where they are known.
pub(crate) fn away_sound<H: RecordHost>(process: &H, role: &str, key: &str, channels: Option<Count<Channel, u16>>) -> SourceInfoOwned {
    let takes = SourceTakesOwned { channels, layout: process.keeper().of(key).layout };
    away(role, &samples(), Some(takes))
}
