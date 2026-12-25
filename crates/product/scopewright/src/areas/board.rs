//! What the windows of the app share about the drawings of the person: each draws its own part of it ([`super::over`]),
//! and the main window follows it.

use eframe::egui;
use egui::{ColorImage, Context, Id, Rect};
use sw_across::{Across, WindowId};
use sw_agent::TileId;
use sw_api::sw_api_types::{SessionId, TargetOwned};
use sw_api::sw_view_api::LinkId;
use sw_areas_ui::comment::Composer;
use sw_areas_ui::menu::{Choice, Offer};
use sw_commands::{AreaHold, Commands};
use sw_panels::Api;
use sw_timeline_ui::TimeAsk;
use ve_picture::{Drawing, Drawn, Ended, Outline, Place, Question};
use ww_si::{Count, units};

use super::wait::WaitId;
use crate::context::{self, Under};
use crate::scene::{self, Ground, Shown};

/// Most outlines agents got on the windows: past it the oldest go. As many areas are kept.
const MARKS_MAX: usize = sw_api::sw_areas_api::AREAS_MAX;

/// Most notices on their way to their windows: past it the oldest go.
const NOTES_MAX: usize = 16;

/// Most frames of the app a tile brought to the front may take to be drawn before the keyboard stays where it is.
const KEYS_FRAMES_MAX: Count<units::Frame, u8> = Count::new(30);

/// Where a drawing is on the screen.
#[derive(Clone)]
pub(super) struct Spot {
    /// The window it was drawn in.
    pub(super) window: WindowId,
    /// The line.
    pub(super) outline: Outline,
    /// What it was drawn on.
    pub(super) ground: Ground,
}

/// An area an agent got, as its outline stays on the window until the message is sent.
#[derive(Clone)]
pub(super) struct Mark {
    /// The project of its link.
    pub(super) session: SessionId,
    /// Its link.
    pub(super) link: LinkId,
    /// What the link leads to, as the chips of it do.
    pub(super) target: TargetOwned,
    /// The tile of the agent that got it.
    pub(super) tile: TileId,
    pub(super) spot: Spot,
}

/// A drawing, told from those before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DrawingId(pub(super) u64);

/// The drawing just made, as its window shows it.
#[derive(Clone)]
pub(super) struct Picked {
    pub(super) id: DrawingId,
    pub(super) spot: Spot,
    /// What was picked, in one line.
    pub(super) head: String,
    /// What can be done with it now.
    pub(super) offer: Offer,
    /// Its menu is open.
    pub(super) has_menu: bool,
}

/// What the person did with the drawing just made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Did {
    /// Took an entry of its menu.
    Chose(Choice),
    /// Closed the menu, or opened it again.
    Menu { is_open: bool },
    /// Let go of the drawing.
    Ended,
}

/// A notice for the window it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Note {
    pub(super) title: &'static str,
    pub(super) why: String,
}

/// A drawing the app has yet to take up.
pub(super) struct Fresh {
    pub(super) window: WindowId,
    pub(super) outline: Outline,
    /// It is the first since the person took the tool: its menu opens by itself.
    pub(super) is_first: bool,
}

/// The keyboard on its way to the tile of an agent.
struct Keys {
    tile: TileId,
    /// The frames of the app it still waits for the tile.
    frames: Count<units::Frame, u8>,
}

/// What the widgets of a window are asked about the drawing just made there.
enum Asked {
    /// The window asks them in its next frame.
    Wanted(WindowId, Outline),
    /// They answer in the frames to come.
    Waiting(WindowId, Question),
    /// They answered.
    Told(Under),
}

impl Asked {
    /// Asks the widgets of the window `ctx` draws about `outline`.
    fn of(ctx: &Context, outline: &Outline) -> Self {
        match context::ask(ctx, outline) {
            Some(question) => Self::Waiting(WindowId::of(ctx), question),
            None => Self::Told(Under::default()),
        }
    }

    /// The window that has yet to answer.
    fn window(&self) -> Option<WindowId> {
        match self {
            Self::Wanted(window, _) | Self::Waiting(window, _) => Some(*window),
            Self::Told(_) => None,
        }
    }
}

/// The comment being written.
struct Writing {
    window: WindowId,
    /// The project it is saved in: the composer rests while its window shows another.
    session: SessionId,
    /// The commands of that window.
    commands: Commands,
    /// `None` while the window draws it.
    composer: Option<Composer>,
}

/// What the windows of the app share about the drawings.
#[derive(Default)]
pub(super) struct Board {
    commands: Option<Commands>,
    marks: Vec<Mark>,
    /// The areas that wait for an agent.
    waits: Vec<(WaitId, Spot)>,
    /// Those the person no longer wants to wait.
    stopped: Vec<WaitId>,
    picked: Option<Picked>,
    did: Option<(DrawingId, Did)>,
    keys: Option<Keys>,
    notes: Vec<(WindowId, Note)>,
    /// The drawing just made, until the app takes it up.
    drawn: Option<Fresh>,
    asked: Option<Asked>,
    writing: Option<Writing>,
    /// A picture on its way to the clipboard, from the window it was drawn in.
    copied: Option<(WindowId, ColorImage)>,
    /// The armed tool, one for all windows.
    drawing: Drawing,
}

/// Runs `with` on the board of the app of `ctx`.
pub(super) fn with_board<T>(ctx: &Context, with: impl FnOnce(&mut Board) -> T) -> T {
    Across::of(ctx).with(with)
}

/// The commands of the app of `ctx`.
pub(crate) fn commands(ctx: &Context) -> Option<Commands> {
    with_board(ctx, |board| board.commands.clone())
}

/// The windows of the app of `ctx` show the areas of `commands` from now on.
pub(crate) fn use_commands(ctx: &Context, commands: Commands) {
    with_board(ctx, |board| board.commands = Some(commands));
}

/// Makes the window of `ctx` one of those that share the armed tool, and takes up what was drawn there. Called at the
/// start of each window's frame.
pub(crate) fn follow_drawing(ctx: &Context) {
    let joined = Id::new("sw.areas.joined");
    if !ctx.data_mut(|data| core::mem::replace(data.get_temp_mut_or_default::<bool>(joined), true)) {
        let (across, here) = (Across::of(ctx), WindowId::of(ctx));
        let drawing = with_board(ctx, |board| board.drawing.clone());
        drawing.join(ctx, move || across.wake_window(here));
    }
    let Some(ended) = ve_picture::tool_ended(ctx) else { return };
    // read before the tool hears of its end
    let is_first = sw_areas_ui::tools::is_fresh(ctx);
    sw_areas_ui::tools::ended(ctx, &ended);
    if let Ended::Drawn(Drawn { outline, .. }) = ended {
        let window = WindowId::at(ctx, outline.window);
        // the widgets are asked now: what the person saw is kept, whatever the tiles show later
        let asked = Asked::of(ctx, &outline);
        sw_timeline_ui::offer_drawing(ctx, window, (&outline, is_first));
        with_board(ctx, |board| {
            board.asked = Some(asked);
            board.drawn = Some(Fresh { window, outline, is_first });
        });
        Across::of(ctx).wake_all();
    }
}

/// Has the widgets of `window` asked about `outline`, which the person did not draw just now.
pub(super) fn want_told(ctx: &Context, window: WindowId, outline: Outline) {
    with_board(ctx, |board| board.asked = Some(Asked::Wanted(window, outline)));
    Across::of(ctx).wake_window(window);
}

/// Asks the widgets of the window `ctx` draws, `shown`, about the drawing made there, and takes their answers.
pub(super) fn follow_asked(ctx: &Context, shown: &Shown) {
    let own = WindowId::of(ctx);
    let mine = |asked: &mut Asked| asked.window() == Some(own);
    // out of the board meanwhile: the widgets are asked without its lock
    let Some(asked) = with_board(ctx, |board| board.asked.take_if(mine)) else {
        return;
    };
    let asked = match asked {
        Asked::Wanted(_, outline) => Asked::of(ctx, &outline),
        Asked::Waiting(window, question) => {
            context::told(ctx, question, &shown.tiles).map_or_else(|| Asked::Waiting(window, question), Asked::Told)
        }
        Asked::Told(under) => Asked::Told(under),
    };
    let is_told = asked.window().is_none();
    with_board(ctx, |board| {
        // a drawing made meanwhile asked anew
        board.asked.get_or_insert(asked);
    });
    if is_told {
        Across::of(ctx).change(|_: &mut Followed| ());
    } else {
        ctx.request_repaint();
    }
}

/// The drawing made since the last call.
pub(super) fn take_drawn(ctx: &Context) -> Option<Fresh> {
    with_board(ctx, |board| board.drawn.take())
}

/// What the widgets under the drawing just made told, once they did; given once. Those of a window that is not among
/// `open` tell nothing more.
pub(super) fn take_told(ctx: &Context, open: &[WindowId]) -> Option<Under> {
    with_board(ctx, |board| {
        let is_over = |asked: &mut Asked| asked.window().is_none_or(|window| !open.contains(&window));
        match board.asked.take_if(is_over)? {
            Asked::Told(under) => Some(under),
            Asked::Wanted(..) | Asked::Waiting(..) => Some(Under::default()),
        }
    })
}

/// Lets go of what is over: the outline of an area that was dropped or whose agent ended, and the keyboard's way to a
/// tile no window shows. Called once a frame of the main window.
pub(super) fn follow_marks(ctx: &Context) {
    let (commands, links) = with_board(ctx, |board| {
        board.keys.take_if(|keys| keys.frames == Count::new(0));
        if let Some(keys) = &mut board.keys {
            keys.frames = keys.frames.saturating_sub(Count::new(1));
            ctx.request_repaint();
        }
        let links: Vec<_> = board.marks.iter().map(|mark| (mark.session, mark.link, mark.tile)).collect();
        (board.commands.clone(), links)
    });
    let Some(commands) = commands.filter(|_| !links.is_empty()) else {
        return;
    };
    let seats = commands.agents().seats();
    let is_over = |&(session, link, tile): &(SessionId, LinkId, TileId)| {
        !commands.keeps_area(session, link) || !seats.iter().any(|seat| seat.tile == tile)
    };
    let over: Vec<_> = links.into_iter().filter(is_over).collect();
    if !over.is_empty() {
        with_board(ctx, |board| board.marks.retain(|mark| !over.contains(&(mark.session, mark.link, mark.tile))));
    }
}

/// Puts the outline of the area `mark`, just given, on its window.
pub(super) fn add_mark(ctx: &Context, mark: Mark) {
    with_board(ctx, |board| {
        board.marks.push(mark);
        let over = board.marks.len().saturating_sub(MARKS_MAX);
        board.marks.drain(..over);
    });
    Across::of(ctx).wake_all();
}

/// Sends the keyboard to the agent in `tile`.
pub(super) fn send_keys(ctx: &Context, tile: TileId) {
    with_board(ctx, |board| board.keys = Some(Keys { tile, frames: KEYS_FRAMES_MAX }));
    Across::of(ctx).wake_all();
}

/// Shows `waits`, the areas that wait for an agent, in place of those shown before.
pub(super) fn show_waits(ctx: &Context, waits: Vec<(WaitId, Spot)>) {
    let is_changed = with_board(ctx, |board| {
        let is_changed = !board.waits.iter().map(|(id, _)| id).eq(waits.iter().map(|(id, _)| id));
        board.waits = waits;
        is_changed
    });
    if is_changed {
        Across::of(ctx).wake_all();
    }
}

/// The waits the person stopped since the last call.
pub(super) fn take_stopped(ctx: &Context) -> Vec<WaitId> {
    with_board(ctx, |board| std::mem::take(&mut board.stopped))
}

/// Shows `picked` with its menu, in place of the drawing shown before; `None` shows none.
pub(super) fn show_picked(ctx: &Context, picked: Option<Picked>) {
    let is_same = |a: &Picked, b: &Picked| (a.id, a.has_menu, &a.head, &a.offer) == (b.id, b.has_menu, &b.head, &b.offer);
    let shows = picked.as_ref().map(|picked| picked.spot.window);
    let shown = with_board(ctx, |board| {
        let is_kept = match (&board.picked, &picked) {
            (Some(old), Some(new)) => is_same(old, new),
            (None, None) => true,
            _ => false,
        };
        let old = core::mem::replace(&mut board.picked, picked);
        (!is_kept).then(|| old.map(|old| old.spot.window))
    });
    let Some(old) = shown else { return };
    for window in old.into_iter().chain(shows) {
        Across::of(ctx).wake_window(window);
    }
}

/// What the person did with the drawing `id` since the last call.
pub(super) fn take_did(ctx: &Context, id: Option<DrawingId>) -> Option<Did> {
    Across::of(ctx).show(ctx, |_: &mut Followed| ());
    let did = with_board(ctx, |board| board.did.take());
    did.filter(|(of, _)| Some(*of) == id).map(|(_, did)| did)
}

/// Tells `note` in `window`.
pub(super) fn tell(ctx: &Context, window: WindowId, note: Note) {
    with_board(ctx, |board| {
        board.notes.push((window, note));
        let over = board.notes.len().saturating_sub(NOTES_MAX);
        board.notes.drain(..over);
    });
    Across::of(ctx).wake_window(window);
}

/// Puts `image` on the clipboard, from `window`.
pub(super) fn copy(ctx: &Context, window: WindowId, image: ColorImage) {
    with_board(ctx, |board| board.copied = Some((window, image)));
    Across::of(ctx).wake_window(window);
}

/// Opens the composer of a comment on `area` of the project `session`, whose drawing is at `drawing` in `window`. It
/// asks `commands`, those of that window, through `api`.
pub(crate) fn write_comment(
    ctx: &Context,
    (window, session): (WindowId, SessionId),
    (area, drawing): (AreaHold, Rect),
    app: (Commands, Api),
) {
    let commands = app.0.clone();
    let composer = Some(Composer::new(area, drawing, app));
    with_board(ctx, |board| board.writing = Some(Writing { window, session, commands, composer }));
    Across::of(ctx).wake_window(window);
}

/// Whether the person writes a comment on an area.
pub(super) fn is_writing(ctx: &Context) -> bool {
    with_board(ctx, |board| board.writing.is_some())
}

/// Lets go of a comment whose window is not among `open` or whose project closed. Without one no timeline shows a time
/// for it. Called once a frame of the main window.
pub(super) fn follow_writing(ctx: &Context, open: &[WindowId]) {
    let of = with_board(ctx, |board| board.writing.as_ref().map(|writing| (writing.session, writing.commands.clone())));
    let has_project = of.is_some_and(|(session, commands)| commands.session_info(session).is_some());
    let is_writing = with_board(ctx, |board| {
        board.writing.take_if(|writing| !has_project || !open.contains(&writing.window));
        board.writing.is_some()
    });
    if !is_writing {
        sw_timeline_ui::ask_time(ctx, None);
    }
}

/// Draws the composer of the window `ctx` draws, if it has one. The composer is out of the board meanwhile: it asks the
/// app's commands, which no lock may wait for.
pub(super) fn draw_composer(ctx: &Context) {
    let own = WindowId::of(ctx);
    let here = with_board(ctx, |board| {
        let writing = board.writing.as_ref().filter(|writing| writing.window == own)?;
        Some((writing.session, writing.commands.clone()))
    });
    // a comment is saved in the project its window shows
    let Some(session) = here.and_then(|(session, commands)| (commands.focused() == session).then_some(session)) else {
        return;
    };
    let composer = with_board(ctx, |board| board.writing.as_mut().and_then(|writing| writing.composer.take()));
    let Some(mut composer) = composer else { return };
    // before the time is asked for again: what was picked ends the picking
    if let Some((_, at)) = sw_timeline_ui::take_time_picked(ctx).filter(|(of, _)| *of == session) {
        composer.pick(at);
    }
    let stays = composer.show(ctx);
    let ask = stays.then(|| TimeAsk { session, pin: composer.pin(), is_picking: composer.is_picking() });
    sw_timeline_ui::ask_time(ctx, ask);
    with_board(ctx, |board| match &mut board.writing {
        Some(writing) if stays => writing.composer = Some(composer),
        writing => *writing = None,
    });
}

/// What one window draws.
pub(super) struct Part {
    pub(super) commands: Commands,
    pub(super) marks: Vec<Mark>,
    pub(super) waits: Vec<(WaitId, Spot)>,
    pub(super) picked: Option<Picked>,
    pub(super) notes: Vec<Note>,
    pub(super) copied: Option<ColorImage>,
    /// The tile of this window the keyboard goes to.
    pub(super) keys: Option<TileId>,
    /// The agents' tiles of this window.
    pub(super) tiles: Vec<(TileId, Place)>,
}

/// What the person did in one window's frame.
#[derive(Default)]
pub(super) struct Done {
    /// The agent the person sent a message to: its outlines go.
    pub(super) sent: Option<TileId>,
    /// The links whose areas were dropped.
    pub(super) dropped: Vec<(SessionId, LinkId)>,
    /// The waits stopped.
    pub(super) stopped: Vec<WaitId>,
    /// What was done with the drawing just made.
    pub(super) did: Option<(DrawingId, Did)>,
}

impl Done {
    fn is_nothing(&self) -> bool {
        self.sent.is_none() && self.dropped.is_empty() && self.stopped.is_empty() && self.did.is_none()
    }
}

impl Board {
    /// How many notices are on their way.
    #[cfg(test)]
    pub(super) fn notes_told(&self) -> usize {
        self.notes.len()
    }

    /// What the window `shown` draws; what it is told once is taken.
    pub(super) fn part(&mut self, shown: &Shown) -> Option<Part> {
        let commands = self.commands.clone()?;
        let window = shown.id;
        let grounds: Vec<Ground> = shown.tiles.iter().filter_map(scene::Tile::ground).chain([shown.page]).collect();
        let tiles = shown.tiles.iter().filter_map(|tile| Some((tile.agent()?, tile.place?)));
        let tiles: Vec<(TileId, Place)> = tiles.collect();
        let is_here = |spot: &Spot| spot.window == window && grounds.contains(&spot.ground);
        let keys = self.keys.as_ref().map(|keys| keys.tile);
        let keys = keys.filter(|tile| tiles.iter().any(|(known, _)| known == tile));
        if keys.is_some() {
            self.keys = None;
        }
        Some(Part {
            commands,
            marks: self.marks.iter().filter(|mark| is_here(&mark.spot)).cloned().collect(),
            waits: self.waits.iter().filter(|(_, spot)| is_here(spot)).cloned().collect(),
            picked: self.picked.clone().filter(|picked| is_here(&picked.spot)),
            notes: self.notes.extract_if(.., |(known, _)| *known == window).map(|(_, note)| note).collect(),
            copied: self.copied.take_if(|(known, _)| *known == window).map(|(_, image)| image),
            keys,
            tiles,
        })
    }
}

/// Takes in what the person `done` in the window `ctx` draws, and wakes the main window for it.
pub(super) fn follow_done(ctx: &Context, done: Done) {
    if done.is_nothing() {
        return;
    }
    with_board(ctx, |board| {
        let Done { sent, dropped, stopped, did } = done;
        board.marks.retain(|mark| Some(mark.tile) != sent && !dropped.contains(&(mark.session, mark.link)));
        board.waits.retain(|(id, _)| !stopped.contains(id));
        board.stopped.extend(stopped);
        if let (Some((_, Did::Menu { is_open })), Some(picked)) = (did, &mut board.picked) {
            picked.has_menu = is_open;
        }
        board.did = did.or(board.did);
    });
    // the app follows it, in the main window's frame
    Across::of(ctx).change(|_: &mut Followed| ());
}

/// Wakes the main window for what the person did with a drawing in another one.
#[derive(Default)]
struct Followed;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, pos2};
    use ve_picture::{Arm, Tool};

    /// A frame of the window `ctx` that gets `events`.
    fn frame(ctx: &Context, events: Vec<Event>) {
        let mut drawn = ctx.run_ui(RawInput { events, ..RawInput::default() }, |ui| follow_drawing(ui.ctx()));
        drawn.textures_delta.clear();
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
        Event::PointerButton { pos, button, pressed, modifiers }
    }

    #[test]
    fn a_tool_armed_in_one_window_draws_in_another() {
        let across = Across::default();
        let [main, other] = [Context::default(), Context::default()];
        let _joined = [&main, &other].map(|ctx| across.join(ctx));
        frame(&main, Vec::new());
        frame(&other, Vec::new());

        ve_picture::arm_tool(&main, Arm::new(Tool::Lasso, "Draw"));
        assert!(ve_picture::armed_tool(&other).is_some(), "each window lets the person draw");
        let corners = [pos2(10.0, 10.0), pos2(90.0, 10.0), pos2(90.0, 90.0), pos2(10.0, 90.0)];
        frame(&other, vec![button(corners[0], true)]);
        frame(&other, corners.map(Event::PointerMoved).to_vec());
        frame(&other, vec![button(corners[3], false)]);

        let Fresh { window, .. } = take_drawn(&main).expect("the app takes it up");
        assert_eq!(window, WindowId::of(&other), "with the window it was drawn in");
        assert!(ve_picture::armed_tool(&main).is_none(), "it is over in each window");
    }

    #[test]
    fn what_was_done_with_an_earlier_drawing_is_not_done_with_the_next() {
        let across = Across::default();
        let ctx = Context::default();
        let _joined = across.join(&ctx);
        let did = Some((DrawingId(1), Did::Chose(Choice::CopyPicture)));
        follow_done(&ctx, Done { did, ..Done::default() });
        assert_eq!(take_did(&ctx, Some(DrawingId(2))), None);
        assert_eq!(take_did(&ctx, Some(DrawingId(1))), None, "it is not kept for later either");
        follow_done(&ctx, Done { did, ..Done::default() });
        assert_eq!(take_did(&ctx, Some(DrawingId(1))), Some(Did::Chose(Choice::CopyPicture)));
    }

    #[test]
    fn notices_on_their_way_are_bounded() {
        let across = Across::default();
        let ctx = Context::default();
        let _joined = across.join(&ctx);
        for at in 0..NOTES_MAX + 3 {
            tell(&ctx, WindowId::of(&ctx), Note { title: "Not given", why: at.to_string() });
        }
        let notes: Vec<String> = with_board(&ctx, |board| board.notes.iter().map(|(_, note)| note.why.clone()).collect());
        assert_eq!((notes.len(), notes[0].as_str()), (NOTES_MAX, "3"), "the oldest go");
    }
}
