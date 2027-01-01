//! The guest's way to the project of another PC: one connection that knocks, waits for its owner's yes and then reads.
//!
//! Nothing the owner's PC says is used as a path here, and every answer is held against what was asked for before it is
//! handed on: its list by the limits of `ww_tape_remote`, its bytes by their number.

use crate::share::locked;
use core::fmt;
use core::ops::Range;
use core::time::Duration;
use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::sync::{Arc, LazyLock, Mutex};
use sw_share_guest_api::{
    ANSWER_LEN_MAX, ByteRange, FILES_MAX, FilesNowOwned, Generation, GuestError, KnockOwned, PROTOCOL, Seen, TITLE_MAX,
};
use tokio::runtime::Handle;
use wire_weaver_client::snapshots::Resolver;
use wire_weaver_client::{CallError, ClientConfig, Commander, StreamOpener, WwClient};
use ww_api::prelude::MaxLen;
use ww_iroh::iroh::{Endpoint, EndpointAddr};
use ww_iroh::{CloseReason, Connected, DialError, Dialler};
use ww_si::{Bytes, Millis};
use ww_tape_remote::{ChangeMark, ListedFile, Listing, Transport, TransportError};

/// How long an answer may take beyond the wait asked for: the owner's PC holds answers back to its upload.
const ANSWER_WAIT: Duration = Duration::from_secs(60);
/// How long the other PC may take to be reached and to answer the link's secret.
const DIAL_WAIT: Duration = Duration::from_secs(20);

/// Why the way is not open.
#[derive(Debug)]
pub(crate) enum RoadError {
    /// The other PC refused, or ended this one: it is not asked again.
    Refused,
    /// The owner did not answer yet: ask again.
    Waits,
    /// Too many ask or look there now.
    Busy,
    /// The owner's PC does not take the name.
    BadName,
    /// The other PC is not reached, or its answer cannot be used.
    Away(Box<dyn StdError + Send + Sync>),
}

impl fmt::Display for RoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Refused => "the other PC refused",
            Self::Waits => "the owner has not answered yet",
            Self::Busy => "too many look at the project or wait for its owner now",
            Self::BadName => "the other PC does not take the name",
            Self::Away(_) => "the other PC is not reached",
        })
    }
}

impl StdError for RoadError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Away(error) => Some(&**error),
            _ => None,
        }
    }
}

/// The way to one shared project. Its connection is made anew by the next call once it failed.
pub(crate) struct Road {
    dialler: Dialler,
    address: EndpointAddr,
    name: String,
    /// Held while a connection is made, so that calls that start together connect once.
    held: tokio::sync::Mutex<Option<Live>>,
    standing: Mutex<Standing>,
    /// Told when [Standing] changed.
    changed: Box<dyn Fn() + Send + Sync>,
}

/// What the owner's PC said so far.
#[derive(Debug, Default, Clone)]
pub(crate) struct Standing {
    /// The title it gave with its yes; `None` before.
    pub(crate) title: Option<String>,
    /// It refused, before or after that: nothing is asked any more.
    pub(crate) is_over: bool,
    /// The owner is being asked.
    pub(crate) waits: bool,
}

/// A connection, kept while its client is.
#[derive(Clone)]
struct Live {
    connected: Connected,
    client: Arc<GuestClient>,
    is_welcome: bool,
}

impl Road {
    /// The way from `endpoint` to `address`, which `secret` opens, as a guest called `name`.
    pub(crate) fn new(
        (endpoint, address): (Endpoint, EndpointAddr),
        secret: &crate::secret::Secret,
        name: String,
        changed: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        let dialler = Dialler::new(endpoint, PROTOCOL).first_message(secret.bytes()).wait(DIAL_WAIT);
        Self {
            dialler,
            address,
            name,
            held: tokio::sync::Mutex::default(),
            standing: Mutex::default(),
            changed,
        }
    }

    pub(crate) fn standing(&self) -> Standing {
        locked(&self.standing).clone()
    }

    fn change(&self, change: impl FnOnce(&mut Standing)) {
        change(&mut locked(&self.standing));
        (self.changed)();
    }

    /// The other PC refused: it is not asked again.
    fn refused(&self) -> RoadError {
        self.change(|standing| (standing.is_over, standing.waits) = (true, false));
        RoadError::Refused
    }

    /// Leaves: the connection closes once the calls on it are given up.
    pub(crate) async fn leave(&self) {
        locked(&self.standing).is_over = true;
        *self.held.lock().await = None;
    }

    /// The client of a connection whose owner said yes; asks for that yes where it is due.
    ///
    /// # Errors
    ///
    /// Why there is none; after [RoadError::Waits] the connection stays, and the next call goes on waiting.
    async fn client(&self) -> Result<Live, RoadError> {
        let mut held = self.held.lock().await;
        if self.standing().is_over {
            return Err(RoadError::Refused);
        }
        let live = held.take().filter(|live| live.connected.connection().close_reason().is_none());
        let mut live = match live {
            Some(live) => live,
            // spirit-level: allow(lock-held-across) an async mutex, held while connecting on purpose: calls that start together connect once, and the dial is bounded
            None => self.dial().await?,
        };
        if !live.is_welcome {
            match self.knock(&live).await {
                Ok(()) => live.is_welcome = true,
                Err(RoadError::Waits) => {
                    *held = Some(live);
                    return Err(RoadError::Waits);
                }
                Err(error) => return Err(error),
            }
        }
        *held = Some(live.clone());
        Ok(live)
    }

    async fn dial(&self) -> Result<Live, RoadError> {
        let connected = self.dialler.connect(self.address.clone()).await.map_err(|error| match error {
            DialError::Closed(CloseReason::Refused | CloseReason::Ended) => self.refused(),
            DialError::Closed(CloseReason::Busy) => RoadError::Busy,
            other => RoadError::Away(Box::new(other)),
        })?;
        let client = GuestClient::connect(connected.opener()).await.map_err(|error| self.told(&connected, error))?;
        Ok(Live { connected, client: Arc::new(client), is_welcome: false })
    }

    /// Asks the owner on `live`, or takes the answer already given.
    async fn knock(&self, live: &Live) -> Result<(), RoadError> {
        let name = MaxLen::new(self.name.clone()).expect("a name is checked before it is asked with");
        if self.standing().title.is_none() {
            self.change(|standing| standing.waits = true);
        }
        match live.client.knock(name).call().await {
            Ok(KnockOwned::Waits) => Err(RoadError::Waits),
            Ok(KnockOwned::Welcome { title }) => {
                let title = crate::name::title(&title, TITLE_MAX);
                self.change(|standing| (standing.title, standing.waits) = (Some(title), false));
                Ok(())
            }
            Ok(KnockOwned::Unknown(_)) => Err(RoadError::Away("the other PC runs a newer Scopewright: update this one".into())),
            Err(error) => Err(self.failed(live, error)),
        }
    }

    /// What `error` of a call on `live` means.
    fn failed(&self, live: &Live, error: CallError<GuestError>) -> RoadError {
        match wire_weaver::call::CallError::from(error) {
            wire_weaver::call::CallError::Api(GuestError::NotLetIn) => self.refused(),
            wire_weaver::call::CallError::Api(GuestError::BadName) => RoadError::BadName,
            wire_weaver::call::CallError::Api(GuestError::Busy) => RoadError::Busy,
            other => self.told(&live.connected, Box::new(other)),
        }
    }

    /// What an error of the connection means: the other PC may have said why it closed it.
    fn told(&self, connected: &Connected, error: Box<dyn StdError + Send + Sync>) -> RoadError {
        match connected.close_reason() {
            Some(CloseReason::Refused | CloseReason::Ended) => self.refused(),
            _ => RoadError::Away(error),
        }
    }

    /// Knocks and waits until the owner says yes.
    ///
    /// # Errors
    ///
    /// Anything but [RoadError::Waits].
    pub(crate) async fn wait_for_yes(&self) -> Result<(), RoadError> {
        loop {
            match self.client().await {
                Ok(_live) => return Ok(()),
                Err(RoadError::Waits) => {}
                Err(error) => return Err(error),
            }
        }
    }

    /// What `call` answers within `wait` and the time an answer may take.
    async fn ask<T>(
        &self,
        wait: Duration,
        call: impl AsyncFnOnce(&GuestClient) -> Result<T, CallError<GuestError>>,
    ) -> Result<T, TransportError> {
        let live = self.client().await.map_err(|error| match error {
            RoadError::Refused | RoadError::BadName => TransportError::refused(error),
            _ => TransportError::link(error),
        })?;
        match tokio::time::timeout(ANSWER_WAIT.saturating_add(wait), call(&live.client)).await {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(CallError::Device(GuestError::NoSuchFile | GuestError::OldGeneration))) => Err(TransportError::Gone),
            Ok(Err(CallError::Device(error @ (GuestError::TooMuch | GuestError::OutOfRange)))) => Err(TransportError::refused(error)),
            Ok(Err(CallError::Device(error @ GuestError::Unreadable))) => Err(TransportError::link(error)),
            Ok(Err(error)) => Err(match self.failed(&live, error) {
                RoadError::Refused => TransportError::refused(RoadError::Refused),
                other => TransportError::link(other),
            }),
            Err(late) => {
                *self.held.lock().await = None;
                Err(TransportError::link(late))
            }
        }
    }
}

/// The owner's list of files as this PC took it so far.
#[derive(Default)]
struct Known {
    seen: Seen,
    files: BTreeMap<String, (Generation, u64, bool)>,
    /// Counts the changes taken; 0 before the first list.
    mark: u64,
}

impl Known {
    /// Takes the answer `now`. More files than a list may hold are refused and the list is forgotten.
    fn take(&mut self, now: FilesNowOwned) -> Result<(), TransportError> {
        if now.whole {
            self.files.clear();
        } else if now.files.is_empty() {
            self.seen = now.seen;
            return Ok(());
        }
        for file in now.files.iter() {
            self.files.insert(file.name.to_string(), (file.generation, file.end.get(), file.closed));
        }
        if self.files.len() > FILES_MAX {
            *self = Self { mark: self.mark, ..Self::default() };
            return Err(TransportError::refused(format!("the other PC lists more than {FILES_MAX} files")));
        }
        (self.seen, self.mark) = (now.seen, self.mark.wrapping_add(1).max(1));
        Ok(())
    }

    fn listing(&self) -> Listing {
        let files = self.files.iter().map(|(name, (generation, end, closed))| ListedFile {
            name: name.clone(),
            generation: ww_tape_remote::Generation::new(generation.0),
            len: *end,
            closed: *closed,
        });
        Listing { files: files.collect(), mark: ChangeMark(self.mark) }
    }
}

/// The files at the other end of a [Road]: its calls block, each for a bounded time, on threads of no async runtime.
pub(crate) struct RoadFiles {
    road: Arc<Road>,
    runtime: Handle,
    /// Never held during a call.
    known: Mutex<Known>,
}

impl RoadFiles {
    pub(crate) fn new(road: Arc<Road>, runtime: Handle) -> Self {
        Self { road, runtime, known: Mutex::default() }
    }

    /// Asks what changed, waiting for a change up to `at_most`.
    fn follow(&self, at_most: Duration) -> Result<(), TransportError> {
        let seen = locked(&self.known).seen;
        let wait = Millis::new(u32::try_from(at_most.as_millis()).unwrap_or(u32::MAX));
        let asked = self.road.ask(at_most, async |client| client.files(seen, wait).call().await);
        let now = self.runtime.block_on(asked)?;
        let mut known = locked(&self.known);
        // another call took the list further meanwhile: this answer would take it back
        if known.seen == seen { known.take(now) } else { Ok(()) }
    }
}

impl Transport for RoadFiles {
    fn list(&self) -> Result<Listing, TransportError> {
        self.follow(Duration::ZERO)?;
        Ok(locked(&self.known).listing())
    }

    fn changed(&self, seen: ChangeMark, at_most: Duration) -> Result<Option<Listing>, TransportError> {
        let news = || {
            let known = locked(&self.known);
            (known.mark != 0 && known.mark != seen.0).then(|| known.listing())
        };
        if let Some(listing) = news() {
            return Ok(Some(listing));
        }
        self.follow(at_most)?;
        Ok(news())
    }

    fn fetch(
        &self,
        name: &str,
        generation: &ww_tape_remote::Generation,
        range: Range<u64>,
        out: &mut Vec<u8>,
    ) -> Result<(), TransportError> {
        // a generation of another length is none this transport listed
        let generation = Generation(<[u8; 16]>::try_from(generation.as_bytes()).map_err(TransportError::refused)?);
        let len = u32::try_from(range.end.saturating_sub(range.start)).map_err(TransportError::refused)?;
        let ranges = MaxLen::new(vec![ByteRange { offset: Bytes::new(range.start), len: Bytes::new(len) }]).expect("one range fits");
        let name = MaxLen::new(name.to_owned()).map_err(|long| TransportError::refused(long.to_string()))?;
        let asked = self.road.ask(Duration::ZERO, async |client| client.read(name, generation, ranges).call().await);
        let read = self.runtime.block_on(asked)?;
        if u32::try_from(read.bytes.len()).ok() != Some(len) {
            return Err(TransportError::refused(format!("the other PC gave {} bytes for {len}", read.bytes.len())));
        }
        *out = read.bytes;
        Ok(())
    }
}

/// A client of the guest API.
pub(crate) struct GuestClient {
    cmd: Commander,
}

impl GuestClient {
    async fn connect(opener: StreamOpener) -> Result<Self, Box<dyn StdError + Send + Sync>> {
        static RESOLVER: LazyLock<Resolver> = LazyLock::new(Resolver::new);
        let message_max = usize::try_from(ANSWER_LEN_MAX.get())?;
        let wait = ANSWER_WAIT.saturating_add(crate::serve::CHANGE_WAIT_MAX);
        let config =
            Self::config(|config| config.stream(opener.clone()).resolver(&RESOLVER).default_timeout(wait).max_message_len(message_max));
        Box::pin(config.connect()).await.map_err(Into::into)
    }
}

impl WwClient for GuestClient {
    fn default_config() -> ClientConfig {
        ClientConfig::default()
    }

    fn try_from_cmd(cmd: Commander) -> Result<Self, wire_weaver_client::Error> {
        Ok(Self { cmd })
    }
}

mod api_client {
    wire_weaver::ww_codegen!(sw_share_guest_api :: ShareGuestApi for super::GuestClient, client = "std_client");
}

/// A guest that calls as a test tells it, not as the app would.
#[cfg(feature = "test-support")]
pub(crate) mod testing {
    use super::{GuestClient, PROTOCOL};
    use crate::ground::{Ground, address};
    use crate::link::Link;
    use core::time::Duration;
    use sw_share_guest_api::{ByteRange, FileBytesOwned, FilesNowOwned, Generation, GuestError, KnockOwned, Seen};
    use wire_weaver_client::CallError;
    use ww_api::prelude::MaxLen;
    use ww_iroh::iroh::Endpoint;
    use ww_iroh::{CloseReason, Connected, DialError, Dialler};
    use ww_si::Millis;

    /// What a call answers, or the refusal of the API; another failure is told as text.
    pub type Answer<T> = Result<T, Result<GuestError, String>>;

    /// One connection that was let through by a link's secret.
    pub struct Dialled {
        connected: Connected,
        client: GuestClient,
        endpoint: Endpoint,
    }

    fn answer<T>(answer: Result<T, CallError<GuestError>>) -> Answer<T> {
        answer.map_err(|error| match error {
            CallError::Device(error) => Ok(error),
            other => Err(other.to_string()),
        })
    }

    /// A connection that proves nothing: it sends no first message.
    pub struct Silent {
        connection: ww_iroh::iroh::endpoint::Connection,
        _endpoint: Endpoint,
    }

    impl Silent {
        /// Connects to the PC of `link` with a key of its own.
        ///
        /// # Errors
        ///
        /// The other end does not take the connection.
        pub async fn dial(link: &str) -> Result<Self, String> {
            let link = Link::read(link).expect("a link");
            let endpoint = Ground::Loopback.guest(None).await.expect("an endpoint on loopback");
            let connection = endpoint.connect(address(&link).expect("an address"), PROTOCOL).await;
            Ok(Self {
                connection: connection.map_err(|error| error.to_string())?,
                _endpoint: endpoint,
            })
        }

        /// Waits until the other end closes the connection.
        pub async fn closed(&self) {
            self.connection.closed().await;
        }

        /// Whether the other end closed it by now.
        #[must_use]
        pub fn is_closed(&self) -> bool {
            self.connection.close_reason().is_some()
        }
    }

    impl Dialled {
        /// Dials `link` with a key of its own, sending `first` in place of the link's secret where it is given.
        ///
        /// # Errors
        ///
        /// Why the other end did not let it in.
        pub async fn dial(link: &str, first: Option<&[u8]>) -> Result<Self, DialError> {
            let link = Link::read(link).expect("a link");
            let endpoint = Ground::Loopback.guest(None).await.expect("an endpoint on loopback");
            Self::from(endpoint, &link, first).await
        }

        /// One more connection of the same guest, by the same key.
        ///
        /// # Errors
        ///
        /// Why the other end did not let it in.
        pub async fn again(&self, link: &str) -> Result<Self, DialError> {
            Self::from(self.endpoint.clone(), &Link::read(link).expect("a link"), None).await
        }

        async fn from(endpoint: Endpoint, link: &Link, first: Option<&[u8]>) -> Result<Self, DialError> {
            let first = first.unwrap_or(link.secret.bytes());
            let dialler = Dialler::new(endpoint.clone(), PROTOCOL).first_message(first).wait(Duration::from_secs(30));
            let connected = dialler.connect(address(link).expect("an address")).await?;
            let client = GuestClient::connect(connected.opener()).await.expect("a stream opens after the yes");
            Ok(Self { connected, client, endpoint })
        }

        /// Leaves, and tells the other end.
        pub async fn leave(self) {
            self.endpoint.close().await;
        }

        /// Says `name`.
        ///
        /// # Errors
        ///
        /// Why it may not ask.
        pub async fn knock(&self, name: &str) -> Answer<KnockOwned> {
            answer(self.client.knock(MaxLen::new(name.to_owned()).expect("a short name")).call().await)
        }

        /// The files.
        ///
        /// # Errors
        ///
        /// Why there are none.
        pub async fn files(&self, seen: Seen, wait: Millis<u32>) -> Answer<FilesNowOwned> {
            answer(self.client.files(seen, wait).call().await)
        }

        /// Bytes of a file.
        ///
        /// # Errors
        ///
        /// Why there are none.
        pub async fn read(&self, name: &str, generation: Generation, ranges: Vec<ByteRange>) -> Answer<FileBytesOwned> {
            let (name, ranges) = (MaxLen::new(name.to_owned()).expect("a name"), MaxLen::new(ranges).expect("ranges"));
            answer(self.client.read(name, generation, ranges).call().await)
        }

        /// Waits until the other end closes the connection, and says why it did.
        pub async fn closed(&self) -> Option<CloseReason> {
            self.connected.connection().closed().await;
            self.connected.close_reason()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Known;
    use sw_share_guest_api::{FILES_MAX, FilesNowOwned, Generation, Seen, SharedFileOwned};
    use ww_api::prelude::MaxLen;
    use ww_si::Bytes;

    fn now(mark: u64, whole: bool, names: impl Iterator<Item = String>) -> FilesNowOwned {
        let files = names.map(|name| SharedFileOwned {
            name: MaxLen::new(name).expect("short"),
            generation: Generation([1; 16]),
            end: Bytes::new(mark),
            closed: false,
        });
        FilesNowOwned {
            seen: Seen { list: 7, mark },
            whole,
            files: MaxLen::new(files.collect()).expect("within the wire's limit"),
        }
    }

    #[test]
    fn changes_add_up_and_a_whole_list_starts_over() {
        let mut known = Known::default();
        known.take(now(1, true, ["a", "b"].map(str::to_owned).into_iter())).expect("taken");
        known.take(now(2, false, ["a".to_owned()].into_iter())).expect("taken");
        let lens = |known: &Known| known.listing().files.into_iter().map(|file| (file.name, file.len)).collect::<Vec<_>>();
        assert_eq!(lens(&known), [("a".to_owned(), 2), ("b".to_owned(), 1)]);
        let mark = known.mark;
        known.take(now(2, false, std::iter::empty())).expect("taken");
        assert_eq!(known.mark, mark, "nothing changed");
        known.take(now(3, true, ["c".to_owned()].into_iter())).expect("taken");
        assert_eq!(lens(&known), [("c".to_owned(), 3)]);
    }

    #[test]
    fn an_owner_that_lists_ever_more_files_is_refused() {
        let mut known = Known::default();
        known.take(now(1, true, (0..FILES_MAX).map(|n| n.to_string()))).expect("as many as may be");
        assert!(known.take(now(2, false, ["one more".to_owned()].into_iter())).is_err());
        assert_eq!((known.files.len(), known.seen), (0, Seen::default()), "the next call starts over");
    }
}
