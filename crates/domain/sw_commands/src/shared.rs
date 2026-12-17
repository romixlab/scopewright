//! The state of the session, which every area of the API works on.

use crate::devices::Devices;
use crate::feed::Feed;
use crate::gate::Bindings;
use crate::hub::Bench;
use crate::jobs::Jobs;
use crate::latest::Watchers;
use crate::layouts::{Arranger, Files};
use crate::lines::Lines;
use crate::lock::locked;
use crate::project::Project;
use crate::view::PRESENCE_WATCHERS_MAX;
use crate::{Clock, Tasks, marks};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use sw_actors::{Actors, Moved};
use sw_api_types::{ActViewOwned, ActorKind, SessionId, TimeRange, TrackRef};
use sw_devices::HubPort;
use sw_items::i2c::I2cCallOwned;
use sw_layouts::Current;
use sw_session::{Doer, TapeError, Tapes, View};
use sw_session_api::ChangeKind;
use sw_view_api::PresenceOwned;

/// The id of the process's one session.
// TODO(PLAT-8): a process holds several sessions, one per open project.
pub const SESSION: SessionId = SessionId(1);

/// What [Commands](crate::Commands), the [Gate](crate::Gate) and the mounted devices share.
pub(crate) struct Shared {
    pub(crate) actors: Arc<Actors>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) tasks: Arc<dyn Tasks>,
    pub(crate) tapes: Mutex<Tapes>,
    /// The record of the process, which numbers the runs of the tapes.
    pub(crate) record: [u8; 16],
    /// Where the project lies on disk; none for a session in memory.
    pub(crate) project: Mutex<Option<Project>>,
    /// How many times the tapes moved to another store: an open, a save under a new name, a close.
    pub(crate) stores: AtomicU64,
    pub(crate) view: Mutex<View>,
    pub(crate) layout: Mutex<Current>,
    pub(crate) files: Mutex<Option<Arc<Files>>>,
    /// The app shell a layout arranges, once the app gave one.
    pub(crate) arranger: Mutex<Option<Arc<dyn Arranger>>>,
    /// The callers that follow the presence of actors in the view.
    pub(crate) presence: Mutex<Watchers<PresenceOwned, PRESENCE_WATCHERS_MAX>>,
    pub(crate) devices: Devices,
    /// The WireWeaver hub, once the app gave one.
    pub(crate) hub: Mutex<Option<Arc<dyn HubPort>>>,
    /// The session's roles, the project's labels of devices, and the devices last found.
    pub(crate) roles: Mutex<Bench>,
    pub(crate) bindings: Mutex<Bindings>,
    /// What changed, for `session.changes`.
    pub(crate) feed: Feed,
    /// Acts that could not be written because the tapes were full.
    pub(crate) unrecorded: AtomicU64,
    /// The line each UART port was last set to.
    pub(crate) lines: Arc<Lines>,
    /// The long commands running in the background, and those that ended last.
    pub(crate) jobs: Mutex<Jobs>,
    /// The spectrograms of sound tracks (TL-10).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) spectrograms: Mutex<crate::spectrograms::Spectrograms>,
}

impl Drop for Shared {
    /// Removes the scratch folder of an untitled project without tapes, comments and markers; one with some stays to
    /// be recovered.
    fn drop(&mut self) {
        // A lock poisoned by a panic leaves the folder.
        let (Ok(project), Ok(tapes)) = (self.project.get_mut(), self.tapes.get_mut()) else {
            return;
        };
        if let Some(project) = project
            && project.untitled_now()
            && tapes.list().is_empty()
            && !tapes.has_items()
        {
            project.drop_scratch();
        }
    }
}

impl Shared {
    /// The state of a session over `actors` and `tapes`, its changes told on `clock` and numbered by `record`.
    pub(crate) fn new(actors: Arc<Actors>, clock: Arc<dyn Clock>, tasks: Arc<dyn Tasks>, tapes: Tapes, record: [u8; 16]) -> Self {
        let mut view = View::default();
        if let Ok(person) = actors.me(sw_actors::Connection(wire_weaver::ConnectionId::LOCAL.0)) {
            view.set_person(person.id);
        }
        Self {
            actors,
            feed: Feed::new(SESSION, clock.clone(), record),
            clock,
            tasks,
            tapes: Mutex::new(tapes),
            record,
            project: Mutex::default(),
            stores: AtomicU64::new(0),
            view: Mutex::new(view),
            layout: Mutex::default(),
            files: Mutex::default(),
            arranger: Mutex::default(),
            presence: Mutex::default(),
            devices: Devices::default(),
            hub: Mutex::default(),
            roles: Mutex::default(),
            bindings: Mutex::new(Bindings::default()),
            unrecorded: AtomicU64::new(0),
            lines: Arc::default(),
            jobs: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            spectrograms: Mutex::default(),
        }
    }

    /// Notes from now on what changes of the actors.
    pub(crate) fn following_actors(self: Arc<Self>) -> Arc<Self> {
        let session = Arc::downgrade(&self);
        self.actors.follow(Arc::new(move |moved| {
            let Some(shared) = session.upgrade() else { return };
            shared.note(match moved {
                Moved::Actors => ChangeKind::Actors,
                Moved::Grants => ChangeKind::Grants,
                Moved::Approval(approval) => ChangeKind::Approval(approval),
            });
        }));
        self
    }

    pub(crate) fn tapes(&self) -> MutexGuard<'_, Tapes> {
        locked(&self.tapes)
    }

    pub(crate) fn view(&self) -> MutexGuard<'_, View> {
        locked(&self.view)
    }

    /// Runs `change` on the tapes, and notes what it changed of them.
    pub(crate) fn change_tapes<T>(&self, change: impl FnOnce(&mut Tapes) -> T) -> T {
        let (done, moved) = {
            let mut tapes = self.tapes();
            (change(&mut tapes), tapes.take_moved())
        };
        if moved.tapes {
            self.note(ChangeKind::Tapes);
        }
        if moved.recording {
            self.note(ChangeKind::Capture);
        }
        done
    }

    /// Runs `change` on the view, and notes it when the view is another one then.
    pub(crate) fn change_view<T>(&self, change: impl FnOnce(&mut View) -> T) -> T {
        let (done, moved) = {
            let mut view = self.view();
            let before = view.get().clone();
            (change(&mut view), *view.get() != before)
        };
        if moved {
            self.note(ChangeKind::View);
        }
        done
    }

    /// Notes that `what` changed, for the callers that follow the session's changes.
    pub(crate) fn note(&self, what: ChangeKind) {
        self.feed.note(what);
    }

    /// Gives the presence in the view to every caller that follows it.
    pub(crate) fn publish_presence(&self) {
        let now = self.view().presence();
        locked(&self.presence).publish(&now);
    }

    /// Writes `act` on the Who track of the current tape, opening a bench tape outside a recording.
    pub(crate) fn record(&self, act: ActViewOwned) {
        // An actor gone before its act is written is named by its id.
        let info = self.actors.get(act.actor);
        let fallback = format!("actor {:016x}", act.actor.0);
        let doer = match &info {
            Some(info) => Doer { name: info.name.as_str(), kind: info.kind },
            None => Doer { name: &fallback, kind: ActorKind::Tool },
        };
        // A full set of tapes keeps the act off the track; the session shows the tape limit, not each act.
        match self.change_tapes(|tapes| tapes.record_act(&act, doer)) {
            Ok(lane) => {
                let track = TrackRef { tape: lane.tape, track: lane.track };
                self.note(ChangeKind::Items { track, range: act.span, added: ww_si::Count::new(1) });
            }
            Err(error) => self.unrecorded(&error),
        }
    }

    /// Writes `call`, made on the bus `bus` of the device of `role` over `span`, on that bus's I2C track (I2C-2).
    pub(crate) fn record_i2c(&self, call: &I2cCallOwned, (role, bus): (&str, &str), span: TimeRange) {
        match self.change_tapes(|tapes| tapes.record_i2c(call, role, bus)) {
            Ok(track) => self.note(ChangeKind::Items { track, range: span, added: ww_si::Count::new(1) }),
            Err(error) => self.unrecorded(&error),
        }
    }

    fn unrecorded(&self, error: &TapeError) {
        self.unrecorded.fetch_add(1, Ordering::Relaxed);
        marks::unrecorded(error);
    }
}
