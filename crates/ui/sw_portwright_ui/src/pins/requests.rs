//! The requests of the panel: what each asks of the dongle, and the words that say it was done.

use super::{DATA, DETECT, ORIENTATION, PULLUPS, ROUTE_USB, VIO, written};
use portwright_api::{DataPath, Orientation, TargetLevel, VioError};
use sw_device_panels::DevicePanel;
use sw_panels::Failed;
use sw_portwright::pins::{Pins, found};
use sw_portwright::words;
use ww_si::Volt;

/// Connects or cuts the USB data lines of the plug.
pub(super) fn data(device: &mut DevicePanel<Pins>, data: DataPath) {
    device.send(DATA, move |device| async move {
        device.set("plug.data", &data).await.map_err(words::told_plain)?;
        Ok::<_, Failed>(match data {
            DataPath::Connected => "USB data is connected.".to_owned(),
            DataPath::Cut => "USB data is cut.".to_owned(),
        })
    });
}

/// Takes this side of the plug as the first.
pub(super) fn orientation(device: &mut DevicePanel<Pins>, orientation: Orientation) {
    device.send(ORIENTATION, move |device| async move {
        device.set("plug.orientation", &orientation).await.map_err(words::told_plain)?;
        Ok::<_, Failed>("The next session on the SBU pins uses that side.".to_owned())
    });
}

/// Calls the method `name`, which lets go of pins; `done` says that it did.
pub(super) fn let_go(device: &mut DevicePanel<Pins>, name: &'static str, done: &'static str) {
    device.send(name, move |device| async move {
        device.call::<_, ()>(name, &()).await.map_err(words::told_plain)?;
        Ok::<_, Failed>(done.to_owned())
    });
}

/// Puts the SBU lines on the hub, as USB.
pub(super) fn route_usb(device: &mut DevicePanel<Pins>) {
    device.send(ROUTE_USB, |device| async move {
        device.call::<_, ()>("sbu.route_usb", &true).await.map_err(words::told_plain)?;
        Ok::<_, Failed>("The SBU pins carry USB.".to_owned())
    });
}

/// Switches the pull-ups of the SBU lines.
pub(super) fn pullups(device: &mut DevicePanel<Pins>, on: bool) {
    device.send(PULLUPS, move |device| async move {
        device.set("sbu.pullups", &on).await.map_err(words::told_plain)?;
        let done = if on { "The pull-ups are on." } else { "The pull-ups are off." };
        Ok::<_, Failed>(done.to_owned())
    });
}

/// Sets the signal level; 0 switches it off.
pub(super) fn vio(device: &mut DevicePanel<Pins>, level: Volt) {
    device.send(VIO, move |device| async move {
        device.write::<_, VioError>("vio.level", &level).await.map_err(words::told)?;
        let volts = level.to_f64();
        let is_on = volts > 0.0;
        Ok::<_, Failed>(if is_on {
            format!("VIO goes to {}.", written(Some(volts)))
        } else {
            "VIO goes off.".to_owned()
        })
    });
}

/// Measures the target's level and takes it.
pub(super) fn detect(device: &mut DevicePanel<Pins>) {
    device.send(DETECT, |device| async move {
        let target = device.ask::<_, TargetLevel, VioError>("vio.detect", &()).await.map_err(words::told)?;
        Ok::<_, Failed>(found(&target))
    });
}
