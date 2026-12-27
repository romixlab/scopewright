//! `picture.video`: films of what the app shows and of recorded time (PLAT-82, PLAT-83).
//!
//! The app makes them through the [Videographer] it gives [Commands]; [sw_video::Clips] holds them. Who may see what is
//! decided here as for a picture, and asked again by the app for every frame. A person sees every clip, an agent its own.

use crate::Commands;
use crate::pictures::{PICTURE_TASK, viewer, waited};
use crate::process::Process;
use std::path::PathBuf;
use std::sync::Arc;
use sw_actors::ProjectKey;
use sw_api_types::{ActorKind, AreaId, AreaOwned, SessionId, TILE_TITLE_MAX, TileNumber, TrackId, WallTime, cut_list};
use sw_areas::Seen;
use sw_jobs::Stop;
use sw_picture_api::video::{
    CLIPS_MAX, ClipEnd, ClipFileOwned, ClipFrameOwned, ClipId, ClipInfoOwned, ClipStateOwned, ClipTime, Filming, Rendered, Rendering,
    SHEET_CELLS_MAX, SHEET_WIDTH_MAX, SavedSounds, Scene, SheetOwned, SheetTimesOwned, VideoError, Videos,
};
use sw_picture_api::{PICTURE_PATH_MAX, PICTURE_SIDE_MIN, PictureError, Subject};
use sw_session_host::calls::{connection, invalid, wrong_state};
use sw_session_host::lock::locked;
use sw_session_host::refused_unbuilt;
use sw_tiling::Viewer;
use sw_video::{ClipTeller, Looks, NewClip};
use wire_weaver::call::{BoxFuture, CallError, Error};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Millis, Nanos, Percent};

/// What a video command answers.
type Reply<T> = Result<T, CallError<VideoError>>;

/// Why there is no film without an app that makes them.
const NO_APP: &str = "no app here makes films";

/// The app that films its windows and draws films of recorded time.
pub trait Videographer: Send + Sync {
    /// Films what is `wanted` from its next frame on and tells `teller` of it; the answer comes with that frame, or says why
    /// there is none. Who drops the answer before gives the film up. It moves, raises and focuses nothing.
    fn film(&self, wanted: FilmWanted, teller: ClipTeller) -> BoxFuture<'static, Result<(), PictureError>>;

    /// Ends the film `clip` for the reason `end`; its teller says when the file is whole.
    fn stop(&self, clip: ClipId, end: ClipEnd);

    /// Draws what is `wanted` off screen, once those before it are drawn, and tells `teller` of it.
    fn render(&self, wanted: RenderWanted, teller: ClipTeller);
}

/// A film asked of the app.
#[derive(Debug, Clone, PartialEq)]
pub struct FilmWanted {
    /// The project of the caller.
    pub session: SessionId,
    /// The project the call is for: the film ends with it.
    pub project: ProjectKey,
    /// The caller's connection: the film ends with it.
    pub connection: ConnectionId,
    /// What it shows.
    pub of: FilmOf,
    /// Who looks, asked for every frame.
    pub viewer: Viewer,
    /// Its rate, its size and when it ends by itself.
    pub how: Filming,
    /// The device key of the microphone the person picked; `None` without a voice.
    pub voice: Option<String>,
    /// The folder its file goes in.
    pub folder: PathBuf,
    /// When it was asked for: the date in its name.
    pub at: WallTime,
}

/// What a film asked of the app shows.
#[derive(Debug, Clone, PartialEq)]
pub enum FilmOf {
    /// A lane on screen.
    Track(TrackId),
    /// A tile; with `title`, only while it is headed so.
    Tile {
        /// Its number.
        tile: TileNumber,
        /// The title the person allowed.
        title: Option<String>,
    },
    /// The place of an area.
    Area(Box<AreaOwned>),
    /// The window that shows the project.
    Window,
}

/// A film of recorded time asked of the app.
#[derive(Clone)]
pub struct RenderWanted {
    /// The project it is of.
    pub session: SessionId,
    /// The caller's connection, on which that project is read ([Commands::of_project]).
    pub connection: ConnectionId,
    /// The project the call is for: the film is given up with it.
    pub project: ProjectKey,
    /// What it shows.
    pub scene: Scene,
    /// Its rate, its speed and its size.
    pub how: Rendering,
    /// The folder its file goes in.
    pub folder: PathBuf,
    /// When it was asked for: the date in its name.
    pub at: WallTime,
    /// Whether its job was cancelled.
    pub stop: Stop,
}

impl Commands {
    /// Lets the `picture.video` commands film the app through `videographer` (PLAT-82).
    pub fn use_videographer(&self, videographer: Arc<dyn Videographer>) {
        *locked(&self.process.videographer) = Some(videographer);
    }

    /// Reads the frames of the clips through `reader`; without a call, out of their files.
    pub fn use_clip_reader(&self, reader: Arc<dyn sw_video::ClipReader>) {
        *locked(&self.process.clip_reader) = reader;
    }

    /// The clips of the app, for the window that shows how they stand.
    pub fn clips(&self) -> sw_video::Clips {
        self.process.clips.clone()
    }
}

/// The `picture.video` area, as [Commands] serves it.
pub struct VideoArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> VideoArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    fn videographer(&self) -> Reply<Arc<dyn Videographer>> {
        locked(&self.process.videographer).clone().ok_or_else(|| Error::unavailable(NO_APP).into())
    }

    /// The clips the caller may see.
    fn looks(&self, cx: &CallContext) -> Result<Looks, Error> {
        let me = self.process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        Ok(match me.kind {
            ActorKind::Person => Looks::Person,
            _ => Looks::Own(me.id),
        })
    }

    /// The folder of the caller's films: those of agents lie apart, as nobody may want to keep them.
    #[cfg(not(target_arch = "wasm32"))]
    fn folder(&self, looks: Looks) -> Reply<PathBuf> {
        let folders = locked(&self.process.folders).clone();
        let folders = folders.ok_or_else(|| Error::unavailable("no folder for films"))?;
        Ok(match looks {
            Looks::Person => folders.videos(),
            Looks::Own(_) => folders.agent_videos(),
        })
    }

    #[cfg(target_arch = "wasm32")]
    fn folder(&self, _looks: Looks) -> Reply<PathBuf> {
        Err(Error::unavailable("the browser gives no files").into())
    }

    /// Now, by the clock on the wall.
    fn wall_now(&self) -> WallTime {
        let since = self.process.clock.now().raw();
        WallTime::new(Nanos::new(self.process.clock.wall_zero().0.saturating_add(since)))
    }

    /// The place of `area`, when the caller may see it.
    fn area(&self, area: AreaId, viewer: &Viewer) -> Reply<FilmOf> {
        match locked(&self.process.areas).seen(area, viewer) {
            Seen::Open(kept) => Ok(FilmOf::Area(Box::new(kept.area.clone()))),
            Seen::Refused => Err(CallError::Api(PictureError::NotYourArea.into())),
            Seen::Gone => Err(CallError::Api(PictureError::Gone.into())),
        }
    }

    /// Films `of` for `viewer`; the number of its clip once its first frame came.
    async fn film(&self, cx: &CallContext, (of, viewer): (FilmOf, Viewer), how: Filming) -> Reply<ClipId> {
        let videographer = self.videographer()?;
        let looks = self.looks(cx)?;
        let (project, session) = self.process.fixed(cx)?;
        let by = self.process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?.id;
        let wanted = FilmWanted {
            session: session.id,
            project,
            connection: cx.connection,
            of,
            viewer,
            how,
            voice: None,
            folder: self.folder(looks)?,
            at: self.wall_now(),
        };
        let teller = self.process.clips.begin(NewClip { by, job: None }).map_err(CallError::Api)?;
        let clip = teller.clip();
        let begun = waited(self.process, videographer.film(wanted, teller)).await;
        begun.unwrap_or(Err(PictureError::Late)).map_err(|why| CallError::Api(why.into()))?;
        Ok(clip)
    }
}

impl Videos for VideoArea<'_> {
    async fn start(&self, cx: &CallContext, what: Subject, how: Filming) -> Reply<ClipId> {
        if let Some(fault) = how.fault() {
            return Err(invalid(1, fault));
        }
        let viewer = viewer(self.process, cx)?;
        let of = match what {
            Subject::Area(area) => self.area(area, &viewer)?,
            Subject::Track(track) => FilmOf::Track(track),
            Subject::Tile(tile) => FilmOf::Tile { tile, title: None },
            Subject::Lane(_) | Subject::Xy(_) => return Err(invalid(0, "`render` draws a view that is not on screen")),
            Subject::Unknown(_) => return Err(invalid(0, "a kind of subject this version does not know")),
        };
        self.film(cx, (of, viewer), how).await
    }

    async fn start_with_voice(&self, _cx: &CallContext, _what: Subject, _how: Filming) -> Reply<ClipId> {
        refused_unbuilt!("picture.video.start_with_voice", Some("`picture.video.start` films without a voice."))
    }

    async fn start_window(&self, _cx: &CallContext, _how: Filming) -> Reply<ClipId> {
        refused_unbuilt!("picture.video.start_window", Some("`picture.window` takes a picture of the window."))
    }

    async fn start_private_tile(
        &self,
        _cx: &CallContext,
        _title: MaxLen<String, TILE_TITLE_MAX>,
        _tile: TileNumber,
        _how: Filming,
    ) -> Reply<ClipId> {
        refused_unbuilt!("picture.video.start_private_tile", Some("`picture.private_tile` takes a picture of the tile."))
    }

    async fn stop(&self, cx: &CallContext, clip: ClipId) -> Reply<ClipInfoOwned> {
        let clips = &self.process.clips;
        let looks = self.looks(cx)?;
        let info = clips.one(looks, clip).map_err(CallError::Api)?;
        match info.state {
            ClipStateOwned::Ready(_) | ClipStateOwned::Failed { .. } => return Ok(info),
            ClipStateOwned::Rendering(_) => return Err(wrong_state("it is drawn by a job: `session.jobs.cancel` ends that")),
            _ => {}
        }
        let me = self.process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        let end = if me.id == info.by { ClipEnd::Done } else { ClipEnd::Stopped };
        let settled = clips.settled(clip);
        self.videographer()?.stop(clip, end);
        let settled = waited(self.process, Box::pin(settled)).await;
        // a teller that went without a word wakes this too: the clip then says so
        settled.ok_or(CallError::Api(VideoError::NotReady))?.ok();
        clips.one(looks, clip).map_err(CallError::Api)
    }

    async fn render(&self, _cx: &CallContext, _what: Scene, _how: Rendering) -> Reply<Rendered> {
        refused_unbuilt!(
            "picture.video.render",
            Some("`picture.take` draws one moment of a lane or of two series against each other.")
        )
    }

    async fn wait(&self, _cx: &CallContext, _clip: ClipId, _longest: Millis<u32>) -> Reply<ClipInfoOwned> {
        refused_unbuilt!("picture.video.wait", Some("`picture.video.clips` tells how each clip stands."))
    }

    async fn clips(&self, cx: &CallContext) -> Reply<MaxLen<Vec<ClipInfoOwned>, CLIPS_MAX>> {
        Ok(cut_list(self.process.clips.seen(self.looks(cx)?)))
    }

    async fn frame(&self, _cx: &CallContext, _clip: ClipId, _at: ClipTime, _scale: Percent<u8>) -> Reply<ClipFrameOwned> {
        refused_unbuilt!("picture.video.frame", Some("`picture.video.sheet` shows one frame or many."))
    }

    async fn sheet(&self, cx: &CallContext, clip: ClipId, times: SheetTimesOwned, width: u16) -> Reply<SheetOwned> {
        let is_none = match &times {
            SheetTimesOwned::Even(count) => !(1..=SHEET_CELLS_MAX).contains(&usize::from(count.get())),
            SheetTimesOwned::At(times) => times.is_empty(),
            SheetTimesOwned::Unknown(_) => true,
        };
        if is_none {
            return Err(invalid(1, "a sheet shows 1 to 24 frames"));
        }
        if !(PICTURE_SIDE_MIN..=SHEET_WIDTH_MAX).contains(&width) {
            return Err(invalid(2, "a sheet is 100 to 4096 pixels wide"));
        }
        let read = self.process.clips.readable(self.looks(cx)?, clip).map_err(CallError::Api)?;
        let reader = locked(&self.process.clip_reader).clone();
        let sheet = move || reader.sheet(&read, &times, width);
        sw_session_host::host::blocking(&*self.process.tasks, PICTURE_TASK, sheet)
            .await?
            .map_err(CallError::Api)
    }

    async fn file(&self, _cx: &CallContext, _clip: ClipId) -> Reply<ClipFileOwned> {
        refused_unbuilt!("picture.video.file", None)
    }

    async fn save(
        &self,
        _cx: &CallContext,
        _clip: ClipId,
        _path: MaxLen<String, PICTURE_PATH_MAX>,
        _sounds: SavedSounds,
    ) -> Reply<Bytes<u64>> {
        refused_unbuilt!("picture.video.save", None)
    }

    async fn remove(&self, _cx: &CallContext, _clip: ClipId) -> Reply<()> {
        refused_unbuilt!("picture.video.remove", None)
    }
}
