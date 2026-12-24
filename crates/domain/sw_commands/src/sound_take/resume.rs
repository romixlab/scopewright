//! A sound card's recording goes on once the card is back (REC-19): a take ends with its device, and the next one
//! begins onto the same tracks, with nothing on them for the time between.
//!
//! The input is an endpoint of one card on one port, so only that card on that port is opened again. It is tried every
//! [TRY_AFTER], as no backend tells each return. While it is away the source stays recorded and is told as waiting. The
//! wait ends with Stop waiting, and with every stop of the source, as that takes the source out of the session's takes.

use super::{Card, Gone, Opened, refused, sound_source, take};
use crate::host::blocking;
use crate::lock::locked;
use crate::marks;
use crate::sources::{SOUND_SOURCE, device_key};
use crate::state::Session;
use crate::{Clock, record};
use futures_channel::oneshot;
use futures_lite::future::or;
use std::sync::{Arc, Weak};
use sw_api_types::{SessionSpan, TapeId};
use sw_devices::SoundError;
use sw_session_api::{ChangeKind, TakeOnto, WhenBack};
use sw_sound_take::SoundTakeError;
use wire_weaver::call::Error;

/// The time between two tries to open a card that went.
const TRY_AFTER: SessionSpan = SessionSpan::new(1_000_000_000);

/// What the work that keeps a source going is called.
const KEEPER: &str = "sw-sound-keeper";

/// What a try to begin the next take is called: it opens the device.
const TRY: &str = "sw-sound-try";

/// Keeps the recording of one sound card's input going, from take to take.
#[derive(Clone)]
pub(super) struct Keeper {
    session: Weak<Session>,
    tape: TapeId,
    card: Card,
    /// The key the person's choice for the card's return is kept by, and the card's own.
    key: String,
    /// Tells the source held from a later recording of it.
    id: Arc<()>,
}

/// How a try to begin the next take ended.
enum Tried {
    /// It runs, and tells once its device went.
    Runs(oneshot::Receiver<Gone>),
    /// The card is not back, or does not open yet.
    Away(SoundError),
    /// No take of it can begin any more.
    Over,
}

impl Keeper {
    /// The keeper of the recording of `card` in `session`, whose takes join `tape`.
    pub(super) fn new(session: &Arc<Session>, tape: TapeId, card: Card) -> Self {
        // a card whose app closes has nothing to go on with
        let key = card.process.upgrade().map(|process| device_key(&process, &card.role));
        Self {
            session: Arc::downgrade(session),
            tape,
            key: key.unwrap_or_default(),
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
    pub(super) fn keep(self, session: &Session, gone: oneshot::Receiver<Gone>, ended: oneshot::Receiver<()>) {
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
        if let Err(error) = session.tasks.spawn(KEEPER, Box::pin(work)) {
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
    async fn back(&self) -> Option<oneshot::Receiver<Gone>> {
        let process = self.card.process.upgrade()?;
        if process.inputs.when_back(&self.key) == WhenBack::Wait {
            self.stop();
            return None;
        }
        let mut wait = process.inputs.wait(sound_source(&self.card.role));
        process.note(ChangeKind::Sources);
        let clock = Arc::clone(&process.clock);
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
    async fn begun(&self, clock: &dyn Clock) -> Option<oneshot::Receiver<Gone>> {
        let mut told = None;
        loop {
            clock.sleep_until(clock.now() + TRY_AFTER).await;
            if self.another_card()? {
                continue;
            }
            let tasks = Arc::clone(&self.session.upgrade()?.tasks);
            let keeper = self.clone();
            match blocking(&*tasks, TRY, move || keeper.tried()).await {
                Ok(Tried::Runs(gone)) => return Some(gone),
                Ok(Tried::Over) => return None,
                Ok(Tried::Away(error)) => {
                    if told.as_ref() != Some(&error) {
                        marks::not_opened(&self.card.role, SOUND_SOURCE, &refused(&self.card.role, &error));
                        told = Some(error);
                    }
                }
                // a host out of threads may have one at the next try
                Err(error) => marks::not_opened(&self.card.role, SOUND_SOURCE, &error),
            }
        }
    }

    /// Whether the role has another device now; `None` once the app closes.
    fn another_card(&self) -> Option<bool> {
        let now = self.card.process.upgrade()?.devices.key_of(&self.card.role);
        Some(now.is_some_and(|key| key != self.key))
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
        let (next, gone) = match take(&session, self.tape, opened) {
            Ok(begun) => begun,
            Err(SoundTakeError::Refused(refusal)) => return Tried::Away(SoundError::Refused(refusal)),
            Err(error) => {
                marks::sound_not_placed(&self.card.role, &error);
                return Tried::Over;
            }
        };
        let stale = {
            let mut takes = locked(&session.takes.0);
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
    fn held(&self, session: &Session) -> bool {
        locked(&session.takes.0).iter().any(|held| Arc::ptr_eq(&held.id, &self.id))
    }

    /// Stops the source, unless a stop came first.
    fn stop(&self) {
        let (Some(process), Some(session)) = (self.card.process.upgrade(), self.session.upgrade()) else {
            return;
        };
        if self.held(&session) {
            record::stop_source(&process, &session, sound_source(&self.card.role));
        }
    }
}
