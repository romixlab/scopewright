//! What a session's sources are called: by the name the person gave the device (REC-1), a sound card without one by its
//! own name, any other device by its role.

use crate::process::Process;
use std::collections::BTreeMap;
use sw_devices::SOUND_KEY_PREFIX;
use sw_recording::sources::SOUND_SOURCE;
use sw_session_api::{SOURCE_NAME_MAX, SourceInfoOwned};
use ww_api::prelude::MaxLen;

/// What the device under a role is called.
struct Called {
    name: String,
    is_card: bool,
}

/// Names each of `sources` whose device has a name. A sound card has one input, which is called as the card is; the
/// others keep their path after the device's name.
pub(crate) fn name(process: &Process, sources: &mut [SourceInfoOwned]) {
    let called = called(sw_recording::hub::devices(process));
    for source in sources {
        let Some(device) = called.get(source.source.role.0.as_str()) else {
            continue;
        };
        let path = source.source.path.as_str();
        let name = if device.is_card && path == SOUND_SOURCE {
            device.name.clone()
        } else {
            format!("{} {path}", device.name)
        };
        source.name = MaxLen::new(sw_actors::clipped(&name, SOURCE_NAME_MAX)).expect("clipped to SOURCE_NAME_MAX");
    }
}

/// The devices with a name, by role; two of one name have their role behind it.
fn called(devices: Vec<sw_recording::hub::Listed>) -> BTreeMap<String, Called> {
    let named = devices.into_iter().filter_map(|(found, label, role, _)| {
        let is_card = found.key.starts_with(SOUND_KEY_PREFIX);
        let name = label.or_else(|| (is_card && !found.product.is_empty()).then_some(found.product))?;
        Some((role?, Called { name, is_card }))
    });
    let mut called: BTreeMap<String, Called> = named.collect();
    let mut times: BTreeMap<String, bool> = BTreeMap::new();
    for device in called.values() {
        times.entry(device.name.clone()).and_modify(|again| *again = true).or_insert(false);
    }
    for (role, device) in &mut called {
        if times.get(&device.name).is_some_and(|again| *again) {
            device.name = format!("{} ({role})", device.name);
        }
    }
    called
}
