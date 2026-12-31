//! Small lanes in a panel: a device's value over the last seconds, drawn as the timeline draws it (TL-379).
//!
//! A panel makes a [PanelLane] for each of its lanes in each frame and shows it on the [LaneHost] of its device. The lanes
//! of a window share one reader of the project's live values and one painter. A lane keeps the span and the scale the
//! person chose with the layout, tells the commands what it shows, and takes the look a command wants.

mod panel;
mod told;
mod window;
mod words;

use egui::{Context, CornerRadius, Response, Role, Sense, Ui, Vec2, WidgetInfo};
use eventfull_gpu::NoWgpu;
use eventfull_timeline::small::{Chosen, Extremes, LanePoint, LaneState, Offer, SIZE_DEFAULT, Scale, SmallLane, Span, SpanOffer};
use eventfull_timeline::theme::{Theme, install_fonts};
use std::borrow::Cow;
use sw_api::Caller;
use sw_api::sw_api_types::{SessionTime, TargetOwned, TimeRange, TrackRef};
use sw_api::sw_layouts_api::{PanelLaneLook, PanelLaneScale};
use sw_capture::delay::Frame;
use sw_capture::eventfull_store::LaneTrack;
use sw_capture::{Captures, Tick, TickSpan, TrackId};
use sw_live::{Live, LiveError, LiveItem};
use sw_panels::{Failed, LaneHost, field, notice, tile};
use ww_si::{Millis, Nanos};

use panel::{Kept, Lane};
use window::{Slot, WindowLanes};

/// The spans a lane offers, shortest first.
pub const SPANS: [Millis<u32>; 3] = [Millis::new(8_000), Millis::new(30_000), sw_live::SPAN_MAX];

/// How much of the panel's ground covers a lane whose newest value is old.
const VEIL: f32 = 0.5;

/// How old the newest value may be before the lane counts as quiet: between two readings it is not.
const QUIET_AFTER: Nanos<i64> = Nanos::new(2_000_000_000);

/// The session's clock ticks in nanoseconds.
const NANOS_PER_MILLI: i64 = 1_000_000;

/// A small lane of a panel, made anew each frame.
#[must_use = "a lane draws nothing until it is shown"]
pub struct PanelLane<'a> {
    name: &'a str,
    item: &'a LiveItem,
    field: Option<&'a str>,
    limit: Option<f64>,
    reach: Option<f64>,
    words: &'a [(f64, &'a str)],
    about: Option<&'a str>,
    size: Vec2,
    refused: Option<&'a str>,
}

/// What a lane shows, for the value a panel writes beside it.
#[derive(Debug, Clone)]
pub struct Shown {
    /// egui's answer for the whole lane.
    pub response: Response,
    /// The newest value; `None` before the first.
    pub newest: Option<LanePoint>,
    /// The lowest and highest of the values it shows.
    pub extremes: Option<Extremes>,
    /// How it stands.
    pub state: LaneState,
}

/// A lane as it was drawn, and what is left to do for it.
struct Drawn {
    shown: Shown,
    look: PanelLaneLook,
    track: Option<LaneTrack>,
    chosen: Option<Chosen>,
}

impl<'a> PanelLane<'a> {
    /// The lane of the live value `item`, called `name`, which no other lane of the panel is.
    pub fn new(name: &'a str, item: &'a LiveItem) -> Self {
        Self {
            name,
            item,
            field: None,
            limit: None,
            reach: None,
            words: &[],
            about: None,
            size: SIZE_DEFAULT,
            refused: None,
        }
    }

    /// The number in the value, by its path there: `current`.
    pub fn field(mut self, field: &'a str) -> Self {
        self.field = Some(field);
        self
    }

    /// A dashed line at a limit of the device, in the lane's unit.
    pub fn limit(mut self, limit: Option<f64>) -> Self {
        self.limit = limit;
        self
    }

    /// The least value the lane reaches from zero, in its unit, so the noise of an idle device stays flat. A lane fitted
    /// to its values ignores it.
    pub fn reach(mut self, reach: Option<f64>) -> Self {
        self.reach = reach;
        self
    }

    /// Names for exact values, such as "low" for 0 and "high" for 1.
    pub fn words(mut self, words: &'a [(f64, &'a str)]) -> Self {
        self.words = words;
        self
    }

    /// One line of help in the card on hover, under the value: "Average since the reading before".
    pub fn about(mut self, about: &'a str) -> Self {
        self.about = Some(about);
        self
    }

    /// Its size in points.
    pub fn size(mut self, size: Vec2) -> Self {
        self.size = size;
        self
    }

    /// Why the device gives no such value, said in place of the graph: "This firmware does not have it".
    pub fn refused(mut self, why: Option<&'a str>) -> Self {
        self.refused = why;
        self
    }

    /// Draws it on `host`, and carries out what the person chose.
    ///
    /// It draws no text in the first frame of a window whose fonts are not bound yet, and answers no value then.
    pub fn show(self, ui: &mut Ui, host: &LaneHost) -> Shown {
        // egui panics on a text in a font it has not bound
        if !install_fonts(ui.ctx()) {
            return self.empty(ui);
        }
        let kept = Kept::of(host);
        report(ui.ctx(), &kept);
        let mut lane = kept.take(host, self.name, ui.ctx().cumulative_frame_nr());
        let slot = Slot::of(ui.ctx());
        // the window drawn in before goes without the panel's lock
        let before = kept.held().window.replace(slot.clone());
        drop(before);
        let mut window = slot.take((ui.ctx(), host.home()));
        let drawn = self.draw(ui, host, (&mut lane, &mut window));
        slot.put(window);
        self.tell(ui.ctx(), &mut lane, &drawn);
        kept.put(self.name, lane);
        if let Some(chosen) = drawn.chosen {
            self.choose(ui.ctx(), (host, &kept), (chosen, &drawn));
        }
        drawn.shown
    }

    /// Takes the lane's place without a text.
    fn empty(&self, ui: &mut Ui) -> Shown {
        let (_, response) = ui.allocate_exact_size(self.size, Sense::click());
        response.widget_info(|| WidgetInfo {
            current_text_value: Some(self.refused.unwrap_or(words::NOT_READ).to_owned()),
            ..WidgetInfo::labeled(Role::Unknown, ui.is_enabled(), self.name)
        });
        Shown {
            response,
            newest: None,
            extremes: None,
            state: self.refused.map_or(LaneState::Waiting, |why| LaneState::Refused(why.to_owned())),
        }
    }

    /// Draws it in the look the person or a command wants.
    fn draw(&self, ui: &mut Ui, host: &LaneHost, (lane, window): (&mut Lane, &mut WindowLanes)) -> Drawn {
        let commands = host.commands();
        if let Some(wanted) = lane.link.take() {
            host.looks().set(self.name, wanted);
        }
        let look = host.looks().get(self.name);
        let live = commands.live();
        let track = live.as_ref().ok().and_then(|live| live.track(self.item));
        let refused = self.why_not(&live, window.painter.as_ref().err());
        let is_waiting = refused.is_none() && track.is_none();
        let why = refused.as_deref().or(is_waiting.then_some(words::NOT_READ));
        // without live values the widget only says why, and any store will do
        let captures = live.as_ref().map_or_else(|_| commands.captures(), |live| live.captures().clone());

        let theme = if ui.visuals().dark_mode { Theme::DARK } else { Theme::LIGHT };
        let spans = SPANS.map(|length| SpanOffer { length, why_not: words::why_not_span(length) });
        let why_not_shown = |at: Tick| {
            let recorded = track.and_then(|track| commands.recorded_at(track.track, at));
            recorded.is_none().then(|| words::NOT_RECORDED.to_owned())
        };
        let (reader, mut painter) = window.parts(ui.ctx(), host, &captures);
        let colour = track.and_then(|track| reader.colour(track, &theme));
        let begun = Tick(commands.now().raw());
        let answer = SmallLane::new(lane.source(track, self.field), self.name)
            .span(Span::Last(look.span))
            .scale(scale_of(look.scale))
            .limit(self.limit)
            .reach(self.reach)
            .words(self.words)
            .about(self.about)
            .size(self.size)
            .colour(colour)
            .offer(Offer { spans: &spans, why_not_shown: Some(&why_not_shown) })
            .refused(why)
            .show(ui, &mut reader.lanes, painter.provider(), &theme);
        let done = Tick(commands.now().raw());
        if let Some(track) = track {
            tell_drawn(&captures, track.track, (begun, done), look.span);
        }
        let newest = answer.newest.as_ref().map(|newest| newest.tick);
        let state = if is_waiting {
            LaneState::Waiting
        } else {
            settled(answer.state, newest, done)
        };
        if state == LaneState::Quiet && !answer.response.contains_pointer() {
            dim(ui, &answer.response);
        }
        // the value is dragged onto the views of the project by its lane (TL-383)
        let response = answer.response.interact(Sense::click_and_drag());
        field::pick_up_item(&response, commands, (self.item.role.as_str(), self.item.name.as_str()), self.field);
        let shown = Shown {
            response,
            newest: answer.newest,
            extremes: answer.extremes,
            state,
        };
        Drawn { shown, look, track, chosen: answer.chosen }
    }

    /// Why nothing is drawn: what the panel says, then what the live values say, then the window's GPU.
    fn why_not(&self, live: &Result<Live, LiveError>, no_gpu: Option<&NoWgpu>) -> Option<Cow<'a, str>> {
        if let Some(why) = self.refused {
            return Some(why.into());
        }
        let refused = match live {
            Ok(live) => live.refused(self.item).map(|error| error.to_string()),
            Err(error) => Some(error.to_string()),
        };
        refused.or_else(|| no_gpu.map(ToString::to_string)).map(Cow::from)
    }

    /// Tells the commands what the lane shows, when that is not what they were told last. A panel in no tile tells nothing.
    fn tell(&self, ctx: &Context, lane: &mut Lane, drawn: &Drawn) {
        let Some(tile) = tile::number(ctx) else { return };
        let now = told::Now {
            tile,
            name: self.name,
            item: self.item,
            field: self.field,
            look: drawn.look,
            state: &drawn.shown.state,
            newest: drawn.shown.newest.as_ref(),
            extremes: drawn.shown.extremes.as_ref(),
        };
        if !lane.told.as_ref().is_some_and(|told| now.is(told)) {
            let told = now.owned();
            lane.link.tell(told.clone());
            lane.told = Some(told);
        }
    }

    /// Keeps the look the person chose, or shows the moment they clicked on the timeline.
    fn choose(&self, ctx: &Context, (host, kept): (&LaneHost, &Kept), (chosen, drawn): (Chosen, &Drawn)) {
        let look = match chosen {
            Chosen::Scale(Scale::FromZero) => PanelLaneLook { scale: PanelLaneScale::FromZero, ..drawn.look },
            Chosen::Scale(Scale::Fitted) => PanelLaneLook { scale: PanelLaneScale::Fitted, ..drawn.look },
            Chosen::Span(span) if words::why_not_span(span).is_none() => PanelLaneLook { span, ..drawn.look },
            // neither is offered
            Chosen::Scale(Scale::Fixed(_)) | Chosen::Span(_) => return,
            Chosen::Show(at) => {
                let recorded = drawn.track.and_then(|track| host.commands().recorded_at(track.track, at));
                match recorded {
                    Some(track) => show_moment(ctx, (host, kept), (track, at)),
                    // the recording went since the lane was drawn
                    None => notice::raise(ctx, words::NOT_SHOWN, words::NOT_RECORDED),
                }
                return;
            }
        };
        host.looks().set(self.name, look);
        ctx.request_repaint();
    }
}

/// Tells the store that a lane drew the last `span` of `track` between `begun` and `done`, for the measure of how far the
/// live values are behind (REC-26).
fn tell_drawn(captures: &Captures, track: TrackId, (begun, done): (Tick, Tick), span: Millis<u32>) {
    let first = Tick(begun.0.saturating_sub(i64::from(span.get()).saturating_mul(NANOS_PER_MILLI)));
    if let Some(span) = TickSpan::new(first, done) {
        captures.delays().drawn(Frame { begun, done, span }, |shown| shown == track);
    }
}

/// The scale of the widget; one of a later version is shown from zero.
fn scale_of(scale: PanelLaneScale) -> Scale {
    match scale {
        PanelLaneScale::Fitted => Scale::Fitted,
        PanelLaneScale::FromZero | PanelLaneScale::Unknown(_) => Scale::FromZero,
    }
}

/// `state`, but not quiet as long as the value at `newest` is young at `now`: the widget calls a lane of samples quiet from
/// each sample to the next.
fn settled(state: LaneState, newest: Option<Tick>, now: Tick) -> LaneState {
    let is_young = newest.is_some_and(|newest| now.0.saturating_sub(newest.0) <= QUIET_AFTER.get());
    if state == LaneState::Quiet && is_young {
        LaneState::Live
    } else {
        state
    }
}

/// Dims a lane that shows old values. The pointer on it takes the veil away.
fn dim(ui: &Ui, lane: &Response) {
    let veil = ui.visuals().panel_fill.gamma_multiply(VEIL);
    ui.painter().rect_filled(lane.rect, CornerRadius::ZERO, veil);
}

/// Selects and shows the moment `at` of `track` on the timeline, as a click on a link to it does.
fn show_moment(ctx: &Context, (host, kept): (&LaneHost, &Kept), (track, at): (TrackRef, Tick)) {
    let Some(api) = host.api() else {
        notice::raise(ctx, words::NOT_SHOWN, "This panel has no session to ask.");
        return;
    };
    let at = SessionTime::new(Nanos::new(at.0));
    // a stretch without a length is a moment
    let target = TargetOwned::Stretch { track, range: TimeRange { start: at, end: at } };
    let show = move |caller: Caller| async move {
        let cx = caller.cx();
        caller.view().show_target(&cx, target).await.map_err(Failed::from)
    };
    let mut shows = core::mem::take(&mut kept.held().shows);
    let started = shows.start(|| sw_panels::spawn(&api, "view.show_target", show));
    kept.held().shows = shows;
    if let Err(full) = started {
        notice::raise(ctx, words::NOT_SHOWN, full.to_string());
    }
}

/// Tells of each moment that could not be shown since the last frame.
fn report(ctx: &Context, kept: &Kept) {
    let done = kept.held().shows.poll();
    for failure in done.into_iter().filter_map(Result::err) {
        notice::raise(ctx, words::NOT_SHOWN, failure.to_string());
    }
}
