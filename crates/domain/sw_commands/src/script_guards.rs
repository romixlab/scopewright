//! Holds of the scripts on the open devices (SCR-10).

use crate::process::Process;
use core::time::Duration;
use std::sync::{Arc, Weak};
use sw_devices::{HoldEnd, HoldRefused, LevelHold};
use sw_script::{Guard, GuardEnd, GuardWrite, Guards, NotHeld, RefusedValue, Taken};
use sw_session_host::lock::locked;
use wire_weaver::call::BoxFuture;

/// The ids before those of a device's own API: the devices, the device's index, and its API in the mount.
const DEVICE_IDS: usize = 3;

/// Takes levels of the devices this app has open. The app keeps its runs, and they keep this: so it does not keep the app.
pub(crate) struct DeviceGuards(pub(crate) Weak<Process>);

impl Guards for DeviceGuards {
    fn take(&self, ids: &[u32]) -> BoxFuture<'static, Result<Taken, NotHeld>> {
        let Some(app) = self.0.upgrade() else {
            // a run holds the app through its commands, so it is over
            return Box::pin(core::future::ready(Err(NotHeld::Refused("the app ends".to_owned()))));
        };
        let port = locked(&app.hub).clone();
        // a level is held by its path in the device's own API, which a slot's is not (DEV-40)
        let device = ids.get(1).filter(|at| app.devices.inner_at(**at).is_none());
        let key = device.and_then(|at| crate::gate::seat(&app, *at)).and_then(|(_, key)| key);
        let (Some(port), Some(key), Some((before, level))) = (port, key, ids.split_at_checked(DEVICE_IDS)) else {
            // no device of the hub: nothing to hold it by
            return Box::pin(core::future::ready(Err(NotHeld::Unsupported)));
        };
        let before = before.to_vec();
        let held = port.hold(&key, level);
        Box::pin(async move {
            let held = held.await.map_err(|refused| match refused {
                HoldRefused::Unsupported => NotHeld::Unsupported,
                HoldRefused::Refused(why) => NotHeld::Refused(why),
            })?;
            let at_close = held
                .at_close
                .into_iter()
                .map(|(ids, value)| GuardWrite { ids: before.iter().copied().chain(ids).collect(), value });
            Ok(Taken {
                at_close: at_close.collect(),
                no_leave: held.no_leave.map(str::to_owned),
                guard: Arc::new(DeviceGuard(held.hold)),
            })
        })
    }
}

/// A hold, its writes counted from the root of the app's API.
struct DeviceGuard(LevelHold);

impl Guard for DeviceGuard {
    fn every(&self) -> Duration {
        self.0.every()
    }

    fn sign(&self) {
        self.0.sign();
    }

    fn check(&self) -> Result<(), String> {
        self.0.check()
    }

    fn values(&self, writes: Vec<GuardWrite>) -> BoxFuture<'static, Result<Vec<RefusedValue>, String>> {
        let own = |write: GuardWrite| (write.ids.get(DEVICE_IDS..).unwrap_or_default().to_vec(), write.value);
        let kept = self.0.values(writes.into_iter().map(own).collect());
        Box::pin(async move {
            let refused = kept.await?.into_iter();
            Ok(refused.map(|refused| RefusedValue { index: refused.index, why: refused.why }).collect())
        })
    }

    fn end(&self, how: GuardEnd) -> BoxFuture<'static, Result<(), String>> {
        self.0.end(match how {
            GuardEnd::Closed => HoldEnd::Closed,
            GuardEnd::Lost => HoldEnd::Lost,
            GuardEnd::Leave => HoldEnd::Leave,
        })
    }
}
