//! A lane of fields: numbers of one unit over each other on one scale, or the bands of one state or text.

use super::super::graph::Graph;
use super::super::lane::{PartLane, begin, write};
use super::super::place::Place;
use super::super::{Reads, SplitTrack};
use super::Removed;
use egui::{Align2, Role, Sense, Ui, WidgetInfo};
use eventfull_timeline::card::Card;
use eventfull_timeline::frame::Frame;
use eventfull_timeline::lane_view::{LaneView, ViewAt, ViewCx, ViewHit, ViewPlace};
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::LaneAction;
use eventfull_view::series::{Extents, ValueAxisState};
use eventfull_view::{Orientation, ViewState};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::{EntryRef, TrackId};
use sw_capture::ClockKey;
use sw_capture::eventfull_store::{LaneTrack, Tracks};
use sw_lane_split::{Choice, Field, Fields, GraphLanes, RecordedTo, RunEnds, with_lane};

/// The entry of its menu that removes the lane.
const REMOVE: &str = "Remove this lane";
/// Room between the names of its fields and its far edge, in points.
const NAME_PAD_PX: f32 = 4.0;

/// One number, drawn as a line.
struct Line {
    name: String,
    lane: LaneTrack,
    fields: Arc<Fields>,
    field: Field,
    graph: Graph,
    ends: RunEnds,
}

enum Body {
    Lines(Vec<Line>),
    Words(Box<PartLane>),
}

/// The lane of one item of the project.
pub(super) struct FieldLane {
    name: String,
    sources: Vec<LaneTrack>,
    clock: Option<ClockKey>,
    body: Body,
    /// The names of the fields that are no longer there.
    missing: Vec<String>,
    /// What it is in the project, and where its menu asks to remove it.
    removed: (EntryRef, Removed),
}

/// What a field at `path` of a track called `track` is called.
pub(super) fn field_name(track: &str, path: &str) -> String {
    if path.is_empty() {
        track.to_owned()
    } else {
        format!("{track}: {path}")
    }
}

impl FieldLane {
    /// The lane of `fields`, a track and a path each, of which those `found` read. `None` where they are on another clock than
    /// `clock`, the timeline's.
    pub(super) fn new(
        (fields, found): (&[(TrackId, String)], &[Option<Arc<Fields>>]),
        (tracks, clock, recorded): (&Tracks, ClockKey, &RecordedTo),
        removed: (EntryRef, Removed),
    ) -> Option<Self> {
        let mut lane = Self {
            name: String::new(),
            sources: Vec::new(),
            clock: None,
            body: Body::Lines(Vec::new()),
            missing: Vec::new(),
            removed,
        };
        let mut names = Vec::new();
        for ((track, path), found) in fields.iter().zip(found) {
            let facts = tracks.get(LaneTrack::of(*track));
            let name = field_name(facts.map_or("a track that is gone", |facts| facts.display.as_str()), path);
            names.push(name.clone());
            let field = found.as_ref().and_then(|found| Some((Arc::clone(found), found.get(path)?.clone())));
            let (Some(facts), Some((fields, field))) = (facts, field) else {
                lane.missing.push(name);
                continue;
            };
            if facts.clock != clock {
                return None;
            }
            lane.clock = Some(clock);
            lane.sources.push(facts.lane());
            if !field.is_number() {
                let track = words_of(&fields, (facts.lane(), &facts.display, clock), recorded)?;
                lane.body = Body::Words(Box::new(PartLane::at(&track, path, Place::First)?));
            } else if let Body::Lines(lines) = &mut lane.body {
                let graph = Graph::new(path, &field.unit).in_colour(lines.len());
                lines.push(Line {
                    name,
                    lane: facts.lane(),
                    fields,
                    field,
                    graph,
                    ends: RunEnds::within(recorded),
                });
            }
        }
        lane.name = names.join(", ");
        Some(lane)
    }

    /// What its head says.
    pub(super) fn title(&self) -> &str {
        &self.name
    }
}

/// What a lane of bands reads the items of `lane` by; `None` for items without a type that splits.
fn words_of(fields: &Fields, (lane, name, clock): (LaneTrack, &str, ClockKey), recorded: &RecordedTo) -> Option<Arc<SplitTrack>> {
    Some(Arc::new(SplitTrack {
        lane,
        name: name.to_owned(),
        clock,
        source: fields.source()?.clone(),
        graphs: GraphLanes::default(),
        reads: Reads::within(recorded),
        chosen: Mutex::new(Choice::All),
    }))
}

impl Line {
    /// Lays the line out on `axis`. Whether some of it is left for the next frame.
    fn read(&mut self, (cx, view, frame): (&ViewCx<'_>, &ViewState, &Frame), axis: &ValueAxisState) -> Result<bool, String> {
        let Self { lane, fields, field, graph, ends, .. } = self;
        let Some(facts) = cx.tracks.get(*lane) else {
            return Ok(false);
        };
        let read = with_lane(cx.store, facts, ends, |lane| {
            Ok(graph.read(|run| fields.numbers(run, field), lane, (cx, view, frame), axis))
        });
        read.map_err(|error| error.to_string())?.map_err(|error| error.to_string())
    }

    /// The numbers on screen, in words.
    fn said(&self) -> String {
        format!("{}: {}", self.name, self.graph.said().as_deref().unwrap_or("nothing here"))
    }
}

/// Lays `lines` out on one scale. Whether some of them is left for the next frame.
fn read(lines: &mut [Line], at: (&ViewCx<'_>, &ViewState, &Frame)) -> Result<bool, String> {
    let (mut left, mut whole) = (false, Extents::default());
    for line in lines.iter_mut() {
        left |= line.read(at, &ValueAxisState::default())?;
        whole.merge(line.graph.extents());
    }
    if lines.len() > 1 && whole.whole().is_some() {
        let axis = ValueAxisState { fitted: Some(whole), ..ValueAxisState::default() };
        for line in lines {
            line.read(at, &axis)?;
        }
    }
    Ok(left)
}

impl LaneView for FieldLane {
    fn name(&self) -> &str {
        &self.name
    }

    fn sources(&self) -> &[LaneTrack] {
        &self.sources
    }

    fn place(&self) -> ViewPlace {
        ViewPlace {
            pinned: false,
            after: self.sources.first().map(|lane| lane.track),
            clock: self.clock,
        }
    }

    fn across_px(&self, theme: &Theme, o: Orientation) -> f32 {
        match &self.body {
            Body::Lines(_) => theme.sizes.lane_medium_px,
            Body::Words(part) => part.across_px(theme, o),
        }
    }

    fn paint(&mut self, ui: &mut Ui, cx: &ViewCx<'_>, view: &mut ViewState) {
        let lines = match &mut self.body {
            Body::Lines(lines) => lines,
            Body::Words(part) => {
                part.begin_frame();
                part.paint(ui, cx, view);
                return;
            }
        };
        let theme = cx.theme;
        let (frame, painter) = begin(ui, cx);
        match read(lines, (cx, view, &frame)) {
            Ok(true) => ui.ctx().request_repaint(),
            Ok(false) => {}
            Err(error) => {
                let text = format!("Not read: {error}");
                write(&painter, (&text, theme.ui_font(), theme.colors.error), (cx.rect, cx.orientation));
                return;
            }
        }
        if lines.is_empty() {
            let text = format!("No longer there: {}", self.missing.join(", "));
            write(&painter, (&text, theme.ui_font(), theme.colors.error), (cx.rect, cx.orientation));
        }
        let said: Vec<String> = lines.iter().map(Line::said).collect();
        let lane = ui.interact(cx.rect, ui.scope_id().with("sw-field-lane"), Sense::hover());
        lane.widget_info(|| WidgetInfo::labeled(Role::Label, true, said.join("; ")));
        if let Some(line) = lines.iter().find(|line| line.graph.said().is_some()) {
            line.graph.bounds(&painter, theme, &frame);
        }
        let font = theme.tick_font();
        let mut top = cx.rect.top();
        for line in lines.iter() {
            line.graph.paint(&painter, theme, &frame);
            if lines.len() > 1 {
                let at = egui::pos2(cx.rect.right() - NAME_PAD_PX, top);
                top = painter.text(at, Align2::RIGHT_TOP, &line.name, font.clone(), line.graph.colour(theme)).bottom();
            }
        }
    }

    fn actions(&self) -> Vec<LaneAction> {
        vec![LaneAction {
            id: REMOVE.to_owned(),
            label: REMOVE.to_owned(),
            hover: "Takes the lane out of the project. The tracks keep their data, and undo brings the lane back.".to_owned(),
            ..LaneAction::default()
        }]
    }

    fn act(&mut self, id: &str, _view: &mut ViewState) {
        if id == REMOVE {
            let (entry, removed) = &self.removed;
            removed.lock().unwrap_or_else(PoisonError::into_inner).push(*entry);
        }
    }

    fn head_tip(&self, ui: &mut Ui, theme: &Theme) {
        let mut card = Card::new(ui, theme);
        card.text(match self.body {
            Body::Lines(_) => "The numbers of the items of its tracks, each held until the next item, on one scale.",
            Body::Words(_) => "What each item tells, held until the next item. Empty where an item does not have it.",
        });
        if !self.missing.is_empty() {
            card.text(&format!("No longer there: {}", self.missing.join(", ")));
        }
        card.text("Fields put here by a drag, a menu or a command. Drop another number of the same unit on the lane to draw it over them.");
    }

    fn hit(&self, cx: &ViewCx<'_>, at: ViewAt) -> Option<ViewHit> {
        let lines = match &self.body {
            Body::Lines(lines) => lines,
            Body::Words(part) => return part.hit(cx, at),
        };
        let mut told = lines.iter().filter_map(|line| Some(format!("{}: {}", line.name, line.graph.told()?)));
        let title = told.next()?;
        Some(ViewHit { title, lines: told.collect(), ..ViewHit::default() })
    }
}
