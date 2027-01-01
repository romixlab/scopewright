//! One film: what its window and its thread share.

use egui::{Color32, Rect};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::Duration;
use sw_across::{Across, WindowId, time};
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_picture_api::PictureError;
use sw_api::sw_picture_api::video::{ClipEnd, ClipId, ClipSpan};
use sw_commands::{Commands, FilmWanted};
use sw_session_host::lock::locked;
use sw_timeline_ui::{keep_looking, looked, playing_now};
use ve_picture::{Reel, ReelFrame};
use ww_si::units::Frame;
use ww_si::{Count, Millis, Nanos};

use super::notes::{Judged, Notes, Part, Pass, Playing};
use super::subject::{Subject, look, look_id};
use crate::scene::{self, Shown};
use crate::videos::{FilmShown, VoiceNow};

/// How long a tile may be in no window before it counts as closed: one that moves to another window is in none for a moment.
const GONE_MAX: Millis<u32> = Millis::new(1_000);

/// How long a window may draw nothing before its subject is looked for in the others: at rest it draws once a second.
const UNDRAWN_MAX: Millis<u32> = Millis::new(2_500);

/// How soon a window that is to be filmed is drawn again while its subject is not found: a lane is told a frame later.
const FIND_AGAIN: Duration = Duration::from_millis(50);

/// Most changes of the mute kept until the film's thread takes them.
const MUTES_MAX: usize = 64;

/// A second passed without a word from the window: the thread looks at the sound and the disk.
const WORD_MAX: Duration = Duration::from_secs(1);

/// The films that run, each until its file is whole.
#[derive(Default)]
pub(super) struct Running(pub(super) Mutex<Vec<Arc<Take>>>);

/// Where the windows find them.
#[derive(Default)]
pub(super) struct Followed(pub(super) Weak<Running>);

/// A film.
pub(super) struct Take {
    pub(super) clip: ClipId,
    pub(super) wanted: FilmWanted,
    pub(super) commands: Commands,
    /// What is around a subject that does not fill the film.
    pub(super) ground: Color32,
    subject: Subject,
    /// The main window.
    main: egui::Context,
    /// How many passes were noted, for the reel, which must not wait for `state`.
    noted: Arc<AtomicU64>,
    /// Never held while egui or a reel is called.
    state: Mutex<State>,
    /// Wakes the thread.
    news: Condvar,
}

struct State {
    /// The window the subject is in.
    window: WindowId,
    /// The one the notes are of, and how often that changed.
    noted_in: Option<WindowId>,
    moves: u64,
    notes: Notes,
    camera: Option<Camera>,
    /// The last frame of the reel was dropped, and it gives no equal one: it begins again.
    wants_again: bool,
    /// Why the subject was not on screen in the last pass, or the reel did not begin.
    fault: Option<PictureError>,
    /// The session's time in the last pass of the window.
    drawn: Option<SessionTime>,
    /// Where the window's content is.
    content: Rect,
    /// Since when the subject is in no window.
    gone: Option<SessionTime>,
    end: Option<ClipEnd>,
    /// Whether the voice is silence, and the moments of the film at which the person changed that, until the thread took them.
    is_muted: bool,
    mutes: Vec<Mute>,
    voice: Option<VoiceNow>,
    /// Whether something came since the thread looked last.
    has_news: bool,
    is_over: bool,
}

/// From the moment `at` of the film on the voice is silence, or is heard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Mute {
    pub(super) at: ClipSpan,
    pub(super) is_muted: bool,
}

/// The reel of the window.
#[derive(Clone)]
struct Camera {
    ctx: egui::Context,
    window: WindowId,
    reel: Reel,
    /// The moves of the subject when it began.
    moves: u64,
    /// How many passes were noted as the last pixels came. The reel gives no frame that equals the one before it and does
    /// not say so, so no frame has a count of its own: the last one is never too early for it.
    arrived: Arc<AtomicU64>,
}

/// A frame of the window that is not judged yet.
pub(super) struct Exposed {
    pub(super) frame: ReelFrame,
    noted: Count<Frame, u64>,
    moves: u64,
}

/// What the thread asks of the window in every round.
pub(super) struct Standing {
    /// The time of the film.
    pub(super) film: Option<ClipSpan>,
    /// How often the film went on after a break, and its moment then.
    pub(super) runs: (u64, ClipSpan),
    pub(super) is_shown: bool,
    pub(super) fault: Option<PictureError>,
    /// When the window drew last.
    pub(super) drawn: Option<SessionTime>,
    pub(super) end: Option<ClipEnd>,
}

/// The time from `from` to `to`.
pub(super) fn passed(from: SessionTime, to: SessionTime) -> Nanos<u64> {
    Nanos::new(u64::try_from(to.raw().saturating_sub(from.raw())).unwrap_or(0))
}

/// `limit` in the unit of [passed].
pub(super) fn nanos(limit: Millis<u32>) -> Nanos<u64> {
    Nanos::new(u64::from(limit.get()) * 1_000_000)
}

impl Take {
    /// The film `clip` of `subject`, found in `window`; `main` is the main window.
    pub(super) fn new(
        (clip, wanted): (ClipId, FilmWanted),
        (subject, window): (Subject, WindowId),
        main: (&egui::Context, &Commands),
    ) -> Self {
        let (ctx, commands) = main;
        let state = State {
            window,
            noted_in: None,
            moves: 0,
            notes: Notes::new(step(&wanted)),
            camera: None,
            wants_again: false,
            fault: None,
            drawn: None,
            content: Rect::NOTHING,
            gone: None,
            end: None,
            is_muted: false,
            mutes: Vec::new(),
            voice: None,
            has_news: false,
            is_over: false,
        };
        Self {
            clip,
            wanted,
            commands: commands.clone(),
            ground: ve_theme::Tokens::of(ctx, ctx.theme()).colors.bg,
            subject,
            main: ctx.clone(),
            noted: Arc::default(),
            state: Mutex::new(state),
            news: Condvar::new(),
        }
    }

    fn told(&self, tell: impl FnOnce(&mut State)) {
        let mut state = locked(&self.state);
        tell(&mut state);
        state.has_news = true;
        drop(state);
        self.news.notify_all();
    }

    /// Ends the film for `end`; the first reason counts.
    pub(super) fn end(&self, end: ClipEnd) {
        self.told(|state| {
            state.end.get_or_insert(end);
        });
    }

    /// Makes the voice silence from this moment of the film on, or heard again.
    pub(super) fn mute(&self, is_muted: bool) {
        let common = time(&self.main);
        self.told(|state| {
            state.is_muted = is_muted;
            let mute = Mute { at: state.notes.film_at(common), is_muted };
            // the thread takes them in each round; past the limit a moment in which the voice was heard goes, never a silent one
            let heard = state.mutes.iter().position(|mute| !mute.is_muted);
            if let Some(heard) = heard.filter(|_| state.mutes.len() >= MUTES_MAX) {
                state.mutes.drain(heard..(heard + 2).min(state.mutes.len()));
            }
            state.mutes.push(mute);
            if let Some(voice) = &mut state.voice {
                voice.is_muted = is_muted;
            }
        });
    }

    /// As the chip shows it; `None` before its first frame and once it ended.
    pub(super) fn shown(&self) -> Option<FilmShown> {
        let state = locked(&self.state);
        let is_on = !state.is_over && state.camera.is_some();
        let place = state.notes.spot().map(|spot| spot.rect().unwrap_or(state.content));
        is_on.then_some(FilmShown {
            clip: self.clip,
            window: state.window,
            place,
            is_window: self.subject.is_window(),
            voice: state.voice,
        })
    }

    pub(super) fn is_over(&self) -> bool {
        locked(&self.state).is_over
    }

    /// Looks for a subject that is not where it was in all `windows` of the app: it may be in another one, or closed.
    pub(super) fn look_for(&self, windows: &[Shown]) {
        let now = self.commands.now();
        let found = self.subject.find(windows).ok();
        let is_gone = found.is_none() && self.subject.is_gone(windows);
        let mut state = locked(&self.state);
        let is_undrawn = state.drawn.is_some_and(|drawn| passed(drawn, now) >= nanos(UNDRAWN_MAX));
        // a second timeline elsewhere is no reason to leave the one that is filmed
        let is_lost = state.fault.is_some() || is_undrawn;
        let moved = found.filter(|window| is_lost && *window != state.window);
        if let Some(window) = moved {
            state.window = window;
        }
        let since = is_gone.then(|| *state.gone.get_or_insert(now));
        state.gone = since;
        drop(state);
        if let Some(window) = moved {
            Across::of(&self.main).wake_window(window);
        }
        if since.is_some_and(|since| passed(since, now) >= nanos(GONE_MAX)) {
            self.end(ClipEnd::TileGone);
        }
    }

    /// Notes a pass of its window `ctx`, whose tiles are `windows` as they were told last: those of the pass before when this one
    /// `begins`, else its own.
    fn pass(&self, ctx: &egui::Context, windows: &[Shown], begins: Begins) {
        let own = WindowId::of(ctx);
        let at = ctx.input(|input| input.time);
        if self.is_noted(own, (at, begins)) {
            return;
        }
        let key = look_id(self.clip);
        let aim = self.subject.aim(windows, |layer| keep_looking(ctx, key, look(own, layer)));
        let playing = playing_now(ctx, self.wanted.session);
        let pointer = ctx.input(|input| input.pointer.latest_pos()).filter(|_| self.wanted.how.pointer);
        let pass = Pass { at, common: time(ctx), session: self.commands.now(), pointer };
        let (is_lost, content) = (aim.is_err(), ctx.content_rect());
        self.told(|state| {
            state.fault = aim.as_ref().err().copied();
            state.drawn = Some(pass.session);
            state.content = content;
            match begins {
                Begins::Yes => state.notes.pass(pass, aim.ok(), playing),
                Begins::No => state.notes.drew(pass, aim.ok(), playing),
            }
            self.noted.store(state.notes.count().get(), Ordering::Release);
        });
        if is_lost {
            self.look_for(&scene::windows(ctx));
        }
        self.keep_reel(ctx, own);
    }

    /// Whether the pass `at` of the window `own` needs no note any more. In a window that is new the notes begin again.
    fn is_noted(&self, own: WindowId, (at, begins): (f64, Begins)) -> bool {
        let mut state = locked(&self.state);
        if state.noted_in == Some(own) {
            return state.is_over || (matches!(begins, Begins::Yes) && state.notes.has_begun(at));
        }
        if state.noted_in.replace(own).is_some() {
            state.moves += 1;
            state.notes.move_on();
        }
        state.is_over
    }

    /// Begins the reel of the window `ctx` once the subject is there, and again where it is to give the same picture twice.
    fn keep_reel(&self, ctx: &egui::Context, own: WindowId) {
        let mut state = locked(&self.state);
        let is_shown = state.notes.spot().is_some();
        let is_here = state.camera.as_ref().is_some_and(|camera| camera.window == own);
        if state.is_over || (is_here && !(state.wants_again && is_shown)) {
            return;
        }
        if !is_shown {
            drop(state);
            ctx.request_repaint_after(FIND_AGAIN);
            return;
        }
        state.wants_again = false;
        let (before, moves) = (state.camera.take(), state.moves);
        drop(state);
        end_camera(before);
        let arrived: Arc<AtomicU64> = Arc::default();
        let (arrives, noted) = (Arc::clone(&arrived), Arc::clone(&self.noted));
        let wake = move || arrives.store(noted.load(Ordering::Acquire), Ordering::Release);
        let reel = ve_picture::reel(ctx, ctx.viewport_id(), f64::from(self.wanted.how.rate.get()), wake);
        let camera = reel.map(|reel| Camera { ctx: ctx.clone(), window: own, reel, moves, arrived });
        let mut late = None;
        self.told(|state| match camera {
            Ok(camera) if state.is_over => late = Some(camera),
            Ok(camera) => state.camera = Some(camera),
            Err(why) => state.fault = Some(crate::pictures::develop::why(why)),
        });
        end_camera(late);
    }

    /// Waits for the window, at most a second. For the film's thread.
    pub(super) fn wait(&self) {
        let state = locked(&self.state);
        let waited = self.news.wait_timeout_while(state, WORD_MAX, |state| !state.has_news);
        // as `locked`: a window that panicked with the notes in its hands left them in no known state
        let (mut state, _) = waited.expect("a panic while the state was held poisoned it");
        state.has_news = false;
    }

    /// The oldest frame of the window that was not read yet.
    pub(super) fn next_frame(&self) -> Option<Exposed> {
        let camera = locked(&self.state).camera.clone()?;
        let frame = ve_picture::next_frame(&camera.ctx, camera.reel)?;
        // the reel woke before it gave the frame out
        let noted = Count::new(camera.arrived.load(Ordering::Acquire));
        Some(Exposed { frame, noted, moves: camera.moves })
    }

    /// What to make of `exposed`.
    pub(super) fn judge(&self, exposed: &Exposed) -> Judged {
        let state = locked(&self.state);
        if exposed.moves != state.moves {
            return Judged::Dropped;
        }
        state.notes.judge(exposed.frame.at, exposed.noted)
    }

    /// Asks for the picture of the window once more, as the last one was no good.
    pub(super) fn again(&self) {
        let mut state = locked(&self.state);
        state.wants_again = true;
        let camera = state.camera.clone();
        drop(state);
        if let Some(camera) = camera {
            Across::of(&camera.ctx).wake_window(camera.window);
        }
    }

    /// The film begins with the frame at `first`.
    pub(super) fn begin_at(&self, first: ClipSpan) {
        let mut state = locked(&self.state);
        state.notes.begin_at(first);
        for mute in &mut state.mutes {
            mute.at = ClipSpan::new(mute.at.get().saturating_sub(first.get()));
        }
    }

    pub(super) fn standing(&self) -> Standing {
        let state = locked(&self.state);
        Standing {
            film: state.notes.film(),
            runs: state.notes.runs(),
            is_shown: state.notes.spot().is_some(),
            fault: state.fault,
            drawn: state.drawn,
            end: state.end,
        }
    }

    /// What played in the passes after the first `count`, and how many there are.
    pub(super) fn played(&self, count: Count<Frame, u64>) -> (Vec<(ClipSpan, Playing)>, Count<Frame, u64>) {
        let state = locked(&self.state);
        (state.notes.played(count), state.notes.count())
    }

    /// The moments at which the person muted the voice or had it heard again since the last call.
    pub(super) fn mutes(&self) -> Vec<Mute> {
        std::mem::take(&mut locked(&self.state).mutes)
    }

    /// The parts without a break between two moments of the film.
    pub(super) fn parts(&self, span: [ClipSpan; 2]) -> Vec<Part> {
        locked(&self.state).notes.parts(span)
    }

    /// Tells the chip how the voice stands.
    pub(super) fn set_voice(&self, voice: Option<VoiceNow>) {
        locked(&self.state).voice = voice;
    }

    /// The film is over: its window is not looked at any more. Called also after a panic of the film's thread.
    pub(super) fn close(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.is_over = true;
        let camera = state.camera.take();
        drop(state);
        self.news.notify_all();
        end_camera(camera);
        looked(&self.main, look_id(self.clip));
        self.main.request_repaint();
    }

    /// Waits until the film is over, at most `longest`. For the end of the app.
    pub(super) fn settle(&self, longest: Duration) {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        // one that takes longer is finished at the next start
        let _settled = self.news.wait_timeout_while(state, longest, |state| !state.is_over);
    }
}

/// The time between two frames of the film `wanted`.
pub(super) fn step(wanted: &FilmWanted) -> Nanos<u64> {
    Nanos::new(1_000_000_000 / u64::from(wanted.how.rate.get().max(1)))
}

fn end_camera(camera: Option<Camera>) {
    if let Some(camera) = camera {
        ve_picture::end_reel(&camera.ctx, camera.reel);
    }
}

/// Whether a window calls at the start of its pass, when its tiles are those of the pass before.
#[derive(Clone, Copy)]
enum Begins {
    Yes,
    No,
}

/// Notes what the films see in the window `ctx` draws. Called at the start of each frame of a window with a menu, after
/// `pictures::take`.
pub fn follow(ctx: &egui::Context) {
    follow_as(ctx, Begins::Yes);
}

/// As [follow], for a window of tiles alone, which calls it at the end of its frame, after it told of its tiles.
pub fn follow_drawn(ctx: &egui::Context) {
    follow_as(ctx, Begins::No);
}

fn follow_as(ctx: &egui::Context, begins: Begins) {
    let Some(running) = Across::of(ctx).with(|Followed(running)| running.upgrade()) else {
        return;
    };
    let own = WindowId::of(ctx);
    let mut takes = locked(&running.0).clone();
    takes.retain(|take| locked(&take.state).window == own);
    if takes.is_empty() {
        return;
    }
    let windows: Vec<Shown> = scene::own(ctx).into_iter().collect();
    for take in takes {
        if !take.is_over() {
            sw_panels::pictured::tell(ctx);
        }
        take.pass(ctx, &windows, begins);
    }
}
