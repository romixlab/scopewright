//! The levels scripts arm on the open devices (SCR-10).

use crate::process::Process;
use core::time::Duration;
use std::sync::{Arc, Weak};
use sw_devices::{ArmEnd, ArmRefused, HubPort, LevelArming};
use sw_script::{Guard, GuardEnd, GuardLost, Guards, NotArmed, OwnValue, OwnValues, Taken};
use sw_session_host::lock::locked;
use wire_weaver::call::BoxFuture;

/// The ids before those of a device's own API: the devices, the device's index, and its API in the mount.
const DEVICE_IDS: usize = 3;
/// Why nothing is armed on what is no device of the hub.
const ARMS_NOTHING: &str = "it is reached in a way that arms nothing";

/// Arms levels of the devices this app has open. The app keeps its runs, and they keep this: so it does not keep the app.
pub(crate) struct DeviceGuards(pub(crate) Weak<Process>);

/// The port to an open device and its key there.
type Reached = (Arc<dyn HubPort>, String);

/// The device of the hub `ids` lead into; `None` for any other.
fn reached(app: &Arc<Process>, ids: &[u32]) -> Option<Reached> {
    let port = locked(&app.hub).clone()?;
    // a level is armed by its path in the device's own API, which a slot's is not (DEV-40)
    let device = ids.get(1).filter(|at| app.devices.inner_at(**at).is_none())?;
    let (_, key) = crate::gate::seat(app, *device)?;
    Some((port, key?))
}

impl Guards for DeviceGuards {
    fn take(&self, ids: &[u32]) -> BoxFuture<'static, Result<Taken, NotArmed>> {
        let Some(app) = self.0.upgrade() else {
            // a run holds the app through its commands, so it is over
            return Box::pin(core::future::ready(Err(NotArmed::Refused("the app ends".to_owned()))));
        };
        let (Some((port, key)), Some((_, level))) = (reached(&app, ids), ids.split_at_checked(DEVICE_IDS)) else {
            return Box::pin(core::future::ready(Err(NotArmed::Unguarded(ARMS_NOTHING.to_owned()))));
        };
        let armed = port.arm(&key, level);
        Box::pin(async move {
            let armed = armed.await.map_err(|refused| match refused {
                ArmRefused::Unguarded(why) => NotArmed::Unguarded(why),
                ArmRefused::Refused(why) => NotArmed::Refused(why),
            })?;
            Ok(Taken {
                not_guarded: armed.not_guarded,
                no_leave: armed.no_leave.map(str::to_owned),
                guard: Arc::new(DeviceGuard(armed.arming)),
            })
        })
    }

    fn own_values(&self, ids: &[u32]) -> Result<OwnValues, String> {
        let app = self.0.upgrade().ok_or("the app ends")?;
        let (port, key) = reached(&app, ids).ok_or(ARMS_NOTHING)?;
        let (before, property) = ids.split_at_checked(DEVICE_IDS).ok_or(ARMS_NOTHING)?;
        let own = port.own_values(&key, property)?;
        Ok(OwnValues {
            level: before.iter().copied().chain(own.level).collect(),
            at_loss: value_of(own.at_loss),
            at_close: value_of(own.at_close),
        })
    }
}

fn value_of(own: sw_devices::OwnValue) -> OwnValue {
    match own {
        sw_devices::OwnValue::Nothing => OwnValue::Nothing,
        sw_devices::OwnValue::Value(value) => OwnValue::Value(value),
        sw_devices::OwnValue::NotKnown(why) => OwnValue::NotKnown(why),
    }
}

/// An armed level.
struct DeviceGuard(LevelArming);

impl Guard for DeviceGuard {
    fn every(&self) -> Duration {
        self.0.every()
    }

    fn ping(&self) {
        self.0.ping();
    }

    fn check(&self) -> Result<(), GuardLost> {
        self.0.check().map_err(|lost| GuardLost { why: lost.why, is_safe: lost.is_safe })
    }

    fn end(&self, how: GuardEnd) -> BoxFuture<'static, Result<(), String>> {
        self.0.end(match how {
            GuardEnd::Closed => ArmEnd::Closed,
            GuardEnd::Lost => ArmEnd::Lost,
            GuardEnd::Leave => ArmEnd::Leave,
        })
    }
}
