//! `picture`: what the app shows, as pictures told in text (AI-33).
//!
//! The app takes them through the [Photographer] it gives [Commands]; without one, as in a headless session, there is
//! no picture. Who sees what is decided here, by [Viewer::sees], and asked again by the app for the very tile a picture
//! is of: an agent sees the tiles of its own project and its own terminal. `window` and `private_tile` show the rest,
//! once the gate let them pass. No picture goes into a log, and none to disk but the file a call of `save` names.

use crate::Commands;
use crate::areas::Seen;
use crate::process::Process;
use std::sync::Arc;
use sw_agent::TileId;
use sw_api_types::{ActorKind, AreaId, AreaOwned, SessionId, SessionSpan, TrackId};
use sw_picture_api::{
    PICTURE_PATH_MAX, PictureError, PictureOwned, PictureSize, Subject, TILE_TITLE_MAX, TILES_MAX, TileInfoOwned, TileNumber,
};
use sw_session_host::calls::{connection, cut, invalid};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Percent;

/// What a picture command answers.
type Reply<T> = Result<T, CallError<PictureError>>;

/// Longest a command waits for the app's picture: the app itself gives up on a window that draws nothing before.
pub const PICTURE_WAIT_MAX: SessionSpan = SessionSpan::new(10_000_000_000);

/// The name of the work that cuts a picture out of the frame and packs it, run through
/// [Tasks::blocking](sw_session_host::Tasks::blocking).
pub const PICTURE_TASK: &str = "sw-picture";

/// Why a session without an app has no picture.
const NO_APP: &str = "this session shows no window";

/// Cuts a picture out of the frame taken and packs it as PNG: work for a thread that serves no calls.
pub type Develop = Box<dyn FnOnce() -> Result<PictureOwned, PictureError> + Send>;

/// The app that shows the windows a picture is taken of.
pub trait Photographer: Send + Sync {
    /// The open tiles of every window; `None` once the app is gone.
    fn tiles(&self) -> BoxFuture<'static, Option<Vec<TileSeen>>>;

    /// The next frame that shows what is `wanted`. It moves, raises and focuses nothing.
    fn photograph(&self, wanted: Wanted) -> BoxFuture<'static, Result<Develop, PictureError>>;
}

/// An open tile, as the app has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileSeen {
    /// Its number.
    pub tile: TileNumber,
    /// The project it is of; `None` for one of no project.
    pub project: Option<SessionId>,
    /// What it is headed.
    pub title: String,
    /// The program it shows, for a tile with a terminal.
    pub terminal: Option<Terminal>,
    /// Whether it is on screen.
    pub is_shown: bool,
}

impl TileSeen {
    /// Its title, cut to what `tiles` answers.
    pub fn short_title(&self) -> &str {
        cut(&self.title, TILE_TITLE_MAX)
    }
}

/// The terminal of a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminal {
    /// Of the program in this tile.
    Of(TileId),
    /// Of no program that ran yet.
    Unused,
}

/// Who looks at a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Viewer {
    /// A person, or a caller the person allowed this picture.
    Allowed,
    /// An agent or a tool.
    Agent {
        /// The project it works on.
        session: SessionId,
        /// The tile it runs in; `None` for one outside the app.
        own: Option<TileId>,
    },
}

impl Viewer {
    /// The tile an agent runs in; `None` for a person and for an agent outside the app.
    pub fn own(&self) -> Option<TileId> {
        match self {
            Self::Allowed => None,
            Self::Agent { own, .. } => *own,
        }
    }

    /// Whether it sees `tile` without asking the person.
    pub fn sees(&self, tile: &TileSeen) -> bool {
        let Self::Agent { session, own } = self else { return true };
        let is_open = match tile.terminal {
            None => true,
            Some(Terminal::Of(of)) => *own == Some(of),
            Some(Terminal::Unused) => false,
        };
        is_open && tile.project == Some(*session)
    }
}

/// A picture asked of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// The project of the caller.
    pub session: SessionId,
    /// What it shows.
    pub view: Framed,
    /// Who looks: the app answers [PictureError::Private] for a tile it does not see.
    pub viewer: Viewer,
    /// Its size against the frame, at most 100 %.
    pub scale: Percent<u8>,
}

/// What a picture asked of the app shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Framed {
    /// A lane of the project's timeline.
    Track(TrackId),
    /// A tile; with `title`, only while it is headed so.
    Tile {
        /// Its number.
        tile: TileNumber,
        /// The title the person allowed.
        title: Option<String>,
    },
    /// The window that shows the project.
    Window,
}

impl Commands {
    /// Lets the `picture` commands show the app through `photographer` (AI-33).
    pub fn use_photographer(&self, photographer: Arc<dyn Photographer>) {
        *locked(&self.process.photographer) = Some(photographer);
    }
}

/// The `picture` area, as [Commands] serves it.
pub struct PictureArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> PictureArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    fn photographer(&self) -> Reply<Arc<dyn Photographer>> {
        locked(&self.process.photographer).clone().ok_or_else(|| Error::unavailable(NO_APP).into())
    }

    /// The caller, as one who asked nobody.
    pub(crate) fn viewer(&self, cx: &CallContext) -> Result<Viewer, Error> {
        let me = self.process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        Ok(match me.kind {
            ActorKind::Person => Viewer::Allowed,
            _ => Viewer::Agent {
                session: self.process.session(cx).id,
                own: self.process.tile_of(connection(cx)),
            },
        })
    }

    /// The picture of `view` for `viewer`, argument `at` of the call being its scale.
    async fn photograph(&self, cx: &CallContext, (view, viewer): (Framed, Viewer), scale: Percent<u8>) -> Reply<PictureOwned> {
        let photographer = self.photographer()?;
        let session = self.process.session(cx).id;
        let taken = photographer.photograph(Wanted { session, view, viewer, scale });
        let develop = self.waited(taken).await.unwrap_or(Err(PictureError::Late)).map_err(CallError::Api)?;
        sw_session_host::host::blocking(&*self.process.tasks, PICTURE_TASK, develop)
            .await?
            .map_err(CallError::Api)
    }

    /// What `given` answers, `None` past [PICTURE_WAIT_MAX].
    async fn waited<T>(&self, given: BoxFuture<'static, T>) -> Option<T> {
        let expired = self.process.clock.sleep_until(self.process.clock.now() + PICTURE_WAIT_MAX);
        futures_lite::future::or(async { Some(given.await) }, async {
            expired.await;
            None
        })
        .await
    }

    /// The picture of `what` for the caller, without asking anyone.
    async fn taken(&self, cx: &CallContext, what: Subject, scale: Percent<u8>) -> Reply<PictureOwned> {
        let view = match what {
            Subject::Area(area) => return self.area(cx, area),
            Subject::Track(track) => Framed::Track(track),
            Subject::Tile(tile) => Framed::Tile { tile, title: None },
            Subject::Unknown(_) => return Err(invalid(0, "a kind of subject this version does not know")),
        };
        check_scale(1, scale)?;
        self.photograph(cx, (view, self.viewer(cx)?), scale).await
    }

    /// The kept picture of `area`, when the caller may see it.
    fn area(&self, cx: &CallContext, area: AreaId) -> Reply<PictureOwned> {
        let viewer = self.viewer(cx)?;
        let seen = locked(&self.process.areas).seen(area, &viewer);
        match seen {
            Seen::Open(kept) => Ok((*kept.picture).clone()),
            Seen::Refused => Err(CallError::Api(PictureError::NotYourArea)),
            Seen::Gone => Err(CallError::Api(PictureError::Gone)),
        }
    }

    /// What lay under `area`, when it was given to the caller.
    pub(crate) fn about(&self, cx: &CallContext, area: AreaId) -> Result<Option<AreaOwned>, Error> {
        let viewer = self.viewer(cx)?;
        Ok(match locked(&self.process.areas).seen(area, &viewer) {
            Seen::Open(kept) => Some(kept.area.clone()),
            Seen::Refused | Seen::Gone => None,
        })
    }

    /// The open tiles, as the app has them.
    pub(crate) async fn tiles_seen(&self) -> Result<Vec<TileSeen>, Error> {
        let photographer = locked(&self.process.photographer).clone().ok_or_else(|| Error::unavailable(NO_APP))?;
        let seen = self.waited(photographer.tiles()).await.flatten();
        seen.ok_or_else(|| Error::unavailable(PictureError::Late.to_string()))
    }

    /// The file the caller may write a picture to.
    #[cfg(not(target_arch = "wasm32"))]
    fn file(&self, cx: &CallContext, path: &str) -> Reply<std::path::PathBuf> {
        let Some(folders) = locked(&self.process.folders).clone() else {
            return Err(Error::unavailable("no folder for pictures").into());
        };
        let named = std::path::Path::new(path).with_extension("png");
        let named = named.to_str().expect("a path made of text and the extension is text");
        let refused = |why| match why {
            CallError::Api(_) => CallError::Api(PictureError::PathRefused),
            CallError::Common(common) => CallError::Common(common),
            other => Error::unavailable(other.to_string()).into(),
        };
        let named = crate::project::Named { path: named, extension: "png", arg: 2 };
        crate::project::file_named(&folders, &self.process.actors, (cx, sw_actors::Access::Write), named).map_err(refused)
    }
}

/// Refuses a `scale` that is none, argument `arg` of the call.
fn check_scale(arg: u8, scale: Percent<u8>) -> Reply<()> {
    match scale.get() {
        1..=100 => Ok(()),
        _ => Err(invalid(arg, "a scale is 1 to 100 percent")),
    }
}

/// Writes `picture` to the new file `file`, in a new folder where there is none; a file that is there stays as it is.
#[cfg(not(target_arch = "wasm32"))]
fn write(file: &std::path::Path, picture: &PictureOwned) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut new = std::fs::OpenOptions::new().write(true).create_new(true).open(file)?;
    new.write_all(&picture.png)?;
    new.sync_all()
}

impl sw_picture_api::Pictures for PictureArea<'_> {
    async fn tiles(&self, cx: &CallContext) -> Reply<MaxLen<Vec<TileInfoOwned>, TILES_MAX>> {
        let photographer = self.photographer()?;
        let viewer = self.viewer(cx)?;
        let seen = self.waited(photographer.tiles()).await.flatten();
        let mut seen = seen.ok_or(CallError::Api(PictureError::Late))?;
        if let Some(own) = crate::reaching::only(self.process, cx) {
            seen.retain(|tile| tile.project == Some(own));
        }
        let told = |tile: TileSeen| TileInfoOwned {
            tile: tile.tile,
            project: tile.project,
            title: MaxLen::new(tile.short_title().to_owned()).expect("cut to TILE_TITLE_MAX"),
            is_private: !viewer.sees(&tile),
            is_shown: tile.is_shown,
        };
        let tiles: Vec<_> = seen.into_iter().take(TILES_MAX).map(told).collect();
        Ok(MaxLen::new(tiles).expect("cut to TILES_MAX"))
    }

    async fn take(&self, cx: &CallContext, what: Subject, scale: Percent<u8>) -> Reply<PictureOwned> {
        self.taken(cx, what, scale).await
    }

    async fn window(&self, cx: &CallContext, scale: Percent<u8>) -> Reply<PictureOwned> {
        check_scale(0, scale)?;
        self.photograph(cx, (Framed::Window, Viewer::Allowed), scale).await
    }

    async fn private_tile(
        &self,
        cx: &CallContext,
        title: MaxLen<String, TILE_TITLE_MAX>,
        tile: TileNumber,
        scale: Percent<u8>,
    ) -> Reply<PictureOwned> {
        check_scale(2, scale)?;
        let view = Framed::Tile { tile, title: Some(title.into_inner()) };
        self.photograph(cx, (view, Viewer::Allowed), scale).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn save(
        &self,
        cx: &CallContext,
        what: Subject,
        scale: Percent<u8>,
        path: MaxLen<String, PICTURE_PATH_MAX>,
    ) -> Reply<PictureSize> {
        let file = self.file(cx, &path)?;
        let picture = self.taken(cx, what, scale).await?;
        let size = picture.size;
        let written = sw_session_host::host::blocking(&*self.process.tasks, PICTURE_TASK, move || write(&file, &picture)).await?;
        written.map_err(|error| {
            let why = error.to_string();
            logweaver_marks::warn!(name: "picture.unwritten", "a picture was not written: {why}", why: str = cut(&why, 96));
            CallError::Api(PictureError::NotWritten)
        })?;
        Ok(size)
    }

    #[cfg(target_arch = "wasm32")]
    async fn save(
        &self,
        _cx: &CallContext,
        _what: Subject,
        _scale: Percent<u8>,
        _path: MaxLen<String, PICTURE_PATH_MAX>,
    ) -> Reply<PictureSize> {
        Err(Error::unavailable("the browser gives no files").into())
    }
}
