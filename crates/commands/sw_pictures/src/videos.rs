//! `picture.video`: films of what the app shows and of recorded time (PLAT-82, PLAT-83).
//!
//! The app makes them through the [Videographer] it gives the [Studio](crate::Studio); [sw_video::Clips] holds them.
//! Who may see what is decided here as for a picture, and asked again by the app for every frame. A person sees every
//! clip, an agent its own. A film ends with the connection and the project of its call; a film of recorded time is a
//! job of its project.

use crate::host::{PictureHost, PicturedSession};
use crate::pictures::{PICTURE_TASK, PictureArea, cameras, check_set, viewer, waited};
use crate::voices_wanted;
use std::path::PathBuf;
use std::sync::Arc;
use sw_actors::{Arrived, ProjectKey};
use sw_api_types::{
    ActorId, ActorInfoOwned, ActorKind, AreaId, AreaOwned, LookupError, SessionId, SessionSpan, TILE_TITLE_MAX, TileNumber, TimeRange,
    TrackId, WallTime, cut_list, cut_text,
};
use sw_areas::Seen;
use sw_jobs::{Ended, Stop};
use sw_picture_api::video::{
    CLIPS_MAX, ClipEnd, ClipFileOwned, ClipFrameOwned, ClipId, ClipInfoOwned, ClipStateOwned, ClipTime, FILMING_MAX, Filming, Rendered,
    Rendering, SHEET_CELLS_MAX, SHEET_WIDTH_MAX, SavedSounds, SceneOwned, SceneSound, SheetOwned, SheetTimesOwned, VideoError, Videos,
    WAIT_MAX,
};
use sw_picture_api::{LanePicture, PICTURE_PATH_MAX, PICTURE_SIDE_MIN, PictureError, SubjectOwned};
use sw_session_api::{ChangeKind, JobId};
use sw_session_host::calls::{connection, invalid, wrong_state};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use sw_tiling::{CameraLeave, Viewer};
use sw_video::{ClipTeller, Looks, NewClip};
use wire_weaver::call::{BoxFuture, CallError, Error};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Millis, Nanos, Percent};

mod drawn;
mod files;
mod making;

use drawn::{frames, is_too_big};
use files::{copied, pc, refused_by_disk};
pub(crate) use making::Films;
use making::{Making, is_being_made};
pub use making::{end_project, follow_connections};

/// What a video command answers.
type Reply<T> = Result<T, CallError<VideoError>>;

/// Why there is no film without an app that makes them.
const NO_APP: &str = "no app here makes films";

/// Why a film does not begin whose caller left meanwhile.
const CALLER_LEFT: &str = "who wanted the film is gone";

/// The command that draws a film, as its job names it.
const RENDER: &str = "picture.video.render";

/// The phase of a drawn film's job before its first frame: those before it are drawn first.
const WAITING: &str = "waiting";

/// The name of the work on the files of the clips.
const FILE_TASK: &str = "sw-video-file";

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
    /// Whose cameras it may show the frames of; the others are blank (CAM-3).
    pub cameras: CameraLeave,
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
    /// The caller's connection, on which that project is read (`Commands::of_project` of `sw_commands`).
    pub connection: ConnectionId,
    /// The project the call is for: the film is given up with it.
    pub project: ProjectKey,
    /// Whose cameras it may show the frames of; the others are blank (CAM-3).
    pub cameras: CameraLeave,
    /// What it shows.
    pub scene: SceneOwned,
    /// Its rate, its speed and its size.
    pub how: Rendering,
    /// The folder its file goes in.
    pub folder: PathBuf,
    /// When it was asked for: the date in its name.
    pub at: WallTime,
    /// Its job, which `render_progress` and `render_ended` of `Commands` tell of.
    pub job: JobId,
    /// Whether its job was cancelled.
    pub stop: Stop,
}

/// The `picture.video` area, as the app `H` serves it.
pub struct VideoArea<'a, H> {
    process: &'a Arc<H>,
}

impl<'a, H: PictureHost> VideoArea<'a, H> {
    pub(crate) const fn new(process: &'a Arc<H>) -> Self {
        Self { process }
    }

    fn videographer(&self) -> Reply<Arc<dyn Videographer>> {
        self.process.studio().videographer().ok_or_else(|| Error::unavailable(NO_APP).into())
    }

    fn me(&self, cx: &CallContext) -> Result<ActorInfoOwned, Error> {
        self.process.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))
    }

    /// The clips the caller may see.
    fn looks(&self, cx: &CallContext) -> Result<Looks, Error> {
        self.me(cx).map(|me| looks_of(&me))
    }

    /// The folder of the caller's films: those of agents lie apart, as nobody may want to keep them.
    #[cfg(not(target_arch = "wasm32"))]
    fn folder(&self, looks: Looks) -> Reply<PathBuf> {
        let folders = self.process.folders();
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
        let since = self.process.clock().now().raw();
        WallTime::new(Nanos::new(self.process.clock().wall_zero().0.saturating_add(since)))
    }

    /// A new clip of the caller `by` and the job that draws it, with the job's stop.
    fn begun(&self, session: &H::Session, (by, looks): (ActorId, Looks)) -> Reply<(ClipTeller, JobId, Stop)> {
        let started = session.jobs().start(RENDER, by, WAITING);
        let (job, stop) = started.map_err(|_busy| CallError::Api(VideoError::Busy))?;
        let new = NewClip { by, job: Some(job), stays: looks == Looks::Person };
        let teller = self.process.studio().clips.begin(new).map_err(|why| {
            // nobody was told of the job yet
            let mut jobs = session.jobs();
            jobs.end(job, Ended::Cancelled);
            jobs.forget(job);
            CallError::Api(why)
        })?;
        Ok((teller, job, stop))
    }

    /// The place of `area`, when the caller may see it.
    fn area(&self, area: AreaId, viewer: &Viewer) -> Reply<FilmOf> {
        match locked(self.process.areas()).seen(area, viewer) {
            Seen::Open(kept) => Ok(FilmOf::Area(Box::new(kept.area.clone()))),
            Seen::Refused => Err(CallError::Api(PictureError::NotYourArea.into())),
            Seen::Gone => Err(CallError::Api(PictureError::Gone.into())),
        }
    }

    /// What a film of `what` shows, for `viewer`.
    fn subject(&self, what: SubjectOwned, viewer: &Viewer) -> Reply<FilmOf> {
        match what {
            SubjectOwned::Area(area) => self.area(area, viewer),
            SubjectOwned::Track(track) => Ok(FilmOf::Track(track)),
            SubjectOwned::Tile(tile) => Ok(FilmOf::Tile { tile, title: None }),
            SubjectOwned::Lane(_) | SubjectOwned::Timeline(_) | SubjectOwned::Xy(_) | SubjectOwned::Robot(_) => {
                Err(invalid(0, "`render` draws a view that is not on screen"))
            }
            SubjectOwned::Unknown(_) => Err(invalid(0, "a kind of subject this version does not know")),
        }
    }

    /// Refuses a film of `of` that cannot begin now, before the person is asked about it.
    async fn check_begins(&self, of: &FilmOf, viewer: &Viewer) -> Reply<()> {
        self.videographer()?;
        let all = self.process.studio().clips.seen(Looks::Person);
        let is_filming = |info: &&ClipInfoOwned| is_being_made(info) && !matches!(info.state, ClipStateOwned::Rendering(_));
        if all.iter().filter(is_filming).count() >= FILMING_MAX {
            return Err(CallError::Api(VideoError::Busy));
        }
        let FilmOf::Tile { tile, .. } = of else { return Ok(()) };
        let tiles = PictureArea::new(self.process).tiles_seen().await?;
        let why = match tiles.iter().find(|seen| seen.tile == *tile) {
            None => PictureError::UnknownTile,
            Some(seen) if !viewer.sees(seen) => PictureError::Private,
            Some(seen) if !seen.is_shown => PictureError::Hidden,
            Some(_) => return Ok(()),
        };
        Err(CallError::Api(why.into()))
    }

    /// Who calls, and nobody who gets its connection later.
    fn caller(&self, cx: &CallContext) -> Result<Arrived, Error> {
        self.process.actors().arrived(connection(cx)).ok_or_else(|| Error::denied(CALLER_LEFT))
    }

    /// Who asks for a film: their connection, themselves, and the clips they see.
    fn asked_by(&self, cx: &CallContext) -> Reply<(Arrived, ActorId, Looks)> {
        let caller = self.caller(cx)?;
        let me = self.me(cx)?;
        Ok((caller, me.id, looks_of(&me)))
    }

    /// Films `of` for `viewer`, with the voice of a card where one is given; the number of its clip once its first frame came.
    async fn film(&self, cx: &CallContext, (of, viewer): (FilmOf, Viewer), (how, voice): (Filming, Option<String>)) -> Reply<ClipId> {
        let videographer = self.videographer()?;
        let (caller, by, looks) = self.asked_by(cx)?;
        let (project, session) = self.process.fixed_of(cx)?;
        let wanted = FilmWanted {
            session: session.id(),
            project,
            connection: cx.connection,
            of,
            viewer,
            cameras: cameras(&**self.process, cx)?,
            how,
            voice,
            folder: self.folder(looks)?,
            at: self.wall_now(),
        };
        let new = NewClip { by, job: None, stays: looks == Looks::Person };
        let teller = self.process.studio().clips.begin(new).map_err(CallError::Api)?;
        let film = Making { clip: teller.clip(), caller, project, job: None };
        self.process.studio().films.add(&self.process.studio().clips, film);
        let begun = waited(&**self.process, videographer.film(wanted, teller)).await;
        begun.unwrap_or(Err(PictureError::Late)).map_err(|why| CallError::Api(why.into()))?;
        // what ended it before its first frame told an app that had no film to end yet
        if !self.process.actors().is_here(film.caller) {
            videographer.stop(film.clip, ClipEnd::CallerGone);
        } else if !self.process.is_open(project) {
            videographer.stop(film.clip, ClipEnd::ProjectClosed);
        }
        Ok(film.clip)
    }

    /// `scene` with its span, when a film of it made `how` is neither too long nor too big.
    fn renderable(&self, session: &H::Session, scene: SceneOwned, how: &Rendering) -> Reply<SceneOwned> {
        let (scene, span) = self.spanned(session, scene, how.sound)?;
        frames(span, how).ok_or(CallError::Api(VideoError::TooLong))?;
        if is_too_big(&scene, how.scale) {
            return Err(CallError::Api(PictureError::TooBig.into()));
        }
        Ok(scene)
    }

    /// Refuses a `scene` that shows, and a `sound` that is of, what `session` does not hold.
    fn check_held(session: &H::Session, scene: &SceneOwned, sound: SceneSound) -> Reply<()> {
        let tapes = session.tapes();
        let store = tapes.captures().store();
        let shown = match scene {
            SceneOwned::Lane { picture, .. } => vec![picture.track],
            SceneOwned::Xy { pair, .. } => vec![pair.x.track, pair.y.track],
            SceneOwned::Robot { set, beside, .. } => {
                check_set(store, set).map_err(|why| CallError::Api(why.into()))?;
                beside.iter().copied().collect()
            }
            SceneOwned::Unknown(_) => Vec::new(),
        };
        let heard = if let SceneSound::Of(track) = sound { Some(track) } else { None };
        if shown.into_iter().chain(heard).any(|track| sw_jobs::runs_over(store, track).is_empty()) {
            let lookup = LookupError::UnknownTrack;
            return Err(CallError::Api(PictureError::Lookup { lookup }.into()));
        }
        Ok(())
    }

    /// `scene` with the span it is drawn over, when `session` holds what it shows.
    fn spanned(&self, session: &H::Session, scene: SceneOwned, sound: SceneSound) -> Reply<(SceneOwned, TimeRange)> {
        Self::check_held(session, &scene, sound)?;
        let tapes = session.tapes();
        match scene {
            SceneOwned::Lane { picture: LanePicture { span: Some(span), .. }, .. }
            | SceneOwned::Xy { span, .. }
            | SceneOwned::Robot { span, .. } => Ok((scene, span)),
            SceneOwned::Lane { picture, follows } => {
                // from the start of its first run to the end of its last, up to now for one that is written
                let now = self.process.clock().now();
                let runs = sw_jobs::runs_over(tapes.captures().store(), picture.track);
                let spans = runs.into_iter().filter_map(|run| {
                    let (_, run) = tapes.run(run)?;
                    Some((run.start(), run.end().unwrap_or(now)))
                });
                let whole = spans.reduce(|(s0, e0), (s1, e1)| (s0.min(s1), e0.max(e1)));
                let whole = whole.and_then(|(start, end)| TimeRange::new(start, end).ok()).filter(|span| span.start < span.end);
                let span = whole.ok_or(CallError::Api(PictureError::NotDrawn.into()))?;
                Ok((SceneOwned::Lane { picture: LanePicture { span: Some(span), ..picture }, follows }, span))
            }
            SceneOwned::Unknown(_) => Err(invalid(0, "a kind of scene this version does not know")),
        }
    }

    /// The new MP4 file the caller may write a clip to.
    #[cfg(not(target_arch = "wasm32"))]
    fn target(&self, cx: &CallContext, path: &str) -> Reply<PathBuf> {
        let folders = self.process.folders();
        let folders = folders.ok_or_else(|| Error::unavailable("no folder for films"))?;
        let named = std::path::Path::new(path).with_extension("mp4");
        let named = named.to_str().expect("a path made of text and the extension is text");
        let refused = |why| match why {
            CallError::Api(_) => CallError::Api(VideoError::PathRefused),
            CallError::Common(common) => CallError::Common(common),
            other => Error::unavailable(other.to_string()).into(),
        };
        self.process.file_to_write(&folders, cx, (named, "mp4", 1)).map_err(refused)
    }

    #[cfg(target_arch = "wasm32")]
    fn target(&self, _cx: &CallContext, _path: &str) -> Reply<PathBuf> {
        Err(Error::unavailable("the browser gives no files").into())
    }

    /// Takes the caller's own `clip` off the list and moves its file to the trash.
    #[cfg(not(target_arch = "wasm32"))]
    async fn trash(&self, cx: &CallContext, clip: ClipId) -> Reply<()> {
        let folders = self.process.folders();
        let folders = folders.ok_or_else(|| Error::unavailable("no folder for films"))?;
        let me = self.me(cx)?.id;
        let file = self.process.studio().clips.own_file(me, clip).map_err(CallError::Api)?;
        let gone = move || {
            // one the person moved or deleted is gone already
            if std::fs::symlink_metadata(&file).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
                return Ok(());
            }
            // its own words may name the file, which no log gets
            H::to_trash(folders.trash(), &file).map_err(|_unlogged| std::io::Error::other("the trash did not take it"))
        };
        blocking(&**self.process.tasks(), FILE_TASK, gone).await?.map_err(|error| refused_by_disk(&error))?;
        // a file the trash refused stays on the list, where it can be removed again
        self.process.studio().clips.take_off(me, clip);
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    async fn trash(&self, _cx: &CallContext, _clip: ClipId) -> Reply<()> {
        Err(Error::unavailable("the browser gives no files").into())
    }
}

/// The clips `me` may see.
fn looks_of(me: &ActorInfoOwned) -> Looks {
    match me.kind {
        ActorKind::Person => Looks::Person,
        _ => Looks::Own(me.id),
    }
}

/// Refuses to film as `how`, argument `arg` of the call, where nothing is filmed so.
fn check_filming(arg: u8, how: &Filming) -> Reply<()> {
    how.fault().map_or(Ok(()), |fault| Err(invalid(arg, fault)))
}

/// Refuses to draw `what`, the first argument of the call, as `how`, the second, where nothing is drawn so.
fn check_rendering(what: &SceneOwned, how: &Rendering) -> Reply<()> {
    let fault = how.fault().map(|fault| (1, fault)).or_else(|| Some((0, what.fault()?)));
    fault.map_or(Ok(()), |(arg, fault)| Err(invalid(arg, fault)))
}

impl<H: PictureHost> Videos for VideoArea<'_, H> {
    async fn start(&self, cx: &CallContext, what: SubjectOwned, how: Filming) -> Reply<ClipId> {
        check_filming(1, &how)?;
        let viewer = viewer(&**self.process, cx)?;
        let of = self.subject(what, &viewer)?;
        self.film(cx, (of, viewer), (how, None)).await
    }

    async fn start_with_voice(&self, cx: &CallContext, what: SubjectOwned, how: Filming) -> Reply<ClipId> {
        check_filming(1, &how)?;
        let viewer = viewer(&**self.process, cx)?;
        let of = self.subject(what.clone(), &viewer)?;
        self.check_begins(&of, &viewer).await?;
        let caller = self.caller(cx)?;
        let film = voices_wanted::Film {
            by: self.me(cx)?.id,
            connection: cx.connection,
            what,
            longest: how.longest,
        };
        let voice = voices_wanted::picked(self.process, film).await?;
        // the answer was for who asked
        if !self.process.actors().is_here(caller) {
            return Err(Error::denied(CALLER_LEFT).into());
        }
        self.film(cx, (of, viewer), (how, voice)).await
    }

    async fn start_window(&self, cx: &CallContext, how: Filming) -> Reply<ClipId> {
        check_filming(0, &how)?;
        self.film(cx, (FilmOf::Window, Viewer::Allowed), (how, None)).await
    }

    async fn start_private_tile(
        &self,
        cx: &CallContext,
        title: MaxLen<String, TILE_TITLE_MAX>,
        tile: TileNumber,
        how: Filming,
    ) -> Reply<ClipId> {
        check_filming(2, &how)?;
        let of = FilmOf::Tile { tile, title: Some(title.into_inner()) };
        self.film(cx, (of, Viewer::Allowed), (how, None)).await
    }

    async fn stop(&self, cx: &CallContext, clip: ClipId) -> Reply<ClipInfoOwned> {
        let clips = &self.process.studio().clips;
        let looks = self.looks(cx)?;
        let info = clips.one(looks, clip).map_err(CallError::Api)?;
        match info.state {
            ClipStateOwned::Ready(_) | ClipStateOwned::Failed { .. } => return Ok(info),
            ClipStateOwned::Rendering(_) => return Err(wrong_state("it is drawn by a job: `session.jobs.cancel` ends that")),
            _ => {}
        }
        let end = if self.me(cx)?.id == info.by {
            ClipEnd::Done
        } else {
            ClipEnd::Stopped
        };
        let settled = clips.settled(clip);
        self.videographer()?.stop(clip, end);
        let settled = waited(&**self.process, Box::pin(settled)).await;
        // a teller that went without a word wakes this too: the clip then says so
        settled.ok_or(CallError::Api(VideoError::NotReady))?.ok();
        clips.one(looks, clip).map_err(CallError::Api)
    }

    async fn render(&self, cx: &CallContext, what: SceneOwned, how: Rendering) -> Reply<Rendered> {
        check_rendering(&what, &how)?;
        let videographer = self.videographer()?;
        let (caller, by, looks) = self.asked_by(cx)?;
        let (project, session) = self.process.fixed_of(cx)?;
        let scene = self.renderable(&session, what, &how)?;
        let folder = self.folder(looks)?;
        let (teller, job, stop) = self.begun(&session, (by, looks))?;
        let film = Making { clip: teller.clip(), caller, project, job: Some(job) };
        self.process.studio().films.add(&self.process.studio().clips, film);
        let wanted = RenderWanted {
            session: session.id(),
            connection: cx.connection,
            project,
            cameras: cameras(&**self.process, cx)?,
            scene,
            how,
            folder,
            at: self.wall_now(),
            job,
            stop,
        };
        videographer.render(wanted, teller);
        session.note(ChangeKind::Jobs);
        if !self.process.is_open(project) {
            // it closed before the film was noted
            session.jobs().cancel(job);
        }
        Ok(Rendered { clip: film.clip, job })
    }

    async fn wait(&self, cx: &CallContext, clip: ClipId, longest: Millis<u32>) -> Reply<ClipInfoOwned> {
        let clips = &self.process.studio().clips;
        let looks = self.looks(cx)?;
        clips.one(looks, clip).map_err(CallError::Api)?;
        let settled = clips.settled(clip);
        let longest = SessionSpan::new(i64::from(longest.min(WAIT_MAX).get()) * 1_000_000);
        let expired = self.process.clock().sleep_until(self.process.clock().now() + longest);
        // a teller that went without a word wakes this too: the clip then says so
        futures_lite::future::or(
            async {
                settled.await.ok();
            },
            expired,
        )
        .await;
        clips.one(looks, clip).map_err(CallError::Api)
    }

    async fn clips(&self, cx: &CallContext) -> Reply<MaxLen<Vec<ClipInfoOwned>, CLIPS_MAX>> {
        Ok(cut_list(self.process.studio().clips.seen(self.looks(cx)?)))
    }

    async fn frame(&self, cx: &CallContext, clip: ClipId, at: ClipTime, scale: Percent<u8>) -> Reply<ClipFrameOwned> {
        if !(1..=100).contains(&scale.get()) {
            return Err(invalid(2, "a scale is 1 to 100 percent"));
        }
        let read = self.process.studio().clips.readable(self.looks(cx)?, clip).map_err(CallError::Api)?;
        let reader = self.process.studio().clip_reader();
        blocking(&**self.process.tasks(), PICTURE_TASK, move || reader.frame(&read, at, scale))
            .await?
            .map_err(CallError::Api)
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
        let read = self.process.studio().clips.readable(self.looks(cx)?, clip).map_err(CallError::Api)?;
        let reader = self.process.studio().clip_reader();
        blocking(&**self.process.tasks(), PICTURE_TASK, move || reader.sheet(&read, &times, width))
            .await?
            .map_err(CallError::Api)
    }

    async fn file(&self, cx: &CallContext, clip: ClipId) -> Reply<ClipFileOwned> {
        let path = self.process.studio().clips.file(self.looks(cx)?, clip).map_err(CallError::Api)?;
        let text = path.to_str().and_then(|text| MaxLen::new(text.to_owned()).ok());
        let text = text.ok_or_else(|| Error::unavailable("the path of the film is too long or no text"))?;
        let size = move || std::fs::metadata(&path).map(|about| Bytes::new(about.len()));
        let bytes = blocking(&**self.process.tasks(), FILE_TASK, size).await?.map_err(|error| refused_by_disk(&error))?;
        let pc = pc().unwrap_or_else(|| "localhost".to_owned());
        Ok(ClipFileOwned { path: text, pc: cut_text(&pc), bytes })
    }

    async fn save(&self, cx: &CallContext, clip: ClipId, path: MaxLen<String, PICTURE_PATH_MAX>, sounds: SavedSounds) -> Reply<Bytes<u64>> {
        if let SavedSounds::Unknown(_) = sounds {
            return Err(invalid(2, "sounds this version does not know"));
        }
        let read = self.process.studio().clips.readable(self.looks(cx)?, clip).map_err(CallError::Api)?;
        let to = self.target(cx, &path)?;
        let bytes = blocking(&**self.process.tasks(), FILE_TASK, move || copied(&read.file, &to, sounds))
            .await?
            .map_err(|error| refused_by_disk(&error))?;
        self.process.studio().clips.keep(clip);
        Ok(bytes)
    }

    async fn remove(&self, cx: &CallContext, clip: ClipId) -> Reply<()> {
        self.trash(cx, clip).await
    }
}
