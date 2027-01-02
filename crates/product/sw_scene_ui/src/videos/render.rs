//! A film of recorded time (PLAT-83), drawn frame by frame off screen on a thread of its own: no window waits for it, and
//! no view of the person moves.
//!
//! One film is drawn at a time, up to `RENDERS_WAITING_MAX` wait. The thread runs only while there is a film.
#![cfg(not(target_arch = "wasm32"))]

mod reel;
mod room;

use crate::offstage::{Offstage, theme_of};
use egui::{Theme, Vec2, ViewportId};
use egui_wgpu::RenderState;
use eventfull_export_picture::{FrameRing, Offscreen, Painted, PictureSize};
use eventfull_export_video::{FilmSettings, Sound, Sounds as FilmSounds};
use reel::{Canvas, Reel};
use room::RoomLeft;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{Builder, park_timeout};
use std::time::{Duration, Instant};
use sw_api::sw_api_types::{SessionId, TrackId};
use sw_api::sw_picture_api::video::{
    ClipEnd, ClipSound, ClipSpan, RENDERS_WAITING_MAX, Rendering, SceneOwned, SceneSound, ShownStretch, Speed,
};
use sw_api::sw_session_api::JobId;
use sw_commands::{Commands, Ended, RenderWanted};
use sw_export_ui::DrawsPicture as _;
use sw_session_host::lock::locked;
use sw_video::{
    Began, ClipTeller, Disk as _, Film, FilmError, Heard, LaneSounds, Progress, Room, RoomSaid, Sounds, SystemDisk, discard, free_name,
    heard,
};
use ve_theme::Tokens;
use ww_si::units::Frame;
use ww_si::{Count, Nanos, Permille};

/// Between two words of how far a film is: four a second.
const TELL_EVERY: Duration = Duration::from_millis(250);
/// The passes of a frame that follow each other at once; what is not ready by then waits for another thread.
const PASSES_AT_ONCE: u32 = 8;
/// Between two passes after those: a frame of a window.
const PASS_PAUSE: Duration = Duration::from_millis(16);
/// Between two looks at whether the person answered, or whether the app drew its first frame.
const ANSWER_PAUSE: Duration = Duration::from_millis(50);
/// How long one look waits for the GPU.
const GPU_PATIENCE: Duration = Duration::from_millis(20);
/// The longest the GPU may take for a frame.
const GPU_WAIT_MAX: Duration = Duration::from_secs(30);
/// How much sound is read at once.
const SOUND_STEP: ClipSpan = ClipSpan::new(1_000_000_000);

/// How long the end of the app waits for the files of its films.
pub(super) const SETTLE_MAX: Duration = Duration::from_secs(3);

/// Why a film is not made.
enum Halt {
    /// Somebody gave it up.
    Cancelled(&'static str),
    /// It cannot be drawn or written.
    Failed(String),
}

impl From<String> for Halt {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

impl From<&str> for Halt {
    fn from(why: &str) -> Self {
        Self::Failed(why.to_owned())
    }
}

/// `error` in words.
fn failed(error: impl core::fmt::Display) -> Halt {
    Halt::Failed(error.to_string())
}

/// The films drawn from recorded time: one at a time, in the order asked.
pub(super) struct Renders(Arc<Shared>);

/// What the window's side and the drawing thread share.
struct Shared {
    /// The main window, whose fonts, colours and settings a film takes.
    ctx: egui::Context,
    state: Option<RenderState>,
    commands: Commands,
    queue: Mutex<Queue>,
    /// Wakes the end of the app once the thread is done.
    done: Condvar,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<Asked>,
    /// Whether a thread draws.
    is_drawing: bool,
    /// Whether the app ends.
    is_closed: bool,
}

/// A film that was asked for.
struct Asked {
    wanted: RenderWanted,
    told: Told,
}

impl Renders {
    /// Films with the look of the main window `ctx`, on the GPU `state`, of the projects of `commands`.
    pub(super) fn new(ctx: &egui::Context, state: Option<RenderState>, commands: &Commands) -> Self {
        Self(Arc::new(Shared {
            ctx: ctx.clone(),
            state,
            commands: commands.clone(),
            queue: Mutex::default(),
            done: Condvar::new(),
        }))
    }

    /// Draws what is `wanted` once those before it are done, and tells `teller` and its job of it. Any thread; it never
    /// waits.
    pub(super) fn add(&self, wanted: RenderWanted, teller: ClipTeller) {
        let told = Told {
            teller: Some(teller),
            ctx: self.0.ctx.clone(),
            commands: self.0.commands.clone(),
            session: wanted.session,
            job: wanted.job,
        };
        let asked = Asked { wanted, told };
        let mut queue = locked(&self.0.queue);
        if !queue.is_drawing {
            queue.is_drawing = true;
            drop(queue);
            Shared::start(&self.0, asked);
        } else if queue.waiting.len() < RENDERS_WAITING_MAX {
            queue.waiting.push_back(asked);
        } else {
            drop(queue);
            asked.told.end(Err("As many films wait as may: ask again once one is drawn".into()));
        }
    }
}

impl Drop for Renders {
    /// The app ends: the film that is drawn is given up, and its file goes with it.
    fn drop(&mut self) {
        let waiting = {
            let mut queue = locked(&self.0.queue);
            queue.is_closed = true;
            core::mem::take(&mut queue.waiting)
        };
        drop(waiting);
        let queue = locked(&self.0.queue);
        // one that takes longer leaves its part, which the next start finds
        let _settled = self.0.done.wait_timeout_while(queue, SETTLE_MAX, |queue| queue.is_drawing);
    }
}

impl Shared {
    /// Draws `first` and then what waits, on a thread that ends with the last of them.
    fn start(shared: &Arc<Self>, first: Asked) {
        let turn = Turn(Arc::clone(shared));
        let draw = move || {
            let mut next = Some(first);
            while let Some(Asked { wanted, told }) = next {
                let ended = drawn(&turn.0, &wanted, &told);
                told.end(ended);
                next = turn.0.next();
            }
        };
        if Builder::new().name("films".to_owned()).spawn(draw).is_err() {
            // the film told of its end as it was dropped with the closure; those behind it get no thread either
            let waiting = {
                let mut queue = locked(&shared.queue);
                queue.is_drawing = false;
                core::mem::take(&mut queue.waiting)
            };
            drop(waiting);
        }
    }

    /// The film to draw next; without one, the thread is done.
    fn next(&self) -> Option<Asked> {
        let mut queue = locked(&self.queue);
        let next = queue.waiting.pop_front();
        queue.is_drawing = next.is_some();
        if next.is_none() {
            self.done.notify_all();
        }
        next
    }

    /// Ends the films that were cancelled while they waited.
    fn end_cancelled(&self) {
        let cancelled = {
            let mut queue = locked(&self.queue);
            let all = core::mem::take(&mut queue.waiting).into_iter();
            let (cancelled, kept): (VecDeque<_>, VecDeque<_>) = all.partition(|asked| asked.wanted.stop.asked());
            queue.waiting = kept;
            cancelled
        };
        for asked in cancelled {
            asked.told.end(Err(Halt::Cancelled("It was cancelled")));
        }
    }

    /// Whether the film that is `wanted` may go on; the ones that wait are looked at too.
    ///
    /// # Errors
    ///
    /// [Halt::Cancelled] once its job was cancelled, its project closed or the app ends.
    fn goes_on(&self, wanted: &RenderWanted) -> Result<(), Halt> {
        self.end_cancelled();
        if self.commands.of_project(wanted.connection, wanted.project).is_none() {
            return Err(Halt::Cancelled("Its project closed"));
        }
        if wanted.stop.asked() {
            return Err(Halt::Cancelled("It was cancelled"));
        }
        if locked(&self.queue).is_closed {
            return Err(Halt::Cancelled("The app closed"));
        }
        Ok(())
    }
}

/// The turn of the drawing thread. A film that brings it down does not keep those behind it from being drawn.
struct Turn(Arc<Shared>);

impl Drop for Turn {
    fn drop(&mut self) {
        if std::thread::panicking()
            && let Some(next) = self.0.next()
        {
            Shared::start(&self.0, next);
        }
    }
}

/// Tells the clip and the job of a film how it stands. Both end with it, whatever happens.
struct Told {
    /// None once the film ended.
    teller: Option<ClipTeller>,
    ctx: egui::Context,
    commands: Commands,
    session: SessionId,
    job: JobId,
}

impl Told {
    /// Tells the clip by `tell`.
    fn clip(&self, tell: impl FnOnce(&ClipTeller)) {
        if let Some(teller) = &self.teller {
            tell(teller);
        }
    }

    /// The job is `done` and in this `phase`.
    fn job(&self, done: Permille<u16>, phase: &str) {
        self.commands.render_progress(self.session, self.job, done, phase);
        self.ctx.request_repaint_of(ViewportId::ROOT);
    }

    /// The film ended so.
    fn end(mut self, ended: Result<(), Halt>) {
        let Some(teller) = self.teller.take() else { return };
        let job = match &ended {
            Ok(()) => Ended::Done,
            Err(Halt::Cancelled(_)) => Ended::Cancelled,
            Err(Halt::Failed(why)) => Ended::Failed(why),
        };
        // the job first: who waits for the clip finds both ended
        self.commands.render_ended(self.session, self.job, job);
        match &ended {
            Ok(()) => teller.ready(ClipEnd::Done),
            Err(Halt::Cancelled(why)) => teller.failed(why),
            Err(Halt::Failed(why)) => {
                logweaver_marks::warn!(name: "video.undrawn", "a film of recorded time was not drawn");
                teller.failed(why);
            }
        }
        self.ctx.request_repaint_of(ViewportId::ROOT);
    }
}

impl Drop for Told {
    fn drop(&mut self) {
        // the clip says so itself as its teller goes
        if self.teller.take().is_some() {
            self.commands.render_ended(self.session, self.job, Ended::Failed("the app stopped making it"));
        }
    }
}

/// Draws the film that is `wanted`, from its first frame to its whole file.
fn drawn(shared: &Shared, wanted: &RenderWanted, told: &Told) -> Result<(), Halt> {
    await_fonts(shared, wanted)?;
    let state = shared.state.as_ref().ok_or("The graphics of this PC draw nothing off screen")?;
    let commands = shared.commands.of_project(wanted.connection, wanted.project);
    let commands = commands.ok_or(Halt::Cancelled("Its project closed"))?;
    told.job(Permille::new(0), "reading the data");
    let mut portrait = portrait(shared, &commands, wanted)?;
    let reel = reel(&portrait, &wanted.how)?;
    let canvas = Canvas::new(points(&wanted.scene)?, wanted.how.scale);
    let of = portrait.picture();
    portrait.begin(of)?;
    let track = lane_heard(&portrait, wanted.how.sound).map(|lane| Track { lane, lanes: commands.lane_sounds(), until: ClipSpan::new(0) });
    let offscreen = offscreen((&shared.ctx, state), &canvas, theme(&wanted.scene))?;
    let file = FilmFile::begin(free_name(&wanted.folder, portrait.title(), wanted.at), &canvas, wanted, track.is_some())?;
    told.clip(|teller| {
        teller.began(Began {
            title: portrait.title().to_owned(),
            file: file.path.clone(),
            size: canvas.pixels,
            sounds: track.iter().map(|_| ClipSound::Data).collect(),
        });
        teller.shows(ShownStretch {
            from: ClipSpan::new(0),
            playhead: Some(reel.start()),
            speed: wanted.how.speed,
        });
    });
    let now = Instant::now();
    let studio = Studio {
        shared,
        wanted,
        told,
        reel,
        portrait,
        offscreen,
        ring: FrameRing::new(),
        file,
        track,
        room: RoomLeft::new(commands.settings_of(wanted.session).data.keep_free),
        written: Count::new(0),
        rgba: Vec::new(),
        began: now,
        gpu_at: now,
        told_at: None,
    };
    studio.draw()
}

/// The frames of a film of `portrait` made `how`.
fn reel(portrait: &Offstage, how: &Rendering) -> Result<Reel, Halt> {
    let span = portrait.film_span().ok_or("The film has no span")?;
    Ok(Reel::new(span, how)?)
}

/// Waits until the main window drew once: the fonts of the film are there then.
fn await_fonts(shared: &Shared, wanted: &RenderWanted) -> Result<(), Halt> {
    shared.goes_on(wanted)?;
    while shared.ctx.cumulative_pass_nr_for(ViewportId::ROOT) == 0 {
        shared.goes_on(wanted)?;
        park_timeout(ANSWER_PAUSE);
    }
    Ok(())
}

/// The view that is `wanted`, its data read.
fn portrait(shared: &Shared, commands: &Commands, wanted: &RenderWanted) -> Result<Offstage, Halt> {
    let mut portrait = Offstage::of_scene(&shared.ctx, commands, &wanted.scene)?;
    if !wanted.cameras.sees(Some(wanted.session)) {
        portrait = portrait.without_cameras()?;
    }
    while !portrait.read_on()? {
        shared.goes_on(wanted)?;
        if portrait.waits() {
            park_timeout(PASS_PAUSE);
        }
    }
    Ok(portrait)
}

/// The size of `scene` in points.
fn points(scene: &SceneOwned) -> Result<[u16; 2], Halt> {
    match scene {
        SceneOwned::Lane { picture, .. } => Ok([picture.width, picture.height]),
        SceneOwned::Xy { width, height, .. } | SceneOwned::Robot { width, height, .. } => Ok([*width, *height]),
        SceneOwned::Unknown(_) => Err("A kind of scene this version does not know".into()),
    }
}

/// The lane heard in a film of `portrait`, where that is a sound.
fn lane_heard(portrait: &Offstage, sound: SceneSound) -> Option<TrackId> {
    match sound {
        SceneSound::Own => portrait.sound(None),
        SceneSound::Of(track) => portrait.sound(Some(track)),
        SceneSound::Silent | SceneSound::Unknown(_) => None,
    }
}

/// The colours a film of `scene` was asked in; `None` takes those of the window.
fn theme(scene: &SceneOwned) -> Option<Theme> {
    match scene {
        SceneOwned::Lane { picture, .. } => theme_of(picture.theme),
        SceneOwned::Xy { .. } | SceneOwned::Robot { .. } | SceneOwned::Unknown(_) => None,
    }
}

/// A place to draw `canvas` in `theme` with the look of the window `ctx`, whose GPU `state` is.
fn offscreen((ctx, state): (&egui::Context, &RenderState), canvas: &Canvas, theme: Option<Theme>) -> Result<Offscreen, Halt> {
    let [width, height] = canvas.points;
    let size = PictureSize::new(Vec2::new(width, height), canvas.scale).map_err(failed)?;
    let offscreen = Offscreen::new(ctx, state, size, theme, String::new()).map_err(failed)?;
    for theme in [Theme::Dark, Theme::Light] {
        Tokens::of(ctx, theme).apply(offscreen.context(), theme);
    }
    Ok(offscreen)
}

/// The file of a film. Dropped before its end, nothing of it stays.
struct FilmFile {
    /// None once it ended.
    film: Option<Film>,
    path: PathBuf,
    /// Whether the disk or the encoder refused something: the film then leaves the part it wrote.
    has_failed: bool,
}

impl FilmFile {
    fn begin(path: PathBuf, canvas: &Canvas, wanted: &RenderWanted, is_heard: bool) -> Result<Self, Halt> {
        let settings = FilmSettings {
            size: canvas.pixels.map(u32::from),
            rate_max: wanted.how.rate.get().into(),
            sounds: if is_heard { FilmSounds::One(Sound::Data) } else { FilmSounds::None },
        };
        let film = Film::begin(path.clone(), settings).map_err(failed)?;
        Ok(Self { film: Some(film), path, has_failed: false })
    }

    /// Writes to the film by `write`.
    fn write<T>(&mut self, write: impl FnOnce(&mut Film) -> Result<T, FilmError>) -> Result<T, Halt> {
        let film = self.film.as_mut().ok_or("The film has ended")?;
        let done = write(film);
        self.has_failed |= done.is_err();
        done.map_err(failed)
    }

    /// Ends the film at `end`; how long and how large it is.
    fn end(&mut self, end: ClipSpan) -> Result<Progress, Halt> {
        let film = self.film.take().ok_or("The film has ended")?;
        let ended = film.end(Duration::from_nanos(end.get()));
        self.has_failed |= ended.is_err();
        let filmed = ended.map_err(failed)?;
        Ok(Progress {
            length: ClipSpan::new(u64::try_from(filmed.length.as_nanos()).unwrap_or(u64::MAX)),
            bytes: ww_si::Bytes::new(filmed.bytes),
            frames: Count::new(filmed.frames),
            missed: Count::new(0),
        })
    }
}

impl Drop for FilmFile {
    fn drop(&mut self) {
        drop(self.film.take());
        if self.has_failed {
            discard(&self.path);
        }
    }
}

/// The sound of a film.
struct Track {
    lane: TrackId,
    lanes: Box<dyn LaneSounds>,
    /// Up to where the film has it.
    until: ClipSpan,
}

/// All it takes to draw one film.
struct Studio<'a> {
    shared: &'a Shared,
    wanted: &'a RenderWanted,
    told: &'a Told,
    reel: Reel,
    portrait: Offstage,
    offscreen: Offscreen,
    ring: FrameRing,
    file: FilmFile,
    track: Option<Track>,
    room: RoomLeft,
    /// The frames in the file.
    written: Count<Frame, u32>,
    /// The frame read last.
    rgba: Vec<u8>,
    began: Instant,
    /// When the GPU last took or gave a frame.
    gpu_at: Instant,
    told_at: Option<Instant>,
}

impl Studio<'_> {
    /// Draws every frame and ends the file.
    fn draw(mut self) -> Result<(), Halt> {
        let frames = self.reel.frames();
        for frame in (0..frames.get()).map(Count::new) {
            self.shared.goes_on(self.wanted)?;
            self.report()?;
            let painted = self.lay_out(frame)?;
            self.send(painted)?;
            while self.read_one()? {}
        }
        self.drain()?;
        let progress = self.file.end(self.reel.at(frames))?;
        self.told.clip(|teller| teller.grew(progress));
        Ok(())
    }

    /// Writes the frames the GPU still has.
    fn drain(&mut self) -> Result<(), Halt> {
        while !self.ring.is_empty() {
            self.await_one()?;
        }
        self.shared.goes_on(self.wanted)
    }

    /// Gives the GPU the next frame, once it has room for one.
    fn send(&mut self, painted: Painted) -> Result<(), Halt> {
        while !self.ring.has_room() {
            self.await_one()?;
        }
        if self.offscreen.render_into(&mut self.ring, painted.shapes, painted.ground).is_err() {
            return Err("The GPU took no frame".into());
        }
        self.gpu_at = Instant::now();
        Ok(())
    }

    /// Lays `frame` out, over as many passes as its data takes.
    fn lay_out(&mut self, frame: Count<Frame, u32>) -> Result<Painted, Halt> {
        let at = self.reel.playhead(frame).ok_or("The film goes past the end of the session's time")?;
        self.portrait.go_to(at)?;
        if frame.get() > 0 {
            self.offscreen.next_frame();
        }
        for pass in 0u32.. {
            let (now, portrait) = (self.began.elapsed(), &mut self.portrait);
            let painted = self.offscreen.layout(now, &mut |ui, state| portrait.draw(ui, state)).map_err(failed)?;
            if let Some(why) = self.portrait.failed() {
                return Err(why.into());
            }
            if let Some(painted) = painted {
                return Ok(painted);
            }
            self.shared.goes_on(self.wanted)?;
            if pass >= PASSES_AT_ONCE {
                park_timeout(PASS_PAUSE);
            }
        }
        Err("The view did not get ready".into())
    }

    /// Writes the oldest frame the GPU has ready, or waits a moment for it.
    fn await_one(&mut self) -> Result<(), Halt> {
        if self.read_one()? {
            return Ok(());
        }
        self.shared.goes_on(self.wanted)?;
        if self.gpu_at.elapsed() > GPU_WAIT_MAX {
            return Err("The GPU did not give a frame back".into());
        }
        self.ring.wait(GPU_PATIENCE).map_err(failed)
    }

    /// Writes the oldest frame, where the GPU has it ready; whether it had. It never waits.
    fn read_one(&mut self) -> Result<bool, Halt> {
        let rgba = &mut self.rgba;
        if self.ring.take(|pixels| pixels.copy_to(rgba)).map_err(failed)?.is_none() {
            return Ok(false);
        }
        self.gpu_at = Instant::now();
        let at = self.reel.at(self.written);
        self.hear(at)?;
        let rgba = &self.rgba;
        self.file.write(|film| film.frame(Duration::from_nanos(at.get()), rgba))?;
        self.written = Count::new(self.written.get().saturating_add(1));
        Ok(true)
    }

    /// Writes the sound of the second that begins at `at`, before its first frame.
    fn hear(&mut self, at: ClipSpan) -> Result<(), Halt> {
        let Some(track) = &mut self.track else { return Ok(()) };
        let end = self.reel.at(self.reel.frames());
        let note = Heard {
            from: ClipSpan::new(0),
            playhead: self.reel.start(),
            speed: Speed::RECORDED,
            sounds: Sounds::Lane(track.lane),
        };
        // the end of the film fades the sound out
        let nothing = [Heard { sounds: Sounds::Nothing, ..note.clone() }];
        let ends = Heard { from: end, sounds: Sounds::Nothing, ..note.clone() };
        let notes = [note, ends];
        while track.until <= at && track.until < end {
            let next = Nanos::new(track.until.get().saturating_add(SOUND_STEP.get())).min(end);
            let span = [track.until, next];
            // a piece of the lane that cannot be read is silence, and the film goes on
            let pcm = heard(&notes, span, &mut *track.lanes).or_else(|_silent| heard(&nothing, span, &mut *track.lanes));
            let pcm = pcm.map_err(failed)?;
            self.file.write(|film| film.sound(Sound::Data, &pcm))?;
            track.until = next;
        }
        Ok(())
    }

    /// Tells how far the film is, at most four times a second, and looks at the disk as often.
    fn report(&mut self) -> Result<(), Halt> {
        if self.told_at.is_some_and(|told_at| told_at.elapsed() < TELL_EVERY) {
            return Ok(());
        }
        self.told_at = Some(Instant::now());
        let (written, frames) = (self.written, self.reel.frames());
        let bytes = self.file.write(|film| Ok(film.bytes()))?;
        self.told.clip(|teller| {
            teller.grew(Progress {
                length: self.reel.at(written),
                bytes,
                frames: written,
                missed: Count::new(0),
            });
        });
        self.told.job(
            self.reel.done(written),
            &format!("frame {written} of {frames}", written = written.get(), frames = frames.get()),
        );
        let folder: &Path = &self.wanted.folder;
        match self.room.look(SystemDisk.free(folder), room::coming(bytes, written, frames)) {
            Room::Enough => Ok(()),
            Room::Ask => self.ask_room(),
            Room::Full => Err("The disk has no room for the film".into()),
        }
    }

    /// Asks the person whether the film may take the room, and waits for the answer.
    fn ask_room(&self) -> Result<(), Halt> {
        self.told.clip(ClipTeller::ask_room);
        self.told.job(self.reel.done(self.written), "the disk runs short: waiting for an answer");
        loop {
            self.shared.goes_on(self.wanted)?;
            match self.told.teller.as_ref().map(ClipTeller::room_said) {
                Some(RoomSaid::GoOn) => return Ok(()),
                Some(RoomSaid::Nothing) => park_timeout(ANSWER_PAUSE),
                Some(RoomSaid::Stop) | None => return Err(Halt::Cancelled("Given up, as the disk runs short")),
            }
        }
    }
}
