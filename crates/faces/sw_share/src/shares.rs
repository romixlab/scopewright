//! Every link of this PC and every one opened here: what the `share` commands act on.

use crate::files::Files;
use crate::ground::{Ground, GroundError, Place};
use crate::join::{Join, Way, sweep};
use crate::kept::{Kept, KeptFile};
use crate::link::Link;
use crate::marks;
use crate::rate::Upload;
use crate::secret::Secret;
use crate::share::{Common, Parts, Phase, Share, Shown as ShownShare, locked};
use crate::time::{End, SystemTime, Time};
use core::fmt;
use core::time::Duration;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use sw_api_types::SessionId;
use sw_commands::{Look, NewShare, Onlooker, ShareReply, Sharer, Shown};
use sw_paths::Folders;
use sw_settings::{ShareRelay, ShareSettings, ShareUpload};
use sw_share_api::{
    GUESTS_MAX, GuestId, GuestViewOwned, JOINS_MAX, JoinId, KEY_SHORT_MAX, LinkLife, LinkTextOwned, NAME_MAX, SHARES_MAX, ShareError,
    ShareId, SharePhase, ShareStateOwned, ShareViewOwned, TEXT_MAX, TITLE_MAX,
};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::Semaphore;
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_api::prelude::MaxLen;
use ww_iroh::iroh::SecretKey;
use ww_si::{Bytes, Secs};

/// Most links of this PC that live at once.
const LIVE_MAX: usize = 16;
/// Most ended links that go on refusing, so that who holds one learns no more than from a wrong one.
const ENDED_MAX: usize = 8;
const _: () = assert!(LIVE_MAX + ENDED_MAX <= SHARES_MAX, "every link is listed");
/// Threads of the links' runtime: none of its work waits on a disk.
const THREADS: usize = 2;
/// How long the app's exit waits for the guests to be told that a link ended.
const EXIT_WAIT: Duration = Duration::from_secs(1);
/// Why the settings share nothing.
const HELD: &str = "The [share] settings hold a value this version does not know, so nothing is shared. Open Settings and check them.";

/// What shares projects by link and opens the links of others.
///
/// It starts no thread and opens no socket before the first link. Dropping it closes every link; those the person keeps
/// go on when the app starts again ([Self::resume]).
pub struct Shares(Arc<Inner>);

struct Inner {
    folders: Folders,
    ground: Ground,
    /// `None` while the section of the settings is held.
    settings: Mutex<Option<ShareSettings>>,
    common: Arc<Common>,
    changed: Arc<dyn Fn() + Send + Sync>,
    /// Told that bytes of a project shown came: the same as `changed`, which changes no list.
    news: Arc<dyn Fn() + Send + Sync>,
    /// How often `changed` was told.
    revision: Arc<AtomicU64>,
    runtime: Mutex<Option<Runtime>>,
    shares: Mutex<Vec<Arc<Share>>>,
    joins: Mutex<Vec<Arc<Join>>>,
    /// Links left whose session still closes: their caches go with it.
    left: Mutex<Vec<Arc<Join>>>,
    next: AtomicU32,
}

impl fmt::Debug for Shares {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shares").field("revision", &self.revision()).finish_non_exhaustive()
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        for join in locked(&self.joins).drain(..) {
            join.forget();
        }
        if let Some(runtime) = locked(&self.runtime).take() {
            // the endpoints close with their tasks; this may be a thread of another runtime, which must not wait
            runtime.shutdown_background();
        }
    }
}

impl Shares {
    /// Shares within `settings`, `None` where they cannot be read; `changed` is told from any thread that a link, a guest or
    /// the data of a project shown changed.
    pub fn new(folders: Folders, settings: Option<ShareSettings>, changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self::on((Ground::Net, None), folders, settings, changed)
    }

    /// As [Self::new], but on the loopback of this PC alone, without a relay, by `time`.
    #[cfg(feature = "test-support")]
    pub fn on_loopback(time: Arc<dyn Time>, folders: Folders, settings: ShareSettings, changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self::on((Ground::Loopback, Some(time)), folders, Some(settings), changed)
    }

    fn on(
        (ground, time): (Ground, Option<Arc<dyn Time>>),
        folders: Folders,
        settings: Option<ShareSettings>,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let news: Arc<dyn Fn() + Send + Sync> = Arc::new(changed);
        // 0 is the count without a sharer
        let revision = Arc::new(AtomicU64::new(1));
        let (count, wake) = (Arc::clone(&revision), Arc::clone(&news));
        let changed: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            count.fetch_add(1, Ordering::Release);
            wake();
        });
        let (told, looked) = (Arc::clone(&changed), Arc::clone(&news));
        let common = Common {
            time: time.unwrap_or_else(|| Arc::new(SystemTime::new())),
            upload: Upload::new(settings.as_ref().map_or(ShareUpload::Half, |settings| settings.upload)),
            disk: Arc::new(Semaphore::new(1)),
            links: Mutex::default(),
            changed: Box::new(move || told()),
            looked: Box::new(move || looked()),
        };
        Self(Arc::new(Inner {
            folders,
            ground,
            settings: Mutex::new(settings),
            common: Arc::new(common),
            changed,
            news,
            revision,
            runtime: Mutex::default(),
            shares: Mutex::default(),
            joins: Mutex::default(),
            left: Mutex::default(),
            next: AtomicU32::new(1),
        }))
    }

    /// Shares within `settings` from now on. The rate counts at once; a link that lives keeps its other limits.
    pub fn use_settings(&self, settings: Option<ShareSettings>) {
        if let Some(settings) = &settings {
            self.0.common.upload.set(settings.upload);
        }
        *locked(&self.0.settings) = settings;
    }

    /// Takes up the links the person kept from an earlier run, and removes what a killed app left of others' projects.
    ///
    /// # Errors
    ///
    /// The threads of the links could not start.
    pub fn resume(&self) -> std::io::Result<()> {
        let folders = &self.0.folders;
        if !folders.shares().exists() && !folders.opened_links().exists() {
            return Ok(());
        }
        let inner = Arc::clone(&self.0);
        self.0.runtime()?.spawn(async move {
            let (shares, caches) = (inner.folders.shares(), inner.folders.opened_links());
            let read = tokio::task::spawn_blocking(move || {
                sweep(&caches);
                KeptFile::all(&shares)
            });
            for (file, kept) in read.await.unwrap_or_default() {
                if let Err(_why) = inner.again(file, kept).await {
                    marks::failed("take up a kept link", std::io::ErrorKind::Other);
                }
            }
        });
        Ok(())
    }

    /// Ends with the app: closes every link the person does not keep and removes what was read of others' projects. Waits a
    /// short time for the guests to be told.
    pub fn exit(&self) {
        let shares = locked(&self.0.shares).clone();
        for share in shares.iter().filter(|share| !share.is_kept) {
            share.finish(Phase::Ended);
        }
        let runtime = locked(&self.0.runtime).take();
        let left: Vec<_> = locked(&self.0.left).drain(..).chain(locked(&self.0.joins).drain(..)).collect();
        let Some(runtime) = runtime else { return };
        for join in &left {
            join.leave(runtime.handle());
            join.forget();
        }
        let closing = shares
            .iter()
            .map(|share| share.endpoint())
            .map(|endpoint| runtime.spawn(async move { endpoint.close().await }));
        let closing: Vec<_> = closing.collect();
        let closed = async {
            for close in closing {
                if close.await.is_err() {
                    marks::failed("close a link", std::io::ErrorKind::Other);
                }
            }
        };
        if runtime.block_on(async { tokio::time::timeout(EXIT_WAIT, closed).await }).is_err() {
            marks::failed("close a link", std::io::ErrorKind::TimedOut);
        }
        for share in &shares {
            share.let_go_of_file();
        }
        runtime.shutdown_background();
    }
}

impl Inner {
    /// The runtime of the links, started with the first.
    fn runtime(&self) -> std::io::Result<tokio::runtime::Handle> {
        let mut runtime = locked(&self.runtime);
        if runtime.is_none() {
            *runtime = Some(Builder::new_multi_thread().worker_threads(THREADS).thread_name("sw-share").enable_all().build()?);
        }
        runtime
            .as_ref()
            .map(|runtime| runtime.handle().clone())
            .ok_or_else(|| std::io::ErrorKind::NotFound.into())
    }

    fn settings(&self) -> ShareReply<ShareSettings> {
        locked(&self.settings).clone().ok_or_else(|| Error::unavailable(HELD).into())
    }

    fn next(&self) -> u32 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    fn live(&self) -> usize {
        locked(&self.shares).iter().filter(|share| share.is_live()).count()
    }

    fn share(&self, id: ShareId) -> Result<Arc<Share>, ShareError> {
        locked(&self.shares).iter().find(|share| share.id == id).cloned().ok_or(ShareError::NoSuchLink)
    }

    fn joined(&self, id: JoinId) -> Result<Arc<Join>, ShareError> {
        locked(&self.joins).iter().find(|join| join.id == id).cloned().ok_or(ShareError::NoSuchLink)
    }

    /// The links to the project of `session`, and the one it was opened by.
    fn of_session(&self, session: SessionId) -> (Vec<Arc<Share>>, Vec<Arc<Join>>) {
        let shares = locked(&self.shares).iter().filter(|share| share.session() == Some(session)).cloned().collect();
        let joins = locked(&self.joins).iter().filter(|join| join.session() == Some(session)).cloned().collect();
        (shares, joins)
    }

    /// A new link for `new`.
    async fn begin(&self, new: NewShare) -> ShareReply<ShareId> {
        let settings = self.settings()?;
        let life = seconds_of(new.life).map_err(CallError::Api)?;
        if self.live() >= LIVE_MAX {
            return Err(CallError::Api(ShareError::SharesFull));
        }
        let secret = Secret::random().map_err(|error| Error::internal(error.to_string()))?;
        let key = SecretKey::generate();
        let place = self.ground.share(key.clone(), &settings.relay, None).await;
        let place = place.map_err(|error| Error::unavailable(format!("this PC opens no endpoint: {error}")))?;
        let left = life.map(|life| Duration::from_secs(u64::from(life)));
        let end = left.map(|left| End::after(&*self.common.time, left));
        let title = crate::name::title(&new.title, TITLE_MAX);
        let kept = if new.kept {
            let mut kept = Kept::new((&key.to_bytes(), &secret), new.file.clone(), title.clone());
            kept.relay.clone_from(&place.relay);
            kept.addresses.clone_from(&place.addresses);
            (kept.port, kept.life, kept.ends) = (place.port, life, end.map(|end| end.wall.as_secs()));
            let folder = self.folders.shares();
            let written = tokio::task::spawn_blocking(move || KeptFile::write(&folder, &kept)).await;
            let written = written.map_err(std::io::Error::other).and_then(|written| written);
            Some(written.map_err(|error| Error::unavailable(format!("the link cannot be kept: {error}")))?)
        } else {
            None
        };
        let parts = Parts {
            id: ShareId(self.next()),
            title,
            place,
            secret,
            session: Some(new.session),
            end,
            kept,
            is_together: true,
            files: Files::new(new.file, list_number()?),
            settings,
        };
        self.add(parts)
    }

    /// The link `kept` of an earlier run once more, whose file is `file`.
    async fn again(&self, file: KeptFile, kept: Kept) -> Result<(), GroundError> {
        let (key, secret) = kept.keys().ok_or("the file was changed")?;
        let time = &*self.common.time;
        let life = Duration::from_secs(u64::from(kept.life.unwrap_or(u32::MAX)));
        let end = kept.ends.map(|ends| End::at(time, Duration::from_secs(ends), life));
        if end.is_some_and(|end| end.left(time).is_zero()) {
            return Ok(file.remove()?);
        }
        let settings = self.settings().map_err(|error| error.to_string())?;
        // the relay the link names, whichever is set by now: guests go there
        let relay = kept.relay.clone().map_or(ShareRelay::Off, ShareRelay::Url);
        let place = self.ground.share(SecretKey::from_bytes(&key), &relay, kept.port).await?;
        // the text of the link stays what it was
        let place = Place {
            relay: kept.relay.clone(),
            addresses: kept.addresses.clone(),
            ..place
        };
        let list = list_number().map_err(|error| error.to_string())?;
        let parts = Parts {
            id: ShareId(self.next()),
            title: crate::name::title(&kept.title, TITLE_MAX),
            place,
            secret,
            session: None,
            end,
            kept: Some(file),
            is_together: kept.together,
            files: Files::new(PathBuf::clone(&kept.project), list),
            settings,
        };
        self.add(parts).map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Starts the link of `parts`, and lets go of the oldest ended ones.
    fn add(&self, parts: Parts) -> ShareReply<ShareId> {
        let share = Share::start(parts, Arc::clone(&self.common)).map_err(|error| Error::internal(error.to_string()))?;
        let mut shares = locked(&self.shares);
        shares.push(Arc::clone(&share));
        let ended = shares.iter().filter(|share| !share.is_live()).count();
        let mut over = ended.saturating_sub(ENDED_MAX);
        let mut gone = Vec::new();
        shares.retain(|share| {
            let goes = over > 0 && !share.is_live();
            if goes {
                over -= 1;
                gone.push(share.endpoint());
            }
            !goes
        });
        drop(shares);
        for endpoint in gone {
            tokio::spawn(async move { endpoint.close().await });
        }
        locked(&self.common.links).retain(|share| share.strong_count() > 0);
        share.tell();
        Ok(share.id)
    }

    /// Closes the links that ended by themselves in the list of those opened here.
    fn let_go(&self, join: &Join) {
        if let Ok(runtime) = self.runtime() {
            join.leave(&runtime);
        }
    }
}

/// A random number for a list of files.
fn list_number() -> ShareReply<u64> {
    let number = getrandom::u64().map_err(|error| Error::internal(error.to_string()))?;
    // 0 is the list of a guest that knows none
    Ok(number.max(1))
}

impl Sharer for Shares {
    fn list(&self) -> ShareStateOwned {
        let shares = locked(&self.0.shares).clone();
        let joins = locked(&self.0.joins).clone();
        let unavailable = locked(&self.0.settings).is_none().then(|| text::<TEXT_MAX>(HELD));
        ShareStateOwned {
            shares: MaxLen::new(shares.iter().take(SHARES_MAX).map(|share| view(share, share.shown())).collect()).expect("taken to fit"),
            joins: MaxLen::new(joins.iter().take(JOINS_MAX).map(|join| join.view()).collect()).expect("taken to fit"),
            unavailable,
        }
    }

    fn revision(&self) -> u64 {
        self.0.revision.load(Ordering::Acquire)
    }

    fn start(&self, share: NewShare) -> BoxFuture<'static, ShareReply<ShareId>> {
        let inner = Arc::clone(&self.0);
        Box::pin(async move {
            let runtime = inner.runtime().map_err(|error| Error::unavailable(error.to_string()))?;
            let started = runtime.spawn(async move { inner.begin(share).await }).await;
            started.map_err(|failed| Error::internal(failed.to_string()))?
        })
    }

    fn link(&self, share: ShareId) -> ShareReply<LinkTextOwned> {
        self.0.share(share).and_then(|share| share.text()).map_err(CallError::Api)
    }

    fn answer(&self, share: ShareId, guest: GuestId, yes: bool) -> ShareReply<()> {
        self.0.share(share).and_then(|share| share.answer(guest, yes)).map_err(CallError::Api)
    }

    fn end_guest(&self, share: ShareId, guest: GuestId) -> ShareReply<()> {
        self.0.share(share).and_then(|share| share.end_guest(guest)).map_err(CallError::Api)
    }

    fn set_together(&self, share: ShareId, on: bool) -> ShareReply<()> {
        self.0.share(share).map_err(CallError::Api)?.set_together(on)
    }

    fn look(&self, session: SessionId, look: &Look) {
        let (shares, joins) = self.0.of_session(session);
        for share in shares {
            share.owner_looks(look);
        }
        for join in joins {
            join.company.look(look);
        }
    }

    fn onlookers(&self, session: SessionId) -> Vec<Onlooker> {
        let (shares, joins) = self.0.of_session(session);
        let guests = shares.iter().flat_map(|share| share.onlookers());
        guests.chain(joins.iter().flat_map(|join| join.company.others())).collect()
    }

    fn end(&self, share: ShareId) -> ShareReply<()> {
        let share = self.0.share(share).map_err(CallError::Api)?;
        if share.finish(Phase::Ended) {
            Ok(())
        } else {
            Err(CallError::Api(ShareError::Ended))
        }
    }

    fn end_all(&self) {
        let shares = locked(&self.0.shares).clone();
        for share in shares {
            share.finish(Phase::Ended);
        }
    }

    fn closed(&self, session: SessionId) {
        let shares = locked(&self.0.shares).clone();
        for share in shares {
            share.session_closed(session);
        }
        let closed: Vec<_> = locked(&self.0.joins).extract_if(.., |join| join.session() == Some(session)).collect();
        for join in closed {
            self.0.let_go(&join);
            join.forget();
        }
        for join in locked(&self.0.left).extract_if(.., |join| join.session() == Some(session)) {
            join.forget();
        }
        (self.0.changed)();
    }

    fn join(&self, link: &LinkTextOwned, name: &str) -> ShareReply<JoinId> {
        let settings = self.0.settings()?;
        let link = Link::read(&link.0).ok_or(CallError::Api(ShareError::NotALink))?;
        let name = crate::name::guest(name, NAME_MAX).filter(|name| name.len() <= NAME_MAX);
        let name = name.ok_or(CallError::Api(ShareError::BadName))?.to_owned();
        let runtime = self.0.runtime().map_err(|error| Error::unavailable(error.to_string()))?;
        let join = {
            let mut joins = locked(&self.0.joins);
            if joins.len() >= JOINS_MAX {
                return Err(CallError::Api(ShareError::SharesFull));
            }
            let join = Arc::new(Join::new(JoinId(self.0.next())));
            joins.push(Arc::clone(&join));
            join
        };
        let way = Way {
            ground: self.0.ground,
            settings,
            caches: self.0.folders.opened_links(),
            runtime: runtime.clone(),
            changed: Arc::clone(&self.0.changed),
            news: Arc::clone(&self.0.news),
        };
        runtime.spawn(Arc::clone(&join).run(link, name, way));
        Ok(join.id)
    }

    fn shown(&self, join: JoinId) -> ShareReply<Shown> {
        let join = self.0.joined(join).map_err(CallError::Api)?;
        join.shown().ok_or(CallError::Api(ShareError::NotReady))
    }

    fn opened(&self, join: JoinId, session: SessionId) -> bool {
        let opened = self.0.joined(join).is_ok_and(|join| join.opened(session));
        (self.0.changed)();
        opened
    }

    fn leave(&self, join: JoinId) -> ShareReply<Option<SessionId>> {
        let join = self.0.joined(join).map_err(CallError::Api)?;
        locked(&self.0.joins).retain(|other| other.id != join.id);
        self.0.let_go(&join);
        let session = join.session();
        if session.is_some() {
            locked(&self.0.left).push(join);
        } else {
            join.forget();
        }
        (self.0.changed)();
        Ok(session)
    }
}

/// `text` cut to `MAX` bytes.
fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(crate::name::title(text, MAX)).expect("cut to MAX")
}

/// `share` as the commands list it.
fn view(share: &Share, shown: ShownShare) -> ShareViewOwned {
    let secs = |time: Duration| Secs::new(u32::try_from(time.as_secs()).unwrap_or(u32::MAX));
    let guests = shown.guests.into_iter().take(GUESTS_MAX).map(|guest| GuestViewOwned {
        id: guest.id,
        name: text::<NAME_MAX>(&guest.name),
        key: text::<KEY_SHORT_MAX>(&guest.key),
        presence: guest.presence,
        way: guest.way,
        since: secs(guest.since),
        sent: Bytes::new(guest.sent),
    });
    ShareViewOwned {
        id: share.id,
        title: text::<TITLE_MAX>(&share.title),
        session: shown.session,
        kept: share.is_kept,
        together: shown.is_together,
        phase: match shown.phase {
            Phase::Live => SharePhase::Live,
            Phase::Ended => SharePhase::Ended,
            Phase::Expired => SharePhase::Expired,
        },
        left: shown.left.map(secs),
        relay: share.place.relay.as_deref().map(text::<TEXT_MAX>),
        guests: MaxLen::new(guests.collect()).expect("taken to fit"),
        sent: Bytes::new(shown.sent),
        turned_away: shown.turned_away,
        trouble: shown.trouble.as_deref().map(text::<TEXT_MAX>),
    }
}
/// The seconds that `life` lasts; `None` for a link that lives until it is ended.
fn seconds_of(life: LinkLife) -> Result<Option<u32>, ShareError> {
    match life {
        LinkLife::For { time } if time.get() > 0 => Ok(Some(time.get())),
        LinkLife::UntilEnded => Ok(None),
        LinkLife::For { .. } | LinkLife::Unknown(_) => Err(ShareError::BadLife),
    }
}
