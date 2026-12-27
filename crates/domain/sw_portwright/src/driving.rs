//! What a dongle powers or drives at the moment: what stops once it leaves, as for a firmware update (DEV-4).

use portwright_api::{PdSource, VbusState};
use sw_tree::typed::Device;
use wire_weaver::call::Error;
use ww_gpio::Mode;

const RELAY: &str = "header.relay";
const PD_SOURCE: &str = "plug.pd.source";

/// The parts that power or drive something, each with its name for a person.
const PARTS: [(&str, &str); 4] = [
    ("plug.vbus", "plug VBUS"),
    ("header.vbus_sw", "header VBUS"),
    (RELAY, "the relay"),
    (PD_SOURCE, "the USB PD source"),
];

/// What `device` powers and drives now, in words: "plug VBUS", "the relay", "2 GPIO pins". A part the device has not is
/// left out.
///
/// # Errors
///
/// The gate's or the device's refusal of a read, or a value this version cannot read.
pub async fn driven(device: &Device) -> Result<Vec<String>, Error> {
    let mut driven = Vec::new();
    for (name, what) in PARTS {
        if device.has(name) && is_on(device, name).await? {
            driven.push(what.to_owned());
        }
    }
    match driving_pins(device).await? {
        0 => {}
        1 => driven.push("1 GPIO pin".to_owned()),
        pins => driven.push(format!("{pins} GPIO pins")),
    }
    Ok(driven)
}

/// Whether the part `name` of [PARTS] is on.
async fn is_on(device: &Device, name: &str) -> Result<bool, Error> {
    match name {
        RELAY => device.read(name).await,
        PD_SOURCE => Ok(!matches!(device.read(name).await?, PdSource::Off)),
        // a state of a later version may be on
        _ => Ok(!matches!(
            device.read(name).await?,
            VbusState::Off | VbusState::TimeUp | VbusState::Fault | VbusState::Tripped(_)
        )),
    }
}

/// How many GPIO pins drive a level.
// spirit-level: allow(exact-units-plain-number) only told in words
async fn driving_pins(device: &Device) -> Result<u32, Error> {
    if !device.has("gpio[0].pin[0].mode") {
        return Ok(0);
    }
    let mut pins = 0;
    for bank in device.indices("gpio").await? {
        for pin in device.indices(&format!("gpio[{bank}].pin")).await? {
            let mode: Mode = device.call(&format!("gpio[{bank}].pin[{pin}].mode"), &()).await?;
            pins += u32::from(mode.is_driving());
        }
    }
    Ok(pins)
}
