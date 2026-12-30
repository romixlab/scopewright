//! Sound cards as devices (DEV-19): each capture endpoint of an [AudioInput] is listed beside the hub's devices and
//! opened as an [AudioInputServer], which serves `eventfull_audio_in`'s `AudioInputApi`. A role binds to it as to any
//! device, so the generic device view and agents reach its probe, state, notices and settings through the mount, and a
//! recording reaches the endpoint itself through [HubPort::sound], as do its levels without one ([InputReadings], REC-13).

mod card;
mod format;
mod listen;
mod recording;
mod remembered;
mod set_ups;
mod sharing;
mod voice;

use crate::beside::{self, Beside, Heard};
use crate::port::{Follower, Found, HubPort, Listing, MoveRefusal, PortError, Presence, Route, Sound};
use crate::readings::InputReadings;
use card::{Card, write};
use eventfull_audio_in::{
    AudioInput, AudioInputServer, CaptureStream, EndpointOwned, Following, Format, Mode, NoticeOwned, Presence as EndpointPresence,
    ProbeOwned, RefusalOwned, SetupOwned, SourceOwned, TakeOwned,
};
pub use format::DefaultRate;
use remembered::Remembered;
use set_ups::{Mounted, PerCard};
pub use sharing::sharing;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api::sw_api_types::{PRODUCT_MAX, SessionTime, SourceRefOwned};
use sw_api::sw_devices_api::{BACKEND_MAX, FIRMWARE_MAX, LOCATION_MAX, REASON_MAX};
use sw_api::sw_session_api::InputFormat;
pub use voice::{VoiceCard, VoiceOpened, VoiceSource};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::slot::MountBackend;

/// What the key of a sound card's endpoint starts with; the backend's id of the endpoint follows.
pub use sw_api::sw_devices_api::SOUND_KEY_PREFIX;

/// What ends a name clipped to its field of the device list.
const CLIP_MARK: &str = "…";

/// The most endpoints of a sound backend listed: a PC with more lists the first ones by id.
pub const SOUND_ENDPOINTS_MAX: usize = 64;

/// Item ids of `AudioInputApi`'s settings, in its order.
const FORMAT_ITEM: u32 = 4;
const BLOCK_ITEM: u32 = 5;
const SETUP_ITEM: u32 = 6;
const MODE_ITEM: u32 = 21;

/// The session's clock, as an input reads the time of its readings.
pub type SessionNow = Arc<dyn Fn() -> SessionTime + Send + Sync>;

/// A capture stream of a sound card, as a recording takes it.
pub type SoundStream = Box<dyn CaptureStream + Send>;

/// A sound card's endpoint opened for a recording: the stream, stopped, and what the recording keeps of it.
pub struct SoundOpened {
    /// The stream at the format set, not yet started.
    pub stream: SoundStream,
    /// The source a recording keeps with its run: format, endpoint, levels at the open and the person's setup.
    pub source: SourceOwned,
}

/// Why a sound card's endpoint did not open for a recording.
#[derive(Debug, Clone, PartialEq)]
pub enum SoundError {
    /// What keeps a recording from starting: the endpoint is gone, held, denied or does not take the format.
    Blocked(Vec<NoticeOwned>),
    /// The backend refused.
    Refused(RefusalOwned),
}

impl core::fmt::Display for SoundError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Blocked(notices) => {
                f.write_str("the sound card cannot record now")?;
                for notice in notices {
                    write!(f, "; {notice}")?;
                }
                Ok(())
            }
            Self::Refused(refusal) => write!(f, "the sound card refused: {refusal}"),
        }
    }
}

impl core::error::Error for SoundError {}

/// A sound card's capture endpoint as a mounted device serves it to a recording.
pub trait SoundInput: Send + Sync {
    /// The format its next recording takes: the one chosen, else the one it was used at last (REC-22), else the first
    /// for the default rate (REC-14); the system's while its recordings share it (REC-23). `None` when the card tells or
    /// takes none, and before it was asked where that opens it.
    fn format(&self) -> Option<Format>;

    /// [Self::format] and the length of its blocks, as an input tells what it records at.
    fn input_format(&self) -> Option<InputFormat>;

    /// How the person set up the inputs on the hardware.
    fn setup(&self) -> SetupOwned;

    /// The probe, asked once and kept.
    ///
    /// # Errors
    ///
    /// The backend's refusal.
    fn probe(&self) -> Result<ProbeOwned, RefusalOwned>;

    /// What the person must know before a recording at the format set.
    ///
    /// # Errors
    ///
    /// The backend's refusal of the probe or the state.
    fn notices(&self) -> Result<Vec<NoticeOwned>, RefusalOwned>;

    /// Opens the endpoint at the format, period and setup set, stopped and measured as it is read, so every client reads
    /// its levels, counters and clock fit while it records; what the last recording told is forgotten. A card without a
    /// format set takes what it was used at last (REC-22), else the default rate, or the nearest it has, at the most
    /// bits (REC-14), and keeps that format once it opened. A program that uses the card loses it to the recording.
    ///
    /// # Errors
    ///
    /// [SoundError::Blocked] with the notices that keep a recording from starting, a program that does not let the card
    /// go among them, [SoundError::Refused] when the
    /// backend refuses or the card takes no format.
    fn open(&self) -> Result<SoundOpened, SoundError>;

    /// Keeps `notice`, told by the recording of the endpoint while it runs, in the [Self::notices] every client reads.
    fn tell(&self, notice: NoticeOwned);

    /// Keeps `take`, the recording of the endpoint as it stands, for every client to read in place of the one before.
    fn keep_take(&self, take: TakeOwned);

    /// The recording last kept, the one that runs or the last one; `None` before the first.
    fn take(&self) -> Option<TakeOwned>;

    /// The rate and bits remembered of the card that it does not offer any more, so that its recordings take the first
    /// choice instead; `None` once a person chose others.
    fn missed(&self) -> Option<InputFormat>;

    /// The endpoint as the input `source` of the session whose time `now` tells: its levels without a recording, its
    /// rate and bits. Everybody who follows it shares the card's one stream (REC-13).
    fn readings(self: Arc<Self>, source: SourceRefOwned, now: SessionNow) -> Arc<dyn InputReadings>;
}

/// Endpoint `id` of `input`.
fn endpoint(input: &impl AudioInput, id: &str) -> Result<EndpointOwned, RefusalOwned> {
    let found = input.endpoints()?.into_iter().find(|endpoint| endpoint.id == id);
    found.ok_or_else(|| RefusalOwned::NoSuchEndpoint { id: id.to_owned() })
}

/// The devices of another port, and the capture endpoints of a sound backend beside them.
///
/// An endpoint's key is [SOUND_KEY_PREFIX] and its id. Its server lives as long as the port, so the settings a client
/// set survive a close and an open. A sound card has no light to blink and never moves into the hub.
pub struct SoundPort<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    shared: Arc<Shared<I>>,
    /// The rate of a card nobody has set.
    default_rate: DefaultRate,
    /// What each card was used at last.
    remembered: Arc<Remembered>,
    /// How each card is set up on the hardware.
    set_ups: Arc<PerCard<SetupOwned>>,
    /// Whether the recordings of each card share it.
    modes: Arc<PerCard<Mode>>,
    /// Whether a card is probed again by itself as the system tells a change of it.
    probes_changes: bool,
}

/// What the port and the follower it gave the other port share.
struct Shared<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    inner: Arc<dyn HubPort>,
    input: Arc<I>,
    heard: Heard,
    held: Mutex<Held<I>>,
    voices: voice::Voices,
}

/// The port's state.
struct Held<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    /// A server per endpoint opened once, by key, each probing again as the system tells changes while the endpoint is
    /// open; `None` while it is closed, and where nothing is probed by itself.
    servers: Vec<(String, Arc<AudioInputServer<I>>, Option<Following>)>,
    /// The keys of the endpoints open now.
    open: BTreeSet<String>,
}

impl<I> SoundPort<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// The devices of `inner` with the capture endpoints of `input`.
    pub fn new(inner: Arc<dyn HubPort>, input: Arc<I>) -> Self {
        let held = Held { servers: Vec::new(), open: BTreeSet::new() };
        Self {
            shared: Arc::new(Shared {
                inner,
                input,
                heard: Heard::default(),
                held: Mutex::new(held),
                voices: voice::Voices::default(),
            }),
            default_rate: DefaultRate::default(),
            remembered: Arc::default(),
            set_ups: Arc::default(),
            modes: Arc::default(),
            probes_changes: true,
        }
    }

    /// The port with what its cards were used at last, by endpoint id, which a card takes until another format is
    /// chosen; `told` hears an endpoint's id and format each time it is used at another (REC-22). A format the card
    /// does not offer any more gives way to its first choice: [SoundInput::missed].
    #[must_use]
    pub fn with_formats(
        mut self,
        formats: BTreeMap<String, InputFormat>,
        told: impl Fn(&str, &InputFormat) + Send + Sync + 'static,
    ) -> Self {
        self.remembered = Arc::new(Remembered::new(formats, Box::new(told)));
        self
    }

    /// The port with how its cards were set up on the hardware, by endpoint id, which a card starts with; `told` hears an
    /// endpoint's id and set-up each time a client writes another (REC-22).
    #[must_use]
    pub fn with_set_ups(mut self, cards: BTreeMap<String, SetupOwned>, told: impl Fn(&str, &SetupOwned) + Send + Sync + 'static) -> Self {
        self.set_ups = Arc::new(PerCard::new(cards, Box::new(told)));
        self
    }

    /// The port with the cards whose recordings share them with other programs, by endpoint id; `told` hears an
    /// endpoint's id and whether it is recorded shared each time that changes (REC-23).
    #[must_use]
    pub fn with_shared(mut self, cards: BTreeSet<String>, told: impl Fn(&str, bool) + Send + Sync + 'static) -> Self {
        let modes = cards.into_iter().map(|id| (id, Mode::Shared)).collect();
        self.modes = Arc::new(PerCard::new(modes, Box::new(move |id, mode| told(id, *mode == Mode::Shared))));
        self
    }

    /// The port whose cards nobody has set yet record at `rate` as it says then, or the nearest rate each takes (REC-14).
    #[must_use]
    pub fn with_default_rate(mut self, rate: DefaultRate) -> Self {
        self.default_rate = rate;
        self
    }

    /// The port whose cards are probed again only when somebody asks: for a backend that opens the card to probe it, which
    /// would take it from the other programs whenever one of them starts to play (REC-13).
    #[must_use]
    pub const fn probing_when_asked(mut self) -> Self {
        self.probes_changes = false;
        self
    }

    /// Lists the endpoints anew and tells the followers: the backend tells no plug or unplug by itself.
    pub fn relist(&self) {
        beside::tell(self.shared.as_ref());
    }

    /// The server of the endpoint of `key`, made on first use; `None` for a key of no endpoint.
    fn server(&self, key: &str) -> Option<Arc<AudioInputServer<I>>> {
        let id = key.strip_prefix(SOUND_KEY_PREFIX)?;
        let mut held = self.shared.held();
        if let Some((_, server, _)) = held.servers.iter().find(|(known, ..)| known == key) {
            return Some(Arc::clone(server));
        }
        let endpoint = self.shared.input.endpoints().ok()?.into_iter().find(|endpoint| endpoint.id == id)?;
        let server = Arc::new(AudioInputServer::new(Arc::clone(&self.shared.input), id));
        if let Err(error) = self.set_as_before(&server, &endpoint) {
            not_set_up(&error);
        }
        held.servers.push((key.to_owned(), Arc::clone(&server), None));
        Some(server)
    }

    /// Sets `server` of `endpoint` as was kept of it; an endpoint nobody can have alone is recorded shared.
    fn set_as_before(&self, server: &AudioInputServer<I>, endpoint: &EndpointOwned) -> Result<(), Error> {
        if self.modes.of(&endpoint.id) == Some(Mode::Shared) || !endpoint.offers(Mode::Exclusive) {
            write(server, MODE_ITEM, &Mode::Shared)?;
        }
        self.set_ups.of(&endpoint.id).map_or(Ok(()), |setup| write(server, SETUP_ITEM, &setup))
    }

    /// Notes that the endpoint of `key` is open, and has it probed again as the system tells changes until it is closed.
    fn opened(&self, key: &str) {
        let mut held = self.shared.held();
        held.open.insert(key.to_owned());
        let server = held.servers.iter_mut().find(|(known, ..)| known == key).filter(|_| self.probes_changes);
        if let Some((_, server, following @ None)) = server {
            *following = server.follow().inspect_err(not_followed).ok();
        }
    }
}

impl<I: AudioInput<Stream: Send> + Send + Sync + 'static> Shared<I> {
    fn held(&self) -> MutexGuard<'_, Held<I>> {
        crate::lock::locked(&self.held)
    }

    /// Notes that the endpoint of `key` is closed; whether it was open, and what probed it as it changed.
    fn closed(&self, key: &str) -> (bool, Option<Following>) {
        let mut held = self.held();
        let server = held.servers.iter_mut().find(|(known, ..)| known == key);
        let following = server.and_then(|(_, _, following)| following.take());
        (held.open.remove(key), following)
    }

    /// The backend's endpoints, sorted by id, at most [SOUND_ENDPOINTS_MAX], and whether they are listed; none, and
    /// why, when the backend cannot list them.
    fn endpoints(&self) -> (Vec<EndpointOwned>, Sound) {
        match self.input.endpoints() {
            Ok(mut endpoints) => {
                endpoints.sort_by(|a, b| a.id.cmp(&b.id));
                endpoints.truncate(SOUND_ENDPOINTS_MAX);
                let remote = endpoints.iter().any(|endpoint| endpoint.remote.is_some());
                (endpoints, Sound::Listed { backend: clipped::<BACKEND_MAX>(self.input.backend()), remote })
            }
            // a system no backend serves is a state, not a fault: its reason alone, unlogged
            Err(RefusalOwned::NoBackend { why }) => (Vec::new(), Sound::Off(clipped::<REASON_MAX>(&why.to_string()))),
            // a privacy setting is the person's to change, so the panel names it (REC-7)
            Err(RefusalOwned::ConsentDenied) => (Vec::new(), Sound::Denied),
            Err(refusal) => {
                not_listed(&refusal);
                (Vec::new(), Sound::Off(clipped::<REASON_MAX>(&refusal.to_string())))
            }
        }
    }
}

impl<I: AudioInput<Stream: Send> + Send + Sync + 'static> Beside for Shared<I> {
    fn inner(&self) -> &Arc<dyn HubPort> {
        &self.inner
    }

    fn heard(&self) -> &Heard {
        &self.heard
    }

    /// Also says whether the endpoints are listed.
    fn merged(&self, mut merged: Listing) -> Listing {
        let open = self.held().open.clone();
        let (endpoints, sound) = self.endpoints();
        merged.found.extend(endpoints.iter().map(|endpoint| found(endpoint, open.contains(&key(endpoint)))));
        merged.found.sort_by(|a, b| a.key.cmp(&b.key));
        merged.sources.sound = sound;
        merged
    }
}

/// The key of `endpoint`.
fn key(endpoint: &EndpointOwned) -> String {
    format!("{SOUND_KEY_PREFIX}{}", endpoint.id)
}

/// `endpoint` as a device: its device's name as the product, the endpoint's own name as where it is, its driver as
/// what it runs; each clipped to its field (DEV-19).
fn found(endpoint: &EndpointOwned, open: bool) -> Found {
    let presence = match (endpoint.presence, open) {
        (EndpointPresence::Active, true) => Presence::Open,
        (EndpointPresence::Active, false) => Presence::Present,
        _ => Presence::Gone,
    };
    let driver = endpoint.driver.as_ref().map(|driver| {
        let name = if driver.description.is_empty() {
            &driver.service
        } else {
            &driver.description
        };
        format!("{name} {}", driver.version)
    });
    Found {
        key: key(endpoint),
        product: clipped::<PRODUCT_MAX>(&endpoint.device),
        short_name: None,
        board: None,
        serial: endpoint.id.clone(),
        api: Some(format!("{}@{}", eventfull_audio_in::CRATE.crate_id, version())),
        presence,
        location: Some(clipped::<LOCATION_MAX>(&endpoint.name)),
        firmware: driver.map(|driver| clipped::<FIRMWARE_MAX>(&driver)),
        route: open.then_some(Route::Direct),
        holder: None,
    }
}

/// `text` in a field of the device list of `N` bytes: the system names a card as it likes, so a longer name ends in
/// "…" at a whole letter. The mount's probe keeps the whole name.
fn clipped<const N: usize>(text: &str) -> String {
    if text.len() <= N {
        return text.to_owned();
    }
    let mut end = N - CLIP_MARK.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{CLIP_MARK}", &text[..end])
}

/// The version of `eventfull_audio_in`, `major.minor.patch`.
fn version() -> String {
    let version = &eventfull_audio_in::CRATE.version;
    format!("{}.{}.{}", version.major, version.minor, version.patch)
}

/// The refusal of a move of a sound card.
fn no_move() -> PortError {
    PortError::Move {
        refusal: MoveRefusal::Stayed,
        reason: "a sound card is reached directly, never through the hub".to_owned(),
    }
}

impl<I> HubPort for SoundPort<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    fn devices(&self) -> BoxFuture<'_, Result<Listing, PortError>> {
        Box::pin(async move {
            let listing = self.shared.inner.devices().await?;
            Ok(self.shared.merged(listing))
        })
    }

    fn follow(&self, follower: Follower) {
        beside::follow(&self.shared, follower);
    }

    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        Box::pin(async move {
            if !key.starts_with(SOUND_KEY_PREFIX) {
                return self.shared.inner.open(key).await;
            }
            let server = self.server(key).ok_or(PortError::UnknownDevice)?;
            self.opened(key);
            beside::tell(self.shared.as_ref());
            let (set_ups, modes) = (Arc::clone(&self.set_ups), Arc::clone(&self.modes));
            Ok(Arc::new(Mounted { server, set_ups, modes }) as Arc<dyn MountBackend>)
        })
    }

    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        Box::pin(async move {
            if !key.starts_with(SOUND_KEY_PREFIX) {
                return self.shared.inner.close(key).await;
            }
            let (was_open, following) = self.shared.closed(key);
            // its thread ends without the lock
            drop(following);
            if was_open {
                beside::tell(self.shared.as_ref());
            }
            Ok(())
        })
    }

    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        Box::pin(async move {
            if key.starts_with(SOUND_KEY_PREFIX) {
                return Err(PortError::Hub(Error::unimplemented("a sound card has no light to blink")));
            }
            self.shared.inner.identify(key).await
        })
    }

    fn move_to<'a>(&'a self, key: &'a str, to: Route) -> BoxFuture<'a, Result<(), PortError>> {
        Box::pin(async move {
            if key.starts_with(SOUND_KEY_PREFIX) {
                return Err(no_move());
            }
            self.shared.inner.move_to(key, to).await
        })
    }

    // a sound card guards nothing: the port behind knows no such key and says so
    #[cfg(not(target_arch = "wasm32"))]
    fn arm(&self, key: &str, level: &[u32]) -> BoxFuture<'static, Result<crate::ww_hub::ArmedLevel, crate::port::ArmRefused>> {
        self.shared.inner.arm(key, level)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn own_values(&self, key: &str, property: &[u32]) -> Result<crate::ww_hub::OwnValues, String> {
        self.shared.inner.own_values(key, property)
    }

    fn slot(&self, key: &str, path: &[u32]) -> BoxFuture<'static, Result<Arc<dyn MountBackend>, PortError>> {
        self.shared.inner.slot(key, path)
    }

    fn discover(&self) -> BoxFuture<'_, Result<(), PortError>> {
        self.shared.inner.discover()
    }

    fn sound(&self, key: &str) -> Option<Arc<dyn SoundInput>> {
        if !self.shared.held().open.contains(key) {
            return None;
        }
        let server = self.server(key)?;
        Some(Arc::new(Card {
            server,
            default_rate: self.default_rate.clone(),
            remembered: Arc::clone(&self.remembered),
            modes: Arc::clone(&self.modes),
            opens_to_probe: !self.probes_changes,
        }))
    }

    fn sound_endpoints(&self) -> Vec<EndpointOwned> {
        self.shared.endpoints().0
    }
}

/// The backend's endpoints are not listed because of `refusal`.
#[cfg(not(target_arch = "wasm32"))]
fn not_listed(refusal: &RefusalOwned) {
    logweaver_marks::warn!(
        name: "sound.not_listed",
        "the sound cards could not be listed: {error}",
        error: str = logweaver_marks::Text::format(format_args!("{refusal}")).as_str()
    );
}

/// The endpoint is not probed again by itself because of `refusal`: a backend that tells no change is no fault.
#[cfg(not(target_arch = "wasm32"))]
fn not_followed(refusal: &RefusalOwned) {
    if matches!(refusal, RefusalOwned::Unsupported { .. }) {
        return;
    }
    logweaver_marks::warn!(
        name: "sound.not_followed",
        "the sound card's changes are not followed: {error}",
        error: str = logweaver_marks::Text::format(format_args!("{refusal}")).as_str()
    );
}

/// A sound card starts without its set-up because of `error`.
#[cfg(not(target_arch = "wasm32"))]
// spirit-level: allow(near-duplicate-fns) the name and the text of a mark are literals of its macro
fn not_set_up(error: &Error) {
    logweaver_marks::warn!(
        name: "sound.not_set_up",
        "the kept set-up of a sound card was not taken: {error}",
        error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
    );
}

/// A sound card starts without its set-up; the web keeps no log.
#[cfg(target_arch = "wasm32")]
fn not_set_up(_error: &Error) {}

/// The endpoint is not probed again by itself; the web keeps no log.
#[cfg(target_arch = "wasm32")]
fn not_followed(_refusal: &RefusalOwned) {}

/// The backend's endpoints are not listed; the web keeps no log.
#[cfg(target_arch = "wasm32")]
fn not_listed(_refusal: &RefusalOwned) {}
