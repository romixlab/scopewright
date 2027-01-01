//! The registers that are read on a timer, and the reads (I2C-6). [crate::registers] starts and stops them.
//!
//! A timer is a source of its bus's device while it runs: [streaming] lists it beside the device's own streams. The
//! device behind such a source, [Timed], sends each read to the role's slot like any other caller, so the read stands on
//! the bus's I2C lane and takes its turn with what a person sends. It calls for the project the timer runs in, on a
//! connection of its own: the caller was asked when the timer started, and no read uses what they are allowed.
//!
//! While its device is away the recording waits (REC-19) and so does the timer. While the bus is off it tries again
//! every [OFF_AGAIN](sw_i2c::watch::OFF_AGAIN).

use crate::host::RecordHost;
use crate::stop::recorded;
use crate::streaming::Streaming;
use core::future::poll_fn;
use core::task::{Poll, Waker};
use futures_lite::future::or;
use std::sync::{Arc, Mutex};
use sw_actors::ProjectKey;
use sw_api_types::{SessionTime, SourceRefOwned};
use sw_devices::{DeviceStream, Feed};
use sw_i2c::watch::{LaneUnit, Reading, Schedule, TimedRegister};
use sw_session_api::{SessionError, WATCHES_MAX};
use sw_session_host::Clock;
use sw_session_host::calls::{too_many, wrong_state};
use sw_session_host::lock::locked;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, encode, no_item};
use wire_weaver::call::{BoxFuture, CallError, Error, ErrorKind, ItemStream, item_stream};
use wire_weaver::observe::{Observation, ObserveEnd, ObserveMode, ObserveProperty, ObserveRefusal, ObserveRefused, Observed};
use wire_weaver::slot::MountCell;
use wire_weaver::{CallContext, ConnectionId, Principal};
use ww_self::ApiBundleOwned;
use ww_si::prefix::Micro;
use ww_si::units::Ratio;
use ww_si::{Fixed, Micros, Millis, Nanos};

/// The connection the timers call on: nobody's, so no script is told of a read as an act of its caller.
const TIMERS: ConnectionId = ConnectionId(u32::MAX);

/// The registers that are read on a timer.
#[derive(Default)]
pub(crate) struct Registers {
    pub(crate) timers: Arc<Mutex<Timers>>,
}

#[derive(Default)]
pub(crate) struct Timers {
    /// The number of the next timer.
    next: u64,
    pub(crate) all: Vec<Timer>,
}

/// A register read on a timer.
pub(crate) struct Timer {
    /// Its number, never given twice.
    pub(crate) id: u64,
    pub(crate) project: ProjectKey,
    /// What it is recorded as.
    pub(crate) source: SourceRefOwned,
    /// The path of its bus on the device.
    pub(crate) bus: String,
    /// The path of the method that reads it.
    pub(crate) method: Vec<u32>,
    pub(crate) form: TimedRegister,
    pub(crate) every: Millis<u32>,
    /// Whether its recording has not begun yet.
    pub(crate) is_starting: bool,
    /// Who waits for its next read, to be told of another time.
    pub(crate) waits: Option<Waker>,
}

impl Timer {
    fn role(&self) -> &str {
        self.source.role.0.as_str()
    }

    /// The number of its lane among those of its device.
    fn number(&self) -> u32 {
        self.form.lane_number(&self.bus)
    }

    fn stream(&self) -> DeviceStream {
        DeviceStream {
            name: self.source.path.as_str().to_owned(),
            path: vec![sw_adc::tracks::CHANNEL, self.number(), property(self.form.unit())],
            keys: Vec::new(),
            feed: Feed::Property { batched: false },
            series: true,
            blocked: None,
            arguments: Vec::new(),
        }
    }
}

/// The property of [sw_adc::tracks::ChannelApi] whose values are in `unit`.
fn property(unit: LaneUnit) -> u32 {
    use sw_adc::tracks::Measured;
    let measured = match unit {
        LaneUnit::Volt => Measured::Voltage,
        LaneUnit::Ampere => Measured::Current,
        LaneUnit::Kelvin => Measured::Temperature,
        LaneUnit::Plain => Measured::Ratio,
    };
    measured.property()
}

impl Timers {
    fn at(&self, role: &str, number: u32) -> Option<&Timer> {
        self.all.iter().find(|timer| timer.role() == role && timer.number() == number)
    }

    /// Takes out the timers `ended` names; whoever waits for their next read looks again.
    pub(crate) fn remove(&mut self, ended: impl Fn(&Timer) -> bool) {
        for timer in self.all.extract_if(.., |timer| ended(timer)) {
            if let Some(waker) = timer.waits {
                waker.wake();
            }
        }
    }

    /// Sets the time of the timer that `new` asks for once more; `false` when there is none.
    ///
    /// # Errors
    ///
    /// When another project reads the register.
    pub(crate) fn change(&mut self, new: &Timer) -> Result<bool, CallError<SessionError>> {
        let Some(timer) = self.all.iter_mut().find(|timer| timer.source == new.source) else {
            return Ok(false);
        };
        if timer.project != new.project {
            return Err(wrong_state("another project reads this register on a timer"));
        }
        timer.every = new.every;
        if let Some(waker) = timer.waits.take() {
            waker.wake();
        }
        Ok(true)
    }

    /// Adds `new`; its number.
    ///
    /// # Errors
    ///
    /// When its bus has [WATCHES_MAX] timers, or the register is read under another name.
    pub(crate) fn add(&mut self, new: Timer) -> Result<u64, CallError<SessionError>> {
        if self.at(new.role(), new.number()).is_some() {
            return Err(wrong_state("this register is read on a timer under another name"));
        }
        let of_bus = self.all.iter().filter(|timer| timer.role() == new.role() && timer.bus == new.bus);
        if of_bus.count() >= WATCHES_MAX {
            return Err(too_many(WATCHES_MAX));
        }
        let id = self.next;
        self.next += 1;
        self.all.push(Timer { id, ..new });
        Ok(id)
    }
}

/// A timer whose recording is being started: it goes again unless [Self::began] keeps it.
pub(crate) struct Starting {
    pub(crate) timers: Arc<Mutex<Timers>>,
    pub(crate) id: u64,
}

impl Starting {
    /// Keeps the timer, as its recording began; `false` when it was stopped meanwhile.
    pub(crate) fn began(&self) -> bool {
        let mut timers = locked(&self.timers);
        let timer = timers.all.iter_mut().find(|timer| timer.id == self.id);
        timer.map(|timer| timer.is_starting = false).is_some()
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        locked(&self.timers).remove(|timer| timer.id == self.id && timer.is_starting);
    }
}

/// Takes out the timers whose source no session records any more: a stop of the recording, or the end of the project,
/// ended them.
pub(crate) fn forget_ended<H: RecordHost>(process: &H) {
    let timers = &process.inputs().registers.timers;
    // looked at before the recordings are: one that begins meanwhile is not among them
    let begun: Vec<u64> = locked(timers).all.iter().filter(|timer| !timer.is_starting).map(|timer| timer.id).collect();
    if begun.is_empty() {
        return;
    }
    let recorded: Vec<SourceRefOwned> = process.sessions().iter().flat_map(|session| recorded(&**session)).collect();
    locked(timers).remove(|timer| begun.contains(&timer.id) && !recorded.contains(&timer.source));
}

/// The registers read on a timer on the device in the slot `mount` of `role`, whose own API has the hash `served`, as
/// sources beside its own; `None` without any.
pub(crate) fn streaming<H: RecordHost>(process: &H, role: &str, mount: &Arc<MountCell>, served: &[u8]) -> Option<Streaming> {
    forget_ended(process);
    let timers = process.inputs().registers.timers.clone();
    let streams: Vec<_> = locked(&timers).all.iter().filter(|timer| timer.role() == role).map(Timer::stream).collect();
    if streams.is_empty() {
        return None;
    }
    let device = Timed {
        role: role.to_owned(),
        timers,
        mount: mount.clone(),
        clock: process.clock().clone(),
    };
    Some(Streaming {
        role: role.to_owned(),
        device: Arc::new(device),
        mount: mount.clone(),
        served: served.to_vec(),
        module: None,
        api: sw_adc::tracks::api(),
        hash: sw_adc::tracks::hash(),
        streams,
        // a read tells no time of the device: a value stands where it arrived
        clock: None,
        sound: None,
    })
}

/// What serves the timers of one device as properties to observe; any other request goes to the device.
struct Timed {
    role: String,
    timers: Arc<Mutex<Timers>>,
    mount: Arc<MountCell>,
    clock: Arc<dyn Clock>,
}

impl Timed {
    fn observe(&self, level: &[u32], asked: &[ObserveProperty]) -> Result<PathAnswer, Error> {
        let &[sw_adc::tracks::CHANNEL, number] = level else {
            return Err(no_item(level));
        };
        let timers = locked(&self.timers);
        let timer = timers.at(&self.role, number).ok_or_else(|| no_item(level))?;
        let (mut granted, mut refused) = (Vec::new(), Vec::new());
        for property in asked {
            let refusal = if property.index != self::property(timer.form.unit()) {
                ObserveRefusal::NoSuchIndex
            } else if granted.is_empty() {
                // the time of the timer holds, whatever is asked for
                let every = Micros::new(timer.every.get().saturating_mul(1_000));
                granted.push(ObserveProperty { index: property.index, mode: ObserveMode::Periodic { every } });
                continue;
            } else {
                ObserveRefusal::Duplicate
            };
            refused.push(ObserveRefused { index: property.index, reason: refusal });
        }
        let updates = if granted.is_empty() {
            Box::pin(futures_lite::stream::empty())
        } else {
            self.reads(timer).updates()
        };
        Ok(PathAnswer::Observed(Observation { granted, refused, updates }))
    }

    fn reads(&self, timer: &Timer) -> Reads {
        Reads {
            id: timer.id,
            timers: self.timers.clone(),
            mount: self.mount.clone(),
            clock: self.clock.clone(),
            cx: CallContext::local().with_connection(TIMERS).with_principal(Principal(timer.project.to_bits())),
            method: timer.method.clone(),
            form: timer.form.clone(),
            schedule: Schedule::new(timer.every),
            after: None,
            is_over: false,
        }
    }
}

impl ByPath for Timed {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        Some(sw_adc::tracks::api())
    }

    // spirit-level: allow(near-duplicate-fns) each device in front of another passes on what it does not serve itself
    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        match op {
            PathOp::Observe(asked) => Box::pin(core::future::ready(self.observe(path, &asked))),
            op => self.mount.request(cx, path, op),
        }
    }
}

/// What a read ended as.
enum Read {
    Answered(Reading),
    /// The bus is off, or the device did not take the call.
    NotTaken,
    /// The device went away.
    Gone,
    /// It can never be done: the project closed, or the device has no such call.
    Never(Error),
}

/// The reads of one timer over one connection of its device.
struct Reads {
    /// The number of the timer.
    id: u64,
    timers: Arc<Mutex<Timers>>,
    mount: Arc<MountCell>,
    clock: Arc<dyn Clock>,
    /// The caller of each read: the timer's project, without a deadline.
    cx: CallContext,
    method: Vec<u32>,
    form: TimedRegister,
    schedule: Schedule,
    /// The value of a read that came late: the skipped ones are told before it.
    after: Option<Observed>,
    /// The last update ended the observation.
    is_over: bool,
}

impl Reads {
    /// The updates, each read when it is asked for and due.
    fn updates(self) -> ItemStream<Observed> {
        item_stream(futures_lite::stream::unfold(self, Self::next))
    }

    async fn next(mut self) -> Option<(Result<Observed, Error>, Self)> {
        if self.is_over {
            return None;
        }
        if let Some(value) = self.after.take() {
            return Some((Ok(value), self));
        }
        self.due().await?;
        let skipped = self.schedule.take(self.now()).get();
        let update = match self.read().await {
            Read::Answered(Reading::Value(value)) => match self.value(value) {
                Ok(value) if skipped > 0 => {
                    self.after = Some(value);
                    Ok(Observed::Missed { updates: skipped })
                }
                value => value,
            },
            Read::Answered(Reading::Gap) => Ok(Observed::Missed { updates: skipped.saturating_add(1) }),
            Read::NotTaken => {
                self.schedule.put_off(self.now());
                Ok(Observed::Missed { updates: skipped.saturating_add(1) })
            }
            Read::Gone => Ok(Observed::Ended(ObserveEnd::DeviceGone)),
            Read::Never(error) => Err(error),
        };
        self.is_over = matches!(update, Err(_) | Ok(Observed::Ended(_)));
        Some((update, self))
    }

    fn now(&self) -> Nanos<i64> {
        Nanos::new(self.clock.now().raw())
    }

    /// Waits until the next read is due, at the time the timer has by then; `None` once the timer is stopped.
    async fn due(&mut self) -> Option<()> {
        loop {
            let every = locked(&self.timers).all.iter().find(|timer| timer.id == self.id)?.every;
            self.schedule.change(every, self.now());
            let Some(due) = self.schedule.due() else { return Some(()) };
            let slept = async {
                self.clock.sleep_until(SessionTime::new(due)).await;
                true
            };
            let changed = async {
                self.changed(every).await;
                false
            };
            if or(slept, changed).await {
                return Some(());
            }
        }
    }

    /// Ready once the timer has another time than `every`, or is stopped.
    async fn changed(&self, every: Millis<u32>) {
        poll_fn(|cx| {
            let mut timers = locked(&self.timers);
            match timers.all.iter_mut().find(|timer| timer.id == self.id) {
                Some(timer) if timer.every == every => {
                    timer.waits = Some(cx.waker().clone());
                    Poll::Pending
                }
                _ => Poll::Ready(()),
            }
        })
        .await;
    }

    /// Reads the register once.
    async fn read(&self) -> Read {
        let request = self.form.request();
        let args = match request.args() {
            Ok(args) => args,
            Err(error) => return Read::Never(Error::internal(error.to_string())),
        };
        let answer = self.mount.request(&self.cx, &self.method, PathOp::Call(args)).await;
        match answer.and_then(PathAnswer::into_bytes) {
            // an answer that is none of the method is no value either
            Ok(bytes) => Read::Answered(request.answer(&bytes).map_or(Reading::Gap, |answer| self.form.reading(&answer))),
            Err(error) => match error.kind() {
                ErrorKind::Unavailable => Read::Gone,
                ErrorKind::Denied | ErrorKind::Unimplemented => Read::Never(error),
                _ => Read::NotTaken,
            },
        }
    }

    /// `millionths` of the lane's unit as an update of its property.
    fn value(&self, millionths: i64) -> Result<Observed, Error> {
        Ok(Observed::Value {
            index: property(self.form.unit()),
            t: None,
            // the bytes of a fixed number are those of its count, whatever its unit
            value: encode(&Fixed::<Ratio, Micro, i64>::new(millionths))?,
        })
    }
}
