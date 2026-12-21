//! The transport of the app's bottom bar (TL-286): play or pause, stop, rewind, loop, speed and the playhead's place,
//! shown on every page and tab, whichever timeline plays.
//!
//! The window's bar and its timelines meet in egui's data, per viewport. Each timeline of the window says each frame
//! where its transport stands ([publish]), drawn or not; the bar shows one of them ([transport]) and a click comes
//! back to that timeline as an [Ask] ([take]). A timeline that is not drawn, on a page not shown, plays on in its
//! widget's logic (module `unseen`).
//!
//! Playback never touches a recording. While the session records, a playhead that plays holds the window; paused, the
//! window stays there and the follow button takes it back to the recording; Stop goes back to the recording at once
//! ([Replay]).

mod bar;
mod unseen;

use eventfull_time::FloatSecs;
use eventfull_view::arrange::run_offset;
use eventfull_view::{Speed, ViewState};
use sw_capture::{Tick, TickSpan};

pub use bar::{REWIND, STOP, TransportBar};
pub(crate) use unseen::Seen;

/// Why nothing plays while the session holds nothing.
pub(crate) const NOTHING_TO_PLAY: &str = "the session holds nothing yet: record, or open a file";
/// Why the transport of the bar is off while the window has no timeline.
const NO_TIMELINE: &str = "no timeline is open: show the Timeline page once";

/// What a click on the bar's transport asks of the timeline it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ask {
    /// Play from the playhead at real time, or pause.
    PlayPause,
    /// Pause and put the playhead back where play began.
    Stop,
    /// Put the playhead at the start; play goes on from there.
    Rewind,
    /// Loop the selection's range, or stop the loop.
    Loop,
    /// Play at this speed.
    Speed(Speed),
}

/// Why each control of a transport cannot act now, a sentence's rest for its tooltip; none where it can.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Off {
    pub(crate) play: Option<String>,
    pub(crate) stop: Option<String>,
    pub(crate) rewind: Option<String>,
    pub(crate) looping: Option<String>,
}

impl Off {
    /// Every control off for the reason `why`.
    fn all(why: &str) -> Self {
        let why = Some(why.to_owned());
        Self {
            play: why.clone(),
            stop: why.clone(),
            rewind: why.clone(),
            looping: why,
        }
    }
}

/// Where a timeline's transport stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct State {
    /// The speed while playing.
    pub(crate) playing: Option<Speed>,
    /// Whether play loops the selection.
    pub(crate) looping: bool,
    /// The fastest the speed menu offers, in times real time.
    pub(crate) top: u8,
    pub(crate) off: Off,
    /// The playhead's offset into the run and the run's length.
    pub(crate) position: Option<(String, String)>,
}

impl State {
    /// A transport that can do nothing, for the reason `why`.
    pub(crate) fn off(why: &str) -> Self {
        Self {
            playing: None,
            looping: false,
            top: Speed::FORWARD.magnitude(),
            off: Off::all(why),
            position: None,
        }
    }

    /// The transport of `view` over `run`, the run shown.
    pub(crate) fn of(view: &ViewState, run: Option<TickSpan>) -> Self {
        let transport = view.transport();
        let playing = transport.playing();
        let Some(run) = run else { return Self::off(NOTHING_TO_PLAY) };
        let stop = match view.stop_to() {
            _ if playing.is_some() => None,
            None => Some("nothing has played from the playhead yet"),
            Some(began) if view.cursor() == Some(began) => Some("the playhead is where play began"),
            Some(_) => None,
        };
        let rewind = (view.cursor() == Some(run.start())).then_some("the playhead is at the start");
        let ranged = view.selection().range().is_some_and(|span| span.start() < span.end());
        let looping = (!ranged && !transport.is_looping()).then_some("select a time range on the timeline first");
        Self {
            playing,
            looping: transport.is_looping(),
            top: transport.top_speed(),
            off: Off {
                play: None,
                stop: stop.map(str::to_owned),
                rewind: rewind.map(str::to_owned),
                looping: looping.map(str::to_owned),
            },
            position: run_offset(view, run),
        }
    }
}

/// Does what `ask` says to `view` over `run`, the run shown; `lane` is where the lane that plays starts.
///
/// # Errors
///
/// The window could not move to the playhead.
pub(crate) fn apply(view: &mut ViewState, ask: Ask, (run, lane): (Option<TickSpan>, Option<Tick>)) -> Result<(), String> {
    let Some(run) = run else { return Ok(()) };
    match ask {
        Ask::PlayPause => view.transport_mut().play_pause(),
        Ask::Speed(speed) => view.transport_mut().play(speed),
        Ask::Loop => {
            view.toggle_loop();
        }
        Ask::Stop => {
            view.stop().map_err(|e| e.to_string())?;
        }
        Ask::Rewind => {
            let to = lane.filter(|&start| view.cursor().is_some_and(|at| at > start)).unwrap_or(run.start());
            return rewind(view, to);
        }
    }
    Ok(())
}

/// Puts the playhead of `view` at `to`, in view. Paused, follow lets go of the window, so a recording that runs does
/// not take it off the playhead; playing, the window follows the playhead.
fn rewind(view: &mut ViewState, to: Tick) -> Result<(), String> {
    if view.transport().playing().is_some() {
        view.set_cursor(Some(to));
    } else {
        view.scrub(to);
    }
    let visible = view.visible().map_err(|e| e.to_string())?;
    if visible.contains(to) {
        return Ok(());
    }
    view.centre_on(to).map_err(|e| e.to_string())
}

/// Who holds a view's window while the session records.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Replay {
    /// The recording: the window follows the session's time.
    #[default]
    Live,
    /// The playhead, which plays.
    Plays,
    /// The person: play paused, and the window stays at the playhead.
    Paused,
}

impl Replay {
    /// Who holds the window of `view` in this frame, after `self` in the last one, while the session records or not.
    ///
    /// # Errors
    ///
    /// The window could not move.
    pub(crate) fn next(self, view: &mut ViewState, records: bool) -> Result<Self, String> {
        if view.transport().playing().is_some() {
            return Ok(Self::Plays);
        }
        if !records || self == Self::Live || (self == Self::Paused && view.transport().holds()) {
            return Ok(Self::Live);
        }
        self.rest(view)
    }

    /// Who holds the window of `view` once its playhead stands still, after `self` in the last frame.
    fn rest(self, view: &mut ViewState) -> Result<Self, String> {
        if view.cursor().is_some() && view.cursor() == view.stop_to() {
            // Stop put the playhead back: the window goes back to the recording.
            view.set_following(true).map_err(|e| e.to_string())?;
            return Ok(Self::Live);
        }
        if self == Self::Plays {
            // A pan by nothing: follow lets go, and its button offers the way back to the recording.
            view.pan(FloatSecs::of(0.0)).map_err(|e| e.to_string())?;
        }
        Ok(Self::Paused)
    }
}

/// A timeline's name between it and its window's bar, given once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key(u64);

impl Key {
    /// A name no other timeline of `ctx` has.
    pub(crate) fn new(ctx: &egui::Context) -> Self {
        ctx.data_mut(|d| {
            let next = d.get_temp_mut_or_default::<u64>(egui::Id::new("sw_timeline_ui::transport_key"));
            *next = next.wrapping_add(1);
            Self(*next)
        })
    }
}

/// A timeline's transport as it last said.
#[derive(Debug, Clone)]
struct Published {
    key: Key,
    state: State,
    /// Whether it said so since the bar last drew.
    fresh: bool,
}

/// A click on the bar.
#[derive(Debug, Clone, Copy)]
struct Asked {
    of: Key,
    ask: Ask,
    /// The viewport's frame of the click, as egui counts them.
    frame: u64,
}

/// What a viewport's bar and its timelines share.
#[derive(Debug, Clone, Default)]
struct Shared {
    /// The timelines that said where their transport stands in this frame or the one before.
    timelines: Vec<Published>,
    /// The timeline the bar shows.
    shown: Option<Key>,
    /// A click on the bar, until the timeline takes it.
    ask: Option<Asked>,
    /// Where the bar's slot is this frame, once drawn.
    slot: Option<egui::Rect>,
    /// The width the slot's content took last, points.
    width: Option<f32>,
}

/// Reads and changes the shared state of the viewport `ctx` draws.
fn shared<R>(ctx: &egui::Context, f: impl FnOnce(&mut Shared) -> R) -> R {
    let key = egui::Id::new("sw_timeline_ui::transport").with(ctx.viewport_id());
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Shared>(key)))
}

/// The transport of the window's timeline, for its bottom bar: of the one that plays, else of the one shown last.
///
/// The window calls it once per frame, before it draws its bar.
pub fn transport(ctx: &egui::Context) -> TransportBar {
    shared(ctx, |s| {
        s.slot = None;
        // One frame without a word is a page change: the widget's logic speaks from the next one on.
        s.timelines.retain_mut(|timeline| core::mem::take(&mut timeline.fresh));
        s.ask = s.ask.filter(|asked| s.timelines.iter().any(|timeline| timeline.key == asked.of));
        let kept = s.timelines.iter().find(|timeline| Some(timeline.key) == s.shown);
        let shown = kept
            .filter(|timeline| timeline.state.playing.is_some())
            .or_else(|| s.timelines.iter().find(|timeline| timeline.state.playing.is_some()))
            .or(kept)
            .or_else(|| s.timelines.first());
        let of = shown.map(|timeline| (timeline.key, timeline.state.clone()));
        s.shown = of.as_ref().map(|(key, _)| *key);
        TransportBar::new(of, s.width)
    })
}

/// Says where the transport of the timeline `key` stands, for the bar of the window `ctx` draws.
pub(crate) fn publish(ctx: &egui::Context, key: Key, state: State) {
    shared(ctx, |s| match s.timelines.iter_mut().find(|timeline| timeline.key == key) {
        Some(timeline) => (timeline.state, timeline.fresh) = (state, true),
        None => s.timelines.push(Published { key, state, fresh: true }),
    });
}

/// What a click on the bar in an earlier frame asked of the timeline `key`, once: a frame egui draws in two passes
/// sees its click in both, so the click's own frame gives nothing.
pub(crate) fn take(ctx: &egui::Context, key: Key) -> Option<Ask> {
    let frame = ctx.cumulative_frame_nr();
    shared(ctx, |s| {
        let ask = s.ask.filter(|asked| asked.of == key && asked.frame != frame).map(|asked| asked.ask);
        if ask.is_some() {
            s.ask = None;
        }
        ask
    })
}

/// Where the bar drew the transport this frame; none before it did.
pub(crate) fn slot(ctx: &egui::Context) -> Option<egui::Rect> {
    shared(ctx, |s| s.slot)
}
