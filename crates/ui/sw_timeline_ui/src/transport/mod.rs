//! The transport of the app's bottom bar (TL-286): play to the end of a recording or pause, play to the end of the
//! project, stop, the jumps between recordings' starts and ends (TL-356), loop, speed and the playhead's place,
//! shown on every page and tab, of the active timeline.
//!
//! The window's bar and its timelines meet in egui's data, per viewport, as both belong to the window. Which timeline of
//! the app plays is shared by all windows, since only one does. Each timeline of the window says each frame
//! where its transport stands ([publish]), drawn or not; the bar shows one of them ([transport]) and a click comes
//! back to that timeline as an [Ask] ([take]). A timeline that is not drawn, on a page not shown, plays on in its
//! widget's logic (module `unseen`).
//!
//! Playback never touches a recording. While the session records, a playhead that plays holds the window; paused, the
//! window stays there and the follow button takes it back to the recording; Stop goes back to the recording at once
//! ([Replay]).

mod bar;
pub(crate) mod now;
mod speeds;
mod unseen;

use core::time::Duration;
use eventfull_time::{FloatSecs, Tick};
use eventfull_timeline::active::{self, TimelineId};
use eventfull_view::arrange::{RunPlace, run_place};
use eventfull_view::{EdgesOf, SlowPlay, Speed, ViewState, WindowError};
use sw_capture::TickSpan;
use sw_commands::{Commands, PlayAsk};
use sw_script_track_ui::Asker;
use ve_theme::transport::RecordKey;

pub use bar::{BACK, NEXT, RECORD, RECORDING, STOP, THROUGH, TransportBar};
pub(crate) use unseen::Seen;

/// Why nothing plays while the session holds nothing.
pub(crate) const NOTHING_TO_PLAY: &str = "the session holds nothing yet: record, or open a file";
/// Why nothing plays to an end, and the jumps go nowhere, where the lanes they go by hold nothing.
const NO_STRETCH: &str = "the lanes selected, or those shown while none is, hold no recording";
/// Why the transport of the bar is off while the window has no timeline.
const NO_TIMELINE: &str = "no timeline is open: show the Timeline page once";

/// What a click on the bar's transport asks of the timeline it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ask {
    /// Pause.
    Pause,
    /// Pause and put the playhead back where play began.
    Stop,
    /// Play to the end of the recorded stretch under the playhead, or of the next one; pause while it does.
    Stretch,
    /// Play on through the gaps to the end of the run, also from a play to a stretch's end.
    Through,
    /// Put the playhead at the nearest start or end `of` recorded stretches, the `later` one or the one before; play goes
    /// on from there.
    Jump { later: bool, of: EdgesOf },
    /// Put the playhead at the start; play goes on from there.
    Rewind,
    /// Loop the selection's range, or stop the loop.
    Loop,
    /// Play at this speed.
    Speed(Speed),
    /// Play at this speed from there, else from the playhead.
    From(Option<Tick>, Speed),
    /// Move the window to the span within the time.
    Glide(TickSpan, Duration),
}

impl Ask {
    /// Whether it puts the playhead elsewhere, play going on from there or not.
    const fn puts_playhead(&self) -> bool {
        matches!(self, Self::Stop | Self::Jump { .. } | Self::Rewind)
    }

    /// What a command asked; `None` for a speed no timeline plays at and a span that ends before it starts, which the
    /// session refuses.
    fn of(ask: PlayAsk) -> Option<Self> {
        let jump = |later, of| Some(Self::Jump { later, of });
        match ask {
            PlayAsk::Stretch => Some(Self::Stretch),
            PlayAsk::Previous => jump(false, EdgesOf::Together),
            PlayAsk::Next => jump(true, EdgesOf::Together),
            PlayAsk::Start => Some(Self::Rewind),
            PlayAsk::PreviousOnAnyLane => jump(false, EdgesOf::AnyLane),
            PlayAsk::NextOnAnyLane => jump(true, EdgesOf::AnyLane),
            PlayAsk::Play { from, speed, .. } => Speed::new(speed).map(|speed| Self::From(from.map(|from| Tick(from.raw())), speed)),
            PlayAsk::Pause => Some(Self::Pause),
            PlayAsk::Glide { to, during } => TickSpan::new(Tick(to.start.raw()), Tick(to.end.raw()))
                .map(|span| Self::Glide(span, Duration::from_millis(during.get().into()))),
        }
    }
}

/// Why each control of a transport cannot act now, a sentence's rest for its tooltip; none where it can.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Off {
    /// The first play button, which plays to the end of a recorded stretch.
    pub(crate) play: Option<String>,
    /// The second, which plays on to the end of the run; the speeds with it.
    pub(crate) through: Option<String>,
    pub(crate) stop: Option<String>,
    pub(crate) back: Option<String>,
    pub(crate) next: Option<String>,
    /// The jumps by any one lane, clicked with Shift.
    pub(crate) back_lane: Option<String>,
    pub(crate) next_lane: Option<String>,
    /// The jump back clicked with Ctrl, to the start.
    pub(crate) rewind: Option<String>,
    pub(crate) looping: Option<String>,
}

impl Off {
    /// Every control off for the reason `why`.
    fn all(why: &str) -> Self {
        let why = Some(why.to_owned());
        Self {
            play: why.clone(),
            through: why.clone(),
            stop: why.clone(),
            back: why.clone(),
            next: why.clone(),
            back_lane: why.clone(),
            next_lane: why.clone(),
            rewind: why.clone(),
            looping: why,
        }
    }
}

/// Where a timeline's transport stands.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct State {
    /// The speed while playing.
    pub(crate) playing: Option<Speed>,
    /// Whether it plays on to the end of the run, past the ends of recorded stretches.
    pub(crate) through: bool,
    /// Whether play loops the selection.
    pub(crate) looping: bool,
    /// The fastest the speed menu offers, in times real time.
    pub(crate) top: u8,
    /// What plays here does below real time.
    pub(crate) slow: SlowPlay,
    pub(crate) off: Off,
    /// The playhead's place in the run and the run's length.
    pub(crate) place: Option<RunPlace>,
    /// Whether the timeline follows a recording that runs: the place is the recording's end.
    pub(crate) live: bool,
}

impl State {
    /// A transport that can do nothing, for the reason `why`.
    pub(crate) fn off(why: &str) -> Self {
        Self {
            playing: None,
            through: false,
            looping: false,
            top: 1,
            slow: SlowPlay::Refused,
            off: Off::all(why),
            place: None,
            live: false,
        }
    }

    /// The transport of a start page that is a script: it plays or is paused, and starts anew. The script moves the view, as
    /// `moves` says.
    pub(crate) fn of_page(is_paused: bool, moves: &'static str) -> Self {
        let mut state = Self::off(moves);
        state.playing = (!is_paused).then_some(Speed::FORWARD);
        (state.off.play, state.off.stop, state.off.rewind) = (None, None, None);
        state
    }

    /// The transport of `view` over `run`, the run shown, while the session `records` or not.
    pub(crate) fn of(view: &ViewState, run: Option<TickSpan>, records: bool) -> Self {
        let transport = view.transport();
        let playing = transport.playing();
        let Some(run) = run else { return Self::off(NOTHING_TO_PLAY) };
        let stop = match view.stop_to() {
            _ if playing.is_some() => None,
            None => Some("nothing has played from the playhead yet"),
            Some(began) if view.cursor() == Some(began) => Some("the playhead is where play began"),
            Some(_) => None,
        };
        let none = view.stretches().is_empty();
        let edge = |(later, of), why| {
            let why = if none { NO_STRETCH } else { why };
            view.stretch_edge(later, of, Some(run)).is_none().then(|| why.to_owned())
        };
        let ranged = view.selection().range().is_some_and(|span| span.start() < span.end());
        let looping = (!ranged && !transport.is_looping()).then_some("select a time range on the timeline first");
        Self {
            playing,
            through: transport.plays_through(),
            looping: transport.is_looping(),
            top: transport.top_speed(),
            slow: transport.slow_play(),
            off: Off {
                play: (none && playing.is_none()).then(|| NO_STRETCH.to_owned()),
                through: None,
                stop: stop.map(str::to_owned),
                back: edge((false, EdgesOf::Together), "no recording starts or ends before the playhead"),
                next: edge((true, EdgesOf::Together), "no recording starts or ends after the playhead"),
                back_lane: edge((false, EdgesOf::AnyLane), "no lane's recording starts or ends before the playhead"),
                next_lane: edge((true, EdgesOf::AnyLane), "no lane's recording starts or ends after the playhead"),
                rewind: (!view.stands_off(run.start())).then(|| "the playhead is at the session's start".to_owned()),
                looping: looping.map(str::to_owned),
            },
            place: run_place(view, run),
            live: records && playing.is_none() && transport.is_following(),
        }
    }
}

/// Does what `ask` says to `view` over `run`, the run shown; without one a glide alone does something.
///
/// # Errors
///
/// The window could not move to the playhead.
pub(crate) fn apply(view: &mut ViewState, ask: Ask, run: Option<TickSpan>) -> Result<(), String> {
    let moved = match (ask, run) {
        // a place to look at needs nothing recorded there
        (Ask::Glide(span, during), _) => glide(view, span, during),
        (ask, Some(run)) => steer(view, ask, run),
        (_, None) => Ok(()),
    };
    moved.map_err(|e| e.to_string())
}

/// Does what `ask` says to `view` over `run`.
fn steer(view: &mut ViewState, ask: Ask, run: TickSpan) -> Result<(), WindowError> {
    match ask {
        Ask::Pause => view.pause(),
        Ask::Through => view.transport_mut().play_through(),
        Ask::Speed(speed) => view.transport_mut().play(speed),
        Ask::From(from, speed) => play_from(view, from, speed),
        Ask::Glide(span, during) => return glide(view, span, during),
        Ask::Loop => {
            view.toggle_loop();
        }
        Ask::Stop => return view.stop().map(drop),
        Ask::Stretch => return view.play_stretch().map(drop),
        Ask::Jump { later, of } => return view.jump_stretch(later, of, Some(run)).map(drop),
        Ask::Rewind => return view.rewind(run.start()),
    }
    Ok(())
}

/// Plays `view` at `speed` from there, else from its playhead.
fn play_from(view: &mut ViewState, from: Option<Tick>, speed: Speed) {
    if from.is_some() {
        view.set_cursor(from);
    }
    view.transport_mut().play(speed);
}

/// Moves the window of `view` to `span` within `during`, at once for a person who asked for less motion.
fn glide(view: &mut ViewState, span: TickSpan, during: Duration) -> Result<(), WindowError> {
    // a pan by nothing: a playhead that plays lets go of the window
    view.pan(FloatSecs::of(0.0))?;
    let own = view.glide_length();
    view.set_glide_length(if own.is_zero() { own } else { during });
    let moved = view.fit(span);
    view.set_glide_length(own);
    moved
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

/// A timeline's transport as it last said.
#[derive(Debug, Clone)]
struct Published {
    key: TimelineId,
    state: State,
    /// Whether it said so since the bar last drew.
    fresh: bool,
}

/// A click on the bar.
#[derive(Debug, Clone, Copy)]
struct Asked {
    of: TimelineId,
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
    shown: Option<TimelineId>,
    /// A click on the bar, until the timeline takes it.
    ask: Option<Asked>,
    /// Where the bar's slot is this frame, once drawn.
    slot: Option<egui::Rect>,
}

/// Reads and changes the shared state of the viewport `ctx` draws.
fn shared<R>(ctx: &egui::Context, f: impl FnOnce(&mut Shared) -> R) -> R {
    let key = egui::Id::unique("sw_timeline_ui::transport").with(ctx.viewport_id());
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Shared>(key)))
}

/// The transport of the window's timeline, for its bottom bar: of the active one, and where the window shows none now,
/// of the one that plays, else of the one shown last; `record` is the app's own key at its start.
///
/// The window calls it once per frame, before it draws its bar.
pub fn transport(ctx: &egui::Context, record: RecordKey) -> TransportBar {
    let active = active::active(ctx);
    let of = shared(ctx, |s| {
        s.slot = None;
        // One frame without a word is a page change: the widget's logic speaks from the next one on.
        s.timelines.retain_mut(|timeline| core::mem::take(&mut timeline.fresh));
        s.ask = s.ask.filter(|asked| s.timelines.iter().any(|timeline| timeline.key == asked.of));
        let kept = s.timelines.iter().find(|timeline| Some(timeline.key) == s.shown);
        let shown = s
            .timelines
            .iter()
            .find(|timeline| Some(timeline.key) == active)
            .or_else(|| kept.filter(|timeline| timeline.state.playing.is_some()))
            .or_else(|| s.timelines.iter().find(|timeline| timeline.state.playing.is_some()))
            .or(kept)
            .or_else(|| s.timelines.first());
        let of = shown.map(|timeline| (timeline.key, timeline.state.clone()));
        s.shown = of.as_ref().map(|(key, _)| *key);
        of
    });
    TransportBar::new(ctx, of, record)
}

/// Says where the transport of the timeline `key` stands, for the bar of the window `ctx` draws.
pub(crate) fn publish(ctx: &egui::Context, key: TimelineId, state: State) {
    shared(ctx, |s| match s.timelines.iter_mut().find(|timeline| timeline.key == key) {
        Some(timeline) => (timeline.state, timeline.fresh) = (state, true),
        None => s.timelines.push(Published { key, state, fresh: true }),
    });
}

/// Says where the transport of the start page `state` stands in the timeline `key`; all is off while it plays nothing.
pub(crate) fn publish_start(ctx: &egui::Context, key: TimelineId, state: Option<State>) {
    publish(ctx, key, state.unwrap_or_else(|| State::off(NOTHING_TO_PLAY)));
}

/// What a click on the bar in an earlier frame asked of the timeline `key`, once: a frame egui draws in two passes
/// sees its click in both, so the click's own frame gives nothing. Without one, what a command asked of the session's
/// timeline (AI-1), where the view given is the one that leads; `asker` takes who asked, or that the click puts the playhead.
pub(crate) fn take(ctx: &egui::Context, key: TimelineId, of: Option<(&Commands, &ViewState)>, asker: &mut Asker) -> Option<Ask> {
    let frame = ctx.cumulative_frame_nr();
    shared(ctx, |s| {
        let ask = s.ask.filter(|asked| asked.of == key && asked.frame != frame).map(|asked| asked.ask);
        if ask.is_some() {
            s.ask = None;
        }
        ask
    })
    .inspect(|ask| asker.is_put = ask.puts_playhead())
    .or_else(|| {
        let asked = of.filter(|(_, view)| view.leads())?.0.take_play()?;
        asker.take(&asked);
        Ask::of(asked.ask)
    })
}

/// Where the bar drew the transport this frame; none before it did.
pub(crate) fn slot(ctx: &egui::Context) -> Option<egui::Rect> {
    shared(ctx, |s| s.slot)
}
