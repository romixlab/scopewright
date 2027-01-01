//! `session.can.send_every`, `stop_sending` and `sending`: frames sent again and again (CAN-7).
//!
//! The app sends each frame by itself and never leaves that to the device, so a frame ends with who asked for it: when
//! its caller, its project or its device goes, which is looked at before each send and while one waits. Nothing starts
//! such a frame again. Whoever stops an agent or a script stops its frames with it. The caller was asked when the timer started; the sends run for the project, on a connection of
//! their own, and use nothing of what the caller is allowed.
//!
//! While the queue of the bus is full a send waits. The times that pass meanwhile count as missed and are never made up.

use crate::host::{RecordHost, RecordedSession as _};
use crate::state::can_timers::Origin;
use crate::state::can_timers::Sending;
use crate::state::can_timers::Timer;
use crate::state::can_timers::passed;
use crate::state::can_timers::sum;
pub use crate::state::can_timers::{OnOver, Over};
use core::future::poll_fn;
use core::pin::pin;
use core::task::Poll;
use futures_channel::oneshot;
use futures_lite::future::or;
use logweaver_marks::Text;
use std::sync::{Arc, Weak};
use sw_actors::ProjectKey;
use sw_api_types::{SessionTime, SourceRefOwned};
use sw_i2c::watch::Schedule;
use sw_session_api::{CAN_EVERY_MAX, CAN_EVERY_MIN, CanTimerId, CanTimerOwned, SessionError};
use sw_session_host::Clock;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::lock::locked;
use wire_weaver::call::{BoxFuture, CallError, Error, ErrorKind};
use wire_weaver::{CallContext, ConnectionId, Principal};
use ww_can_bus::FrameOwned;
use ww_si::{Count, Millis, Nanos};

/// The connection the timers send on: nobody's, as that of the registers read on a timer.
const TIMERS: ConnectionId = ConnectionId(u32::MAX);

/// The name of the work of a timer.
const TASK: &str = "sw-can-timer";

/// How often a send that waits looks whether its caller, project and device are still there.
const LOOK_EVERY: Millis<u32> = Millis::new(100);

/// What `send_every` is asked for.
pub struct Asked {
    /// The bus, `can[0]`.
    pub bus: SourceRefOwned,
    pub frame: FrameOwned,
    /// The time between two sends.
    pub every: Millis<u32>,
    /// Hears that the timer ended by itself.
    pub over: OnOver,
}

impl Origin {
    /// What of the timer went; `None` while the caller, the project and the device are all still there, and the caller may
    /// go on.
    fn over<H: RecordHost>(&self, process: &H) -> Option<Over> {
        if process.actors().arrival(self.connection) != Some(self.arrival) || !process.actors().goes_on(self.by) {
            Some(Over::CallerLeft)
        } else if self.sending.device().is_none() {
            Some(Over::DeviceLeft)
        } else if !process.sessions().iter().any(|session| session.still_holds(self.project).is_ok()) {
            Some(Over::ProjectClosed)
        } else {
            None
        }
    }
}

/// Sends the frame `asked` for at once and then on its time, for the caller of `cx` in `of`, their project and its
/// session.
///
/// # Errors
///
/// When the time or the frame is none a bus takes, the bus or its device is not there, there are too many timers, or the
/// work does not start.
pub async fn start<H: RecordHost>(
    process: &Arc<H>,
    cx: &CallContext,
    of: &(ProjectKey, Arc<H::Session>),
    asked: Asked,
) -> Result<CanTimerId, CallError<SessionError>> {
    let Asked { bus, frame, every, over } = asked;
    if !(CAN_EVERY_MIN..=CAN_EVERY_MAX).contains(&every) {
        return Err(invalid(2, "the time between two sends is 1 ms to 1 h"));
    }
    let sending = Sending::new(&**process, &bus, frame.clone())?;
    let caller = connection(cx);
    let gone = || Error::denied("the caller left");
    let arrival = process.actors().arrival(caller).ok_or_else(gone)?;
    let by = process.actors().me(caller).map_err(|error| Error::denied(error.to_string()))?.id;
    // the first send tells nobody here that there is no such bus
    sending.check_bus(cx).await?;
    let from = Arc::new(Origin { project: of.0, connection: caller, by, arrival, sending });
    forget_ended(&**process);
    let timers = &process.inputs().can_timers;
    let (stop, stopped) = oneshot::channel();
    let id = timers.add(&from, |id| Timer {
        id,
        from: from.clone(),
        bus,
        frame,
        sent: Count::new(0),
        missed: Count::new(0),
        schedule: Schedule::new(every),
        is_sending: false,
        stop,
        over,
    })?;
    let work = Work {
        process: Arc::downgrade(process),
        clock: process.clock().clone(),
        id,
        cx: CallContext::local().with_connection(TIMERS).with_principal(Principal(of.0.to_bits())),
        from,
    };
    let ended = async {
        // a stop, or the app that dropped its timers
        stopped.await.ok();
    };
    if let Err(error) = process.tasks().spawn(TASK, Box::pin(or(ended, work.run()))) {
        // the caller hears it by the answer
        drop(timers.end(now(&**process.clock()), |timer| timer.id == id));
        return Err(Error::unavailable(format!("the timer did not start: {error}")).into());
    }
    Ok(id)
}

/// Stops the frame on the timer `id` of `project`; the timer as it was then.
///
/// # Errors
///
/// [SessionError::UnknownJob] when the project has none of that number.
pub fn stop<H: RecordHost>(process: &H, project: ProjectKey, id: CanTimerId) -> Result<CanTimerOwned, CallError<SessionError>> {
    forget_ended(process);
    let is_it = |timer: &Timer| timer.id == id && timer.from.project == project;
    let gone = process.inputs().can_timers.end(now(&**process.clock()), is_it).pop();
    gone.map(|gone| gone.told).ok_or(CallError::Api(SessionError::UnknownJob))
}

/// Stops every frame on a timer, of every project, as the app quits.
pub fn stop_all<H: RecordHost>(process: &H) {
    process.inputs().can_timers.end_by_itself(now(&**process.clock()), |_| true, &Over::CallerLeft);
}

/// The frames on a timer in `project`, the oldest first.
pub fn list<H: RecordHost>(process: &H, project: ProjectKey) -> Vec<CanTimerOwned> {
    forget_ended(process);
    let now = now(&**process.clock());
    let timers = locked(&process.inputs().can_timers.0);
    timers
        .all
        .iter()
        .filter(|timer| timer.from.project == project)
        .map(|timer| timer.told(now))
        .collect()
}

/// Ends the timers whose caller, project or device went, or whose caller was stopped: their work sees it only at the next
/// send.
pub fn forget_ended<H: RecordHost>(process: &H) {
    let timers = &process.inputs().can_timers;
    let all: Vec<_> = locked(&timers.0).all.iter().map(|timer| (timer.id, timer.from.clone())).collect();
    for (id, from) in all {
        if let Some(why) = from.over(process) {
            timers.end_by_itself(now(&**process.clock()), |timer| timer.id == id, &why);
        }
    }
}

fn now(clock: &dyn Clock) -> Nanos<i64> {
    Nanos::new(clock.now().raw())
}

/// The sends of one timer.
struct Work<H> {
    /// Weak, so that a timer keeps no app open.
    process: Weak<H>,
    clock: Arc<dyn Clock>,
    id: CanTimerId,
    /// The caller of each send: the timer's project, without a deadline.
    cx: CallContext,
    from: Arc<Origin>,
}

impl<H: RecordHost> Work<H> {
    /// Sends until the timer ends.
    async fn run(self) {
        let why = loop {
            if let Err(why) = self.turn().await {
                break why;
            }
        };
        if let Some(process) = self.process.upgrade() {
            process.inputs().can_timers.end_by_itself(now(&*self.clock), |timer| timer.id == self.id, &why);
        }
    }

    /// Waits for the next time and sends then.
    ///
    /// # Errors
    ///
    /// Why the timer is over.
    async fn turn(&self) -> Result<(), Over> {
        if let Some(due) = self.with(|timer, _| timer.schedule.due())? {
            self.clock.sleep_until(SessionTime::new(due)).await;
        }
        if let Some(why) = self.over() {
            return Err(why);
        }
        self.with(|timer, now| {
            timer.missed = sum(timer.missed, timer.schedule.take(now));
            timer.is_sending = true;
        })?;
        let answer = self.send().await?;
        if let Err(error) = &answer
            && is_final(error)
        {
            logweaver_marks::warn!(
                name: "can.timer_ended",
                "a frame on a timer is sent no more: {error}",
                error: str = Text::format(format_args!("{error}")).as_str()
            );
            return Err(Over::Refused(error.to_string()));
        }
        self.with(|timer, now| {
            timer.is_sending = false;
            timer.missed = sum(timer.missed, passed(&mut timer.schedule, now));
            let count = if answer.is_ok() { &mut timer.sent } else { &mut timer.missed };
            *count = sum(*count, Count::new(1));
        })
    }

    /// Sends the frame once, however long the bus's queue is full; the device's answer.
    ///
    /// # Errors
    ///
    /// What of the timer went before the device took the frame.
    async fn send(&self) -> Result<Result<(), Error>, Over> {
        let mut send = pin!(self.from.sending.send(&self.cx));
        let mut look = self.next_look();
        poll_fn(|cx| {
            // before the send goes on: room in the queue wakes it, also after the caller left
            if let Some(why) = self.over() {
                return Poll::Ready(Err(why));
            }
            if let Poll::Ready(answer) = send.as_mut().poll(cx) {
                return Poll::Ready(Ok(answer));
            }
            while look.as_mut().poll(cx).is_ready() {
                look = self.next_look();
            }
            Poll::Pending
        })
        .await
    }

    /// Ready when a send that waits looks again whether it is still wanted.
    fn next_look(&self) -> BoxFuture<'static, ()> {
        let wait: Nanos<i64> = LOOK_EVERY.convert().expect("100 ms fit in i64 nanoseconds");
        let at = now(&*self.clock).get().saturating_add(wait.get());
        self.clock.sleep_until(SessionTime::new(Nanos::new(at)))
    }

    /// [Origin::over], where an app that is gone took the caller along.
    fn over(&self) -> Option<Over> {
        self.process.upgrade().map_or(Some(Over::CallerLeft), |process| self.from.over(&*process))
    }

    /// Does `work` on the timer at the time it is now.
    ///
    /// # Errors
    ///
    /// The timer is no longer listed: who ended it told why, so this reason is never told.
    fn with<T>(&self, work: impl FnOnce(&mut Timer, Nanos<i64>) -> T) -> Result<T, Over> {
        let process = self.process.upgrade().ok_or(Over::CallerLeft)?;
        let now = now(&*self.clock);
        let mut timers = locked(&process.inputs().can_timers.0);
        let timer = timers.all.iter_mut().find(|timer| timer.id == self.id).ok_or(Over::CallerLeft)?;
        Ok(work(timer, now))
    }
}

/// Whether no later send can do better after `error`: the device or the project went, or the device has no such sink.
fn is_final(error: &Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::Unavailable | ErrorKind::Denied | ErrorKind::Unimplemented | ErrorKind::BadIndex
    )
}
