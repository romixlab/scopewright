//! The clock of a device while its streams are recorded, read again and again so that its drift is followed (DEV-6).

use logweaver_marks::Text;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::SessionSpan;
use sw_capture::{ClockFollower, DeviceClock, Tick};
use sw_devices::{ClockError, device_time};
use sw_session_host::lock::locked;
use sw_session_host::{Clock, Tasks};
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath;

/// What the background work that follows a device's clock is called.
const FOLLOWER: &str = "sw-device-clock";

/// The time between two readings: a crystal 50 ppm off drifts half a millisecond in it.
const EVERY: SessionSpan = SessionSpan::new(10_000_000_000);

/// A device's clock, shared by the streams recorded from it.
pub struct FollowedClock {
    role: String,
    device: Arc<dyn ByPath>,
    /// The method that tells the device's time.
    path: Vec<u32>,
    host: Arc<dyn Clock>,
    /// `None` while the device told no time.
    follower: Mutex<Option<ClockFollower>>,
}

impl FollowedClock {
    /// The clock of `device` under `role`, told by the method at `path` and not read yet.
    pub fn new(role: &str, device: &Arc<dyn ByPath>, path: &[u32], host: &Arc<dyn Clock>) -> Self {
        Self {
            role: role.to_owned(),
            device: device.clone(),
            path: path.to_vec(),
            host: host.clone(),
            follower: Mutex::default(),
        }
    }

    /// The clock as last read.
    pub fn now(&self) -> Option<DeviceClock> {
        locked(&self.follower).as_ref().map(ClockFollower::clock)
    }

    /// Reads the clock at the start of a stream. When the device does not answer, its earlier clock is forgotten, as
    /// it may have started anew: items are placed at their arrival then.
    pub async fn read_anew(&self, cx: &CallContext) {
        if let Err(error) = self.read(cx).await {
            *locked(&self.follower) = None;
            no_clock(&self.role, &error);
        }
    }

    async fn read(&self, cx: &CallContext) -> Result<(), ClockError> {
        let sent = self.host_now();
        let time = device_time(&*self.device, cx, &self.path).await?;
        let answered = self.host_now();
        let mut follower = locked(&self.follower);
        match follower.as_mut() {
            // A reading that tells nothing leaves the clock as it is.
            Some(follower) => {
                follower.read(time, sent, answered);
            }
            None => *follower = DeviceClock::read(time, sent, answered).map(ClockFollower::new),
        }
        Ok(())
    }

    fn host_now(&self) -> Tick {
        Tick(self.host.now().raw())
    }
}

/// Reads `clock` from now on as long as a stream holds it, on `tasks`.
pub fn follow(clock: &Arc<FollowedClock>, cx: CallContext, tasks: &dyn Tasks) {
    let work = followed(Arc::downgrade(clock), clock.host.clone(), cx);
    if let Err(error) = tasks.spawn(FOLLOWER, Box::pin(work)) {
        not_followed(&clock.role, &error);
    }
}

async fn followed(clock: Weak<FollowedClock>, host: Arc<dyn Clock>, cx: CallContext) {
    loop {
        let due = host.now() + EVERY;
        host.sleep_until(due).await;
        let Some(clock) = clock.upgrade() else { return };
        if host.now() < due {
            // The host could not sleep: the readings would follow each other without a pause.
            not_followed(&clock.role, &"the host has no timer");
            return;
        }
        // A device that is away tells no time: the next reading comes when it is back, or before its streams open.
        clock.read(&cx).await.ok();
    }
}

/// The device under `role` did not tell its time because of `error`: its items are placed at their arrival.
fn no_clock(role: &str, error: &ClockError) {
    logweaver_marks::warn!(
        name: "record.no_clock",
        "{role} is recorded at arrival times: {error}",
        role: str = role,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The drift of the device under `role` is not followed because of `error`.
fn not_followed(role: &str, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "record.clock_not_followed",
        "the drift of the clock of {role} is not followed: {error}",
        role: str = role,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use sw_api_types::SessionTime;
    use tokio::time::Instant;
    use wire_weaver::by_path::{PathAnswer, PathOp, encode};
    use wire_weaver::call::{BoxFuture, Error, ItemStream};
    use wire_weaver::slot::{MountBackend, MountCell};
    use wire_weaver::ww_api::mount::MountPresenceOwned;
    use ww_self::ApiBundleOwned;
    use ww_si::{Nanos, Second};

    /// The session clock on tokio's clock, which the tests pause.
    struct Paused(Instant);

    impl Paused {
        fn nanos(&self) -> i64 {
            i64::try_from(self.0.elapsed().as_nanos()).expect("a short test")
        }
    }

    impl Clock for Paused {
        fn now(&self) -> SessionTime {
            SessionTime::new(Nanos::new(self.nanos()))
        }

        fn wall_zero(&self) -> Tick {
            Tick(0)
        }

        fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
            let nanos = u64::try_from(at.raw()).expect("after the start");
            Box::pin(tokio::time::sleep_until(self.0 + Duration::from_nanos(nanos)))
        }
    }

    /// What a clock 100 ppm too fast, started with the host's, tells at `host`.
    fn fast(host: i64) -> i64 {
        host + host / 10_000
    }

    /// A device of a [fast] clock and nothing else.
    struct Ticking {
        host: Arc<Paused>,
        silent: AtomicBool,
    }

    impl ByPath for Ticking {
        fn api(&self) -> Option<Arc<ApiBundleOwned>> {
            None
        }

        fn request<'a>(&'a self, _cx: &'a CallContext, _path: &'a [u32], _op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
            let micros = u64::try_from(fast(self.host.nanos()) / 1_000).expect("after the boot");
            let answer = if self.silent.load(Ordering::Relaxed) {
                Err(Error::unavailable("silent"))
            } else {
                encode(&Second::micro(micros)).map(PathAnswer::Bytes)
            };
            Box::pin(core::future::ready(answer))
        }
    }

    impl MountBackend for Ticking {
        fn presence(&self) -> MountPresenceOwned {
            MountPresenceOwned::Absent
        }

        fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
            Box::pin(futures_lite::stream::pending())
        }
    }

    /// The device and its clock, not read yet.
    fn ticking() -> (Arc<Ticking>, Arc<FollowedClock>) {
        let host = Arc::new(Paused(Instant::now()));
        let device = Arc::new(Ticking { host: host.clone(), silent: AtomicBool::new(false) });
        let cell = Arc::new(MountCell::new());
        cell.mount(device.clone());
        let cell: Arc<dyn ByPath> = cell;
        let host: Arc<dyn Clock> = host;
        (device, Arc::new(FollowedClock::new("pw0", &cell, &[1], &host)))
    }

    #[tokio::test(start_paused = true)]
    async fn the_drift_is_followed_while_a_stream_holds_the_clock() {
        let (device, clock) = ticking();
        let cx = CallContext::local();
        clock.read_anew(&cx).await;
        let work = tokio::spawn(followed(Arc::downgrade(&clock), clock.host.clone(), cx));
        tokio::time::sleep(Duration::from_secs(65)).await;
        let at = device.host.nanos();
        let off = clock.now().expect("read").followed(Tick(fast(at))).0 - at;
        assert!(off.abs() < 100_000, "off by {off} ns, where the drift alone makes 6.5 ms");

        drop(clock);
        tokio::time::timeout(Duration::from_secs(20), work)
            .await
            .expect("it ends with the last stream")
            .expect("no panic");
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_that_comes_back_without_a_time_has_no_clock() {
        let (device, clock) = ticking();
        let cx = CallContext::local();
        clock.read_anew(&cx).await;
        assert!(clock.now().is_some());
        device.silent.store(true, Ordering::Relaxed);
        clock.read_anew(&cx).await;
        assert_eq!(clock.now(), None, "its earlier clock may be of another boot");
    }
}
