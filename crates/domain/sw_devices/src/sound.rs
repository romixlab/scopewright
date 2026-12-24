//! Sound cards as devices (DEV-19): each capture endpoint of an [AudioInput] is listed beside the hub's devices and
//! opened as an [AudioInputServer], which serves `eventfull_audio_in`'s `AudioInputApi`. A role binds to it as to any
//! device, so the generic device view and agents reach its probe, state, notices and settings through the mount, and a
//! recording reaches the endpoint itself through [HubPort::sound], as do its levels without one ([InputReadings], REC-13).

mod format;
mod listen;
mod remembered;

use crate::InputReadings;
use crate::beside::{self, Beside, Heard};
use crate::port::{Follower, Found, HubPort, Listing, MoveRefusal, PortError, Presence, Route, Sound};
use eventfull_audio_in::{
    AudioInput, AudioInputServer, CaptureStream, EndpointOwned, Following, Format, NoticeOwned, Period, Presence as EndpointPresence,
    ProbeOwned, Rate, RefusalOwned, SetupOwned, SourceOwned, TakeOwned,
};
use remembered::Remembered;
use std::collections::{BTreeMap, BTreeSet};
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use sw_api::sw_api_types::{PRODUCT_MAX, SessionTime, SourceRefOwned};
use sw_api::sw_devices_api::{BACKEND_MAX, FIRMWARE_MAX, LOCATION_MAX, REASON_MAX};
use sw_api::sw_session_api::InputFormat;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathOp};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::shrink_wrap::SerializeShrinkWrapOwned;
use wire_weaver::slot::MountBackend;

/// What the key of a sound card's endpoint starts with; the backend's id of the endpoint follows.
pub use sw_api::sw_devices_api::SOUND_KEY_PREFIX;

/// What ends a name clipped to its field of the device list.
const CLIP_MARK: &str = "…";

/// The most endpoints of a sound backend listed: a PC with more lists the first ones by id.
pub const SOUND_ENDPOINTS_MAX: usize = 64;

/// The rate a sound card nobody has set yet records at, until [SoundPort::set_default_rate] says another.
const DEFAULT_RATE: Rate = Rate::new(48_000);

/// Item ids of `AudioInputApi`'s settings, in its order.
const FORMAT_ITEM: u32 = 4;
const PERIOD_ITEM: u32 = 5;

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
    /// for the default rate (REC-14); `None` when the card tells or takes none.
    fn format(&self) -> Option<Format>;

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
    /// bits (REC-14), and keeps that format.
    ///
    /// # Errors
    ///
    /// [SoundError::Blocked] with the notices that keep a recording from starting, [SoundError::Refused] when the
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

/// What a card's next recording takes.
struct Next {
    format: Format,
    period: Period,
    /// What was remembered of the card and is not offered any more.
    missed: Option<InputFormat>,
}

/// A sound card's endpoint as the port hands it out: its server, and what a card nobody has set takes.
struct Card<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    server: Arc<AudioInputServer<I>>,
    default_rate: Arc<Mutex<Rate>>,
    remembered: Arc<Remembered>,
}

impl<I> Card<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// What its next recording takes: the format chosen, else the one it was used at last (REC-22), else the first one
    /// for the default rate (REC-14).
    fn next(&self) -> Result<Next, RefusalOwned> {
        let period = self.server.period();
        let last = self.remembered.last(self.server.id());
        if let Some(format) = self.server.format() {
            // a recording that was blocked chose the first format already: what it missed is still said
            let probe = self.server.probe().ok();
            let missed = last.filter(|last| probe.is_some_and(|probe| format::of(&probe.formats, last).is_none()));
            return Ok(Next { format, period, missed });
        }
        let probe = self.server.probe()?;
        if let Some(last) = &last
            && let Some(format) = format::of(&probe.formats, last)
        {
            let period = format::period(last.block, probe.periods).unwrap_or(Period::Default);
            return Ok(Next { format, period, missed: None });
        }
        let wanted = *crate::locked(&self.default_rate);
        let first = format::first(&probe.formats, wanted);
        let format = first.ok_or_else(|| RefusalOwned::Unsupported { what: "the sound card takes no format".to_owned() })?;
        Ok(Next { format, period, missed: last })
    }

    /// Has the next recordings take `format` in blocks of `period`.
    fn choose(&self, format: Format, period: Period) -> Result<(), Error> {
        self.set(FORMAT_ITEM, &Some(format))?;
        self.set(PERIOD_ITEM, &period)
    }

    /// Remembers that the card is used at `next`.
    fn keep(&self, next: &Next) {
        self.remembered.keep(self.server.id(), format::told(&next.format, next.period), next.missed);
    }

    /// Writes `value` to setting `item` of the endpoint, as a client does.
    fn set(&self, item: u32, value: &impl SerializeShrinkWrapOwned) -> Result<(), Error> {
        let bytes = value
            .to_ww_bytes_owned()
            .map_err(|e| Error::internal(format!("the setting does not encode: {e:?}")))?;
        let (cx, path) = (CallContext::local(), [item]);
        let written = pin!(self.server.request(&cx, &path, PathOp::Write(bytes)));
        // the server is in this process and keeps a setting at once
        match written.poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(answer) => answer.map(drop),
            Poll::Pending => Err(Error::internal("the sound card's server did not keep the setting at once")),
        }
    }
}

/// `error` of a setting of the endpoint as a refusal.
fn not_set(error: &Error) -> RefusalOwned {
    RefusalOwned::Backend {
        call: "setting the format".to_owned(),
        code: 0,
        text: error.to_string(),
    }
}

impl<I> SoundInput for Card<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    fn format(&self) -> Option<Format> {
        self.next().ok().map(|next| next.format)
    }

    fn setup(&self) -> SetupOwned {
        self.server.setup()
    }

    fn probe(&self) -> Result<ProbeOwned, RefusalOwned> {
        self.server.probe()
    }

    fn notices(&self) -> Result<Vec<NoticeOwned>, RefusalOwned> {
        self.server.notices()
    }

    fn open(&self) -> Result<SoundOpened, SoundError> {
        let server = &self.server;
        let next = self.next().map_err(SoundError::Refused)?;
        if server.format().is_none() {
            self.choose(next.format, next.period).map_err(|e| SoundError::Refused(not_set(&e)))?;
        }
        let blocking: Vec<_> = server.notices().map_err(SoundError::Refused)?.into_iter().filter(NoticeOwned::blocks).collect();
        if !blocking.is_empty() {
            return Err(SoundError::Blocked(blocking));
        }
        let input = server.input();
        let endpoint = endpoint(&**input, server.id()).map_err(SoundError::Refused)?;
        let state = input.state(server.id()).map_err(SoundError::Refused)?;
        let stream = server.open().map_err(SoundError::Refused)?;
        server.forget_told();
        self.keep(&next);
        let source = SourceOwned::new(stream.info().clone(), endpoint, state, String::new()).with_setup(server.setup());
        Ok(SoundOpened { stream: Box::new(stream), source })
    }

    fn tell(&self, notice: NoticeOwned) {
        self.server.tell(notice);
    }

    fn keep_take(&self, take: TakeOwned) {
        self.server.keep_take(take);
    }

    fn take(&self) -> Option<TakeOwned> {
        self.server.take()
    }

    fn missed(&self) -> Option<InputFormat> {
        self.remembered.missed(self.server.id()).or_else(|| self.next().ok()?.missed)
    }

    fn readings(self: Arc<Self>, source: SourceRefOwned, now: SessionNow) -> Arc<dyn InputReadings> {
        Arc::new(listen::Readings::new(self, source, now))
    }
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
    /// What each card was used at last.
    remembered: Arc<Remembered>,
}

/// What the port and the follower it gave the other port share.
struct Shared<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    inner: Arc<dyn HubPort>,
    input: Arc<I>,
    heard: Heard,
    held: Mutex<Held<I>>,
    /// The rate of a card nobody has set.
    default_rate: Arc<Mutex<Rate>>,
}

/// The port's state.
struct Held<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    /// A server per endpoint opened once, by key, each probing again as the system tells changes while it lives;
    /// `None` where the backend tells none.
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
                default_rate: Arc::new(Mutex::new(DEFAULT_RATE)),
            }),
            remembered: Arc::default(),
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

    /// Has the cards nobody has set yet record at `rate` from now on, or the nearest rate each takes: the setting
    /// `record.default_rate` (REC-14).
    pub fn set_default_rate(&self, rate: Rate) {
        *crate::locked(&self.shared.default_rate) = rate;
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
        let listed = self.shared.input.endpoints().ok()?.iter().any(|endpoint| endpoint.id == id);
        listed.then(|| {
            let server = Arc::new(AudioInputServer::new(Arc::clone(&self.shared.input), id));
            let following = server.follow().inspect_err(not_followed).ok();
            held.servers.push((key.to_owned(), Arc::clone(&server), following));
            server
        })
    }
}

impl<I: AudioInput<Stream: Send> + Send + Sync + 'static> Shared<I> {
    fn held(&self) -> MutexGuard<'_, Held<I>> {
        crate::locked(&self.held)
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
            self.shared.held().open.insert(key.to_owned());
            beside::tell(self.shared.as_ref());
            Ok(server as Arc<dyn MountBackend>)
        })
    }

    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        Box::pin(async move {
            if !key.starts_with(SOUND_KEY_PREFIX) {
                return self.shared.inner.close(key).await;
            }
            if self.shared.held().open.remove(key) {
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

    fn discover(&self) -> BoxFuture<'_, Result<(), PortError>> {
        self.shared.inner.discover()
    }

    fn sound(&self, key: &str) -> Option<Arc<dyn SoundInput>> {
        if !self.shared.held().open.contains(key) {
            return None;
        }
        let server = self.server(key)?;
        let (default_rate, remembered) = (Arc::clone(&self.shared.default_rate), Arc::clone(&self.remembered));
        Some(Arc::new(Card { server, default_rate, remembered }))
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

/// The endpoint is not probed again by itself; the web keeps no log.
#[cfg(target_arch = "wasm32")]
fn not_followed(_refusal: &RefusalOwned) {}

/// The backend's endpoints are not listed; the web keeps no log.
#[cfg(target_arch = "wasm32")]
fn not_listed(_refusal: &RefusalOwned) {}
