//! The CAN frames that are sent on a timer (CAN-7), and whom each lives with.

use futures_channel::oneshot;
use std::sync::Mutex;
use std::sync::{Arc, Weak};
use sw_actors::{Arrival, Connection, ProjectKey};
use sw_api_types::{ActorId, SourceRefOwned};
use sw_i2c::watch::Schedule;
use sw_session_api::{CAN_TIMERS_LISTED_MAX, CAN_TIMERS_MAX, CanTimerId, CanTimerOwned, SessionError};
use sw_session_host::calls::too_many;
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};
use wire_weaver::slot::{BuiltFor, MountBackend, MountCell};
use ww_can_bus::FrameOwned;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Where a frame goes, and its bytes: found and checked once, sent as often as wanted.
pub(crate) struct Sending {
    pub(crate) mount: Arc<MountCell>,
    /// The device the bus was found on. Weak, so that it closes; a frame never goes to the next one in its slot.
    pub(crate) device: Weak<dyn MountBackend>,
    /// The API the paths were found in: the device takes a frame for no other.
    pub(crate) built_for: BuiltFor,
    /// The path of the bus's `tx` sink.
    pub(crate) sink: Vec<u32>,
    /// The item of the sink.
    pub(crate) item: Vec<u8>,
}

/// Hears of a timer that ended by itself, as it was then, and why. It is called without a lock held, and never for one that
/// [stop](crate::can_timers::stop) ended or that did not start.
pub type OnOver = Box<dyn FnOnce(&CanTimerOwned, &Over) + Send>;

/// Why a frame on a timer is sent no more, though nobody stopped the timer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Over {
    /// Its caller left or may do no more, or the app quits.
    CallerLeft,
    /// The device left its slot, also when it or another came since.
    DeviceLeft,
    /// Its project closed.
    ProjectClosed,
    /// The device refuses every send, for this reason.
    Refused(String),
}

/// The frames sent on a timer, of every project.
#[derive(Default)]
pub(crate) struct CanTimers(pub(crate) Mutex<Timers>);

#[derive(Default)]
pub(crate) struct Timers {
    /// The number of the next timer.
    next: u32,
    /// The oldest first.
    pub(crate) all: Vec<Timer>,
}

/// A frame on a timer.
pub(crate) struct Timer {
    pub(crate) id: CanTimerId,
    pub(crate) from: Arc<Origin>,
    pub(crate) bus: SourceRefOwned,
    pub(crate) frame: FrameOwned,
    pub(crate) sent: Count<Item, u64>,
    pub(crate) missed: Count<Item, u64>,
    pub(crate) schedule: Schedule,
    /// Whether a send is under way.
    pub(crate) is_sending: bool,
    /// Ends its work.
    pub(crate) stop: oneshot::Sender<()>,
    pub(crate) over: OnOver,
}

/// A timer that is no longer listed.
pub(crate) struct Gone {
    /// The timer as it ended.
    pub(crate) told: CanTimerOwned,
    over: OnOver,
}

impl Timer {
    /// The timer as `sending` tells it at `now`.
    pub(crate) fn told(&self, now: Nanos<i64>) -> CanTimerOwned {
        // a send that waits still missed the times that passed since it began
        let mut schedule = self.schedule;
        let waited = if self.is_sending {
            passed(&mut schedule, now)
        } else {
            Count::new(0)
        };
        CanTimerOwned {
            id: self.id,
            bus: self.bus.clone(),
            frame: self.frame.clone(),
            every: self.schedule.every(),
            by: self.from.by,
            sent: self.sent,
            missed: sum(self.missed, waited),
        }
    }
}

pub(crate) fn sum(one: Count<Item, u64>, other: Count<Item, u64>) -> Count<Item, u64> {
    Count::new(one.get().saturating_add(other.get()))
}

/// Takes the times of `schedule` that came by `now` without a send for them; how many.
pub(crate) fn passed(schedule: &mut Schedule, now: Nanos<i64>) -> Count<Item, u64> {
    if schedule.due().is_none_or(|due| due.get() > now.get()) {
        return Count::new(0);
    }
    sum(schedule.take(now), Count::new(1))
}

impl CanTimers {
    /// Adds the timer that `make` gives for its number.
    ///
    /// # Errors
    ///
    /// When the bus of `from` or the app has as many as it may.
    pub(crate) fn add(&self, from: &Origin, make: impl FnOnce(CanTimerId) -> Timer) -> Result<CanTimerId, CallError<SessionError>> {
        let mut timers = locked(&self.0);
        let of_bus = timers.all.iter().filter(|timer| timer.from.sending.shares_bus(&from.sending));
        if of_bus.count() >= CAN_TIMERS_MAX {
            return Err(too_many(CAN_TIMERS_MAX));
        }
        if timers.all.len() >= CAN_TIMERS_LISTED_MAX {
            return Err(too_many(CAN_TIMERS_LISTED_MAX));
        }
        let id = CanTimerId(timers.next);
        // no number is given twice, so the last one is never given
        timers.next = timers.next.checked_add(1).ok_or_else(|| Error::internal("every number of a timer was given"))?;
        timers.all.push(make(id));
        Ok(id)
    }

    /// Ends the timers `ended` names at `now`, a send of them that waits too. Each is given out once, so its end is told once.
    pub(crate) fn end(&self, now: Nanos<i64>, ended: impl Fn(&Timer) -> bool) -> Vec<Gone> {
        let gone: Vec<Timer> = locked(&self.0).all.extract_if(.., |timer| ended(timer)).collect();
        gone.into_iter()
            .map(|timer| {
                let told = timer.told(now);
                // work that ended by itself listens no more
                timer.stop.send(()).ok();
                Gone { told, over: timer.over }
            })
            .collect()
    }

    /// [CanTimers::end] for timers that end by themselves: tells of each `why`.
    pub(crate) fn end_by_itself(&self, now: Nanos<i64>, ended: impl Fn(&Timer) -> bool, why: &Over) {
        for Gone { told, over } in self.end(now, ended) {
            over(&told, why);
        }
    }
}

/// Whom and what a timer lives with.
pub(crate) struct Origin {
    pub(crate) project: ProjectKey,
    pub(crate) connection: Connection,
    /// Who asked for it.
    pub(crate) by: ActorId,
    /// Tells the caller from a later one on a connection of the same number.
    pub(crate) arrival: Arrival,
    /// The frame and the device it goes to.
    pub(crate) sending: Sending,
}
