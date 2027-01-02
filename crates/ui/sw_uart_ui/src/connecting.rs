//! The device of a terminal's port: connected once the person opened the port, and again after it was away. One that the
//! person disconnected stays so. It connects only a device that nobody has open, so it takes none from a recording and asks
//! nothing.

use sw_api::Caller;
use sw_api::sw_api_types::RoleOwned;
use sw_api::sw_devices_api::DeviceState;
use sw_panels::{Api, Failed, Started};
use ww_api::prelude::MaxLen;

/// The connections a tile makes.
#[derive(Default)]
pub(crate) struct Connecting {
    /// The device is to be connected as soon as it is there.
    is_wanted: bool,
    /// It was open under this tile, so it is wanted again after it was away.
    was_open: bool,
    calls: Started<()>,
    /// Why the last try failed.
    trouble: Option<String>,
}

impl Connecting {
    /// Connects the device as soon as it is there: the person asked for it.
    pub(crate) fn want(&mut self) {
        (self.is_wanted, self.trouble) = (true, None);
    }

    /// The tile leaves its port.
    pub(crate) fn leave(&mut self) {
        *self = Self::default();
    }

    /// Takes in how the device of `role` stands, `None` for one that is not listed, and connects it where it is wanted.
    pub(crate) fn poll(&mut self, api: &Api, role: &str, state: Option<DeviceState>) {
        for done in self.calls.poll() {
            self.trouble = done.err().map(|failure| failure.to_string());
        }
        if self.wants_now(state) && self.calls.is_empty() {
            self.is_wanted = false;
            let role = role.to_owned();
            // one waits at a time, so there is room
            let _started = self.calls.start(|| sw_panels::spawn(api, "uart.connect", |api| connect(api, role)));
        }
    }

    /// Whether the device, standing at `state` now, is to be connected.
    fn wants_now(&mut self, state: Option<DeviceState>) -> bool {
        match state {
            Some(DeviceState::Open) => {
                (self.was_open, self.is_wanted, self.trouble) = (true, false, None);
                false
            }
            // unplugged, not disconnected by the person: then it would still be there
            None | Some(DeviceState::Gone) => {
                self.is_wanted |= std::mem::take(&mut self.was_open);
                false
            }
            Some(DeviceState::Present) => {
                self.was_open = false;
                self.is_wanted
            }
            Some(_) => false,
        }
    }

    /// Whether a try is on its way.
    pub(crate) fn is_connecting(&self) -> bool {
        !self.calls.is_empty()
    }

    /// Why the last try failed.
    pub(crate) fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }
}

async fn connect(api: Caller, role: String) -> Result<(), Failed> {
    let named = MaxLen::new(role).map_err(|error| Failed::new(format!("the role's name is too long: {error}")))?;
    api.hub().connect(&api.cx(), RoleOwned(named)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Connecting;
    use sw_api::sw_devices_api::DeviceState::{Gone, Open, Present};

    #[test]
    fn a_device_is_connected_again_after_it_was_away_and_not_after_a_disconnect() {
        let mut device = Connecting::default();
        assert!(!device.wants_now(Some(Present)), "nobody asked");
        assert!(!device.wants_now(Some(Open)));
        assert!(!device.wants_now(Some(Present)), "the person disconnected it");
        assert!(!device.wants_now(Some(Open)));
        assert!(!device.wants_now(Some(Gone)));
        assert!(device.wants_now(Some(Present)), "it is back");
        assert!(!device.wants_now(Some(Open)));
        assert!(!device.wants_now(None), "one that is listed no more is away too");
        assert!(device.wants_now(Some(Present)));
    }
}
