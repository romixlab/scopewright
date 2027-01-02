//! One link of this PC: its endpoint and gate, its guests, and its end.

use crate::files::Files;
use crate::ground::Place;
use crate::guests::{Guests, Key};
use crate::kept::KeptFile;
use crate::link::Link;
use crate::looks::Scene;
use crate::marks;
use crate::rate::{SECOND, Upload};
use crate::secret::Secret;
use crate::time::{End, Time};
use core::time::Duration;
use exact_units::{Bytes, Count};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use sw_api_types::SessionId;
use sw_settings::ShareSettings;
use sw_share_api::{GuestId, GuestPresence, GuestWay, LinkTextOwned, ShareError, ShareId};
use sw_share_guest_api::{GuestError, RANGES_WIRE_MAX, ReadLimits};
use tokio::sync::{Semaphore, watch};
use wire_weaver::PeerKey;
use ww_api::prelude::MaxLen;
use ww_iroh::iroh::Endpoint;
use ww_iroh::{Answer, Bounds, Gate, GateError, KeyAnswer, Refused, same_secret};

/// Connections one guest may have at once: a new one may come before the old one is known to be lost.
const CONNECTIONS_PER_GUEST_MAX: u16 = 2;
/// Streams one connection may have at once; the guest's app uses one.
const STREAMS_MAX: u16 = 2;
/// What an answer holds beside the bytes read.
const ANSWER_HEAD_MAX: Bytes<u64> = Bytes::new(1 << 10);
/// The bounds of [ShareSettings::answer_max]. A connection has one longest message for both ways, and this PC takes none over
/// [sw_share_guest_api::REQUEST_LEN_MAX], so a longer answer would not go out.
const ANSWER_MAX: (Bytes<u64>, Bytes<u64>) = (
    Bytes::new(sw_share_guest_api::READ_LEN_MIN.get() as u64),
    Bytes::new(sw_share_guest_api::REQUEST_LEN_MAX.get() as u64 - ANSWER_HEAD_MAX.get()),
);
/// Longest sleep between two looks at the clocks.
const LOOK_EVERY: Duration = Duration::from_secs(30);

/// What the links of this PC share.
pub(crate) struct Common {
    pub(crate) time: Arc<dyn Time>,
    pub(crate) upload: Upload,
    /// The one thread that reads files for all guests.
    pub(crate) disk: Arc<Semaphore>,
    /// Every link, for what their guests' connections carry.
    pub(crate) links: Mutex<Vec<Weak<Share>>>,
    /// Told when a list of links or guests changed.
    pub(crate) changed: Box<dyn Fn() + Send + Sync>,
    /// Told when somebody looks elsewhere: no list changed.
    pub(crate) looked: Box<dyn Fn() + Send + Sync>,
}

/// How a link stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Live,
    Ended,
    Expired,
}

/// What a guest let in may take with one request.
pub(crate) struct Admission {
    /// Its requests that may still start.
    pub(crate) requests: Arc<Semaphore>,
    /// Its turn to wait for the upload.
    pub(crate) turn: Arc<Semaphore>,
    /// Its calls about looks that may still start.
    pub(crate) look_calls: Arc<Semaphore>,
    pub(crate) ranges_max: usize,
    pub(crate) answer_max: Bytes<u64>,
}

impl Admission {
    /// What the guest is told of it, so that its app asks for no more.
    pub(crate) fn limits(&self) -> ReadLimits {
        let ranges = self.ranges_max.min(RANGES_WIRE_MAX);
        ReadLimits {
            ranges_max: Count::new(u32::try_from(ranges).unwrap_or(u32::MAX)),
            len_max: Bytes::new(u32::try_from(self.answer_max.get()).unwrap_or(u32::MAX)),
        }
    }
}

/// How a guest who knocks stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    Asks,
    In,
    Out,
}

/// One link of this PC.
pub(crate) struct Share {
    pub(crate) id: ShareId,
    pub(crate) title: String,
    pub(crate) is_kept: bool,
    pub(crate) place: Place,
    settings: ShareSettings,
    link: OnceLock<ww_iroh::Link>,
    state: Mutex<State>,
    /// Counts what changed for the guests.
    pub(crate) news: watch::Sender<u64>,
    /// Counts the looks, and what else changes who sees whom.
    pub(crate) looks: watch::Sender<u64>,
    /// The project's files, measured by one guest's request at a time.
    pub(crate) files: Arc<tokio::sync::Mutex<Files>>,
    /// What keeps guests from reading.
    trouble: Mutex<Option<String>>,
    pub(crate) common: Arc<Common>,
}

/// What changes of a link.
pub(crate) struct State {
    phase: Phase,
    /// `None` once the link ended: wiped.
    secret: Option<Secret>,
    session: Option<SessionId>,
    end: Option<End>,
    pub(crate) guests: Guests,
    /// Where its people look.
    pub(crate) scene: Scene,
    sent: u64,
    pub(crate) kept: Option<KeptFile>,
}

/// What a new [Share] is made of.
pub(crate) struct Parts {
    pub(crate) id: ShareId,
    pub(crate) title: String,
    pub(crate) place: Place,
    pub(crate) secret: Secret,
    pub(crate) session: Option<SessionId>,
    pub(crate) end: Option<End>,
    pub(crate) kept: Option<KeptFile>,
    /// Whether its guests see each other.
    pub(crate) is_together: bool,
    pub(crate) files: Files,
    pub(crate) settings: ShareSettings,
}

/// A guest as the panel shows it.
pub(crate) struct Seen {
    pub(crate) id: GuestId,
    pub(crate) name: String,
    pub(crate) key: String,
    pub(crate) presence: GuestPresence,
    pub(crate) way: GuestWay,
    pub(crate) since: Duration,
    pub(crate) sent: u64,
}

/// A link as the panel shows it.
pub(crate) struct Shown {
    pub(crate) phase: Phase,
    pub(crate) session: Option<SessionId>,
    pub(crate) is_together: bool,
    pub(crate) left: Option<Duration>,
    pub(crate) guests: Vec<Seen>,
    pub(crate) sent: u64,
    pub(crate) turned_away: u32,
    pub(crate) trouble: Option<String>,
}

impl Share {
    /// Starts a link: it is served and ends in time from here on.
    ///
    /// # Errors
    ///
    /// The bounds the settings come to are not taken.
    ///
    /// # Panics
    ///
    /// Outside a tokio runtime.
    pub(crate) fn start(parts: Parts, common: Arc<Common>) -> Result<Arc<Self>, ww_iroh::BoundsError> {
        let Parts {
            id,
            title,
            place,
            secret,
            session,
            end,
            kept,
            is_together,
            files,
            settings,
        } = parts;
        let bounds = bounds(&settings);
        let endpoint = place.endpoint.clone();
        let clock = crate::time::Shared(Arc::clone(&common.time));
        let share = Arc::new(Self {
            id,
            title,
            is_kept: kept.is_some(),
            place,
            link: OnceLock::new(),
            state: Mutex::new(State {
                phase: Phase::Live,
                secret: Some(secret),
                session,
                end,
                guests: Guests::new(&settings),
                scene: Scene::new(is_together),
                sent: 0,
                kept,
            }),
            settings,
            news: watch::Sender::new(0),
            looks: watch::Sender::new(0),
            files: Arc::new(tokio::sync::Mutex::new(files)),
            trouble: Mutex::default(),
            common,
        });
        let dummy = Secret::random().ok();
        let gate = Door { share: Arc::downgrade(&share), dummy };
        let acceptor = ww_iroh::Acceptor::new(endpoint, sw_share_guest_api::PROTOCOL, gate).bounds(bounds).clock(clock);
        let (link, listener) = acceptor.start()?;
        assert!(share.link.set(link).is_ok(), "a link is started once");
        locked(&share.common.links).push(Arc::downgrade(&share));
        tokio::spawn(crate::serve::serve(Arc::downgrade(&share), listener, bounds, share.settings.requests_max));
        tokio::spawn(watch_over(Arc::downgrade(&share)));
        marks::started(id);
        Ok(share)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.state)
    }

    /// The keys that are connected now.
    pub(crate) fn connected(&self) -> BTreeSet<Key> {
        self.link
            .get()
            .map(|link| link.guests().iter().map(|guest| guest.key.0).collect())
            .unwrap_or_default()
    }

    /// The state of the link while it lives; one whose time ran out ends here.
    pub(crate) fn live(&self) -> Option<MutexGuard<'_, State>> {
        let state = self.state();
        if state.phase != Phase::Live {
            return None;
        }
        if state.end.is_some_and(|end| end.left(&*self.common.time).is_zero()) {
            drop(state);
            self.finish(Phase::Expired);
            return None;
        }
        Some(state)
    }

    pub(crate) fn is_live(&self) -> bool {
        self.live().is_some()
    }

    /// The session of the project.
    pub(crate) fn session(&self) -> Option<SessionId> {
        self.state().session
    }

    /// Whether `secret` opens the link for `key` now. Every reason not to takes the same path and the same time.
    fn opens(&self, key: &Key, secret: &[u8], dummy: &Secret) -> bool {
        let connected = self.connected();
        let now = self.common.time.now();
        let Some(mut state) = self.live() else {
            // compared all the same, and kept from the optimiser, so that the time tells nothing
            core::hint::black_box(same_secret(secret, dummy.bytes()));
            return false;
        };
        let is_right = same_secret(secret, state.secret.as_ref().unwrap_or(dummy).bytes());
        is_right && state.guests.may_come(key, now, &connected)
    }

    /// `key` says its `name`.
    ///
    /// # Errors
    ///
    /// Why it may not ask.
    pub(crate) fn knock(&self, key: &Key, name: &str) -> Result<(), GuestError> {
        let name = crate::name::guest(name, self.settings.name_max.get()).ok_or(GuestError::BadName)?;
        let (connected, now) = (self.connected(), self.common.time.now());
        self.live().ok_or(GuestError::NotLetIn)?.guests.knock(key, name, now, &connected)?;
        self.tell();
        Ok(())
    }

    /// How `key` stands now.
    pub(crate) fn standing(&self, key: &Key) -> Standing {
        match self.live().and_then(|state| state.guests.get(key).map(|guest| guest.is_in)) {
            Some(true) => Standing::In,
            Some(false) => Standing::Asks,
            None => Standing::Out,
        }
    }

    /// What `key` may take now.
    ///
    /// # Errors
    ///
    /// `NotLetIn`: the person did not let it in, or does no longer.
    pub(crate) fn admission(&self, key: &Key) -> Result<Admission, GuestError> {
        let state = self.live().ok_or(GuestError::NotLetIn)?;
        let guest = state.guests.get(key).filter(|guest| guest.is_in).ok_or(GuestError::NotLetIn)?;
        Ok(Admission {
            requests: Arc::clone(&guest.requests),
            turn: Arc::clone(&guest.turn),
            look_calls: Arc::clone(&guest.look_calls),
            ranges_max: self.settings.ranges_max.get(),
            answer_max: self.settings.answer_max.clamp(ANSWER_MAX.0, ANSWER_MAX.1),
        })
    }

    /// Notes that `len` bytes go to `key`, if it is still let in.
    ///
    /// # Errors
    ///
    /// `NotLetIn`, and nothing may go.
    pub(crate) fn send(&self, key: &Key, len: Bytes<u64>) -> Result<(), GuestError> {
        let mut state = self.live().ok_or(GuestError::NotLetIn)?;
        state.guests.get(key).filter(|guest| guest.is_in).ok_or(GuestError::NotLetIn)?;
        state.guests.sent(key, len.get());
        state.sent = state.sent.saturating_add(len.get());
        Ok(())
    }

    /// Answers guest `id`, who asks.
    ///
    /// # Errors
    ///
    /// As [Guests::let_in] and [Guests::refuse], or the link ended.
    pub(crate) fn answer(&self, id: GuestId, yes: bool) -> Result<(), ShareError> {
        if !yes {
            return self.end_guest(id);
        }
        let connected = self.connected();
        self.live().ok_or(ShareError::Ended)?.guests.let_in(id, &connected)?;
        self.tell();
        Ok(())
    }

    /// Ends guest `id` at once, for good.
    ///
    /// # Errors
    ///
    /// `NoSuchGuest`, or the link ended.
    pub(crate) fn end_guest(&self, id: GuestId) -> Result<(), ShareError> {
        let key = self.live().ok_or(ShareError::Ended)?.guests.refuse(id)?;
        self.cut(&key);
        self.tell();
        Ok(())
    }

    fn cut(&self, key: &Key) {
        if let Some(link) = self.link.get() {
            link.end(&PeerKey(*key));
        }
    }

    /// Ends the link at once as `phase`: its secret is wiped and every connection closed. Whether it lived.
    pub(crate) fn finish(&self, phase: Phase) -> bool {
        let kept = {
            let mut state = self.state();
            if state.phase != Phase::Live {
                return false;
            }
            state.phase = phase;
            state.secret = None;
            state.guests.clear();
            state.scene.forget_owner();
            state.kept.take()
        };
        if let Some(link) = self.link.get() {
            link.end_where(|_| true);
        }
        if let Some(Err(error)) = kept.map(KeptFile::remove) {
            marks::failed("forget a kept link", error.kind());
        }
        marks::ended(self.id, phase);
        self.tell();
        true
    }

    /// Tells the guests who wait and the app that something changed.
    pub(crate) fn tell(&self) {
        self.news.send_modify(|news| *news = news.wrapping_add(1));
        self.looks.send_modify(|news| *news = news.wrapping_add(1));
        (self.common.changed)();
    }

    /// The project of session `closed` was closed: a kept link goes on without a session, any other ends.
    pub(crate) fn session_closed(&self, closed: SessionId) {
        if self.session() != Some(closed) {
            return;
        }
        if self.is_kept {
            {
                let mut state = self.state();
                state.session = None;
                state.scene.forget_owner();
            }
            self.looked();
        } else {
            self.finish(Phase::Ended);
        }
    }

    /// The text of the link.
    ///
    /// # Errors
    ///
    /// `Ended`.
    pub(crate) fn text(&self) -> Result<LinkTextOwned, ShareError> {
        let secret = self.live().and_then(|state| state.secret.clone()).ok_or(ShareError::Ended)?;
        let link = Link {
            key: *self.place.endpoint.id().as_bytes(),
            secret,
            relay: self.place.relay.clone(),
            addresses: self.place.addresses.clone(),
        };
        let text = MaxLen::new(link.text().to_string()).expect("a relay and 8 addresses fit LINK_MAX");
        Ok(LinkTextOwned(text))
    }

    /// Notes what keeps guests from reading, or that nothing does.
    pub(crate) fn set_trouble(&self, trouble: Option<String>) {
        let mut held = locked(&self.trouble);
        if *held != trouble {
            *held = trouble;
            drop(held);
            (self.common.changed)();
        }
    }

    /// The link as the panel shows it.
    pub(crate) fn shown(&self) -> Shown {
        drop(self.live());
        let connections = self.link.get().map(ww_iroh::Link::guests).unwrap_or_default();
        let connected = connections.iter().map(|guest| guest.key.0).collect();
        let mut state = self.state();
        state.guests.forget_gone(&connected);
        let now = self.common.time.now();
        let guests = state.guests.all().into_iter().map(|(key, guest)| {
            let connection = connections.iter().rfind(|connection| connection.key.0 == key);
            Seen {
                id: guest.id,
                name: guest.name,
                key: key.iter().take(4).map(|byte| format!("{byte:02x}")).collect(),
                presence: match (guest.is_in, connection.is_some()) {
                    (false, _) => GuestPresence::Asks,
                    (true, true) => GuestPresence::Looks,
                    (true, false) => GuestPresence::Away,
                },
                way: connection.map_or(GuestWay::NotKnown, |connection| way(&connection.connection)),
                since: now.saturating_sub(guest.since),
                sent: guest.sent,
            }
        });
        Shown {
            phase: state.phase,
            session: state.session,
            is_together: state.scene.is_together,
            left: state.end.filter(|_| state.phase == Phase::Live).map(|end| end.left(&*self.common.time)),
            guests: guests.collect(),
            sent: state.sent,
            turned_away: state.guests.turned_away,
            trouble: locked(&self.trouble).clone(),
        }
    }

    /// What the connections of the guests carry in a second, by their own estimate; `None` without one.
    fn carries(&self) -> Option<u64> {
        let guests = self.link.get()?.guests();
        guests.iter().filter_map(|guest| carried(&guest.connection)).reduce(u64::saturating_add)
    }

    /// Lets go of the file of a kept link, which stays on the disk: the next start of the app takes it up.
    pub(crate) fn let_go_of_file(&self) {
        drop(locked(&self.state).kept.take());
    }

    /// The endpoint, to close it once the link is let go.
    pub(crate) fn endpoint(&self) -> Endpoint {
        self.place.endpoint.clone()
    }
}

impl Common {
    /// What the connections of the guests of all links carry in a second.
    pub(crate) fn carried(&self) -> Option<Bytes<u64>> {
        let links: Vec<_> = locked(&self.links).iter().filter_map(Weak::upgrade).collect();
        links.iter().filter_map(|share| share.carries()).reduce(u64::saturating_add).map(Bytes::new)
    }
}

/// The bounds of the gate that `settings` come to.
fn bounds(settings: &ShareSettings) -> Bounds {
    let places = |set: usize| u16::try_from(set.min(crate::guests::PLACES_MAX)).unwrap_or(u16::MAX);
    let guests = places(settings.guests_max.get()) + places(settings.asking_max.get());
    let unproven_max = u16::try_from(settings.unproven_max.get()).unwrap_or(u16::MAX);
    Bounds {
        connections_max: guests * CONNECTIONS_PER_GUEST_MAX,
        connections_per_peer_max: CONNECTIONS_PER_GUEST_MAX,
        unproven_max,
        unproven_per_peer_max: Bounds::DEFAULT.unproven_per_peer_max.min(unproven_max),
        unproven_wait: proof_wait(settings),
        first_message_max: Bytes::new(64),
        streams_max: STREAMS_MAX,
        openings_per_peer_max: STREAMS_MAX,
        message_max: Bytes::new(sw_share_guest_api::REQUEST_LEN_MAX.get()),
        ..Bounds::DEFAULT
    }
}

/// How long a connection has to prove the secret, and then to say its name.
fn proof_wait(settings: &ShareSettings) -> Duration {
    Duration::from_secs(u64::from(settings.proof_wait.get().max(1)))
}

/// How `connection` runs now.
fn way(connection: &ww_iroh::iroh::endpoint::Connection) -> GuestWay {
    let paths = connection.paths();
    match paths.iter().find(ww_iroh::iroh::endpoint::Path::is_selected) {
        Some(path) if path.is_relay() => GuestWay::Relay,
        Some(path) if path.is_ip() => GuestWay::Direct,
        _ => GuestWay::NotKnown,
    }
}

/// What `connection` carries in a second: its congestion control's estimate, else its window over its round trip.
fn carried(connection: &ww_iroh::iroh::endpoint::Connection) -> Option<u64> {
    let paths = connection.paths();
    let path = paths.iter().find(ww_iroh::iroh::endpoint::Path::is_selected)?;
    let stats = path.stats();
    if let Some(bits) = stats.bandwidth_estimate {
        return Some(bits / 8);
    }
    let carried = u128::from(stats.cwnd) * SECOND.as_nanos() / path.rtt().as_nanos().max(1);
    Some(u64::try_from(carried).unwrap_or(u64::MAX))
}

/// The gate of a link.
struct Door {
    share: Weak<Share>,
    /// Compared with once the link has no secret any more; `None` where the system gave no random bytes, which refuses all.
    dummy: Option<Secret>,
}

impl Gate for Door {
    async fn by_key(&self, _key: &PeerKey) -> Result<KeyAnswer, GateError> {
        // also for a key that is refused: how it is refused tells nobody which it was
        Ok(KeyAnswer::AskMessage)
    }

    async fn by_message(&self, key: &PeerKey, message: &[u8]) -> Result<Answer, GateError> {
        let (Some(share), Some(dummy)) = (self.share.upgrade(), &self.dummy) else {
            return Ok(Answer::No);
        };
        Ok(if share.opens(&key.0, message, dummy) {
            Answer::Yes
        } else {
            Answer::No
        })
    }

    fn refused(&self, _key: &PeerKey, why: &Refused) {
        if let Some(share) = self.share.upgrade() {
            let why = match why {
                Refused::ByMessage => "secret, or no place",
                Refused::Late => "late",
                Refused::Malformed | Refused::TooLong => "malformed",
                Refused::Ended => "ended",
                _ => "gate",
            };
            marks::refused(share.id, why);
        }
    }
}

/// Ends the link in time, and those who proved its secret and say no name, until the link is over.
async fn watch_over(share: Weak<Share>) {
    loop {
        let sleep = {
            let Some(share) = share.upgrade() else { return };
            let wait = proof_wait(&share.settings);
            let now = share.common.time.now();
            let (left, silent) = {
                let Some(mut state) = share.live() else { return };
                (state.end.map(|end| end.left(&*share.common.time)), state.guests.take_silent(now, wait))
            };
            for key in &silent {
                share.cut(key);
            }
            share.common.time.sleep(left.unwrap_or(LOOK_EVERY).min(wait).min(LOOK_EVERY))
        };
        sleep.await;
    }
}

/// The state behind `mutex`; a panic while it was held poisoned it, and this one panics too: a gate never goes on with a
/// state that may be half changed.
pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while the state was held poisoned it")
}
