//! The project's markers on the timeline (TL-366): a lane under the ruler with each marker's kind, name and author, and
//! its shape on the ruler and in the overview. A click on any of them goes there.
//!
//! The markers are read from the project, whoever put them and through whatever: every timeline of the session shows
//! each at once.

mod lane;
mod look;
mod pin;

use egui::{Pos2, Rect, Sense, Ui, WidgetInfo, WidgetType};
use eventfull_timeline::card::Card;
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::Timeline;
use eventfull_view::{Orientation, ViewState, Viewport};
use lane::MarksLane;
pub use pin::{PICK_LABEL, PIN_LABEL, TimeAsk, ask_time, take_time_picked};
pub(crate) use pin::{Places, show as show_pin};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::ww_si::Nanos;
use sw_api_types::{ActorKind, EntryRef, MarkerKind, TrackId};
use sw_capture::{Captures, Placement, Tick, TickSpan};
use sw_commands::MarkerShown;
use ve_theme::icons::ph;

/// The id of the markers' lane among the view lanes: a layout names it to size, hide or unpin it.
pub(crate) const MARKERS_VIEW: &str = "scopewright.markers";
/// The most markers a tooltip lists; it counts the rest.
const LISTED_MAX: usize = 12;
/// The widest a tooltip grows, in points.
const TOOLTIP_PX: f32 = 320.0;

/// A marker as the timeline draws it.
#[derive(Debug)]
struct Mark {
    id: EntryRef,
    kind: MarkerKind,
    name: String,
    /// Who put it, with what they are.
    author: String,
    /// The icon of what its author is, before the name.
    author_icon: &'static str,
    /// From the start of the first place it is on to the end of the last.
    hull: TickSpan,
    /// Each stretch it is on, with the track it is on; no track for a time alone.
    spots: Vec<(TickSpan, Option<TrackId>)>,
    /// What it is on, in words.
    on: String,
}

impl Mark {
    /// `shown` on the timeline of `captures`; `None` when none of it is on the session's timeline.
    fn of(captures: &Captures, shown: MarkerShown) -> Option<Self> {
        let spots: Vec<_> = shown
            .spots
            .iter()
            .filter_map(|spot| Some((TickSpan::new(Tick(spot.range.start.raw()), Tick(spot.range.end.raw()))?, spot.track)))
            .collect();
        let hull = spots.iter().map(|(span, _)| *span).reduce(TickSpan::hull)?;
        let (author, author_icon) = match shown.author {
            Some((name, kind)) => (format!("{name} ({})", actor_word(kind)), actor_icon(kind)),
            None => ("author unknown".to_owned(), ph::QUESTION),
        };
        let on = match spots.iter().find_map(|(_, track)| *track) {
            Some(track) => format!("on {}", crate::names::lane_name(captures, track)),
            None => "on the time".to_owned(),
        };
        Some(Self {
            id: shown.id,
            kind: shown.kind,
            name: shown.name,
            author,
            author_icon,
            hull,
            spots,
            on,
        })
    }

    /// What a chip and a screen reader call it.
    fn label(&self) -> String {
        format!("{} {}, {}", look::word(self.kind), self.name, self.author)
    }

    /// When it is, in session time.
    fn when(&self) -> String {
        let at = |tick: Tick| Nanos::new(tick.0);
        let (start, end) = (at(self.hull.start()), at(self.hull.end()));
        if start == end {
            format!("at {start:#}")
        } else {
            format!("{start:#} to {end:#}")
        }
    }
}

/// What an actor of `kind` is, in a word.
fn actor_word(kind: ActorKind) -> &'static str {
    match kind {
        ActorKind::Person => "person",
        ActorKind::Agent => "agent",
        ActorKind::Tool => "tool",
        ActorKind::Unknown(_) => "unknown kind",
    }
}

/// The icon of an actor of `kind`.
fn actor_icon(kind: ActorKind) -> &'static str {
    match kind {
        ActorKind::Person => ph::USER,
        ActorKind::Agent => ph::ROBOT,
        ActorKind::Tool => ph::WRENCH,
        ActorKind::Unknown(_) => ph::QUESTION,
    }
}

/// Where a click on markers takes the view.
#[derive(Clone, Copy, Debug)]
enum Go {
    /// To one marker: the cursor on its start, the window over it.
    To(TickSpan),
    /// To several drawn as one: the window over all of them, so they part.
    Part(TickSpan),
}

impl Go {
    /// The way to `marks`; `None` for none.
    fn to(marks: &[&Mark]) -> Option<Self> {
        let hull = marks.iter().map(|mark| mark.hull).reduce(TickSpan::hull)?;
        // markers on one time never part
        let one = marks.len() == 1 || hull.start() == hull.end();
        Some(if one { Self::To(hull) } else { Self::Part(hull) })
    }
}

/// What the markers' lane leaves for the panel within a frame: eventfull owns the lane.
#[derive(Default)]
struct Left {
    /// Where a click takes the view.
    go: Option<Go>,
    /// The shapes in the overview, with the indexes of the markers each stands for.
    overview: Vec<(Rect, Vec<usize>)>,
}

/// [Left], shared by the lane and the panel.
type Shared = Arc<Mutex<Left>>;

fn lock(left: &Shared) -> MutexGuard<'_, Left> {
    left.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The markers of a timeline's project, read again as the project changes.
#[derive(Default)]
pub(crate) struct Marks {
    /// The project's version and the clocks' places the markers were read at.
    read: Option<(u64, Arc<Placement>)>,
    /// In order of time.
    all: Arc<[Mark]>,
    left: Shared,
}

impl Marks {
    /// Reads the markers of `captures` if its project changed since, and gives `timeline` their lane: none without a
    /// marker.
    pub(crate) fn follow(&mut self, captures: &Captures, timeline: &mut Timeline) {
        let at = (captures.store().project().version(), captures.placement());
        if self
            .read
            .as_ref()
            .is_some_and(|(version, placement)| *version == at.0 && Arc::ptr_eq(placement, &at.1))
        {
            return;
        }
        self.read = Some(at);
        let shown = sw_commands::markers(captures);
        let count = shown.len();
        let mut all: Vec<Mark> = shown.into_iter().filter_map(|marker| Mark::of(captures, marker)).collect();
        all.sort_by_key(|mark| (mark.hull.start(), mark.id));
        let unplaced = count - all.len();
        self.all = all.into();
        *lock(&self.left) = Left::default();
        let lane = (count > 0).then(|| MarksLane::new(Arc::clone(&self.all), unplaced, Arc::clone(&self.left)));
        timeline.set_view(MARKERS_VIEW, lane.map(|lane| Box::new(lane) as Box<dyn eventfull_timeline::lane_view::LaneView>));
    }

    /// Draws the markers on `ruler`, takes the clicks on them there and in the overview, and moves `view` to what was
    /// clicked in this frame, on the lane too.
    pub(crate) fn show(&self, ui: &Ui, theme: &Theme, view: &mut ViewState, (ruler, o): (Rect, Orientation)) -> Result<(), String> {
        let overview = core::mem::take(&mut lock(&self.left).overview);
        if self.all.is_empty() {
            return Ok(());
        }
        for (rect, group) in overview {
            self.press(ui, theme, (rect, &group), "in the overview");
        }
        self.on_ruler(ui, theme, view, (ruler, o))?;
        let go = lock(&self.left).go.take();
        match go {
            Some(Go::To(span)) => view.reveal(span).map_err(|e| e.to_string()),
            Some(Go::Part(span)) => view.fit(span).map_err(|e| e.to_string()),
            None => Ok(()),
        }
    }

    /// Draws the shapes of the markers in the window of `view` on `ruler` and takes the clicks on them.
    fn on_ruler(&self, ui: &Ui, theme: &Theme, view: &ViewState, (ruler, o): (Rect, Orientation)) -> Result<(), String> {
        let Some(vp) = Viewport::new(f64::from(along(ruler.size().to_pos2(), o))) else {
            return Ok(());
        };
        let visible = view.visible().map_err(|e| e.to_string())?;
        let mut places = Vec::new();
        for (n, mark) in self.all.iter().enumerate() {
            let at = mark.hull.start();
            if (visible.start()..=visible.end()).contains(&at) {
                places.push((n, view.px_at_tick(at, vp).map_err(|e| e.to_string())? as f32));
            }
        }
        let painter = ui.painter().with_clip_rect(ruler.expand(look::GLYPH_PX / 2.0));
        for (at, group) in look::groups(&places) {
            let rect = glyph_rect(ruler, at, o);
            look::glyph(&painter, theme, rect, look::first_kind(group.iter().filter_map(|&n| self.all.get(n))));
            self.press(ui, theme, (rect, &group), "on the ruler");
        }
        Ok(())
    }

    /// Takes the pointer on the shape in `rect` that stands for the markers of `group`, which is `place`.
    fn press(&self, ui: &Ui, theme: &Theme, (rect, group): (Rect, &[usize]), place: &str) {
        let marks: Vec<&Mark> = group.iter().filter_map(|&n| self.all.get(n)).collect();
        let Some(first) = marks.first() else { return };
        let label = format!("{} {place}", group_label(&marks));
        // a click only: a drag that starts here stays the ruler's or the overview's
        let response = ui.interact(rect, ui.id().with(("sw-marker", place, first.id)), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
        if response.on_hover_ui(|ui| tooltip(ui, theme, &marks)).clicked() {
            lock(&self.left).go = Go::to(&marks);
        }
    }
}

/// What one shape that stands for `marks` is called.
fn group_label(marks: &[&Mark]) -> String {
    match marks {
        [mark] => mark.label(),
        _ => format!("{} markers", marks.len()),
    }
}

/// The card over one shape of `marks`: what each is, who put it, when and on what.
fn tooltip(ui: &mut Ui, theme: &Theme, marks: &[&Mark]) {
    ui.set_max_width(TOOLTIP_PX);
    let mut card = Card::new(ui, theme);
    if let [mark] = marks {
        card.title(&mark.name, eventfull_view::card::Mark::None, look::word(mark.kind));
        card.text(&format!("by {}", mark.author));
        card.line(&format!("{}, {}", mark.when(), mark.on));
        card.note("click to go there");
        return;
    }
    card.title(&format!("{} markers", marks.len()), eventfull_view::card::Mark::None, "");
    for mark in marks.iter().take(LISTED_MAX) {
        card.text(&mark.label());
        card.line(&mark.when());
    }
    if marks.len() > LISTED_MAX {
        card.note(&format!("and {} later ones", marks.len() - LISTED_MAX));
    }
    card.note("click to zoom to them");
}

/// The coordinate of `at` along time.
fn along(at: Pos2, o: Orientation) -> f32 {
    match o {
        Orientation::Horizontal => at.x,
        Orientation::Vertical => at.y,
    }
}

/// The square of a shape `at` points along `strip`, at its edge next to the lanes.
fn glyph_rect(strip: Rect, at: f32, o: Orientation) -> Rect {
    let half = look::GLYPH_PX / 2.0;
    let centre = match o {
        Orientation::Horizontal => egui::pos2(strip.left() + at, strip.bottom() - half),
        Orientation::Vertical => egui::pos2(strip.right() - half, strip.top() + at),
    };
    Rect::from_center_size(centre, egui::Vec2::splat(look::GLYPH_PX))
}
