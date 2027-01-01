//! The project's markers on the timeline (TL-366): a lane under the ruler with each marker's kind, name and author, and
//! its shape on the ruler and in the overview. A click on any of them goes there.
//!
//! The markers are read from the project, whoever put them and through whatever: every timeline of the session shows
//! each at once. A person places one from a menu or by a key and changes it from its own menu (TL-377).

mod aim;
mod calls;
mod edit;
mod key;
mod lane;
mod look;
mod menu;
mod pin;

pub(crate) use aim::Session;
pub(crate) use edit::takes_escape;
pub use edit::{MARKER_LEAVE, MARKER_NAME, MARKER_SET};
use egui::{Pos2, Rect, Role, Sense, Ui, WidgetInfo};
use eventfull_timeline::active;
use eventfull_timeline::card::Card;
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::{LaneActionChosen, LaneActions, Timeline};
use eventfull_view::{Orientation, ViewState, Viewport};
pub use key::give_marker_key;
use lane::MarksLane;
pub(crate) use menu::on_selection;
pub use menu::{MARKER_ENTRY, MARKER_REMOVE, MARKER_RENAME};
pub use pin::{PICK_LABEL, PIN_LABEL, TimeAsk, ask_time, take_time_picked};
pub(crate) use pin::{Places, show as show_pin};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::ww_si::Nanos;
use sw_api_types::{ActorKind, EntryRef, MarkerKind, TrackId};
use sw_capture::{Captures, Tick, TickSpan};
use sw_commands::MarkerShown;
use sw_session_clock::Placement;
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
            Some(track) => format!("on {}", sw_linked_ui::names::lane_name(captures, track)),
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
    /// What the person chose in a marker's menu.
    asked: Option<menu::Asked>,
    /// What a lane's menu says of placing a marker.
    offered: menu::Offered,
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
    /// The editor of a marker, and the changes on their way.
    editing: edit::Editing,
    /// What was under the pointer at the last right click on the lanes, whose menu may be open.
    clicked: Option<aim::Pointed>,
}

/// Where a new marker is aimed at: the timeline as last drawn, its view, its lanes and which way they run.
pub(crate) type Aimed<'a> = (&'a Timeline, &'a ViewState, Rect, Orientation);

/// The time under the pointer of `ui` on the lanes `aimed` at; `None` beside them or under another window.
pub(crate) fn pointed_at(ui: &Ui, (_, view, lanes, o): Aimed<'_>) -> Option<Tick> {
    aim::tick_at(ui, (view, lanes, o))
}

impl Marks {
    /// The entries `rest` of a lane's menu and the one that places a marker.
    pub(crate) fn on_lanes(&self, rest: Option<LaneActions>) -> LaneActions {
        menu::on_lanes(Arc::clone(&self.left), rest)
    }

    /// The time under the pointer at the last right click on the lanes.
    pub(crate) fn clicked_at(&self) -> Option<Tick> {
        self.clicked.map(|clicked| clicked.at)
    }

    /// The first item under the pointer at the last right click on the lanes, and how many there were.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn clicked_items(&self) -> Option<crate::packets::Under> {
        self.clicked?.items.map(|under| (under.first, under.count))
    }

    /// Sends the changes of markers over `api` and takes their answers.
    pub(crate) fn send(&mut self, ctx: &egui::Context, api: Option<&sw_panels::Api>) {
        self.editing.pump(ctx, api);
    }

    /// Before the timeline draws in `ui`: takes Esc for the open editor and the key that places a marker, and notes
    /// what a right click is on.
    pub(crate) fn before(&mut self, ui: &Ui, session: Session<'_>, (timeline, view, lanes, o): Aimed<'_>) {
        let ctx = ui.ctx();
        self.editing.escape(ui);
        let pointed = || aim::pointed(ui, session.captures, (timeline, view, lanes, o));
        if ctx.input(|input| input.pointer.secondary_clicked()) {
            self.clicked = pointed();
        }
        // asked for only while a menu may show it
        if ctx.input(|input| input.pointer.secondary_clicked()) || egui::Popup::is_any_open(ctx) {
            let offered = menu::offer_on_lane(ctx, session, view, self.clicked);
            lock(&self.left).offered = offered;
        }
        let is_free =
            active::takes_keys(ctx, timeline.id()) && ctx.memory(|memory| memory.focused().is_none()) && !egui::Popup::is_any_open(ctx);
        if is_free && key::take(ctx, key::key(ctx)) {
            self.open(ctx, aim::by_key(session, view, pointed()));
        }
    }

    /// Opens the editor when the entry that places a marker was `picked` in the selection's menu or `on_lane`; gives
    /// back what was chosen else.
    pub(crate) fn chosen(
        &mut self,
        ctx: &egui::Context,
        (session, view): (Session<'_>, &ViewState),
        (picked, on_lane): (Option<String>, Option<LaneActionChosen>),
    ) -> (Option<String>, Option<LaneActionChosen>) {
        if picked.as_deref() == Some(menu::PLACE) {
            if let Some(aim) = aim::on_selection(session, view.selection()) {
                self.open(ctx, aim);
            }
            return (None, on_lane);
        }
        if on_lane.as_ref().is_some_and(|chosen| chosen.id == menu::PLACE) {
            let aim = aim::by_lane(session, view, self.clicked);
            self.open(ctx, aim);
            return (picked, None);
        }
        (picked, on_lane)
    }

    /// Opens the editor at `aim`, or tells why there is no place.
    fn open(&mut self, ctx: &egui::Context, aim: Result<aim::Aim, &'static str>) {
        match aim {
            Ok(aim) => self.editing.open(aim),
            Err(why) => sw_panels::notice::raise(ctx, "No marker placed", why),
        }
        ctx.request_repaint();
    }

    /// Does what was chosen in a marker's menu, and draws the editor on `places` while it is open.
    pub(crate) fn edit(&mut self, ui: &Ui, theme: &Theme, view: &ViewState, places: &Places) {
        let asked = lock(&self.left).asked.take();
        match asked {
            Some(menu::Asked::Rename(id)) => {
                if let Some(mark) = self.all.iter().find(|mark| mark.id == id) {
                    self.editing.rename(id, (mark.kind, &mark.name, mark.hull.start()));
                }
            }
            Some(menu::Asked::Change(change)) => self.editing.change(change.into()),
            None => {}
        }
        self.editing.show(ui, theme, view, places);
    }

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
        let response = ui.interact(rect, ui.scope_id().with(("sw-marker", place, first.id)), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        menu::of_marks(&response, &marks, &self.left);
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
        card.note("click to go there, right click to change it");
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
    card.note("click to zoom to them, right click to change one");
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
