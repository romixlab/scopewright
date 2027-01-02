//! Where the dongle of the panel is plugged in, as the session's device list has it: the dongle itself cannot tell.

use egui::Context;
use sw_api::Caller;
use sw_api::sw_devices_api::HubError;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed, failed_read, following, run};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_device::State;
use wire_weaver::call::CallError;
use ww_si::Millis;

/// How the place of a device on a USB port starts; its bus and ports follow.
const USB: &str = "usb ";

/// How long after a read that failed the next one starts.
const RETRY: Millis<u32> = Millis::new(1_000);

/// Where the device of a role is plugged in, read again as the devices change.
#[derive(Default)]
pub(super) struct Plugged {
    /// Made in the first frame, on the panel's API.
    feed: Option<Feed<Option<String>, Failed, Changes>>,
    /// The place as the list words it: "usb 3-1.2".
    place: Option<String>,
    /// The list was read.
    is_read: bool,
    /// Why the last read failed.
    failed: Option<String>,
}

impl Plugged {
    /// Takes what the session told of the device of `role` since the last frame. Once per frame; it never blocks.
    pub(super) fn poll(&mut self, ctx: &Context, api: &Api, role: &str) {
        let shows: fn(&ChangeKind) -> bool = |what| matches!(what, ChangeKind::Devices | ChangeKind::Roles);
        let feed = self.feed.get_or_insert_with(|| following(api.clone(), shows));
        let read = || {
            let role = role.to_owned();
            run(api, Spec::read("hub.devices"), move |caller| place_of(caller, role.clone()))
        };
        for place in feed.poll(ctx, read).into_iter().flatten() {
            (self.place, self.is_read, self.failed) = (place, true, None);
        }
        if let Some(why) = failed_read(feed, ctx, RETRY) {
            self.failed = Some(why);
        }
    }

    /// The name of the line that shows the place, and the place: its bus and ports on USB, in the list's words elsewhere.
    pub(super) fn line(&self) -> (&'static str, Option<String>) {
        let place = self.place.as_deref();
        match place.map(|place| (place, place.strip_prefix(USB))) {
            Some((_, Some(path))) => ("USB path", Some(path.to_owned())),
            Some((place, None)) => ("place", Some(place.to_owned())),
            None => ("USB path", None),
        }
    }

    /// How the line stands while the device stands as `device`.
    pub(super) fn state(&self, device: State) -> State {
        match (&self.failed, device) {
            (Some(why), State::Ready) => State::not_now(why.clone()),
            (None, State::Ready) if !self.is_read => State::unread("The device list is not read yet."),
            (None, State::Ready) if self.place.is_none() => State::not_now("The device list does not say where it is."),
            (_, device) => device,
        }
    }
}

/// Where the device of `role` is plugged in; `None` where the list does not say, and in a session without a device list.
async fn place_of(caller: Caller, role: String) -> Result<Option<String>, Failed> {
    let devices = match caller.hub().devices(&caller.cx()).await {
        Ok(devices) => devices.into_inner(),
        Err(CallError::Api(HubError::NoHub)) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let ours = devices.into_iter().find(|device| device.role.as_ref().is_some_and(|of| of.0.as_str() == role));
    let place = ours.map(|device| device.location.into_inner());
    Ok(place.filter(|place| !place.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(place: Option<&str>) -> Plugged {
        Plugged {
            place: place.map(str::to_owned),
            is_read: true,
            ..Plugged::default()
        }
    }

    #[test]
    fn a_port_is_a_usb_path_and_an_address_is_not() {
        assert_eq!(read(Some("usb 3-1.2")).line(), ("USB path", Some("3-1.2".to_owned())));
        assert_eq!(read(Some("ws://bench:8080")).line(), ("place", Some("ws://bench:8080".to_owned())));
        assert_eq!(read(None).line(), ("USB path", None));
    }

    #[test]
    fn a_dash_says_why_there_is_no_place() {
        assert!(matches!(Plugged::default().state(State::Ready), State::Unread(_)));
        assert!(matches!(read(None).state(State::Ready), State::NotNow(_)));
        assert_eq!(read(Some("usb 3-1")).state(State::Ready), State::Ready);
        assert!(
            matches!(read(None).state(State::gone("left")), State::Gone(_)),
            "a device that left says that first"
        );
    }
}
