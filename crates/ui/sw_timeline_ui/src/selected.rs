//! What a selection of the timeline offers (PLAT-79). A drawing that lies whole on the lanes becomes the selection
//! ([offer_drawing]). Its menu holds the entries of `sw_areas_ui`: beside the first drawing after a tool was taken, and
//! on a right click. The app holds one selection at a time, over all its windows.

use crate::ask::{OwnLane, grabbed, hand, handed, own_lanes, shown_of, tell};
use crate::drawn::Drawn;
use crate::place::session_span;
use egui::{Pos2, Rect, Ui};
use eventfull_timeline::widget::{LaneAction, PathOver, Timeline};
use eventfull_view::shape::{Shape, ShapeKind};
use eventfull_view::{Orientation, Selection, ViewState, Viewport, Window};
use sw_across::{Across, WindowId};
use sw_actors::Connection;
use sw_agent::TileId;
use sw_api_types::{SessionId, TimeRange, TrackId};
use sw_areas_ui::menu::{self, Choice, MenuEnd, Offer};
use sw_areas_ui::tools;
use sw_capture::{ClockKey, Tick};
use sw_commands::{Commands, HandOver};
use ve_picture::{DRAG_MIN, Outline, Tool};

/// What a notice is headed when another entry did nothing.
const NOT_DONE: &str = "Nothing done";
/// What the menu beside a selection is headed when it names no data.
const HEAD: &str = "On the timeline";
/// Why no agent gets the selection.
const NO_SPAN: &str = "Select a range of time or draw a shape: a link leads to a stretch of time";
/// Why the selection has no picture.
const NOT_SHOWN: &str = "Select a range of time or draw a shape, and keep it on the screen: the picture is of what shows there";
/// Why the selection takes no comment.
const NO_PERSON: &str = "The session knows no person at this window, who would sign the comment";
/// Why the composer did not open.
const NO_COMMENTS: &str = "The timeline shows no comments";
/// Why an entry the app follows is off until the app said that it can.
const NO_HOST: &str = "The app does not do this here";
/// How many passes after the one a drawing was offered in decide it: the rest of that one, and a whole one.
const DECIDED_AFTER: u64 = 2;

/// What the app can do with a selection of a timeline, or why it cannot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostOffer {
    /// Start an agent that gets it ([take_agent_wanted]).
    pub start_agent: Result<(), String>,
    /// Prepare a bug report with it ([take_area_wanted]).
    pub report: Result<(), String>,
    /// Copy its picture ([take_area_wanted]).
    pub picture: Result<(), String>,
}

impl Default for HostOffer {
    fn default() -> Self {
        let off = || Err(NO_HOST.to_owned());
        Self { start_agent: off(), report: off(), picture: off() }
    }
}

/// A selection just made on a timeline, at the release: the app takes its picture and what is under it now, since a live
/// timeline moves on before an entry is chosen.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaMade {
    /// The project of the timeline.
    pub session: SessionId,
    /// The window it is in.
    pub window: WindowId,
    /// Where it is on the screen.
    pub outline: Outline,
    /// Its number, from 1; no other selection gets it.
    pub number: u64,
}

/// A selection whose picture the app is to report or copy: as if it was drawn in the window and that entry chosen.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaWanted {
    /// The project of the timeline.
    pub session: SessionId,
    /// The window it is in; for an [AreaMade], the one it was made in.
    pub window: WindowId,
    /// Where it is on the screen; for an [AreaMade], where it was at the release.
    pub outline: Outline,
    /// The number of its [AreaMade]; 0, which none has, when no release made it: the keyboard or an agent did.
    pub number: u64,
    /// [Choice::Report] or [Choice::CopyPicture].
    pub choice: Choice,
}

/// Whose the one selection of the app is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sole {
    /// Of the timelines on this clock, which select together.
    Timelines(ClockKey),
    /// An area of a window.
    Area,
}

/// A drawing the timelines of its window may take.
struct Offered {
    window: WindowId,
    outline: Outline,
    /// Whether it is the first since its tool was taken, whose menu opens.
    is_first: bool,
    /// The pass of the window it was offered in.
    pass: u64,
    is_taken: bool,
}

/// What the app and the timelines of all windows tell each other of drawings and selections.
#[derive(Default)]
struct Board {
    offered: Option<Offered>,
    sole: Option<Sole>,
    /// Whether a timeline's selection ended the app's area, until the app took it.
    has_ended_area: bool,
    host: HostOffer,
    agent: Option<(SessionId, HandOver)>,
    area: Option<AreaWanted>,
    /// The newest selection made at a release, until the app took it.
    made: Option<AreaMade>,
    /// The number given last.
    last: u64,
}

impl Board {
    /// Tells the app of a selection made on a timeline of `session` in `window`, where `outline` is.
    fn make(&mut self, (session, window): (SessionId, WindowId), outline: Outline) -> AreaMade {
        self.last += 1;
        let made = AreaMade { session, window, outline, number: self.last };
        self.made = Some(made.clone());
        made
    }
}

/// Offers what the person drew in `window` to the timelines there. The one on whose lanes it lies whole selects it;
/// [drawing_taken] tells. Its menu opens with it when it `is_first` since its tool was taken ([tools::is_fresh], asked
/// before [tools::ended]).
pub fn offer_drawing(ctx: &egui::Context, window: WindowId, (outline, is_first): (&Outline, bool)) {
    let across = Across::of(ctx);
    let pass = across.passes(ctx, &[window]).first().map(|(_, pass)| *pass);
    let offered = pass.map(|pass| Offered {
        window,
        outline: outline.clone(),
        is_first,
        pass,
        is_taken: false,
    });
    across.change(|board: &mut Board| board.offered = offered);
    across.wake_window(window);
    ctx.request_repaint();
}

/// Whether the drawing of [offer_drawing] became a timeline's selection, which shows its own menu. `None` until the
/// window drew again. `Some(false)`, also for a closed window or one without a timeline: the drawing is the app's, and
/// the timelines let their selections go.
pub fn drawing_taken(ctx: &egui::Context) -> Option<bool> {
    let across = Across::of(ctx);
    let offered = across.show(ctx, |board: &mut Board| board.offered.as_ref().map(|o| (o.window, o.pass, o.is_taken)));
    let Some((window, pass, is_taken)) = offered else {
        return Some(false);
    };
    let now = across.passes(ctx, &[window]).first().map(|(_, now)| *now);
    if !is_taken && now.is_some_and(|now| now < pass.saturating_add(DECIDED_AFTER)) {
        across.wake_window(window);
        ctx.request_repaint();
        return None;
    }
    across.change(|board: &mut Board| {
        board.offered = None;
        if !is_taken {
            board.sole = Some(Sole::Area);
            board.has_ended_area = false;
        }
    });
    Some(is_taken)
}

/// Whether a selection on a timeline of any window became the only one since the app's area was drawn, once: the area is
/// to go.
pub fn selected_elsewhere(ctx: &egui::Context) -> bool {
    Across::of(ctx).show(ctx, |board: &mut Board| core::mem::take(&mut board.has_ended_area))
}

/// Says what the app does with a selection of a timeline; the entries it cannot follow are off with the reason. Called
/// each frame; until then all of them are off.
pub fn offer_on_selections(ctx: &egui::Context, host: HostOffer) {
    let across = Across::of(ctx);
    if across.with(|board: &mut Board| board.host != host) {
        across.change(|board: &mut Board| board.host = host);
    }
}

/// The selection an agent is to be started for, once: its project and what the agent gets when its prompt is ready.
pub fn take_agent_wanted(ctx: &egui::Context) -> Option<(SessionId, HandOver)> {
    Across::of(ctx).show(ctx, |board: &mut Board| board.agent.take())
}

/// The selection a release just made on a timeline of any window, once.
pub fn take_area_made(ctx: &egui::Context) -> Option<AreaMade> {
    Across::of(ctx).show(ctx, |board: &mut Board| board.made.take())
}

/// The selection whose picture is to be reported or copied, once.
pub fn take_area_wanted(ctx: &egui::Context) -> Option<AreaWanted> {
    Across::of(ctx).show(ctx, |board: &mut Board| board.area.take())
}

/// What a timeline keeps of its selection from frame to frame.
#[derive(Default)]
pub(crate) struct Own {
    /// The selection as the last frame left it.
    before: Option<Selection>,
    /// Where a drag that may select began on the lanes, and the selection then.
    press: Option<(Pos2, Selection)>,
    /// A drawing taken, whose selection shows from the next frame on, and whether it opens the menu.
    taken: Option<(AreaMade, bool)>,
    /// The selection a release made, while it stays, and what the app was told of it.
    made: Option<(Selection, AreaMade)>,
    path: Option<Path>,
    menu: Option<OpenMenu>,
}

/// The menu open beside a selection. It stays where it opened: lanes that move under it take it neither along nor away.
struct OpenMenu {
    of: Selection,
    /// What the selection is, in one line.
    head: String,
    /// Where the selection was on the screen.
    beside: Rect,
}

/// The line a selection was drawn with, right while the selection and the time and lanes on the screen stay.
struct Path {
    outline: Outline,
    selection: Selection,
    window: Window,
    lanes: Option<Rect>,
}

/// Before the timeline `drawn` draws in `ui`: shows the menu beside the selection and does what was chosen there, ends a
/// selection when another was made elsewhere, and gives the right-click menu its entries. The menu comes first, so Escape
/// closes it and not the selection too.
pub(crate) fn prepare(ui: &Ui, commands: &Commands, drawn: &mut Drawn) {
    let ctx = ui.ctx();
    if let Some(choice) = beside(ctx, commands, drawn) {
        act(ctx, commands, drawn, choice);
    }
    let (host, sole) = Across::of(ctx).show(ctx, |board: &mut Board| (board.host.clone(), board.sole));
    let mine = Sole::Timelines(drawn.view.clock().key());
    let selection = drawn.view.selection();
    let is_old = drawn.own.before.as_ref().is_none_or(|before| before == selection);
    if sole.is_some_and(|sole| sole != mine) && is_old && !selection.is_empty() {
        drawn.view.select(Selection::default());
    }
    let marker = crate::marks::on_selection(ctx, commands);
    let (commands, is_shown) = (commands.clone(), has_picture(ctx, drawn));
    drawn.timeline.set_comment_entries(Some(Box::new(move |selection| {
        let entries = menu::entries(&offer(&commands, selection, (&host, is_shown)));
        entries.into_iter().map(action).chain([marker(selection)]).collect()
    })));
}

/// After the timeline `drawn` drew in `ui`: takes a drawing offered, opens the menu for the first one of a tool and does
/// what was `picked` on a right click. Another entry's id comes back.
pub(crate) fn follow(ui: &Ui, commands: &Commands, drawn: &mut Drawn, picked: Option<String>) -> Option<String> {
    let ctx = ui.ctx();
    if let Some((made, opens_menu)) = drawn.own.taken.take() {
        let selection = drawn.view.selection().clone();
        drawn.own.made = Some((selection.clone(), made.clone()));
        drawn.own.path = Some(Path {
            outline: made.outline,
            selection,
            window: drawn.view.window(),
            lanes: drawn.timeline.bodies_rect(),
        });
        if opens_menu {
            open_menu((ctx, commands), drawn);
        }
    }
    if has_drawn(ui, drawn) {
        let place = (commands.focused(), WindowId::of(ctx));
        let made = outline_of(ctx, drawn).map(|outline| Across::of(ctx).change(|board: &mut Board| board.make(place, outline)));
        drawn.own.made = made.map(|made| (drawn.view.selection().clone(), made));
        if tools::is_fresh(ctx) {
            tools::used(ctx);
            open_menu((ctx, commands), drawn);
        }
    }
    claim(ctx, drawn);
    take_offered(ui, commands, drawn);
    let Some(choice) = picked.as_deref().and_then(Choice::of_id) else {
        return picked;
    };
    act(ctx, commands, drawn, choice);
    None
}

/// Opens the menu beside the selection of `drawn`, from the next frame on.
fn open_menu((ctx, commands): (&egui::Context, &Commands), drawn: &mut Drawn) {
    let Some(outline) = outline_of(ctx, drawn) else { return };
    // said once: it counts the items
    let what = selected(drawn).and_then(|(tracks, span)| handed(commands, (&tracks, Some(span))));
    let head = what.map_or_else(|_| HEAD.to_owned(), |what| what.what);
    drawn.own.menu = Some(OpenMenu {
        of: drawn.view.selection().clone(),
        head,
        beside: outline.bounds(),
    });
    ctx.request_repaint();
}

/// Whether a drag of this frame's release selected something new on the lanes with the timeline's own tool. One that
/// began on the selected span moved it.
fn has_drawn(ui: &Ui, drawn: &mut Drawn) -> bool {
    let ctx = ui.ctx();
    let (is_pressed, is_released, at) = ctx.input(|input| {
        let pointer = &input.pointer;
        (pointer.primary_pressed(), pointer.primary_released(), pointer.latest_pos())
    });
    if is_pressed {
        let is_on_lanes = |at: &Pos2| {
            let is_on = |own: OwnLane| drawn.timeline.lane_rect(own.lane).is_some_and(|lane: Rect| lane.contains(*at));
            is_over(ui, *at) && own_lanes(&drawn.timeline).any(is_on) && grabbed(ctx, (drawn, *at)).is_none()
        };
        let press = at.filter(is_on_lanes).zip(drawn.own.before.clone());
        drawn.own.press = press;
    }
    if !is_released {
        return false;
    }
    let selection = drawn.view.selection();
    let is_new = |(from, before): (Pos2, Selection)| at.is_some_and(|at| from.distance(at) >= DRAG_MIN) && before != *selection;
    drawn.own.press.take().is_some_and(is_new) && !selection.is_empty()
}

/// Whether `at` is on what `ui` shows, under nothing but a tooltip or the drawing itself.
fn is_over(ui: &Ui, at: Pos2) -> bool {
    let is_own = |layer: egui::LayerId| layer == ui.layer_id() || layer.order == egui::Order::Tooltip;
    ui.clip_rect().contains(at) && ui.ctx().layer_id_at(at).is_none_or(is_own)
}

/// Makes a selection new in this frame the only one of the app.
fn claim(ctx: &egui::Context, drawn: &mut Drawn) {
    let selection = drawn.view.selection();
    let is_new = drawn.own.before.as_ref().is_some_and(|before| before != selection);
    let (across, mine) = (Across::of(ctx), Some(Sole::Timelines(drawn.view.clock().key())));
    if is_new && !selection.is_empty() && across.with(|board: &mut Board| board.sole != mine) {
        across.change(|board: &mut Board| {
            board.has_ended_area |= board.sole == Some(Sole::Area);
            board.sole = mine;
        });
    }
    drawn.own.before = Some(selection.clone());
    // the same span selected again later is another selection
    drawn.own.made.take_if(|(of, _)| of != selection);
}

/// Selects the drawing offered in the window of `ui` when it lies whole on the lanes of `drawn`.
fn take_offered(ui: &Ui, commands: &Commands, drawn: &mut Drawn) {
    let ctx = ui.ctx();
    let (across, here) = (Across::of(ctx), WindowId::of(ctx));
    let is_here = |offered: &&Offered| offered.window == here && !offered.is_taken;
    let offered =
        across.with(|board: &mut Board| board.offered.as_ref().filter(is_here).map(|offered| (offered.outline.clone(), offered.is_first)));
    let Some((outline, is_first)) = offered else { return };
    let Some(shape) = shape_on(ui, &drawn.timeline, &outline) else {
        return;
    };
    let session = commands.focused();
    let made = across.change(|board: &mut Board| {
        board.offered.as_mut().filter(|offered| !offered.is_taken)?.is_taken = true;
        Some(board.make((session, here), outline))
    });
    if let Some(made) = made {
        drawn.timeline.select_shape(shape);
        drawn.own.taken = Some((made, is_first));
        ctx.request_repaint();
    }
}

/// The shape `outline` is on the lanes of `timeline`; `None` when a part of it is beside them or under another window.
fn shape_on(ui: &Ui, timeline: &Timeline, outline: &Outline) -> Option<Shape> {
    if !outline.points().iter().all(|at| is_over(ui, *at)) {
        return None;
    }
    let over = match outline.tool {
        Tool::Rectangle => {
            let corners = Rect::from_points(outline.points());
            timeline.path_shape(ShapeKind::Rect, &[corners.min, corners.max])
        }
        Tool::Lasso => timeline.path_shape(ShapeKind::Lasso, outline.points()),
        Tool::Stroke => timeline.path_shape(ShapeKind::Stroke, outline.points()),
    };
    match over {
        Ok(PathOver::Lanes(shape)) => Some(shape),
        // a time past the end of the clock is on no lane
        Ok(PathOver::Partly(_) | PathOver::Nothing) | Err(_) => None,
    }
}

/// Shows the menu beside the selection while it is open; what was chosen in it.
fn beside(ctx: &egui::Context, commands: &Commands, drawn: &mut Drawn) -> Option<Choice> {
    let selection = drawn.view.selection();
    let open = drawn.own.menu.take().filter(|open| open.of == *selection)?;
    let is_shown = has_picture(ctx, drawn);
    let host = Across::of(ctx).with(|board: &mut Board| board.host.clone());
    match menu::beside(ctx, open.beside, &open.head, &offer(commands, selection, (&host, is_shown))) {
        None => {
            drawn.own.menu = Some(open);
            None
        }
        Some(MenuEnd::Closed) => None,
        Some(MenuEnd::Chosen(choice)) => Some(choice),
    }
}

/// What can be done with `selection`, by what the app does and whether it is on the screen.
fn offer(commands: &Commands, selection: &Selection, (host, is_shown): (&HostOffer, bool)) -> Offer {
    let shown = if is_shown { Ok(()) } else { Err(NOT_SHOWN.to_owned()) };
    let is_signed = commands.actors().me(Connection::LOCAL).is_ok();
    Offer {
        agents: agents(commands, selection, host),
        comment: if is_signed { Ok(()) } else { Err(NO_PERSON.to_owned()) },
        report: host.report.clone().and(shown.clone()),
        picture: host.picture.clone().and(shown),
    }
}

/// The agents that can get `selection`, none where the app can start one; else why no agent gets it.
fn agents(commands: &Commands, selection: &Selection, host: &HostOffer) -> Result<Vec<(TileId, String)>, String> {
    span_of(selection).ok_or_else(|| NO_SPAN.to_owned())?;
    let agents = commands.agents_here();
    if agents.is_empty() {
        host.start_agent.clone()?;
    }
    Ok(agents)
}

/// The time `selection` covers; `None` for items alone and for an instant.
fn span_of(selection: &Selection) -> Option<TimeRange> {
    selection.range().and_then(session_span).filter(|span| span.start < span.end)
}

/// `entry` in the timeline's own menu.
fn action(entry: menu::Entry) -> LaneAction {
    LaneAction {
        id: entry.choice.id(),
        label: entry.label,
        hover: entry.about,
        off: entry.off,
        menu: entry.menu.map(str::to_owned).into_iter().collect(),
        ..LaneAction::default()
    }
}

/// Does `choice` with the selection of `drawn`, or tells in a notice why not.
fn act(ctx: &egui::Context, commands: &Commands, drawn: &mut Drawn, choice: Choice) {
    let done = match choice {
        Choice::Give(tile) => {
            let given = selected(drawn).and_then(|(tracks, span)| hand(commands, tile, (&tracks, Some(span))));
            return tell(ctx, given);
        }
        Choice::Comment => {
            let is_open = drawn.timeline.comment_on_selection(ctx);
            is_open.then_some(()).ok_or_else(|| NO_COMMENTS.to_owned())
        }
        Choice::StartAgent => {
            let what = selected(drawn).and_then(|(tracks, span)| handed(commands, (&tracks, Some(span))));
            what.map(|what| Across::of(ctx).change(|board: &mut Board| board.agent = Some((commands.focused(), what))))
        }
        Choice::Report | Choice::CopyPicture => {
            let now = |outline| (commands.focused(), WindowId::of(ctx), outline, 0);
            let made = made_of(drawn).cloned().map(|made| (made.session, made.window, made.outline, made.number));
            let made = made.or_else(|| outline_of(ctx, drawn).map(now)).ok_or_else(|| NOT_SHOWN.to_owned());
            let wanted = made.map(|(session, window, outline, number)| AreaWanted { session, window, outline, number, choice });
            wanted.map(|wanted| Across::of(ctx).change(|board: &mut Board| board.area = Some(wanted)))
        }
    };
    match done {
        Ok(()) => ctx.request_repaint(),
        Err(why) => sw_panels::notice::raise(ctx, NOT_DONE, why),
    }
}

/// The lanes and the time selected in `drawn`; the reason when there is no time.
fn selected(drawn: &Drawn) -> Result<(Vec<TrackId>, TimeRange), String> {
    let selection = drawn.view.selection();
    let span = span_of(selection).ok_or_else(|| NO_SPAN.to_owned())?;
    Ok((shown_of(&drawn.timeline, |track| selection.covers(track)), span))
}

/// What the app was told of the selection of `drawn` at the release that made it.
fn made_of(drawn: &Drawn) -> Option<&AreaMade> {
    drawn.own.made.as_ref().filter(|(of, _)| of == drawn.view.selection()).map(|(_, made)| made)
}

/// Whether the app can have a picture of the selection of `drawn`: from its release, or of what shows now.
fn has_picture(ctx: &egui::Context, drawn: &Drawn) -> bool {
    made_of(drawn).is_some() || outline_of(ctx, drawn).is_some()
}

/// Where the selection of `drawn` is on the screen: the line it was drawn with while nothing moved since, else a
/// rectangle around its time on its lanes.
fn outline_of(ctx: &egui::Context, drawn: &Drawn) -> Option<Outline> {
    let is_right = |path: &&Path| {
        let is_still = path.window == drawn.view.window() && path.lanes == drawn.timeline.bodies_rect();
        is_still && path.selection == *drawn.view.selection()
    };
    if let Some(path) = drawn.own.path.as_ref().filter(is_right) {
        return Some(path.outline.clone());
    }
    let area = selected_area(drawn)?;
    Outline::new(ctx.viewport_id(), Tool::Rectangle, &[area.min, area.max])
}

/// The rectangle around the selected time on the lanes selected; `None` when it is not on the screen.
fn selected_area(drawn: &Drawn) -> Option<Rect> {
    let (selection, area) = (drawn.view.selection(), drawn.lanes_area);
    let range = selection.range()?;
    let lanes = own_lanes(&drawn.timeline).filter(|own| selection.covers(own.track));
    let lanes = lanes.filter_map(|own| drawn.timeline.lane_rect(own.lane)).reduce(Rect::union)?.intersect(area);
    let orientation = drawn.layout.arrangement.orientation;
    let len = match orientation {
        Orientation::Horizontal => area.width(),
        Orientation::Vertical => area.height(),
    };
    let [from, to] = [range.start(), range.end()].map(|tick| along(&drawn.view, len, tick));
    let (from, to) = (from?, to?);
    let shown = match orientation {
        Orientation::Horizontal => Rect::from_x_y_ranges(area.left() + from..=area.left() + to, lanes.y_range()),
        Orientation::Vertical => Rect::from_x_y_ranges(lanes.x_range(), area.top() + from..=area.top() + to),
    };
    shown.is_positive().then_some(shown)
}

/// How far along lanes `len` points long `view` shows `tick`, held to their ends.
fn along(view: &ViewState, len: f32, tick: Tick) -> Option<f32> {
    let px = view.px_at_tick(tick, Viewport::new(f64::from(len))?).ok()?;
    Some((px as f32).clamp(0.0, len))
}

#[cfg(test)]
mod tests {
    use super::{AreaWanted, Board, HostOffer, drawing_taken, offer_drawing, take_area_wanted};
    use egui::{Context, RawInput, ViewportId, pos2};
    use sw_across::{Across, WindowId};
    use sw_api_types::SessionId;
    use sw_areas_ui::menu::Choice;
    use ve_picture::{Outline, Tool};

    fn drawn() -> Outline {
        Outline::new(ViewportId::ROOT, Tool::Rectangle, &[pos2(10.0, 10.0), pos2(90.0, 60.0)]).expect("a drag")
    }

    /// A frame of a window without a timeline, which asks for the answer at its start.
    fn frame(ctx: &Context) -> Option<bool> {
        let mut answer = None;
        let mut output = ctx.run_ui(RawInput::default(), |ui| answer = drawing_taken(ui.ctx()));
        output.textures_delta.clear();
        answer
    }

    #[test]
    fn a_drawing_in_a_window_without_a_timeline_is_the_apps_after_a_whole_frame() {
        let ctx = Context::default();
        frame(&ctx);
        offer_drawing(&ctx, WindowId::of(&ctx), (&drawn(), true));
        assert_eq!(frame(&ctx), None, "a timeline of this frame may draw after the question");
        let answers: Vec<_> = (0..2).map(|_| frame(&ctx)).collect();
        assert!(answers.contains(&Some(false)), "{answers:?}");
    }

    #[test]
    fn a_drawing_in_a_closed_window_is_the_apps_at_once() {
        let ctx = Context::default();
        frame(&ctx);
        offer_drawing(&ctx, WindowId::at(&ctx, ViewportId::from_hash_of("closed")), (&drawn(), true));
        assert_eq!(drawing_taken(&ctx), Some(false));
    }

    #[test]
    fn what_the_app_is_to_do_is_taken_once() {
        let ctx = Context::default();
        let wanted = AreaWanted {
            session: SessionId(3),
            window: WindowId::of(&ctx),
            outline: drawn(),
            number: 1,
            choice: Choice::Report,
        };
        Across::of(&ctx).change(|board: &mut Board| board.area = Some(wanted.clone()));
        assert_eq!(take_area_wanted(&ctx), Some(wanted));
        assert_eq!(take_area_wanted(&ctx), None);
    }

    #[test]
    fn the_app_does_nothing_until_it_says_so() {
        let host = HostOffer::default();
        assert!([host.start_agent, host.report, host.picture].iter().all(Result::is_err));
    }
}
