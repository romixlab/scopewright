//! What a client refused a device for its versions, as the session says it: which side is older, and by what (DEV-36).

use crate::port::FirmwareMismatch;
use core::cmp::Ordering;
use sw_api::sw_devices_api::{OlderSide, SpokenLayer, SpokenVersion};
use wire_weaver_client::Error;
use ww_firmware_info::VersionOwned;

/// The mismatch `error` tells of; `None` for every other cause.
pub(crate) fn of(error: &Error) -> Option<FirmwareMismatch> {
    match error {
        Error::IncompatibleGeneration { layer, device, host } => Some(FirmwareMismatch {
            layer: layer_of(layer)?,
            firmware: SpokenVersion::Generation { number: *device },
            app: SpokenVersion::Generation { number: *host },
            older: older(device.cmp(host)),
        }),
        // Only firmware from before the generations is refused so.
        Error::IncompatibleLinkVersion { device, host } => Some(FirmwareMismatch {
            layer: SpokenLayer::Link,
            firmware: release_in(device),
            app: release_in(host),
            older: OlderSide::Firmware,
        }),
        // Another API is another device, not another version.
        Error::IncompatibleDeviceProtocol { device, host, .. } if device.crate_id != host.crate_id => None,
        Error::IncompatibleDeviceProtocol { device, device_wire, host, host_wire, .. } => Some(match device_wire {
            Some(wire) => FirmwareMismatch {
                layer: SpokenLayer::Api,
                firmware: SpokenVersion::Wire { line: wire.line.0, revision: wire.revision.0 },
                app: SpokenVersion::Wire { line: host_wire.line.0, revision: host_wire.revision.0 },
                older: older(wire.line.0.cmp(&host_wire.line.0)),
            },
            // Only firmware from before the wire versions does not tell its own.
            None => FirmwareMismatch {
                layer: SpokenLayer::Api,
                firmware: release(&device.version),
                app: release(&host.version),
                older: OlderSide::Firmware,
            },
        }),
        _ => None,
    }
}

/// The layer of a generation, as wire_weaver names it.
fn layer_of(name: &str) -> Option<SpokenLayer> {
    Some(match name {
        "framer" => SpokenLayer::Framer,
        "link" => SpokenLayer::Link,
        "shrink_wrap" => SpokenLayer::WireFormat,
        "API model" => SpokenLayer::ApiModel,
        _ => return None,
    })
}

/// The older side, by how the firmware's version compares to the app's.
fn older(firmware: Ordering) -> OlderSide {
    match firmware {
        Ordering::Less => OlderSide::Firmware,
        Ordering::Greater => OlderSide::App,
        Ordering::Equal => OlderSide::Untold,
    }
}

fn release(version: &VersionOwned) -> SpokenVersion {
    SpokenVersion::Release {
        major: version.major.0,
        minor: version.minor.0,
        patch: version.patch.0,
    }
}

/// The release a text starts with: "0.4.1" of "0.4.1 (before the hello)".
fn release_in(text: &str) -> SpokenVersion {
    let mut numbers = text.split_whitespace().next().unwrap_or_default().split('.').map(str::parse);
    match (numbers.next(), numbers.next(), numbers.next(), numbers.next()) {
        (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch)), None) => SpokenVersion::Release { major, minor, patch },
        _ => SpokenVersion::Untold,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire_weaver_client::ww_version::{FullVersionOwned, WireVersion};

    /// The refusal of a device of API `device` 0.7.0 on wire version `wire`, by an app of `dongle_api` 0.13.0 on w4.7.
    fn other_api(device: &str, wire: Option<WireVersion>) -> Error {
        let version = |name: &str, minor| Box::new(FullVersionOwned::new(name.to_owned(), VersionOwned::new(0, minor, 0)));
        Error::IncompatibleDeviceProtocol {
            device: version(device, 7),
            device_wire: wire,
            host: version("dongle_api", 13),
            host_wire: WireVersion::new(4, 7),
            host_other_wires: Vec::new(),
        }
    }

    #[test]
    fn another_api_line_tells_both_versions_and_the_older_side() {
        let told = |line| {
            let mismatch = of(&other_api("dongle_api", Some(WireVersion::new(line, 1))));
            mismatch.expect("a mismatch").to_string()
        };
        assert_eq!(
            told(2),
            "This app and the device's firmware do not match: of the device's API, the firmware speaks version w2.1 and \
             this app version w4.7. The firmware is older: update the firmware, then connect again."
        );
        let newer = told(5);
        assert!(newer.ends_with("This app is older: update the app, then connect again."), "{newer}");
    }

    #[test]
    fn an_api_from_before_the_wire_versions_tells_its_release() {
        let mismatch = of(&other_api("dongle_api", None)).expect("a mismatch");
        assert_eq!(mismatch.layer, SpokenLayer::Api);
        assert_eq!(mismatch.firmware, SpokenVersion::Release { major: 0, minor: 7, patch: 0 });
        assert_eq!(mismatch.app, SpokenVersion::Release { major: 0, minor: 13, patch: 0 });
        assert_eq!(mismatch.older, OlderSide::Firmware);
    }

    #[test]
    fn another_api_is_another_device() {
        assert_eq!(of(&other_api("scale_api", Some(WireVersion::new(2, 1)))), None);
    }

    fn generation(layer: &'static str, device: u8, host: u8) -> String {
        let mismatch = of(&Error::IncompatibleGeneration { layer, device, host });
        mismatch.expect("a mismatch").to_string()
    }

    #[test]
    fn older_firmware_is_the_side_to_update() {
        assert_eq!(
            generation("link", 1, 2),
            "This app and the device's firmware do not match: of the WireWeaver link, the firmware speaks version 1 and \
             this app version 2. The firmware is older: update the firmware, then connect again."
        );
    }

    #[test]
    fn an_older_app_is_the_side_to_update() {
        for layer in ["framer", "link", "shrink_wrap", "API model"] {
            let told = generation(layer, 3, 2);
            assert!(told.ends_with("This app is older: update the app, then connect again."), "{told}");
        }
    }

    #[test]
    fn firmware_from_before_the_generations_tells_its_release() {
        let error = Error::IncompatibleLinkVersion {
            device: "0.4.1 (before the hello)".to_owned(),
            host: "0.20.0".to_owned(),
        };
        let mismatch = of(&error).expect("a mismatch");
        assert_eq!(mismatch.firmware, SpokenVersion::Release { major: 0, minor: 4, patch: 1 });
        assert_eq!(mismatch.app, SpokenVersion::Release { major: 0, minor: 20, patch: 0 });
        assert_eq!(mismatch.older, OlderSide::Firmware);
    }

    #[test]
    fn a_text_without_a_release_tells_none() {
        for text in ["", "new", "1.2", "1.2.3.4", "1.2.x"] {
            assert_eq!(release_in(text), SpokenVersion::Untold, "{text}");
        }
    }

    #[test]
    fn other_causes_are_no_mismatch() {
        assert_eq!(of(&Error::Timeout), None);
        assert_eq!(of(&Error::UnknownPeerFormat { kind: 4, bytes: vec![1] }), None);
    }
}
