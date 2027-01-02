//! A stream of a device opened for a recording, and opened again each time the device comes back (TL-4).
//!
//! A stream ends with its device: when it says so, or when the role's slot holds another connection or none, as a
//! stream of the old one may never end. It is opened again once the device is there after that. A stream that ended
//! while its device stayed waits for the same: the device closed it, and would close it again.
//!
//! A stream that opens at none of its tries leaves a failed job of [JOB] in `session.jobs.list`, which says why, and is
//! told as stuck in `session.inputs.list` until its device leaves. `session.inputs.record_on` has it tried again.
//!
//! While its device is away the source is told as waiting (REC-19). The wait ends with Stop waiting, and does not begin
//! where the person chose to start again by hand: then the source stops as `capture.stop` of it does. A device that came
//! back on another port is recorded once the person binds the role to it (`hub.bind`).

use crate::host::{RecordHost, RecordedSession as _};
use crate::hub;
use crate::marks;
use crate::sources::{away, device_key, stream_readings};
use crate::state::bench::Hold;
use crate::state::lanes::Lanes;
use crate::state::waits::{Asked, Away, Told, Tries};
use crate::streaming::{Streaming, module_mark};
use core::future::{pending, poll_fn};
use core::task::{Context, Poll};
use futures_lite::Stream;
use futures_lite::future::or;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::{ActorId, SessionSpan, SourceRefOwned};
use sw_device_capture::Items;
use sw_devices::{DeviceStream, Feed, Sent, StreamReadings};
use sw_jobs::Ended;
use sw_jobs::Host as _;
use sw_session::Stopped;
use sw_session_api::{ChangeKind, INPUT_WHY_MAX, InputStuckOwned, WhenBack};
use sw_session_host::Clock;
use sw_session_host::calls::{connection as caller, cut};
use sw_session_host::device_clock::FollowedClock;
use sw_session_host::lock::locked;
use sw_session_host::recorders::ClaimId;
use sw_session_host::recorders::source_ref;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{Error, ItemStream, item_stream};
use wire_weaver::slot::{MountBackend, MountCell};
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_api::prelude::MaxLen;

/// Most times a stream is asked for after its device came back; after that it waits for the device to come again.
const TRIES_MAX: u32 = 5;

/// The time between two tries: a device that just started may not serve its streams yet.
const TRY_AFTER: SessionSpan = SessionSpan::new(1_000_000_000);

/// The command that the job of a stream that did not open again names.
const JOB: &str = "capture.record";

/// What the work that stops a source whose wait ended is called.
const ENDER: &str = "sw-record-ender";

/// How the location of a device on a USB port starts; the port follows, then what is on it.
const USB: &str = "usb ";

/// Longest name of a stream in a mark, in bytes: it shares a mark's 128 bytes of arguments with the role.
const STREAM_HEAD_MAX: usize = 64;

/// Opens one stream of a device, as often as the device comes back.
pub(super) struct Opener<H: RecordHost> {
    /// Tells which device is under the role; gone with the app.
    process: Weak<H>,
    /// The session that records.
    session: Weak<H::Session>,
    /// Claims the stream for this recording of it: a later one has a claim of its own.
    claim: ClaimId,
    /// Who records; `None` when they left before the stream opened.
    actor: Option<ActorId>,
    cx: CallContext,
    role: String,
    /// What answers at the stream's path.
    device: Arc<dyn ByPath>,
    /// The levels shown of the stream: while it records they come from the recording's items (REC-15).
    readings: Arc<StreamReadings>,
    /// The API the device served when the stream was found, or the module, as its [Link] tells it.
    served: Vec<u8>,
    /// The stream is of a module in a slot of the device.
    is_module: bool,
    /// Which device it was, and on which port.
    seat: Seat,
    /// Keeps the device for the role while it is away, and tells once the person bound the role to one; `None` for a
    /// device not from the hub.
    hold: Option<Hold>,
    /// The key the person's choice for the device's return is kept by.
    key: String,
    stream: DeviceStream,
    clock: Option<Arc<FollowedClock>>,
    host: Arc<dyn Clock>,
    link: Arc<Mutex<Link>>,
}

impl<H: RecordHost> Opener<H> {
    /// An opener of `stream` of `device` for a recording of `session`, whose items `clock` places.
    pub(super) fn new(
        (process, session, claim): (&Arc<H>, &Arc<H::Session>, ClaimId),
        cx: &CallContext,
        device: &Streaming,
        stream: &DeviceStream,
        clock: Option<Arc<FollowedClock>>,
    ) -> Self {
        let mut cx = *cx;
        // The caller's time is for its call: the stream is opened again long after.
        cx.deadline = None;
        Self {
            process: Arc::downgrade(process),
            session: Arc::downgrade(session),
            claim,
            actor: process.actors().me(caller(&cx)).ok().map(|me| me.id),
            cx,
            role: device.role.clone(),
            device: device.device.clone(),
            readings: stream_readings(&**process, device, stream),
            served: device.served.clone(),
            is_module: device.module.is_some(),
            seat: Seat::of(&**process, &device.role),
            hold: hub::hold(&**process, &device.role),
            key: device_key(&**process, &device.role),
            stream: stream.clone(),
            clock,
            host: process.clock().clone(),
            link: Arc::new(Mutex::new(Link::new(
                device.mount.clone(),
                if device.module.is_some() { module_mark } else { api_hash },
            ))),
        }
    }

    /// Opens the stream; its items go on each time the device comes back.
    pub(super) async fn items(self) -> Result<Items, Error> {
        poll_fn(|cx| {
            locked(&self.link).begin(cx);
            Poll::Ready(())
        })
        .await;
        let items = Box::new(self.open().await?);
        let clock = self.clock.clone();
        let opener = Arc::new(self);
        Ok(Items::Kept {
            items,
            again: Box::new(move || Box::pin(opener.clone().again())),
            clock: Arc::new(move || clock.as_ref().and_then(|clock| clock.now())),
        })
    }

    /// The items once the device is back; `None` when the source records no more: its wait was stopped, the person
    /// starts it again by hand, or the app closes.
    async fn again(self: Arc<Self>) -> Option<Items> {
        poll_fn(|cx| locked(&self.link).poll_left(cx)).await;
        let process = self.process.upgrade()?;
        if process.inputs().when_back(&self.wanted(&process).0) == WhenBack::Wait {
            self.end(Stopped::Asked);
            return None;
        }
        let lanes = self.session.upgrade().map(|session| Lanes::of_stream(&*session, &self.source()));
        let info = away(&self.role, &self.stream, None);
        let mut wait = process.inputs().wait(Away { info, format: None, lanes, stuck: None });
        let tries = wait.tries();
        process.note(ChangeKind::Sources);
        // the wait may outlast the app
        drop(process);
        let stopped = async {
            wait.stopped().await;
            self.end(Stopped::Asked);
            None
        };
        let items = or(stopped, self.back(tries)).await;
        drop(wait);
        if let Some(process) = self.process.upgrade() {
            process.note(ChangeKind::Sources);
        }
        items
    }

    /// The source it opens, as `session.sources.list` names it.
    fn source(&self) -> SourceRefOwned {
        source_ref(&self.role, &self.stream)
    }

    /// Stops the source because of `why`, as work of its own: the recorder that polls this has a part in the stop. One stopped and
    /// recorded again by then is left alone.
    fn end(&self, why: Stopped) {
        let Some(session) = self.session.upgrade() else { return };
        let (process, of, source, claim) = (self.process.clone(), self.session.clone(), self.source(), self.claim);
        let work = async move {
            if let (Some(process), Some(session)) = (process.upgrade(), of.upgrade())
                && locked(process.recorders()).holds(claim, &source)
            {
                crate::stop::stop_source(&*process, &*session, source, why);
            }
        };
        if let Err(error) = session.tasks().spawn(ENDER, Box::pin(work)) {
            let error = Error::unavailable(format!("its end did not start: {error}"));
            marks::not_opened(&self.role, &self.stream.name, &error);
        }
    }

    /// The items once the device is back and opens the stream; `None` when it never will be, as the app closes, or as another
    /// module is in the slot of its own: the recording of that one ended.
    async fn back(&self, mut tries: Tries) -> Option<Items> {
        loop {
            let came = or(self.came(&tries.told), self.bound());
            let asked = self.asked_again(&mut tries.asked);
            let same_api = or(came, asked).await?;
            let same_device = self.same_device()?;
            if self.is_module && same_device && !same_api {
                self.end(Stopped::AnotherModule);
                return None;
            }
            if !same_api || !same_device {
                another_device(&self.role, &self.stream.name);
                self.noted(tries.told.clear());
                continue;
            }
            tries.told.begin();
            if let Some(items) = self.tried(&tries.told).await {
                return Some(items);
            }
            self.noted(tries.told.settle());
        }
    }

    /// Whether the device serves the same API, each time it came; `None` when it never will. A stream that did not open
    /// waits for its device like any other once that is gone, and is `told` so.
    async fn came(&self, told: &Told) -> Option<bool> {
        poll_fn(|cx| {
            let (back, is_away) = {
                let mut link = locked(&self.link);
                (link.poll_back(&self.served, cx), connection(&link.device).is_none())
            };
            if is_away {
                self.noted(told.clear());
            }
            back
        })
        .await
    }

    /// Whether the device there serves the same API, each time somebody asked for more tries.
    async fn asked_again(&self, asked: &mut Asked) -> Option<bool> {
        loop {
            asked.next().await;
            let there = poll_fn(|cx| Poll::Ready(locked(&self.link).take_up(&self.served, cx))).await;
            // a device that is not up yet tells once it is
            if there.is_some() {
                return there;
            }
        }
    }

    /// Notes that the source is told otherwise, where that `is_news`.
    fn noted(&self, is_news: bool) {
        if is_news && let Some(process) = self.process.upgrade() {
            process.note(ChangeKind::Sources);
        }
    }

    /// Whether the device there serves the same API, each time the person bound the role to it.
    async fn bound(&self) -> Option<bool> {
        let Some(hold) = &self.hold else { return pending().await };
        loop {
            poll_fn(|cx| hold.poll_moved(cx)).await;
            let there = poll_fn(|cx| Poll::Ready(locked(&self.link).take_up(&self.served, cx))).await;
            // a device that is not up yet tells once it is
            if there.is_some() {
                return there;
            }
        }
    }

    /// The key of the device to go on with and the port it is to be on: those the recording began with, or those the
    /// person bound the role to since.
    fn wanted(&self, process: &H) -> (String, Option<String>) {
        let kept = self.hold.as_ref().and_then(|hold| hub::kept(process, hold));
        let began = || (self.key.clone(), self.seat.port.clone());
        kept.map_or_else(began, |kept| (kept.key, kept.location.as_deref().and_then(usb_port).map(str::to_owned)))
    }

    /// The items at the first try the device lets the stream open; `None` after [TRIES_MAX], with the reason left in
    /// the session's jobs and `told`, and once the device that came back is gone again, as another may be in its place.
    async fn tried(&self, told: &Told) -> Option<Items> {
        let mut refused = None;
        for nth in 0..TRIES_MAX {
            if nth > 0 {
                self.host.sleep_until(self.host.now() + TRY_AFTER).await;
            }
            if self.gone().await {
                return None;
            }
            if let Some(clock) = &self.clock {
                clock.read_anew(&self.cx).await;
            }
            match self.open().await {
                Ok(items) => return if self.gone().await { None } else { Some(items) },
                Err(error) => {
                    marks::not_opened(&self.role, &self.stream.name, &error);
                    refused = Some(error);
                }
            }
        }
        if let Some(error) = refused {
            self.gave_up(told, &error);
        }
        None
    }

    /// Says that the stream is not recorded on, and why: as `told` of its wait, and as a failed job of the session.
    fn gave_up(&self, told: &Told, error: &Error) {
        let (role, stream) = (&self.role, &self.stream.name);
        let why = format!("{role} is back, but {stream} did not open in {TRIES_MAX} tries: {error}");
        told.gave_up(InputStuckOwned {
            at: self.host.now(),
            why: MaxLen::new(cut(&why, INPUT_WHY_MAX).to_owned()).expect("cut to INPUT_WHY_MAX"),
            is_trying: false,
        });
        self.noted(true);
        let (Some(session), Some(actor)) = (self.session.upgrade(), self.actor) else {
            return;
        };
        {
            let mut jobs = session.work().jobs();
            // With every job running there is no room for one more; the log has the reason.
            let Ok((job, _)) = jobs.start(JOB, actor, "opening again") else {
                return;
            };
            jobs.end(job, Ended::Failed(&why));
        }
        session.note(ChangeKind::Jobs);
    }

    async fn gone(&self) -> bool {
        poll_fn(|cx| Poll::Ready(locked(&self.link).poll_gone(cx))).await
    }

    /// Whether the device under the role is the one the recording began with, on the same port or the one the person
    /// bound the role to, as far as the hub tells; `None` once the app closes.
    fn same_device(&self) -> Option<bool> {
        let process = self.process.upgrade()?;
        let seat = Seat { serial: self.seat.serial.clone(), port: self.wanted(&process).1 };
        Some(seat.may_be(&Seat::of(&*process, &self.role)))
    }

    /// Opens the stream; its items end when the device's connection is another.
    async fn open(&self) -> Result<Items, Error> {
        // before the stream opens, so that the device streams once: the readings close theirs
        let tap = self.readings.recorded();
        Ok(match self.asked().await? {
            Items::Plain(items) => Items::Plain(self.until_gone(tap.through(items, Sent::Samples))),
            Items::Positioned(items) => Items::Positioned(self.until_gone(tap.through(items, Sent::Samples))),
            Items::Observed { updates, sampled } => {
                let sent = if sampled { Sent::Samples } else { Sent::Changes };
                Items::Observed { updates: self.until_gone(tap.through(updates, sent)), sampled }
            }
            kept @ Items::Kept { .. } => kept,
        })
    }

    async fn asked(&self) -> Result<Items, Error> {
        let path = &self.stream.path;
        if let Feed::Property { batched } = self.stream.feed {
            return crate::observing::open(&*self.device, &self.cx, path, batched).await;
        }
        match self.device.request(&self.cx, path, PathOp::Open(Vec::new())).await? {
            PathAnswer::Positioned { items, .. } => Ok(Items::Positioned(items)),
            opened => opened.into_stream().map(Items::Plain),
        }
    }

    /// `items` up to the last that came before the slot's connection was replaced or taken out.
    fn until_gone<T: 'static>(&self, mut items: ItemStream<T>) -> ItemStream<T> {
        let link = self.link.clone();
        item_stream(futures_lite::stream::poll_fn(move |cx| {
            let next = Stream::poll_next(items.as_mut(), cx);
            if next.is_pending() && locked(&link).poll_gone(cx) {
                return Poll::Ready(None);
            }
            next
        }))
    }
}

/// Which device it is, and where it is plugged in, each where the hub told it.
#[derive(Default)]
struct Seat {
    serial: Option<String>,
    /// The USB port, such as "3-1.2". A device reached another way has none.
    port: Option<String>,
}

impl Seat {
    /// The seat of the device bound to `role`.
    fn of(process: &impl RecordHost, role: &str) -> Self {
        let Some(origin) = crate::hub::origin(process, role) else {
            return Self::default();
        };
        Self {
            port: origin.location.as_deref().and_then(usb_port).map(str::to_owned),
            serial: Some(origin.serial).filter(|serial| !serial.is_empty()),
        }
    }

    /// Whether nothing tells `other` to be another device or on another port.
    fn may_be(&self, other: &Self) -> bool {
        let same = |one: &Option<String>, other: &Option<String>| one.is_none() || other.is_none() || one == other;
        same(&self.serial, &other.serial) && same(&self.port, &other.port)
    }
}

/// The USB port `location` names; `None` for a device that is elsewhere.
fn usb_port(location: &str) -> Option<&str> {
    location.strip_prefix(USB)?.split_whitespace().next()
}

/// Tells the API that a presence says is served from any other; `None` while there is none.
type Served = fn(MountPresenceOwned) -> Option<Vec<u8>>;

/// The hash of the API of a device.
fn api_hash(presence: MountPresenceOwned) -> Option<Vec<u8>> {
    match presence {
        MountPresenceOwned::Up { hash, .. } => Some(hash.no_docs.hash),
        MountPresenceOwned::Absent | MountPresenceOwned::Unknown(_) => None,
    }
}

/// The way to a device, watched from the start of a recording on.
struct Link {
    device: Arc<MountCell>,
    changes: ItemStream<MountPresenceOwned>,
    /// The connection the stream is asked for on; weak, so that an old one closes.
    connection: Option<Weak<dyn MountBackend>>,
    tells: Served,
    /// The API the device serves now as `tells` gives it, `None` while it is away.
    served: Option<Vec<u8>>,
    /// The device's presence changed since that connection was taken.
    moved: bool,
    /// The changes ended: the device's slot is gone.
    over: bool,
}

impl Link {
    fn new(device: Arc<MountCell>, tells: Served) -> Self {
        Self {
            changes: device.presence_changes(),
            connection: None,
            device,
            tells,
            served: None,
            moved: false,
            over: false,
        }
    }

    /// Watches from now on.
    fn begin(&mut self, cx: &mut Context<'_>) {
        self.connection = self.settled(cx);
        self.moved = false;
    }

    /// The connection in the slot, once all changes up to it are taken.
    fn settled(&mut self, cx: &mut Context<'_>) -> Option<Weak<dyn MountBackend>> {
        loop {
            let before = connection(&self.device);
            self.look(cx);
            let after = connection(&self.device);
            if same(before.as_ref(), after.as_ref()) {
                return after;
            }
        }
    }

    /// Takes the changes that are there.
    fn look(&mut self, cx: &mut Context<'_>) {
        while !self.over {
            let Poll::Ready(change) = Stream::poll_next(self.changes.as_mut(), cx) else {
                return;
            };
            self.moved = true;
            self.over = change.is_none();
            self.served = change.and_then(Result::ok).and_then(self.tells);
        }
    }

    /// Whether the slot holds another connection than the stream's, or none.
    fn poll_gone(&mut self, cx: &mut Context<'_>) -> bool {
        self.look(cx);
        let now = connection(&self.device);
        now.is_none() || !same(self.connection.as_ref(), now.as_ref())
    }

    /// Ready once the connection the stream was on is no longer the slot's, or changed since.
    fn poll_left(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        if self.poll_gone(cx) || self.moved || self.over {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }

    /// Takes the connection in the slot now as the stream's; whether it serves the API of `hash`, `None` while the
    /// device is away.
    fn take_up(&mut self, hash: &[u8], cx: &mut Context<'_>) -> Option<bool> {
        self.connection = self.settled(cx);
        self.connection.as_ref()?;
        let same = self.served.as_ref().map(|served| served == hash);
        self.moved &= same.is_none();
        same
    }

    /// Ready each time the device came, with whether it serves the API of `hash`; with `None` when it never will.
    fn poll_back(&mut self, hash: &[u8], cx: &mut Context<'_>) -> Poll<Option<bool>> {
        let now = self.settled(cx);
        if self.over {
            return Poll::Ready(None);
        }
        match &self.served {
            Some(served) if self.moved => {
                self.moved = false;
                self.connection = now;
                Poll::Ready(Some(served == hash))
            }
            _ => Poll::Pending,
        }
    }
}

/// The connection in the slot of `device` now.
fn connection(device: &MountCell) -> Option<Weak<dyn MountBackend>> {
    device.backend().map(|backend| Arc::downgrade(&backend))
}

fn same(one: Option<&Weak<dyn MountBackend>>, other: Option<&Weak<dyn MountBackend>>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => Weak::ptr_eq(one, other),
        (one, other) => one.is_none() && other.is_none(),
    }
}

/// Another device, or one of another API, came under `role`: `stream` waits for its own.
fn another_device(role: &str, stream: &str) {
    logweaver_marks::warn!(
        name: "record.another_device",
        "{role} is another device now, {stream} waits for its own",
        role: str = role,
        stream: str = sw_actors::head(stream, STREAM_HEAD_MAX)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(serial: &str, location: &str) -> Seat {
        Seat {
            serial: Some(serial.to_owned()),
            port: usb_port(location).map(str::to_owned),
        }
    }

    #[test]
    fn only_the_same_device_on_the_same_port_goes_on() {
        let began = seat("A", "usb 3-1.2 c0de:cafe");
        assert!(began.may_be(&seat("A", "usb 3-1.2 c0de:cafe")));
        assert!(!began.may_be(&seat("A", "usb 3-1.3 c0de:cafe")), "another port is a new input");
        assert!(!began.may_be(&seat("B", "usb 3-1.2 c0de:cafe")), "another device");
        assert!(began.may_be(&seat("A", "CAN bus can0, node 7")), "a port is compared only where both have one");
        assert!(began.may_be(&Seat::default()), "the hub told nothing");
    }
}
