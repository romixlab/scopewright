//! A sound card's recording goes on once the card is back (REC-19): a take ends with its device, and the next one
//! begins onto the same tracks, with nothing on them for the time between.
//!
//! The input is an endpoint of one card on one port, so only that card on that port is opened again by itself; the card
//! on another port is one more endpoint, taken once the person binds the role to it (`hub.bind`). It is tried every
//! [TRY_AFTER], as no backend tells each return. While it is away the source stays recorded and is told as waiting. The
//! wait ends with Stop waiting, and with every stop of the source, as that takes the source out of the session's takes.

use super::{Card, Gone, Opened, last_take, refused, take};
use crate::host::{RecordHost, RecordedSession as _};
use crate::hub::{self, Hold};
use crate::marks;
use crate::sources::{Away, SOUND_SOURCE, away_sound, device_key, sound_of};
use crate::stop::stop_source;
use crate::takes::sound_source;
use crate::waiting::Lanes;
use futures_channel::oneshot;
use futures_lite::future::or;
use std::sync::{Arc, Weak};
use sw_api_types::{SessionSpan, TapeId};
use sw_capture::eventfull_store::describe::track_def_id;
use sw_devices::SoundError;
use sw_jobs::Host as _;
use sw_session::Stopped;
use sw_session_api::{ChangeKind, TakeOnto, WhenBack};
use sw_session_host::Clock;
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use sw_sound_take::SoundTakeError;
use wire_weaver::call::Error;

/// The time between two tries to open a card that went.
const TRY_AFTER: SessionSpan = SessionSpan::new(1_000_000_000);

/// Longest time between two tries of a card that opens and does not start: each try begins a run and drops it.
const TRY_AFTER_MAX: SessionSpan = SessionSpan::new(60_000_000_000);

/// What the work that keeps a source going is called.
const KEEPER: &str = "sw-sound-keeper";

/// What a try to begin the next take is called: it opens the device.
const TRY: &str = "sw-sound-try";

/// Keeps the recording of one sound card's input going, from take to take.
pub(super) struct Keeper<H: RecordHost> {
    session: Weak<H::Session>,
    tape: TapeId,
    card: Card<H>,
    /// The key the person's choice for the card's return is kept by, and the card's own.
    key: String,
    /// Keeps the card for the role while it is away; `None` for a card not from the hub.
    hold: Option<Arc<Hold>>,
    /// Tells the source held from a later recording of it.
    id: Arc<()>,
}

/// How a try to begin the next take ended.
enum Tried {
    /// It runs, and tells once its device went.
    Runs(oneshot::Receiver<Gone>),
    /// The card is not back, or does not open yet.
    Away(SoundError),
    /// The card opens and refuses to start.
    Refused(SoundError),
    /// No take of it can begin any more.
    Over,
}

impl<H: RecordHost> Clone for Keeper<H> {
    fn clone(&self) -> Self {
        Self {
            session: self.session.clone(),
            tape: self.tape,
            card: self.card.clone(),
            key: self.key.clone(),
            hold: self.hold.clone(),
            id: Arc::clone(&self.id),
        }
    }
}

impl<H: RecordHost> Keeper<H> {
    /// The keeper of the recording of `card` in `session`, whose takes join `tape`.
    pub(super) fn new(session: &Arc<H::Session>, tape: TapeId, card: Card<H>) -> Self {
        // a card whose app closes has nothing to go on with
        let process = card.process.upgrade();
        let key = process.as_ref().map(|process| device_key(&**process, &card.role));
        let hold = process.and_then(|process| hub::hold(&*process, &card.role));
        Self {
            session: Arc::downgrade(session),
            tape,
            key: key.unwrap_or_default(),
            hold: hold.map(Arc::new),
            card,
            id: Arc::new(()),
        }
    }

    /// The role of its card.
    pub(super) fn role(&self) -> &str {
        &self.card.role
    }

    /// What tells its source from a later recording of it.
    pub(super) fn id(&self) -> Arc<()> {
        Arc::clone(&self.id)
    }

    /// Keeps the source going from the take that tells `gone` on, until `ended`. Without room for the work the take
    /// runs all the same and ends with its device.
    pub(super) fn keep(self, session: &H::Session, gone: oneshot::Receiver<Gone>, ended: oneshot::Receiver<()>) {
        let role = self.card.role.clone();
        let process = self.card.process.clone();
        let until = async move {
            ended.await.ok();
        };
        let work = async move {
            or(until, self.run(gone)).await;
            // a stop that ended a wait told of itself before the wait was gone
            if let Some(process) = process.upgrade() {
                process.note(ChangeKind::Sources);
            }
        };
        if let Err(error) = session.tasks().spawn(KEEPER, Box::pin(work)) {
            let error = Error::unavailable(format!("it does not go on by itself: {error}"));
            marks::not_opened(&role, SOUND_SOURCE, &error);
        }
    }

    /// Begins a take each time the device of the last one is back, until the source records no more.
    async fn run(mut self, mut gone: oneshot::Receiver<Gone>) {
        while let Ok(Gone { placed }) = gone.await {
            if placed {
                // the tracks of the take that went, also where the first began tracks of its own
                self.card.layout.onto = TakeOnto::Last;
            }
            let Some(next) = self.back().await else { return };
            gone = next;
        }
        // the take failed: a source that records nothing is not told as recorded
        self.stop();
    }

    /// Waits for the card and begins its next take; `None` once the source records no more.
    async fn back(&mut self) -> Option<oneshot::Receiver<Gone>> {
        let process = self.card.process.upgrade()?;
        if process.inputs().when_back(&self.wanted(&process)) == WhenBack::Wait {
            self.stop();
            return None;
        }
        let mut wait = process.inputs().wait(self.away(&process));
        process.note(ChangeKind::Sources);
        let clock = Arc::clone(process.clock());
        // the wait may outlast the app
        drop(process);
        let stopped = async {
            wait.stopped().await;
            None
        };
        let next = or(stopped, self.begun(&*clock)).await;
        if next.is_none() {
            self.stop();
        }
        drop(wait);
        if let Some(process) = self.card.process.upgrade() {
            process.note(ChangeKind::Sources);
        }
        next
    }

    /// The next take once it runs; `None` when none can begin any more. A reason why the card does not open is logged
    /// once.
    async fn begun(&mut self, clock: &dyn Clock) -> Option<oneshot::Receiver<Gone>> {
        let mut told = None;
        let mut pause = TRY_AFTER;
        loop {
            clock.sleep_until(clock.now() + pause).await;
            if !self.is_here()? {
                continue;
            }
            let tasks = Arc::clone(self.session.upgrade()?.tasks());
            let keeper = self.clone();
            let error = match blocking(&*tasks, TRY, move || keeper.tried()).await {
                Ok(Tried::Runs(gone)) => return Some(gone),
                Ok(Tried::Over) => return None,
                Ok(Tried::Away(error)) => {
                    pause = TRY_AFTER;
                    error
                }
                Ok(Tried::Refused(error)) => {
                    pause = longer(pause);
                    error
                }
                // a host out of threads may have one at the next try
                Err(error) => {
                    marks::not_opened(&self.card.role, SOUND_SOURCE, &error);
                    continue;
                }
            };
            if told.as_ref() != Some(&error) {
                marks::not_opened(&self.card.role, SOUND_SOURCE, &refused(&self.card.role, &error));
                told = Some(error);
            }
        }
    }

    /// The key of the card to go on with: its own, or the one the person bound the role to since.
    fn wanted(&self, process: &H) -> String {
        let kept = self.hold.as_ref().and_then(|hold| hub::kept(process, hold));
        kept.map_or_else(|| self.key.clone(), |kept| kept.key)
    }

    /// The card's source while it is away: the channels and the format of the take that went.
    fn away(&self, process: &H) -> Away {
        let channels = self.card.input.format().map(|format| format.channels);
        Away {
            info: away_sound(process, &self.card.role, &self.wanted(process), channels),
            format: self.card.input.input_format(),
            lanes: self.lanes(),
        }
    }

    /// The lanes the next take goes on on, those of the last take; `None` where it takes tracks of its own.
    fn lanes(&self) -> Option<Lanes> {
        if self.card.layout.onto != TakeOnto::Last {
            return None;
        }
        let session = self.session.upgrade()?;
        let store = Arc::clone(session.tapes().captures().store());
        let (_, run) = last_take(&*session, &store, &self.card.role)?;
        let tracks = store.described(run).ok()?.tracks.values().map(track_def_id).collect();
        Some(Lanes::from_now(&*session, tracks))
    }

    /// Whether the card may be opened: the role has no other device. Takes up the card the person bound the role to
    /// once that is under it. `None` once the app closes.
    fn is_here(&mut self) -> Option<bool> {
        let process = self.card.process.upgrade()?;
        let now = process.devices().key_of(&self.card.role);
        let wanted = self.wanted(&process);
        if wanted == self.key {
            return Some(now.is_none_or(|key| key == self.key));
        }
        if now.as_ref() != Some(&wanted) {
            return Some(false);
        }
        let Some(input) = sound_of(&*process, &self.card.role) else {
            return Some(false);
        };
        self.card.input = input;
        self.key = wanted;
        Some(true)
    }

    /// Opens the card and begins a take, held in place of the one that ended.
    fn tried(&self) -> Tried {
        let Some(session) = self.session.upgrade() else {
            return Tried::Over;
        };
        if !self.held(&session) {
            return Tried::Over;
        }
        let opened = match self.card.input.open() {
            Ok(opened) => Opened { card: self.card.clone(), opened },
            Err(error) => return Tried::Away(error),
        };
        // opening takes its time, and a source stopped meanwhile gets no more take
        if !self.held(&session) {
            return Tried::Over;
        }
        let (next, gone) = match take(&session, self.tape, opened) {
            Ok(begun) => begun,
            Err(SoundTakeError::Refused(refusal)) => return Tried::Refused(SoundError::Refused(refusal)),
            Err(error) => {
                marks::sound_not_placed(&self.card.role, &error);
                return Tried::Over;
            }
        };
        let stale = {
            let mut takes = locked(&session.takes().held);
            match takes.iter_mut().find(|held| Arc::ptr_eq(&held.id, &self.id)) {
                Some(held) => core::mem::replace(&mut held.take, next),
                // the source was stopped while the take began
                None => next,
            }
        };
        // outside the lock: this waits for the thread of the take, one that ended or one nothing holds
        if let Err(error) = stale.stop() {
            marks::sound_not_placed(&self.card.role, &error);
        }
        Tried::Runs(gone)
    }

    /// Whether `session` still records the source.
    fn held(&self, session: &H::Session) -> bool {
        locked(&session.takes().held).iter().any(|held| Arc::ptr_eq(&held.id, &self.id))
    }

    /// Stops the source, unless a stop came first.
    fn stop(&self) {
        let (Some(process), Some(session)) = (self.card.process.upgrade(), self.session.upgrade()) else {
            return;
        };
        if self.held(&session) {
            stop_source(&*process, &*session, sound_source(&self.card.role), Stopped::Asked);
        }
    }
}

/// The time to the next try after a card refused to start `pause` after the try before.
fn longer(pause: SessionSpan) -> SessionSpan {
    SessionSpan::new(pause.get().saturating_mul(2).min(TRY_AFTER_MAX.get()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_that_refuses_to_start_is_tried_ever_less_often() {
        let tries = core::iter::successors(Some(TRY_AFTER), |pause| Some(longer(*pause)));
        let seconds: Vec<_> = tries.take(9).map(|pause| pause.get() / 1_000_000_000).collect();
        assert_eq!(seconds, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
    }
}
