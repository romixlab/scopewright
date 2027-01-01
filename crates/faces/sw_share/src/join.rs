//! A link of another PC opened here: the owner is asked, and then the project's files are read through a private cache.

use crate::company::Company;
use crate::files::PROJECT_FILE;
use crate::ground::{Ground, address};
use crate::link::Link;
use crate::marks;
use crate::road::{Road, RoadError, RoadFiles};
use crate::share::locked;
use core::num::NonZeroUsize;
use core::time::Duration;
use eventfull_remote_store::RemoteStoreFiles;
use exact_units::Bytes;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use sw_api_types::SessionId;
use sw_commands::Shown;
use sw_paths::make_private;
use sw_settings::{ShareRelay, ShareSettings};
use sw_share_api::{JoinId, JoinStateOwned, JoinViewOwned, TEXT_MAX, TITLE_MAX};
use tokio::runtime::Handle;
use ww_api::prelude::MaxLen;
use ww_iroh::iroh::Endpoint;
use ww_tape_remote::{BlockCache, RemoteOptions};

/// Requests at once to the owner's PC, below the 16 it takes by default.
const IN_FLIGHT_MAX: usize = 8;
/// The most bytes of one request: the owner's PC may send slowly, and an answer must come in time.
const REQUEST_LEN_MAX: Bytes<u64> = Bytes::new(256 << 10);
/// How long a read that waits does so.
const READ_WAIT: Duration = Duration::from_secs(30);
/// How long the other PC is left alone after it was not reached.
const RETRY_AFTER: Duration = Duration::from_secs(2);
/// The lock that a cache folder in use is held by.
const LOCK: &str = "in_use.lock";

/// A link of another PC opened here.
pub(crate) struct Join {
    pub(crate) id: JoinId,
    /// Those who look at the project too.
    pub(crate) company: Arc<Company>,
    state: Mutex<State>,
}

struct State {
    road: Option<Arc<Road>>,
    endpoint: Option<Endpoint>,
    files: Option<Arc<RemoteStoreFiles>>,
    session: Option<SessionId>,
    /// Why it came to nothing.
    failed: Option<String>,
    cache: Option<CacheFolder>,
    is_left: bool,
}

/// What a join runs with.
pub(crate) struct Way {
    pub(crate) ground: Ground,
    pub(crate) settings: ShareSettings,
    /// The folder of the caches of all links opened here.
    pub(crate) caches: PathBuf,
    pub(crate) runtime: Handle,
    /// Told that the join stands otherwise.
    pub(crate) changed: Arc<dyn Fn() + Send + Sync>,
    /// Told that bytes of the project came.
    pub(crate) news: Arc<dyn Fn() + Send + Sync>,
}

impl Join {
    pub(crate) fn new(id: JoinId) -> Self {
        let state = State {
            road: None,
            endpoint: None,
            files: None,
            session: None,
            failed: None,
            cache: None,
            is_left: false,
        };
        Self {
            id,
            company: Arc::new(Company::new(id)),
            state: Mutex::new(state),
        }
    }

    /// Opens `link` as a guest called `name`, up to where the project can be shown.
    pub(crate) async fn run(self: Arc<Self>, link: Link, name: String, way: Way) {
        let changed = Arc::clone(&way.changed);
        if let Err(why) = self.open(link, name, way).await {
            let mut state = locked(&self.state);
            state.failed = Some(why);
        }
        changed();
    }

    /// As [Self::run]; the error is for the person. A refusal is none: the [Road] tells it.
    async fn open(&self, link: Link, name: String, way: Way) -> Result<(), String> {
        let relay = relay_of(&link, &way.settings.relay)?;
        let endpoint = way.ground.guest(relay).await.map_err(|error| format!("This PC opens no connection: {error}"))?;
        let to = address(&link).map_err(|error| format!("The link names no PC: {error}"))?;
        let changed = Arc::clone(&way.changed);
        let road = Road::new((endpoint.clone(), to), &link.secret, name, Box::new(move || changed()));
        let road = Arc::new(road);
        drop(link);
        let is_left = {
            let mut state = locked(&self.state);
            (state.road, state.endpoint) = (Some(Arc::clone(&road)), Some(endpoint.clone()));
            state.is_left
        };
        if is_left {
            road.leave().await;
            endpoint.close().await;
            return Ok(());
        }
        match road.wait_for_yes().await {
            Ok(()) => {}
            Err(RoadError::Refused) => return Ok(()),
            Err(error) => return Err(told(&error)),
        }
        way.runtime.spawn(Arc::clone(&self.company).keep(Arc::clone(&road), Arc::clone(&way.news)));
        let runtime = way.runtime.clone();
        let opened = runtime.spawn_blocking(move || files_of(road, &way)).await.map_err(|failed| failed.to_string())?;
        let (files, cache) = opened?;
        let mut state = locked(&self.state);
        if state.is_left {
            drop(state);
            drop(files);
            cache.remove();
            return Ok(());
        }
        (state.files, state.cache) = (Some(files), Some(cache));
        Ok(())
    }

    /// The project to show, once it is ready.
    pub(crate) fn shown(&self) -> Option<Shown> {
        let state = locked(&self.state);
        let standing = state.road.as_ref()?.standing();
        if standing.is_over || state.session.is_some() {
            return None;
        }
        let files = Arc::clone(state.files.as_ref()?);
        let project = files.root().join(PROJECT_FILE);
        Some(Shown { files, project, title: standing.title? })
    }

    /// `session` shows it; false where the link was left meanwhile.
    pub(crate) fn opened(&self, session: SessionId) -> bool {
        let mut state = locked(&self.state);
        if state.is_left {
            return false;
        }
        state.session = Some(session);
        true
    }

    pub(crate) fn session(&self) -> Option<SessionId> {
        locked(&self.state).session
    }

    /// Lets go of the link: its connection closes, and the session that shows it reads nothing more. The cache stays until
    /// [Self::forget].
    pub(crate) fn leave(&self, runtime: &Handle) {
        let (road, endpoint) = {
            let mut state = locked(&self.state);
            state.is_left = true;
            state.files = None;
            (state.road.take(), state.endpoint.take())
        };
        runtime.spawn(async move {
            if let Some(road) = road {
                road.leave().await;
            }
            if let Some(endpoint) = endpoint {
                endpoint.close().await;
            }
        });
    }

    /// Removes what was read of the project from this PC, once no session shows it.
    pub(crate) fn forget(&self) {
        let cache = locked(&self.state).cache.take();
        if let Some(cache) = cache {
            cache.remove();
        }
    }

    pub(crate) fn view(&self) -> JoinViewOwned {
        let state = locked(&self.state);
        let standing = state.road.as_ref().map(|road| road.standing()).unwrap_or_default();
        let shown = if let Some(reason) = &state.failed {
            JoinStateOwned::Failed {
                reason: MaxLen::new(crate::name::title(reason, TEXT_MAX)).expect("cut to TEXT_MAX"),
            }
        } else if standing.is_over && standing.title.is_some() {
            JoinStateOwned::EndedByOwner
        } else if standing.is_over {
            JoinStateOwned::Refused
        } else if state.files.is_some() {
            JoinStateOwned::Ready
        } else if standing.title.is_some() {
            JoinStateOwned::Opening
        } else if standing.waits {
            JoinStateOwned::WaitsForYes
        } else {
            JoinStateOwned::Connecting
        };
        JoinViewOwned {
            id: self.id,
            title: MaxLen::new(standing.title.unwrap_or_default()).expect("cut to TITLE_MAX as it came"),
            state: shown,
            session: state.session,
        }
    }
}

const _: () = assert!(TITLE_MAX == sw_share_guest_api::TITLE_MAX, "a title that came over the link fits the panel's");

/// What a way that does not open means to the person.
fn told(error: &RoadError) -> String {
    match error {
        RoadError::Away(source) => format!(
            "The other PC is not reached: {source}. Check that Scopewright runs there with the link still open, and that both PCs \
             are online."
        ),
        RoadError::Busy => "Too many look at the project or wait for its owner now. Try the link again later.".to_owned(),
        RoadError::BadName => "The other PC does not take your name. Choose a shorter one of plain letters.".to_owned(),
        RoadError::Refused | RoadError::Waits => error.to_string(),
    }
}

/// The files at the end of `road`, read through a new private cache; an error is for the person.
fn files_of(road: Arc<Road>, way: &Way) -> Result<(Arc<RemoteStoreFiles>, CacheFolder), String> {
    let cache = CacheFolder::new(&way.caches).map_err(|error| format!("This PC keeps no cache for the project: {error}"))?;
    let opened = || {
        let blocks = BlockCache::open(&cache.folder.join("blocks"), way.settings.cache_max).map_err(|error| error.to_string())?;
        let news = Arc::clone(&way.news);
        let options = RemoteOptions {
            scope: "shared".to_owned(),
            in_flight_max: NonZeroUsize::new(IN_FLIGHT_MAX.min(way.settings.requests_max.get())).unwrap_or(NonZeroUsize::MIN),
            request_len_max: REQUEST_LEN_MAX,
            retry_after: RETRY_AFTER,
            watch_for: crate::serve::CHANGE_WAIT_MAX,
            on_news: Some(Arc::new(move |_| news())),
        };
        let transport = RoadFiles::new(road, way.runtime.clone());
        let files = RemoteStoreFiles::open(transport, &blocks, options, &cache.folder.join("shown"), READ_WAIT);
        let files = files.map_err(|error| error.to_string())?;
        if files.folder().listing().file(PROJECT_FILE).is_none() {
            return Err("the other PC lists no project".to_owned());
        }
        Ok(files)
    };
    match opened() {
        Ok(files) => Ok((files, cache)),
        Err(why) => {
            cache.remove();
            Err(format!("The project of the other PC does not open: {why}"))
        }
    }
}

/// The private folder of one link's cache, held by a lock so that no other process sweeps it away.
struct CacheFolder {
    folder: PathBuf,
    lock: File,
}

impl CacheFolder {
    /// A new one in `caches`, named by random digits.
    fn new(caches: &Path) -> io::Result<Self> {
        make_private(caches)?;
        let mut name = [0; 16];
        getrandom::fill(&mut name).map_err(io::Error::other)?;
        let folder = caches.join(name.iter().map(|byte| format!("{byte:02x}")).collect::<String>());
        make_private(&folder)?;
        let lock = File::create(folder.join(LOCK))?;
        lock.lock()?;
        Ok(Self { folder, lock })
    }

    /// Removes the folder with all in it.
    fn remove(self) {
        drop(self.lock);
        if let Err(error) = std::fs::remove_dir_all(&self.folder) {
            // the sweep of the next start finds it
            marks::failed("remove a cache", error.kind());
        }
    }
}

/// Removes the caches in `caches` that no process uses any more, such as after a kill.
pub(crate) fn sweep(caches: &Path) {
    let Ok(entries) = std::fs::read_dir(caches) else { return };
    for folder in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        let is_ours = folder
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.len() == 32 && name.bytes().all(|digit| digit.is_ascii_hexdigit()));
        let is_folder = std::fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir());
        if !is_ours || !is_folder {
            continue;
        }
        // a folder without a lock is one a kill left half made
        let is_free = File::open(folder.join(LOCK)).map_or(true, |lock| lock.try_lock().is_ok());
        if is_free && let Err(error) = std::fs::remove_dir_all(&folder) {
            marks::failed("remove a cache", error.kind());
        }
    }
}

/// The relay where `link` is met, where the setting `uses` allows one; the error is for the person.
fn relay_of<'a>(link: &'a Link, uses: &ShareRelay) -> Result<Option<&'a str>, String> {
    if *uses != ShareRelay::Off {
        return Ok(link.relay.as_deref());
    }
    if link.addresses.is_empty() {
        let why = "The link meets at a relay, and your settings use none (share.relay). Turn a relay on, or ask for a link without one.";
        return Err(why.to_owned());
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::{CacheFolder, sweep};

    #[test]
    fn a_sweep_leaves_the_caches_in_use_and_what_is_not_a_cache() {
        let root = tempfile::tempdir().expect("a folder");
        let used = CacheFolder::new(root.path()).expect("made");
        let left = CacheFolder::new(root.path()).expect("made");
        let other = root.path().join("not a cache");
        std::fs::create_dir(&other).expect("made");
        let gone = left.folder.clone();
        drop(left);
        sweep(root.path());
        assert!(used.folder.exists() && other.exists());
        assert!(!gone.exists());
        let folder = used.folder.clone();
        used.remove();
        assert!(!folder.exists());
    }
}
