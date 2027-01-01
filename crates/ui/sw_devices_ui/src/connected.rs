//! The connected devices, for what a window says outside of the Devices panel, such as its start page.

use crate::{first, shows, sound};
use egui::Context;
use sw_api::sw_api_types::RoleOwned;
use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceState};
use sw_panels::{Api, Changes, Failed, Started};
use ve_basics::calls::im_promise::Spec;
use ve_basics::calls::{Feed, Full};
use ww_si::Millis;

/// How long after a read that failed the devices are read again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// A device this app has open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectedDevice {
    /// The hub's key of it.
    pub key: String,
    /// Its role in the session.
    pub role: RoleOwned,
    /// What it is, as it tells.
    pub product: String,
}

/// Follows the devices this app has open, the sound cards aside, and opens the view of one.
pub struct ConnectedDevices {
    api: Api,
    feed: Feed<Vec<ConnectedDevice>, Failed, Changes>,
    opening: Started<()>,
}

impl ConnectedDevices {
    /// Follows the devices of the session `api` calls.
    pub fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), shows),
            api,
            opening: Started::new(),
        }
    }

    /// The devices connected now, when they were read again since the last call; never waits. A session that cannot tell
    /// has none: the Devices panel says why.
    pub fn poll(&mut self, ctx: &Context) -> Option<Vec<ConnectedDevice>> {
        let api = &self.api;
        let read = self.feed.poll(ctx, || {
            sw_panels::run(api, Spec::read("hub.connected"), |caller| async move {
                let devices = caller.hub().devices(&caller.cx()).await?.into_inner();
                Ok(devices.iter().filter_map(connected).collect())
            })
        });
        let read = read.into_iter().last().and_then(Result::ok);
        let failed = sw_panels::failed_read(&mut self.feed, ctx, RETRY).is_some();
        read.or_else(|| failed.then(Vec::new))
    }

    /// Brings the generic view of the device of `role` to the front; opens one where the layout has none.
    ///
    /// # Errors
    ///
    /// [Full] while as many are being opened as may.
    pub fn show_view(&mut self, role: RoleOwned) -> Result<(), Full> {
        let api = &self.api;
        self.opening.start(|| {
            sw_panels::run(api, Spec::command("devices.show_view"), move |caller| {
                let role = role.clone();
                async move { first::show_view(&caller, &caller.cx(), role).await.map_err(Failed::from) }
            })
        })
    }

    /// Why views asked for since the last call did not open.
    pub fn failed(&mut self) -> Vec<String> {
        let ended = self.opening.poll().into_iter();
        ended
            .filter_map(Result::err)
            .map(|error| format!("The device's view did not open: {error}"))
            .collect()
    }
}

fn connected(device: &DeviceInfoOwned) -> Option<ConnectedDevice> {
    if device.state != DeviceState::Open || sound::is_card(device) {
        return None;
    }
    Some(ConnectedDevice {
        key: device.key.0.as_str().to_owned(),
        role: device.role.clone()?,
        product: device.product.as_str().to_owned(),
    })
}
