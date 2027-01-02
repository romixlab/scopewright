//! `picture`: what the app shows, as pictures told in text (AI-33).
//!
//! The app takes them through the [Photographer] it gives the [Studio](crate::Studio); without one, as in a headless
//! session, there is no picture. Who sees what is decided here, by [Viewer::sees], and asked again by the app for the
//! very tile a picture is of: an agent sees the tiles of its own project and its own terminal. `window` and
//! `private_tile` show the rest, once the gate let them pass. No picture goes into a log, and none to disk but the file
//! a call of `save` or `save_window` names.

use crate::host::{PictureHost, PicturedSession};
use crate::videos::VideoArea;
use std::sync::Arc;
use sw_actors::ProjectKey;
use sw_api_types::{ActorKind, AreaId, AreaOwned, LookupError, SessionId, SessionSpan, TILE_TITLE_MAX, TileNumber, TrackId};
use sw_areas::Seen;
use sw_capture::eventfull_store::Store;
use sw_picture_api::{
    LanePicture, PICTURE_PATH_MAX, PictureError, PictureOwned, PictureSize, RobotPictureOwned, SubjectOwned, TILES_MAX, TileInfoOwned,
    TimelinePictureOwned, XyPicture,
};
use sw_session_host::calls::{connection, invalid};
use sw_session_host::lock::locked;
use sw_tiling::{CameraLeave, TileSeen, Viewer};
use wire_weaver::call::{BoxFuture, CallError, Error};
use wire_weaver::{CallContext, ConnectionId};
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

/// A picture as an SVG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Svg {
    /// Its size in points, with the length of its text.
    pub size: PictureSize,
    /// The file, at most [SVG_BYTES_MAX](sw_picture_api::SVG_BYTES_MAX) bytes.
    pub text: Vec<u8>,
}

/// Writes the shapes that were taken as an SVG: work for a thread that serves no calls.
pub type DevelopSvg = Box<dyn FnOnce() -> Result<Svg, PictureError> + Send>;

/// The app that shows the windows a picture is taken of.
pub trait Photographer: Send + Sync {
    /// The open tiles of every window; `None` once the app is gone.
    fn tiles(&self) -> BoxFuture<'static, Option<Vec<TileSeen>>>;

    /// The next frame that shows what is `wanted`. It moves, raises and focuses nothing.
    fn photograph(&self, wanted: Wanted) -> BoxFuture<'static, Result<Develop, PictureError>>;

    /// The shapes of what is `wanted`, under the rules of [Self::photograph].
    fn draw(&self, wanted: Wanted) -> BoxFuture<'static, Result<DevelopSvg, PictureError>>;
}

/// A picture asked of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// The project of the caller.
    pub session: SessionId,
    /// The caller's connection, on which that project is read (`Commands::of_project` of `sw_commands`).
    pub connection: ConnectionId,
    /// The project the call is for.
    pub project: ProjectKey,
    /// What it shows.
    pub view: Framed,
    /// Who looks: the app answers [PictureError::Private] for a tile it does not see.
    pub viewer: Viewer,
    /// Whose cameras it may show the frames of; the others are blank (CAM-3).
    pub cameras: CameraLeave,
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
    /// A lane of the project, drawn for the picture alone.
    Lane(LanePicture),
    /// Two series of the project against each other, drawn for the picture alone.
    Xy(XyPicture),
    /// A robot of the project at a time, drawn for the picture alone (FILE-36).
    Robot(RobotPictureOwned),
    /// Lanes of the project on one time axis, drawn for the picture alone.
    Timeline(TimelinePictureOwned),
}

/// The caller of `cx`, as one who asked nobody.
///
/// # Errors
///
/// When nobody calls on its connection.
pub fn viewer<H: PictureHost>(process: &H, cx: &CallContext) -> Result<Viewer, Error> {
    let me = process.actors().me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    Ok(match me.kind {
        ActorKind::Person => Viewer::Allowed,
        _ => Viewer::Agent { own: process.tile_of(connection(cx)) },
    })
}

/// Whose cameras the caller of `cx` sees the frames of: a person all, an agent those of the project of its call once the person
/// let it.
///
/// # Errors
///
/// When nobody calls on its connection, or its project closed.
pub fn cameras<H: PictureHost>(process: &H, cx: &CallContext) -> Result<CameraLeave, Error> {
    let me = process.actors().me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    if me.kind == ActorKind::Person {
        return Ok(CameraLeave::All);
    }
    let (project, _) = process.fixed_of(cx)?;
    Ok(if process.sees_frames(connection(cx), project) {
        CameraLeave::Of(project.session)
    } else {
        CameraLeave::None
    })
}

/// Refuses a robot whose pose set the project in `store` does not have: an agent draws those of its own project alone.
pub(crate) fn check_set(store: &Store, set: &str) -> Result<(), PictureError> {
    // the call tells of no set why it is none: `poses.get` does
    sw_poses::kept::check(store, set).map_err(|_told_by_poses| PictureError::NotDrawn)
}

/// What `given` answers, `None` past [PICTURE_WAIT_MAX].
pub(crate) async fn waited<H: PictureHost, T>(process: &H, given: BoxFuture<'static, T>) -> Option<T> {
    let expired = process.clock().sleep_until(process.clock().now() + PICTURE_WAIT_MAX);
    futures_lite::future::or(async { Some(given.await) }, async {
        expired.await;
        None
    })
    .await
}

/// The `picture` area, as the app `H` serves it.
pub struct PictureArea<'a, H> {
    process: &'a Arc<H>,
}

impl<'a, H: PictureHost> PictureArea<'a, H> {
    /// The area over the sessions of `process`.
    pub const fn new(process: &'a Arc<H>) -> Self {
        Self { process }
    }

    fn photographer(&self) -> Reply<Arc<dyn Photographer>> {
        self.process.studio().photographer().ok_or_else(|| Error::unavailable(NO_APP).into())
    }

    /// The caller, as one who asked nobody.
    ///
    /// # Errors
    ///
    /// When nobody calls on its connection.
    pub fn viewer(&self, cx: &CallContext) -> Result<Viewer, Error> {
        viewer(&**self.process, cx)
    }

    /// The picture of `view` for `viewer`, argument `at` of the call being its scale.
    async fn photograph(&self, cx: &CallContext, (view, viewer): (Framed, Viewer), scale: Percent<u8>) -> Reply<PictureOwned> {
        let photographer = self.photographer()?;
        let taken = photographer.photograph(self.wanted(cx, (view, viewer), scale)?);
        self.developed(taken).await
    }

    /// What the app is asked for the caller of `cx`.
    fn wanted(&self, cx: &CallContext, (view, viewer): (Framed, Viewer), scale: Percent<u8>) -> Reply<Wanted> {
        let (project, session) = self.process.fixed_of(cx)?;
        Ok(Wanted {
            session: session.id(),
            connection: cx.connection,
            project,
            view,
            viewer,
            cameras: cameras(&**self.process, cx)?,
            scale,
        })
    }

    /// What the work `taken` gives of the app makes, on a thread that serves no calls.
    async fn developed<T, W>(&self, taken: BoxFuture<'static, Result<W, PictureError>>) -> Reply<T>
    where
        T: Send + 'static,
        W: FnOnce() -> Result<T, PictureError> + Send + 'static,
    {
        let develop = self.waited(taken).await.unwrap_or(Err(PictureError::Late)).map_err(CallError::Api)?;
        sw_session_host::host::blocking(&**self.process.tasks(), PICTURE_TASK, develop)
            .await?
            .map_err(CallError::Api)
    }

    /// What `given` answers, `None` past [PICTURE_WAIT_MAX].
    async fn waited<T>(&self, given: BoxFuture<'static, T>) -> Option<T> {
        waited(&**self.process, given).await
    }

    /// The picture of `what` for the caller, without asking anyone.
    async fn taken(&self, cx: &CallContext, what: SubjectOwned, scale: Percent<u8>) -> Reply<PictureOwned> {
        if let SubjectOwned::Area(area) = what {
            return self.area(cx, area);
        }
        let view = self.view(cx, what, scale)?;
        self.photograph(cx, view, scale).await
    }

    /// What the app is to show of `what`, which is no area, to the caller as one who asked nobody.
    fn view(&self, cx: &CallContext, what: SubjectOwned, scale: Percent<u8>) -> Reply<(Framed, Viewer)> {
        self.check_subject(cx, &what)?;
        let view = framed(what).ok_or_else(|| invalid(0, "a kind of subject this version does not know"))?;
        check_scale(1, scale)?;
        Ok((view, self.viewer(cx)?))
    }

    /// Refuses a subject drawn for the picture alone that is asked for wrongly or that the caller's project does not hold.
    fn check_subject(&self, cx: &CallContext, what: &SubjectOwned) -> Reply<()> {
        match what {
            SubjectOwned::Lane(lane) => self.check_drawn(cx, lane.fault(), &[lane.track]),
            SubjectOwned::Timeline(timeline) => self.check_drawn(cx, timeline.fault(), &timeline.tracks),
            SubjectOwned::Xy(xy) => self.check_drawn(cx, xy.fault(), &[xy.pair.x.track, xy.pair.y.track]),
            SubjectOwned::Robot(robot) => {
                self.check_drawn(cx, robot.fault(), &[])?;
                let session = self.process.session_of(cx)?;
                check_set(session.tapes().captures().store(), &robot.set).map_err(CallError::Api)
            }
            // the app looks for these on the screen, and answers when they are not there
            SubjectOwned::Area(_) | SubjectOwned::Track(_) | SubjectOwned::Tile(_) | SubjectOwned::Unknown(_) => Ok(()),
        }
    }

    /// Refuses what has a `fault`, and `tracks` with one the caller's project does not hold: an agent draws its own alone.
    fn check_drawn(&self, cx: &CallContext, fault: Option<&'static str>, tracks: &[TrackId]) -> Reply<()> {
        if let Some(fault) = fault {
            return Err(invalid(0, fault));
        }
        let session = self.process.session_of(cx)?;
        let known = |track: &TrackId| !sw_jobs::runs_over(session.tapes().captures().store(), *track).is_empty();
        let lookup = LookupError::UnknownTrack;
        tracks.iter().all(known).then_some(()).ok_or(CallError::Api(PictureError::Lookup { lookup }))
    }

    /// The kept picture of `area`, when the caller may see it.
    fn area(&self, cx: &CallContext, area: AreaId) -> Reply<PictureOwned> {
        let (viewer, cameras) = (self.viewer(cx)?, cameras(&**self.process, cx)?);
        let seen = locked(self.process.areas()).seen(area, &viewer);
        match seen {
            Seen::Open(kept) => Ok(kept.picture_for(cameras).clone()),
            Seen::Refused => Err(CallError::Api(PictureError::NotYourArea)),
            Seen::Gone => Err(CallError::Api(PictureError::Gone)),
        }
    }

    /// What lay under `area`, when it was given to the caller.
    ///
    /// # Errors
    ///
    /// When nobody calls on its connection.
    pub fn about(&self, cx: &CallContext, area: AreaId) -> Result<Option<AreaOwned>, Error> {
        let viewer = self.viewer(cx)?;
        Ok(match locked(self.process.areas()).seen(area, &viewer) {
            Seen::Open(kept) => Some(kept.area.clone()),
            Seen::Refused | Seen::Gone => None,
        })
    }

    /// The open tiles, as the app has them.
    ///
    /// # Errors
    ///
    /// Without an app that shows a window, and when it does not answer in time.
    pub async fn tiles_seen(&self) -> Result<Vec<TileSeen>, Error> {
        let photographer = self.process.studio().photographer().ok_or_else(|| Error::unavailable(NO_APP))?;
        let seen = self.waited(photographer.tiles()).await.flatten();
        seen.ok_or_else(|| Error::unavailable(PictureError::Late.to_string()))
    }

    /// The file the caller may write a picture to, an SVG with `is_svg`; `path` is argument `arg` of the call.
    #[cfg(not(target_arch = "wasm32"))]
    fn file(&self, cx: &CallContext, (path, arg): (&str, u8), is_svg: bool) -> Reply<std::path::PathBuf> {
        let Some(folders) = self.process.folders() else {
            return Err(Error::unavailable("no folder for pictures").into());
        };
        let extension = if is_svg { "svg" } else { "png" };
        let named = std::path::Path::new(path).with_extension(extension);
        let named = named.to_str().expect("a path made of text and the extension is text");
        let refused = |why| match why {
            CallError::Api(_) => CallError::Api(PictureError::PathRefused),
            CallError::Common(common) => CallError::Common(common),
            other => Error::unavailable(other.to_string()).into(),
        };
        self.process.file_to_write(&folders, cx, (named, extension, arg)).map_err(refused)
    }

    /// Writes the shapes of `view` to the SVG `file`.
    #[cfg(not(target_arch = "wasm32"))]
    async fn save_svg(&self, cx: &CallContext, view: (Framed, Viewer), scale: Percent<u8>, file: std::path::PathBuf) -> Reply<PictureSize> {
        let photographer = self.photographer()?;
        let taken = photographer.draw(self.wanted(cx, view, scale)?);
        let Svg { size, text } = self.developed(taken).await?;
        self.write(file, text).await?;
        Ok(size)
    }

    /// Writes `bytes` to `file`, which is not there yet.
    #[cfg(not(target_arch = "wasm32"))]
    async fn write(&self, file: std::path::PathBuf, bytes: Vec<u8>) -> Reply<()> {
        let written =
            sw_session_host::host::blocking(&**self.process.tasks(), PICTURE_TASK, move || sw_session_host::new_file::write(&file, &bytes))
                .await?;
        written.map_err(|error| {
            let why = error.to_string();
            logweaver_marks::warn!(name: "picture.unwritten", "a picture was not written: {why}", why: str = sw_session_host::calls::cut(&why, 96));
            CallError::Api(PictureError::NotWritten)
        })
    }
}

/// Whether the file at `path` is to be an SVG.
#[cfg(not(target_arch = "wasm32"))]
fn is_svg(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
}

/// What the app is asked to draw for `what`; `None` for an area, whose picture is kept, and for a kind of a later version.
fn framed(what: SubjectOwned) -> Option<Framed> {
    match what {
        SubjectOwned::Track(track) => Some(Framed::Track(track)),
        SubjectOwned::Tile(tile) => Some(Framed::Tile { tile, title: None }),
        SubjectOwned::Lane(lane) => Some(Framed::Lane(lane)),
        SubjectOwned::Xy(xy) => Some(Framed::Xy(xy)),
        SubjectOwned::Robot(robot) => Some(Framed::Robot(robot)),
        SubjectOwned::Timeline(timeline) => Some(Framed::Timeline(timeline)),
        SubjectOwned::Area(_) | SubjectOwned::Unknown(_) => None,
    }
}

/// Refuses a `scale` that is none, argument `arg` of the call.
fn check_scale(arg: u8, scale: Percent<u8>) -> Reply<()> {
    match scale.get() {
        1..=100 => Ok(()),
        _ => Err(invalid(arg, "a scale is 1 to 100 percent")),
    }
}

impl<H: PictureHost> sw_picture_api::Pictures for PictureArea<'_, H> {
    type Video<'a>
        = VideoArea<'a, H>
    where
        Self: 'a;

    fn video(&self) -> VideoArea<'_, H> {
        VideoArea::new(self.process)
    }

    async fn tiles(&self, cx: &CallContext) -> Reply<MaxLen<Vec<TileInfoOwned>, TILES_MAX>> {
        let photographer = self.photographer()?;
        let viewer = self.viewer(cx)?;
        let seen = self.waited(photographer.tiles()).await.flatten();
        let seen = seen.ok_or(CallError::Api(PictureError::Late))?;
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

    async fn take(&self, cx: &CallContext, what: SubjectOwned, scale: Percent<u8>) -> Reply<PictureOwned> {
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
        what: SubjectOwned,
        scale: Percent<u8>,
        path: MaxLen<String, PICTURE_PATH_MAX>,
    ) -> Reply<PictureSize> {
        let is_svg = is_svg(&path);
        let file = self.file(cx, (&path, 2), is_svg)?;
        if is_svg {
            if matches!(what, SubjectOwned::Area(_)) {
                return Err(invalid(2, "an area is kept as pixels: give it a path that ends in .png"));
            }
            let view = self.view(cx, what, scale)?;
            return self.save_svg(cx, view, scale, file).await;
        }
        let picture = self.taken(cx, what, scale).await?;
        self.write(file, picture.png.into_inner()).await?;
        Ok(picture.size)
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn save_window(&self, cx: &CallContext, scale: Percent<u8>, path: MaxLen<String, PICTURE_PATH_MAX>) -> Reply<PictureSize> {
        check_scale(0, scale)?;
        let is_svg = is_svg(&path);
        let file = self.file(cx, (&path, 1), is_svg)?;
        let view = (Framed::Window, Viewer::Allowed);
        if is_svg {
            return self.save_svg(cx, view, scale, file).await;
        }
        let picture = self.photograph(cx, view, scale).await?;
        self.write(file, picture.png.into_inner()).await?;
        Ok(picture.size)
    }

    #[cfg(target_arch = "wasm32")]
    async fn save_window(&self, _cx: &CallContext, _scale: Percent<u8>, _path: MaxLen<String, PICTURE_PATH_MAX>) -> Reply<PictureSize> {
        Err(Error::unavailable("the browser gives no files").into())
    }

    #[cfg(target_arch = "wasm32")]
    async fn save(
        &self,
        _cx: &CallContext,
        _what: SubjectOwned,
        _scale: Percent<u8>,
        _path: MaxLen<String, PICTURE_PATH_MAX>,
    ) -> Reply<PictureSize> {
        Err(Error::unavailable("the browser gives no files").into())
    }
}
