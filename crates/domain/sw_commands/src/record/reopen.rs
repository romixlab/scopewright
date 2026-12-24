//! A stream of a device opened for a recording, and opened again each time the device comes back (TL-4).
//!
//! A stream ends with its device: when it says so, or when the role's slot holds another connection or none, as a
//! stream of the old one may never end. It is opened again once the device is there after that. A stream that ended
//! while its device stayed waits for the same: the device closed it, and would close it again.
//!
//! A stream that opens at none of its tries leaves a failed job of [JOB] in `session.jobs.list`, which says why.

use super::followed::FollowedClock;
use crate::Clock;
use crate::calls::connection as caller;
use crate::lock::locked;
use crate::marks;
use crate::process::Process;
use crate::sources::{Streaming, stream_readings};
use crate::state::Session;
use core::future::poll_fn;
use core::task::{Context, Poll};
use futures_lite::Stream;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::{ActorId, SessionSpan};
use sw_capture::Items;
use sw_devices::{DeviceStream, Feed, Sent, StreamReadings};
use sw_jobs::Ended;
use sw_session_api::ChangeKind;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{Error, ItemStream, item_stream};
use wire_weaver::slot::{MountBackend, MountCell};
use wire_weaver::ww_api::mount::MountPresenceOwned;

/// Most times a stream is asked for after its device came back; after that it waits for the device to come again.
const TRIES_MAX: u32 = 5;

/// The time between two tries: a device that just started may not serve its streams yet.
const TRY_AFTER: SessionSpan = SessionSpan::new(1_000_000_000);

/// The command that the job of a stream that did not open again names.
const JOB: &str = "capture.record";

/// Longest name of a stream in a mark, in bytes: it shares a mark's 128 bytes of arguments with the role.
const STREAM_HEAD_MAX: usize = 64;

/// Opens one stream of a device, as often as the device comes back.
pub(super) struct Opener {
    /// Tells which device is under the role; gone with the app.
    process: Weak<Process>,
    /// The session that records.
    session: Weak<Session>,
    /// Who records; `None` when they left before the stream opened.
    actor: Option<ActorId>,
    cx: CallContext,
    role: String,
    /// What answers at the stream's path.
    device: Arc<dyn ByPath>,
    /// The levels shown of the stream: while it records they come from the recording's items (REC-15).
    readings: Arc<StreamReadings>,
    /// The hash of the API the device served when the stream was found.
    served: Vec<u8>,
    /// The device's serial number, where the hub told it.
    serial: Option<String>,
    stream: DeviceStream,
    clock: Option<Arc<FollowedClock>>,
    host: Arc<dyn Clock>,
    link: Arc<Mutex<Link>>,
}

impl Opener {
    /// An opener of `stream` of `device` for a recording of `session`, whose items `clock` places.
    pub(super) fn new(
        (process, session): (&Arc<Process>, &Arc<Session>),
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
            actor: process.actors.me(caller(&cx)).ok().map(|me| me.id),
            cx,
            role: device.role.clone(),
            device: device.device.clone(),
            readings: stream_readings(process, device, stream),
            served: device.served.clone(),
            serial: serial(process, &device.role),
            stream: stream.clone(),
            clock,
            host: process.clock.clone(),
            link: Arc::new(Mutex::new(Link::new(device.mount.clone()))),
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

    /// The items once the device is back; `None` when it never will be, as the app closes.
    async fn again(self: Arc<Self>) -> Option<Items> {
        loop {
            let same_api = poll_fn(|cx| locked(&self.link).poll_back(&self.served, cx)).await?;
            if !same_api || !self.same_device()? {
                another_device(&self.role, &self.stream.name);
                continue;
            }
            if let Some(items) = self.tried().await {
                return Some(items);
            }
        }
    }

    /// The items at the first try the device lets the stream open; `None` after [TRIES_MAX], with the reason left in
    /// the session's jobs, and once the device that
    /// came back is gone again, as another may be in its place.
    async fn tried(&self) -> Option<Items> {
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
            self.gave_up(&error);
        }
        None
    }

    /// Leaves a failed job in the session that says the stream is not recorded on, and why.
    fn gave_up(&self, error: &Error) {
        let (Some(session), Some(actor)) = (self.session.upgrade(), self.actor) else {
            return;
        };
        let (role, stream) = (&self.role, &self.stream.name);
        let why = format!("{role} is back, but {stream} did not open in {TRIES_MAX} tries: {error}");
        {
            let mut jobs = session.work.jobs();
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

    /// Whether the device under the role is the one the recording began with, as far as serial numbers tell; `None`
    /// once the app closes.
    fn same_device(&self) -> Option<bool> {
        let process = self.process.upgrade()?;
        let now = serial(&process, &self.role);
        Some(self.serial.is_none() || now.is_none() || self.serial == now)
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

/// The serial number of the device bound to `role`, where the hub told it.
fn serial(process: &Process, role: &str) -> Option<String> {
    crate::hub::origin(process, role).map(|origin| origin.serial).filter(|serial| !serial.is_empty())
}

/// The way to a device, watched from the start of a recording on.
struct Link {
    device: Arc<MountCell>,
    changes: ItemStream<MountPresenceOwned>,
    /// The connection the stream is asked for on; weak, so that an old one closes.
    connection: Option<Weak<dyn MountBackend>>,
    /// The hash of the API the device serves now, `None` while it is away.
    served: Option<Vec<u8>>,
    /// The device's presence changed since that connection was taken.
    moved: bool,
    /// The changes ended: the device's slot is gone.
    over: bool,
}

impl Link {
    fn new(device: Arc<MountCell>) -> Self {
        Self {
            changes: device.presence_changes(),
            connection: None,
            device,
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
            self.served = match change {
                Some(Ok(MountPresenceOwned::Up { hash, .. })) => Some(hash.no_docs.hash),
                _ => None,
            };
        }
    }

    /// Whether the slot holds another connection than the stream's, or none.
    fn poll_gone(&mut self, cx: &mut Context<'_>) -> bool {
        self.look(cx);
        let now = connection(&self.device);
        now.is_none() || !same(self.connection.as_ref(), now.as_ref())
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
