//! The devices that may be the one a recording waits for, on another port (REC-19).

use crate::model::Shown;
use sw_api::sw_api_types::DeviceKeyOwned;
use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceState, SOUND_KEY_PREFIX};

/// A device that may be the one a recording waits for, on another port.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Offer {
    pub(crate) device: DeviceKeyOwned,
    /// The device and where it is: "UMC202HD 192k, audio1 (usb 3-2)".
    pub(crate) what: String,
}

/// The devices that may be the one of `role` on another port.
pub(crate) fn offers(shown: &Shown, role: &str) -> Vec<Offer> {
    let Some(missing) = shown.devices.get(role) else {
        return Vec::new();
    };
    let records = |other: &str| shown.recorded.iter().any(|key| key.role == other);
    let may_be = |device: &&DeviceInfoOwned| may_be(device, (role, missing.product.as_str()), records);
    shown.listed.iter().filter(may_be).map(Offer::of).collect()
}

/// Whether `device` may be the missing one of `role`, of `product`; `records` tells the roles that record.
fn may_be(device: &DeviceInfoOwned, (role, product): (&str, &str), records: impl Fn(&str) -> bool) -> bool {
    if device.product.as_str() != product || !matches!(device.state, DeviceState::Present | DeviceState::Open) {
        return false;
    }
    let bound = device.role.as_ref().map(|bound| bound.0.as_str());
    if device.key.0.as_str().starts_with(SOUND_KEY_PREFIX) {
        // a card on another port is another device to the hub, and its own port needs no offer
        bound != Some(role) && !bound.is_some_and(records)
    } else {
        // any other device is known by its serial, so it has its role again and only its port is another
        bound == Some(role)
    }
}

impl Offer {
    pub(crate) fn of(device: &DeviceInfoOwned) -> Self {
        let mut what = device.product.as_str().to_owned();
        if let Some(role) = &device.role {
            what = format!("{what}, {}", role.0.as_str());
        }
        if !device.location.is_empty() {
            what = format!("{what} ({})", device.location.as_str());
        }
        Self { device: device.key.clone(), what }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::may_be;
    use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned};
    use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceState};
    use ww_api::prelude::MaxLen;

    /// The device of `key` under `role`, of the product "UMC202HD 192k".
    pub(crate) fn device(key: &str, role: &str) -> DeviceInfoOwned {
        DeviceInfoOwned {
            key: DeviceKeyOwned(MaxLen::new(key.to_owned()).expect("a short key")),
            product: MaxLen::new("UMC202HD 192k".to_owned()).expect("a short product"),
            serial: MaxLen::new(String::new()).expect("empty"),
            api: MaxLen::new(String::new()).expect("empty"),
            state: DeviceState::Present,
            location: MaxLen::new("usb 3-2".to_owned()).expect("a short place"),
            label: None,
            role: Some(RoleOwned(MaxLen::new(role.to_owned()).expect("a short role"))),
            firmware: None,
            route: None,
            holder: None,
            mismatch: None,
        }
    }

    #[test]
    fn only_a_device_that_may_be_the_missing_one_is_offered() {
        let missing = ("audio0", "UMC202HD 192k");
        let free = |_: &str| false;
        let card = device("sound:two", "audio1");
        assert!(may_be(&card, missing, free), "the same product on another port");
        assert!(!may_be(&card, missing, |role| role == "audio1"), "it records itself");
        assert!(!may_be(&card, ("audio0", "Yeti"), free), "another product");
        assert!(!may_be(&device("sound:one", "audio0"), missing, free), "back on its own port");
        let gone = DeviceInfoOwned { state: DeviceState::Gone, ..card };
        assert!(!may_be(&gone, missing, free), "not plugged in");
        let usb = "usb:1209:0001:A";
        assert!(may_be(&device(usb, "audio0"), missing, free), "a serial tells it is the same device");
        assert!(!may_be(&device(usb, "audio1"), missing, free), "another serial is another device");
    }
}
