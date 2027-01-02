//! The lane of one part of a track's items: bands with a word each, marks of errors, or a graph.

use super::graph::Graph;
use super::place::Place;
use super::{Reads, SplitTrack};
use egui::{Align2, Color32, FontId, Painter, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use eventfull_time::Rounding;
use eventfull_timeline::card::Card;
use eventfull_timeline::cut;
use eventfull_timeline::frame::{Frame, PixelGrid};
use eventfull_timeline::lane_view::{LaneView, ViewAt, ViewCx, ViewHit, ViewPlace};
use eventfull_timeline::theme::Theme;
use eventfull_view::series::ValueAxisState;
use eventfull_view::{Orientation, ViewState};
use std::sync::Arc;
use sw_capture::eventfull_store::LaneTrack;
use sw_capture::{Tick, TickSpan};
use sw_lane_split::{Band, Hold, Kind, Shown, with_lane};

/// Room over and under a band, in points.
const PAD_PX: f32 = 2.0;
/// Room before the word of a band, in points.
const WORD_PAD_PX: f32 = 4.0;
/// The shortest band that gets its word, in points.
const WORD_ROOM_MIN_PX: f32 = 14.0;
/// How thick the mark of an error is, in points.
const MARK_PX: f32 = 2.0;
/// How far from a mark the pointer still finds it, in points.
const MARK_REACH_PX: f64 = 5.0;
/// How strong the fill of a band is beside its edge.
const FILL: f32 = 0.35;
/// Most words told to a screen reader of what a lane shows.
const SAID_MAX: usize = 32;
/// What a crowded band says.
const CROWDED: &str = "Several items: zoom in to see each";

/// A band with where it was drawn: points along from its start to its end.
type Drawn = (Band, (f64, f64));

/// What a lane last drew.
enum Body {
    Bands(Vec<Drawn>),
    Graph(Box<Graph>),
}

/// The lane of one part.
pub(super) struct PartLane {
    path: String,
    /// What its head says: the path, or the name of the track for an item that is one value.
    name: String,
    /// What the type says of the part.
    about: String,
    kind: Kind,
    track: Arc<SplitTrack>,
    sources: [LaneTrack; 1],
    place: Place,
    body: Body,
}

impl PartLane {
    /// The lane that the layout keeps under `id`, at `place`; `None` when `track` has no part of that id.
    pub(super) fn new(track: &Arc<SplitTrack>, id: &str, place: Place) -> Option<Self> {
        let own = |path: &str| sw_lane_split::view_id(track.lane.track, path) == id;
        let path = &track.source.split.own().find(|part| own(&part.path))?.path;
        Self::at(track, path, place)
    }

    /// The lane of the part of `track` at `path`, at `place`; `None` for a path that has none.
    pub(super) fn at(track: &Arc<SplitTrack>, path: &str, place: Place) -> Option<Self> {
        let part = track.source.split.own().find(|part| part.path == path)?;
        let body = if part.kind == Kind::Number {
            Body::Graph(Box::new(Graph::new(&part.path, &part.unit)))
        } else {
            Body::Bands(Vec::new())
        };
        Some(Self {
            path: part.path.clone(),
            name: if part.path.is_empty() {
                track.name.clone()
            } else {
                part.path.clone()
            },
            about: part.about.clone(),
            kind: part.kind,
            track: Arc::clone(track),
            sources: [track.lane],
            place,
            body,
        })
    }

    /// Says that a frame begins, to the words kept of one frame. The lanes that split off a track share them, and
    /// [Splits::follow](super::Splits::follow) says it once for all.
    pub(super) fn begin_frame(&self) {
        self.track.reads().words.frame();
    }

    /// Reads what the lane shows now. Whether some of it is left for the next frame.
    fn read(&mut self, cx: &ViewCx<'_>, view: &ViewState, frame: &Frame) -> Result<bool, String> {
        let Some(facts) = cx.tracks.get(self.track.lane) else {
            return Ok(false);
        };
        let mut reads = self.track.reads();
        let Reads { words, ends } = &mut *reads;
        match &mut self.body {
            Body::Graph(graph) => {
                let read = with_lane(cx.store, facts, ends, |lane| {
                    let numbers = |run| self.track.source.numbers(run);
                    Ok(graph.read(numbers, lane, (cx, view, frame), &ValueAxisState::default()))
                });
                read.map_err(|error| error.to_string())?.map_err(|error| error.to_string())
            }
            Body::Bands(bands) => {
                let edges = edges(cx, view);
                let hold = if self.kind == Kind::Errors { Hold::Moment } else { Hold::Next };
                let (source, path) = (&self.track.source, &self.path);
                let read = with_lane(cx.store, facts, ends, |lane| {
                    sw_lane_split::bands(lane, &edges, hold, |place| words.told(source, lane, place, path))
                });
                let read = read.map_err(|error| error.to_string())?;
                let on_axis = |band: Band| {
                    let along = along_axis(cx, view, TickSpan::new(band.from, band.to)?)?;
                    Some((band, along))
                };
                *bands = read.bands.into_iter().filter_map(on_axis).collect();
                Ok(read.pending)
            }
        }
    }

    /// What the lane shows, in words, for a person who hears the screen: `mode: Idle, Run`.
    fn said(&self) -> String {
        let shown = match &self.body {
            Body::Graph(graph) => graph.said(),
            Body::Bands(bands) => {
                let mut words: Vec<&str> = bands
                    .iter()
                    .map(|(band, _)| match &band.shown {
                        Shown::Word(word) => word.as_ref(),
                        Shown::Crowded => "several items",
                    })
                    .collect();
                words.dedup();
                words.truncate(SAID_MAX);
                (!words.is_empty()).then(|| words.join(", "))
            }
        };
        format!("{}: {}", self.name, shown.as_deref().unwrap_or("nothing here"))
    }

    /// Draws `band` over the points `from` to `to` along; the next one starts `next` points along.
    fn band(&self, painter: &Painter, (theme, frame): (&Theme, &Frame), band: &Band, (from, to, next): (f64, f64, f64)) {
        let colors = &theme.colors;
        let is_mark = self.kind == Kind::Errors && band.from == band.to;
        let to = if is_mark { from + f64::from(MARK_PX) } else { to.max(from + 1.0) };
        let rect = frame.rect(from, to, PAD_PX, frame.thick() - PAD_PX);
        let (word, edge) = match &band.shown {
            Shown::Crowded => {
                painter.rect_filled(rect, 0.0, colors.ink3.gamma_multiply(FILL));
                return;
            }
            Shown::Word(word) => (word, colour(theme, self.kind, word)),
        };
        if is_mark {
            painter.rect_filled(rect, 0.0, edge);
        } else {
            painter.rect_filled(rect, theme.sizes.corner_small_px, edge.gamma_multiply(FILL));
            painter.rect_stroke(rect, theme.sizes.corner_small_px, Stroke::new(theme.sizes.hairline_px, edge), StrokeKind::Inside);
        }
        let room = frame.rect(if is_mark { to } else { from }, if is_mark { next } else { to }, PAD_PX, frame.thick() - PAD_PX);
        write(painter, (word, theme.label_font(), colors.ink), (room, frame.o));
    }
}

/// The room of the lane of `cx` with what paints in it, and the line at its far edge.
pub(super) fn begin(ui: &Ui, cx: &ViewCx<'_>) -> (Frame, Painter) {
    let frame = Frame {
        rect: cx.rect,
        o: cx.orientation,
        k: 1.0,
        pixels: PixelGrid::POINTS,
    };
    let painter = ui.painter().with_clip_rect(cx.clip.intersect(cx.rect));
    let edge = [frame.pt(0.0, frame.thick()), frame.pt(frame.len(), frame.thick())];
    painter.line_segment(edge, Stroke::new(cx.theme.sizes.hairline_px, cx.theme.colors.line));
    (frame, painter)
}

/// Writes `word` at the start of `room`, as much of it as fits; nothing where no word would read.
pub(super) fn write(painter: &Painter, (word, font, ink): (&str, FontId, Color32), (room, o): (egui::Rect, Orientation)) {
    if room.width() < WORD_ROOM_MIN_PX || room.height() < font.size {
        return;
    }
    let (shown, _) = cut::fit(painter, word, &font, room.width() - 2.0 * WORD_PAD_PX);
    let (at, align) = match o {
        Orientation::Horizontal => (room.left_center(), Align2::LEFT_CENTER),
        Orientation::Vertical => (room.left_top(), Align2::LEFT_TOP),
    };
    painter.text(at + egui::vec2(WORD_PAD_PX, 0.0), align, shown, font, ink);
}

/// The mark or the crowd of `bands` nearest to `along`, within the pointer's reach.
fn near(bands: &[Drawn], along: f64) -> Option<&Band> {
    let away = |(_, (from, to)): &Drawn| (from - along).max(along - to).max(0.0);
    let nearest = bands.iter().min_by(|a, b| away(a).total_cmp(&away(b)))?;
    (away(nearest) <= MARK_REACH_PX).then_some(&nearest.0)
}

/// The colour of `word` in a lane of `kind`: the same word has the same everywhere, and it is always written too.
fn colour(theme: &Theme, kind: Kind, word: &str) -> Color32 {
    match kind {
        Kind::Errors => theme.colors.error,
        Kind::State => hue(theme, word),
        Kind::Graph | Kind::Number | Kind::Words => theme.colors.ink2,
    }
}

/// The colour of `name` in the palette of the lanes.
pub(super) fn hue(theme: &Theme, name: &str) -> Color32 {
    theme
        .colors
        .hue(name.bytes().fold(0, |sum: usize, byte| sum.wrapping_mul(31).wrapping_add(usize::from(byte))))
}

/// Points along the axis of `cx` from the start to the end of `span`, held to it; `None` when it is off the axis.
pub fn along_axis(cx: &ViewCx<'_>, view: &ViewState, span: TickSpan) -> Option<(f64, f64)> {
    let start = cx.axis.offset_of(view.clock(), span.start())?;
    let end = cx.axis.offset_of(view.clock(), span.end())?;
    let is_off = end.get() < cx.axis.start().get() || start.get() > cx.axis.end().get();
    (!is_off).then(|| (cx.axis.along_clamped(start), cx.axis.along_clamped(end)))
}

/// The ticks at the edges of the points of the screen along the axis of `cx`, in order, each once.
fn edges(cx: &ViewCx<'_>, view: &ViewState) -> Vec<Tick> {
    let Ok(visible) = view.visible() else { return Vec::new() };
    let mut edges = vec![visible.start()];
    let len = cx.axis.len_px();
    let mut along = 1.0;
    while along < len {
        let tick = view.window().tick_at(view.clock(), cx.axis.offset_at(along), Rounding::Floor);
        if let Ok(tick) = tick
            && edges.last().is_some_and(|last| *last < tick)
            && tick < visible.end()
        {
            edges.push(tick);
        }
        along += 1.0;
    }
    edges.push(visible.end());
    edges
}

impl LaneView for PartLane {
    fn name(&self) -> &str {
        &self.name
    }

    fn sources(&self) -> &[LaneTrack] {
        &self.sources
    }

    fn place(&self) -> ViewPlace {
        let after = match self.place {
            Place::After(track) => Some(track),
            Place::First => None,
        };
        ViewPlace { pinned: false, after, clock: Some(self.track.clock) }
    }

    fn across_px(&self, theme: &Theme, _o: Orientation) -> f32 {
        match self.body {
            Body::Bands(_) => theme.sizes.lane_small_px,
            Body::Graph(_) => theme.sizes.lane_medium_px,
        }
    }

    fn paint(&mut self, ui: &mut Ui, cx: &ViewCx<'_>, view: &mut ViewState) {
        let theme = cx.theme;
        let (frame, painter) = begin(ui, cx);
        match self.read(cx, view, &frame) {
            Ok(true) => ui.ctx().request_repaint(),
            Ok(false) => {}
            Err(error) => {
                write(
                    &painter,
                    (&format!("Not read: {error}"), theme.ui_font(), theme.colors.error),
                    (cx.rect, cx.orientation),
                );
                return;
            }
        }
        let lane = ui.interact(cx.rect, ui.scope_id().with(("sw-split-lane", &self.path)), Sense::hover());
        lane.widget_info(|| WidgetInfo::labeled(Role::Label, true, self.said()));
        match &self.body {
            Body::Graph(graph) => {
                graph.bounds(&painter, theme, &frame);
                graph.paint(&painter, theme, &frame);
            }
            Body::Bands(bands) => {
                let mut shown = bands.iter().peekable();
                while let Some((band, (from, to))) = shown.next() {
                    let next = shown.peek().map_or(frame.len(), |(_, (next, _))| *next);
                    self.band(&painter, (theme, &frame), band, (*from, *to, next));
                }
            }
        }
    }

    fn head_tip(&self, ui: &mut Ui, theme: &Theme) {
        let mut card = Card::new(ui, theme);
        if !self.about.is_empty() {
            card.text(&self.about);
        }
        card.text(match self.kind {
            Kind::State => "The state each item tells, held until the next item. Empty where an item does not have it.",
            Kind::Words => "The text each item tells, held until the next item. Empty where an item does not have it.",
            Kind::Errors => "A mark at each item that holds an error.",
            Kind::Graph | Kind::Number => "The number each item tells, held until the next item. Empty, not zero, where an item has none.",
        });
        card.text("Split off the items of its track: the menu of their lane, Split into lanes, picks which parts show.");
    }

    fn hit(&self, _cx: &ViewCx<'_>, at: ViewAt) -> Option<ViewHit> {
        let about = if self.about.is_empty() {
            Vec::new()
        } else {
            vec![self.about.clone()]
        };
        let bands = match &self.body {
            Body::Graph(graph) => {
                let title = format!("{}: {}", self.name, graph.told()?);
                return Some(ViewHit { title, lines: about, ..ViewHit::default() });
            }
            Body::Bands(bands) => bands,
        };
        let along = f64::from(at.along);
        let band = if self.kind == Kind::Errors {
            near(bands, along)?
        } else {
            let on = |(_, (from, to)): &&Drawn| *from <= along && along < to.max(from + 1.0);
            &bands.iter().find(on)?.0
        };
        let (title, lines) = match &band.shown {
            Shown::Word(word) => (format!("{}: {word}", self.name), about),
            Shown::Crowded => (self.name.clone(), vec![CROWDED.to_owned()]),
        };
        Some(ViewHit {
            span: TickSpan::new(band.from, band.to),
            title,
            lines,
            ..ViewHit::default()
        })
    }
}
