//! What the devices of the bench send: three recordings made before a job starts, and what comes in while it runs.
//!
//! A fake device sends all it was ever fed to each new recording, so each recording has devices of its own.

use crate::Failed;
use crate::answer::Current;
use crate::looker::{Looker, list, number};
use exact_units::prefix::Rational;
use exact_units::units::{Frame, Minute, Per, Turn};
use exact_units::{Count, Fixed};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use sw_commands::Commands;
use sw_fake_can_bus::FakeCanBus;
use sw_fake_device::FakePortwright;
use ww_can_bus::{CanId, FrameKind, FrameOwned};
use ww_si::Second;

/// The recording with a log, a current and a CAN bus.
pub const FIRST: &str = "first-run";
/// The recording of the current before a change.
pub const OLD: &str = "old-board";
/// The recording of the current after it.
pub const NEW: &str = "new-board";

/// The console the board logs on.
pub const CONSOLE: &str = "console[0].received";
/// The current through the plug.
pub const CURRENT: &str = "plug.current";
/// The frames of the first CAN bus.
pub const FRAMES: &str = "can[0].rx";

/// How often [FIRST] says that a sensor timed out.
pub const ERRORS: u32 = 7;
/// How many frames of [FIRST] the job `can-ids` is to keep.
pub const FRAMES_KEPT: Count<Frame, u32> = Count::new(31);
/// The highest speed the frames of [FIRST] carry.
pub const SPEED_TOP: EngineSpeed = Fixed::new(11_501);
/// How much more current [NEW] draws than [OLD] on average.
pub const MORE_CURRENT: Current = Fixed::new(30_000);
/// The highest current while a job runs.
pub const LIVE_PEAK: Current = Fixed::new(260_000);

/// A speed as the frames of the engine carry it, in quarters of a turn a minute.
pub type EngineSpeed = Fixed<Per<Turn, Minute>, Rational<1, 4>, u16>;

/// Lines and currents of [FIRST].
const STEPS: u32 = 40;
/// Currents of [OLD] and of [NEW].
const COMPARED: u32 = 20;
/// The most a live device is fed: it takes no more than 4,096 items of a stream.
const LIVE_MAX: u32 = 4_000;
/// How often a live device sends.
const LIVE_EVERY: Duration = Duration::from_millis(200);
/// The identifiers of the frames of [FIRST], each with how many there are.
const IDENTIFIERS: [(u16, u32); 6] = [(0x0F0, 10), (0x100, 20), (0x105, 6), (0x10F, 5), (0x110, 9), (0x200, 4)];

/// The devices plugged in now: a dongle under `pw0` and a CAN adapter under `nb0`.
#[derive(Clone)]
pub struct Devices {
    /// The dongle.
    pub dongle: Arc<FakePortwright>,
    /// The CAN adapter.
    pub adapter: Arc<FakeCanBus>,
}

impl Devices {
    /// Plugs new ones in, in place of those there.
    ///
    /// # Errors
    ///
    /// When the app takes no more devices.
    pub fn plug(commands: &Commands) -> Result<Self, Failed> {
        let devices = Self {
            dongle: Arc::new(FakePortwright::new()),
            adapter: Arc::new(FakeCanBus::new()),
        };
        commands.unmount("pw0");
        commands.unmount("nb0");
        commands.mount("pw0", devices.dongle.clone()).map_err(Failed::at("no dongle"))?;
        commands.mount("nb0", devices.adapter.clone()).map_err(Failed::at("no CAN adapter"))?;
        Ok(devices)
    }

    /// The board draws `current` milliamperes.
    fn draws(&self, current: i32) {
        self.dongle.plug().measure(Fixed::new(current));
    }

    /// A frame with `id` and the engine's `speed` comes `at` milliseconds after the first.
    fn frame(&self, at: u32, id: u16, speed: EngineSpeed) -> Result<(), Failed> {
        let [low, high] = speed.get().to_le_bytes();
        let frame = FrameOwned {
            id: CanId::standard(id).ok_or_else(|| Failed::new("an identifier has 11 bits"))?,
            kind: FrameKind::Data,
            data: ww_api::prelude::MaxLen::new(vec![low, high, 60, 0, 0, 0, 0, 0])
                .map_err(|_too_long| Failed::new("a frame holds 8 bytes"))?,
        };
        self.adapter.buses()[0].receive(Second::milli(at), frame);
        Ok(())
    }
}

/// Records the three recordings, a step of each every `step`.
///
/// # Errors
///
/// When a command refuses or a recording does not get what was sent.
pub async fn recorded(commands: &Commands, looker: &Looker, step: Duration) -> Result<(), Failed> {
    first(&Devices::plug(commands)?, looker, step).await?;
    for (name, mean) in [(OLD, 120), (NEW, 150)] {
        compared(&Devices::plug(commands)?, looker, (name, mean), step).await?;
    }
    Ok(())
}

/// Records [FIRST] from `devices`.
async fn first(devices: &Devices, looker: &Looker, step: Duration) -> Result<(), Failed> {
    record(looker, FIRST, &[("pw0", CONSOLE), ("pw0", CURRENT), ("nb0", FRAMES)]).await?;
    let frames = mixed();
    // the frames come first: they last half a second by the adapter's clock, and so end within the recording
    for (at, id) in (0_u32..).zip(&frames) {
        devices.frame(at * 10, *id, speed(at, *id))?;
    }
    for at in 0..STEPS {
        devices.dongle.consoles()[0].receive(&line(at));
        devices.draws(first_current(at));
        tokio::time::sleep(step).await;
    }
    let sent = u32::try_from(frames.len()).unwrap_or(u32::MAX);
    arrived(looker, &[(CONSOLE, STEPS), (CURRENT, STEPS), (FRAMES, sent)]).await?;
    looker.call("capture.stop", json!({})).await.map(|_stopped| ())
}

/// Records the current of a board under `name`, which draws `mean` milliamperes on average.
async fn compared(devices: &Devices, looker: &Looker, (name, mean): (&str, i32), step: Duration) -> Result<(), Failed> {
    record(looker, name, &[("pw0", CURRENT)]).await?;
    for at in 0..COMPARED {
        devices.draws(if at % 2 == 0 { mean - 10 } else { mean + 10 });
        tokio::time::sleep(step).await;
    }
    arrived(looker, &[(CURRENT, COMPARED)]).await?;
    looker.call("capture.stop", json!({})).await.map(|_stopped| ())
}

/// The speed in the frame `at` of [FIRST]: one frame of the engine carries the highest, all others less.
fn speed(at: u32, id: u16) -> EngineSpeed {
    Fixed::new(match (at, id) {
        (25, 0x100) => SPEED_TOP.get(),
        (at, 0x100) => 3_200 + u16::try_from(at * 40).unwrap_or(0),
        _ => 0xFFFF,
    })
}

/// What the devices send while a job runs, until they were fed as much as they take.
pub async fn live(devices: Devices) {
    for at in 0..LIVE_MAX {
        let is_fifth = at % 5 == 4;
        devices.dongle.consoles()[0].receive(if is_fifth { "status ok\n" } else { "tick\n" });
        devices.draws(if is_fifth { 260 } else { 100 });
        if devices.frame(at * 200, 0x100, Fixed::new(3_200)).is_err() {
            return;
        }
        tokio::time::sleep(LIVE_EVERY).await;
    }
}

/// The track of `source` in the recording `tape`, as `capture.tracks` tells it.
///
/// # Errors
///
/// When there is none.
pub async fn track(looker: &Looker, tape: &str, source: &str) -> Result<Value, Failed> {
    let tapes = looker.call("session.tapes.list", json!({})).await?;
    let of_name = list(&tapes).into_iter().find(|one| one["name"] == tape);
    let of_name = of_name.ok_or_else(|| Failed::new(format!("no recording {tape}")))?;
    let mut tracks = looker.tracks().await?.into_iter();
    let track = tracks.find(|track| track["tape"] == of_name["tape"] && track["source"]["path"] == source);
    track.ok_or_else(|| Failed::new(format!("no track of {source} in {tape}")))
}

/// The mean current of [FIRST].
pub fn first_mean() -> Current {
    let sum: u32 = (0..STEPS).map(|at| first_current(at).unsigned_abs() * 1_000).sum();
    Fixed::new(sum / STEPS)
}

/// The current of [FIRST] at step `at`, in milliamperes; its peak is higher than any while a job runs.
fn first_current(at: u32) -> i32 {
    match at {
        23 => 310,
        at if at % 4 == 0 => 140,
        _ => 100,
    }
}

/// The line of [FIRST] at step `at`.
fn line(at: u32) -> String {
    match at {
        0 => "boot 1.2.0\n".to_owned(),
        4 => "ready\n".to_owned(),
        at if at % 5 == 3 && at / 5 < ERRORS => "error: sensor timeout\n".to_owned(),
        at => format!("tick {at}\n"),
    }
}

/// The identifiers of [FIRST] in the order they come, the kinds mixed.
fn mixed() -> Vec<u16> {
    let most = IDENTIFIERS.iter().map(|(_, count)| *count).max().unwrap_or(0);
    (0..most)
        .flat_map(|round| IDENTIFIERS.iter().filter(move |(_, count)| round < *count).map(|(id, _)| *id))
        .collect()
}

/// Starts a recording `name` of `sources`, each a role and a path.
async fn record(looker: &Looker, name: &str, sources: &[(&str, &str)]) -> Result<(), Failed> {
    let sources: Vec<Value> = sources.iter().map(|(role, path)| json!({ "role": role, "path": path })).collect();
    let spec = json!({ "sources": sources, "onto": { "Own": { "name": name } } });
    looker.call("capture.record", json!({ "spec": spec })).await.map(|_run| ())
}

/// Waits until the newest track of each source holds as many items as it was sent.
async fn arrived(looker: &Looker, sent: &[(&str, u32)]) -> Result<(), Failed> {
    for (source, count) in sent {
        let tracks = looker.tracks().await?;
        let open = tracks.iter().find(|track| track["open"] == true && track["source"]["path"] == *source);
        let track = open.ok_or_else(|| Failed::new(format!("{source} does not record")))?;
        let query = json!({ "track": track["track"], "range": { "start": "0 s", "end": "3600 s" }, "filter": { "types": [] },
            "limit": 1, "detail": "Line" });
        let wanted = f64::from(*count);
        let all = |page: &Value| number(&page["in_range"]).filter(|held| *held >= wanted);
        looker.until(("capture.items", json!({ "query": query })), all).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ERRORS, FRAMES_KEPT, STEPS, line, mixed};

    #[test]
    fn the_first_run_holds_what_the_jobs_ask_for() {
        let errors = (0..STEPS).filter(|at| line(*at).starts_with("error")).count();
        assert_eq!(u32::try_from(errors).unwrap(), ERRORS);
        let kept = mixed().iter().filter(|id| (0x100..=0x10F).contains(*id)).count();
        assert_eq!(u32::try_from(kept).unwrap(), FRAMES_KEPT.get());
        assert_eq!(mixed()[25], 0x100, "the frame with the highest speed is one of the engine");
    }
}
