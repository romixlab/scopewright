//! The demo's pretend dongle (PLAT-10): plugged in on the person's `session.demo`, connected as any device, moved on by
//! the session's clock, and unplugged with the last demo session.
//!
//! Each demo session holds a [Stay]. While one lives a task moves the dongle's time on with the clock; the task ends
//! by itself after the last one is dropped.

use crate::host::{DemoHost, DemoSession, SessionOf, Stays};
use crate::marks;
use std::sync::{Arc, Weak};
use sw_api_types::SessionTime;
use sw_devices::{DemoDevice, DemoPlug};
use sw_recording::{RecordHost, hub};
use sw_session_api::SessionError;
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};
use ww_si::{Millis, Nanos};

/// The name of the task that moves the dongle's time on.
const CLOCK_TASK: &str = "sw-demo-dongle";
/// The time between two moves of the dongle's clock: short enough that its curves look alive.
const STEP: Nanos<i64> = Nanos::new(50_000_000);
/// The most time one move makes up for: after a PC's sleep the dongle goes on where it was.
const CATCH_UP_MAX: Millis<u32> = Millis::new(1_000);

/// The dongle's stay in the process: dropping it unplugs it and takes its role off the bench.
struct Stay<H: DemoHost> {
    /// `None` once it is unplugged.
    plug: Option<DemoPlug>,
    process: Weak<H>,
}

impl<H: DemoHost> Drop for Stay<H> {
    fn drop(&mut self) {
        let Some(plug) = self.plug.take() else { return };
        let key = plug.key().to_owned();
        let process = self.process.upgrade();
        if let Some(process) = &process {
            process.devices().close(&key);
        }
        let role = process.as_ref().and_then(|process| hub::role_of(&**process, &key));
        drop(plug);
        if let (Some(process), Some(role)) = (process, role)
            && let Err(error) = hub::forget(&process, &role)
        {
            marks::not_mounted(&error);
        }
    }
}

/// Plugs the pretend dongle in for `session` and connects it; does nothing where the devices' port has none.
pub(crate) async fn plug_in<H: DemoHost>(process: &Arc<H>, session: &SessionOf<H>) -> Result<(), CallError<SessionError>> {
    let Some(port) = locked(process.hub()).clone() else { return Ok(()) };
    let Some(plug) = port.plug_demo().await? else { return Ok(()) };
    let (stay, fresh) = {
        let mut staying = locked(process.staying());
        match staying.as_ref().and_then(Weak::upgrade) {
            Some(stay) => (stay, None),
            None => {
                let device = plug.device();
                let stay: Arc<Stays> = Arc::new(Stay { plug: Some(plug.clone()), process: Arc::downgrade(process) });
                *staying = Some(Arc::downgrade(&stay));
                (stay, Some(device))
            }
        }
    };
    // Held first: whatever fails below, the dongle goes with the session.
    let before = locked(session.dongle()).replace(stay);
    drop(before);
    let Some(device) = fresh else { return Ok(()) };
    let clock = Arc::clone(RecordHost::clock(&**process));
    RecordHost::tasks(&**process)
        .spawn(CLOCK_TASK, Box::pin(run(clock, device)))
        .map_err(|error| Error::unavailable(format!("the demo's dongle did not start: {error}")))?;
    hub::connect_found(process, port.as_ref(), plug.key())
        .await
        .map_err(|error| Error::unavailable(format!("the demo's dongle did not connect: {error}")).into())
}

/// Lets go of the dongle `session` holds, if any. Call it with no lock held: the last one unplugs it.
pub fn let_go(session: &impl DemoSession) {
    let stay = locked(session.dongle()).take();
    drop(stay);
}

/// Moves `device` on with `clock` until it is unplugged or fails.
pub(crate) async fn run(clock: Arc<dyn sw_session_host::Clock>, device: Weak<dyn DemoDevice>) {
    let mut last = clock.now();
    loop {
        clock.sleep_until(SessionTime::new(Nanos::new(last.raw() + STEP.get()))).await;
        let Some(device) = device.upgrade() else { return };
        let (by, now) = since(last, clock.now());
        if let Err(error) = device.advance(by).await {
            return marks::demo_failed("its dongle stopped", &error);
        }
        last = now;
    }
}

/// The whole milliseconds from `last` to `now`, at most [CATCH_UP_MAX], and the time they reach: the rest of a
/// millisecond counts next time.
fn since(last: SessionTime, now: SessionTime) -> (Millis<u32>, SessionTime) {
    const MILLI: Nanos<i64> = Nanos::new(1_000_000);
    let millis = (now.raw() - last.raw()).max(0) / MILLI.get();
    match u32::try_from(millis).map(Millis::new) {
        Ok(by) if by <= CATCH_UP_MAX => (by, SessionTime::new(Nanos::new(last.raw() + millis * MILLI.get()))),
        _ => (CATCH_UP_MAX, now),
    }
}

#[cfg(test)]
mod tests {
    use super::{CATCH_UP_MAX, since};
    use sw_api_types::SessionTime;
    use ww_si::{Millis, Nanos};

    #[test]
    fn a_long_sleep_is_not_made_up_for() {
        let at = |nanos| SessionTime::new(Nanos::new(nanos));
        assert_eq!(since(at(0), at(50_400_000)), (Millis::new(50), at(50_000_000)), "the rest counts next time");
        assert_eq!(since(at(0), at(3_600_000_000_000)), (CATCH_UP_MAX, at(3_600_000_000_000)));
    }
}
