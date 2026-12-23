//! The lasso (AI-34): the person draws around anything in any window, an agent gets it as a link on its prompt, and the
//! person types the question.
//!
//! Here is what every window draws of it: the outlines given, each with its link's number, and the question which agent
//! gets one. The windows share it through egui's context, as an OS window of a tile has nothing else in common with the
//! app. What becomes of a lasso is the app's part ([`crate::app`]).

use eframe::egui;
use egui::{Align2, Area, Context, Event, Frame, Id, Key, KeyboardShortcut, Modifiers, Order, Popup, Response, Ui, ViewportId};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_agent::TileId;
use sw_api::sw_api_types::{SessionId, TargetOwned};
use sw_api::sw_view_api::LinkId;
use sw_commands::Commands;
use ve_picture::{Outline, Place};
use ve_theme::{Tip, UiExt as _};
use ww_si::{Count, units};

/// What a window says at its top while the person can draw.
const HINT: &str = "Draw around what you ask an agent about. Esc cancels";

/// The key of the lasso, as [`crate::edit`] gives it to the menu.
const KEY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::CTRL.plus(Modifiers::SHIFT), Key::L);

/// The title of the notice about a lasso no agent got.
const NOT_GIVEN: &str = "The lasso was not given";

/// Most outlines on the windows: past it the oldest go. As many lassos are kept.
const MARKS_MAX: usize = sw_commands::LASSOS_MAX;

/// Most frames of the app a tile brought to the front may take to be drawn before the keyboard stays where it is.
const KEYS_FRAMES_MAX: Count<units::Frame, u8> = Count::new(30);

/// What an outline was drawn on, a tile where it is now or else a page: it is shown while that is.
pub(crate) type Ground = Id;

/// A lasso an agent got, as its outline stays on the window until the message is sent.
#[derive(Clone)]
pub(crate) struct Mark {
    /// The project of its link.
    pub(crate) session: SessionId,
    /// Its link.
    pub(crate) link: LinkId,
    /// What the link leads to, as the chips of it do.
    pub(crate) target: TargetOwned,
    /// The tile of the agent that got it.
    pub(crate) tile: TileId,
    /// The line.
    pub(crate) outline: Outline,
    /// What it was drawn on.
    pub(crate) ground: Ground,
}

/// The question which agent gets a lasso.
#[derive(Clone)]
pub(crate) struct Question {
    /// The lasso.
    pub(crate) outline: Outline,
    /// The agents of its project, each with its name.
    pub(crate) agents: Vec<(TileId, String)>,
    /// Why the last one picked did not get it.
    pub(crate) refused: Option<String>,
}

/// What the person answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    /// This agent gets it.
    Give(TileId),
    /// A tile to start an agent in opens; the question stays.
    Open,
    /// No agent gets it.
    Cancel,
}

/// The keyboard on its way to the tile of an agent.
struct Keys {
    tile: TileId,
    /// The frames of the app it still waits for the tile.
    frames: Count<units::Frame, u8>,
}

/// What the windows of the app share about its lassos.
#[derive(Default)]
pub(crate) struct Board {
    commands: Option<Commands>,
    marks: Vec<Mark>,
    question: Option<Question>,
    answer: Option<Answer>,
    keys: Option<Keys>,
    /// Where the tiles of the agents are on the screen.
    places: Vec<(TileId, Place)>,
    /// What the windows show.
    grounds: Vec<Ground>,
    /// What went wrong, for the window the lasso was drawn in.
    refused: Option<(ViewportId, String)>,
}

/// The board of the app of `ctx`.
fn board(ctx: &Context) -> Arc<Mutex<Board>> {
    ctx.data_mut(|data| data.get_temp_mut_or_default::<Arc<Mutex<Board>>>(Id::new("sw.lasso")).clone())
}

/// Runs `with` on the board of the app of `ctx`.
fn with_board<T>(ctx: &Context, with: impl FnOnce(&mut Board) -> T) -> T {
    let board = board(ctx);
    let mut board: MutexGuard<'_, Board> = board.lock().unwrap_or_else(PoisonError::into_inner);
    with(&mut board)
}

/// The windows of the app of `ctx` show the lassos of `commands` from now on.
pub(crate) fn use_commands(ctx: &Context, commands: Commands) {
    with_board(ctx, |board| board.commands = Some(commands));
}

/// Lets the person draw a lasso.
pub(crate) fn arm(ctx: &Context) {
    ve_picture::arm_lasso(ctx, HINT);
}

/// Whether anything of a lasso is on the windows, so they need to be told where the tiles are ([`follow`]).
pub(crate) fn is_used(ctx: &Context) -> bool {
    with_board(ctx, |board| !board.marks.is_empty() || board.keys.is_some())
}

/// Where the app's tiles and windows are in this frame: `places` of the agents' tiles, `grounds` that show. An
/// outline goes once its lasso is dropped or its agent ended.
pub(crate) fn follow(ctx: &Context, places: Vec<(TileId, Place)>, grounds: Vec<Ground>) {
    let (commands, links) = with_board(ctx, |board| {
        board.places = places;
        board.grounds = grounds;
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
        !commands.keeps_lasso(session, link) || !seats.iter().any(|seat| seat.tile == tile)
    };
    let over: Vec<_> = links.into_iter().filter(is_over).collect();
    if !over.is_empty() {
        with_board(ctx, |board| board.marks.retain(|mark| !over.contains(&(mark.session, mark.link, mark.tile))));
    }
}

/// The tile the keyboard is on its way to, with the window that shows it.
pub(crate) fn keys_window(ctx: &Context) -> Option<ViewportId> {
    with_board(ctx, |board| {
        let keys = board.keys.as_ref()?;
        Some(board.place(keys.tile)?.window)
    })
}

/// Puts the outline of the lasso `mark`, just given, on its window and sends the keyboard to its agent.
pub(crate) fn given(ctx: &Context, mark: Mark) {
    with_board(ctx, |board| {
        board.question = None;
        board.keys = Some(Keys { tile: mark.tile, frames: KEYS_FRAMES_MAX });
        board.marks.push(mark);
        let over = board.marks.len().saturating_sub(MARKS_MAX);
        board.marks.drain(..over);
    });
    ctx.request_repaint();
}

/// Asks `question` at its lasso, in place of the one asked before; `None` asks nothing more.
pub(crate) fn ask(ctx: &Context, question: Option<Question>) {
    let window = question.as_ref().map(|question| question.outline.window);
    with_board(ctx, |board| board.question = question);
    ctx.request_repaint_of(window.unwrap_or(ViewportId::ROOT));
}

/// What the person answered since the last call.
pub(crate) fn take_answer(ctx: &Context) -> Option<Answer> {
    with_board(ctx, |board| board.answer.take())
}

/// Tells in `window` why no agent got the lasso drawn there.
pub(crate) fn refuse(ctx: &Context, window: ViewportId, why: String) {
    with_board(ctx, |board| board.refused = Some((window, why)));
    ctx.request_repaint_of(window);
}

/// What one window draws.
struct Part {
    commands: Commands,
    marks: Vec<Mark>,
    question: Option<Question>,
    refused: Option<String>,
    /// The tile of this window the keyboard goes to.
    keys: Option<TileId>,
    /// The agents' tiles of this window.
    tiles: Vec<(TileId, Place)>,
}

impl Board {
    fn place(&self, tile: TileId) -> Option<&Place> {
        self.places.iter().find(|(known, _)| *known == tile).map(|(_, place)| place)
    }

    /// What `window` draws; what it is told once is taken.
    fn part(&mut self, window: ViewportId) -> Option<Part> {
        let commands = self.commands.clone()?;
        let is_here = |mark: &&Mark| mark.outline.window == window && self.grounds.contains(&mark.ground);
        let keys = self.keys.as_ref().map(|keys| keys.tile);
        let keys = keys.filter(|tile| self.place(*tile).is_some_and(|place| place.window == window));
        if keys.is_some() {
            self.keys = None;
        }
        Some(Part {
            commands,
            marks: self.marks.iter().filter(is_here).cloned().collect(),
            question: self.question.clone().filter(|question| question.outline.window == window),
            refused: self.refused.take_if(|(known, _)| *known == window).map(|(_, why)| why),
            keys,
            tiles: self.places.iter().filter(|(_, place)| place.window == window).copied().collect(),
        })
    }
}

/// [`over`] for the OS window of a tile, which has no menu and no keys of the shell: the lasso's key works there too.
pub(crate) fn over_tiles(ctx: &Context) {
    if ctx.input_mut(|input| input.consume_shortcut(&KEY)) {
        arm(ctx);
    }
    over(ctx);
}

/// Draws the lassos over the window `ctx` draws and follows what the person does with them there. Called once a frame of
/// each window, after its tiles.
pub(crate) fn over(ctx: &Context) {
    let window = ctx.viewport_id();
    let Some(part) = with_board(ctx, |board| board.part(window)) else {
        return;
    };
    if let Some(why) = part.refused {
        sw_panels::notice::raise(ctx, NOT_GIVEN, why);
    }
    if let Some(tile) = part.keys {
        sw_panels::carry::give_keys(ctx, tile);
    }
    let sent = sent_in(ctx, &part.tiles);
    let dropped = part.marks.iter().filter(|mark| draw(ctx, &part.commands, mark));
    let dropped: Vec<(SessionId, LinkId)> = dropped.map(|mark| (mark.session, mark.link)).collect();
    let answer = part.question.and_then(|question| ask_ui(ctx, &question));
    if sent.is_none() && dropped.is_empty() && answer.is_none() {
        return;
    }
    with_board(ctx, |board| {
        board.marks.retain(|mark| Some(mark.tile) != sent && !dropped.contains(&(mark.session, mark.link)));
        board.answer = answer.or(board.answer);
    });
    // the app follows the answer, in the main window's frame
    ctx.request_repaint_of(ViewportId::ROOT);
}

/// The tile among `tiles` whose agent the person sends a message now: Enter goes to its terminal.
fn sent_in(ctx: &Context, tiles: &[(TileId, Place)]) -> Option<TileId> {
    // the terminal took the event itself: what came in still has it
    let is_enter =
        |event: &Event| matches!(event, Event::Key { key: Key::Enter, pressed: true, repeat: false, modifiers, .. } if modifiers.is_none());
    if !ctx.input(|input| input.raw.events.iter().any(is_enter)) {
        return None;
    }
    let focused = ctx.memory(|memory| memory.focused()).and_then(|id| ctx.read_response(id))?;
    let at = focused.rect.center();
    tiles.iter().find(|(_, place)| place.rect.contains(at)).map(|(tile, _)| *tile)
}

/// Draws the outline of `mark`; whether the person dropped it.
fn draw(ctx: &Context, commands: &Commands, mark: &Mark) -> bool {
    let (session, target) = (mark.session, &mark.target);
    let name = format!("{}{}", sw_api::sw_view_api::LINK_PREFIX, mark.link.0);
    let is_lit = sw_timeline_ui::is_pointed(ctx, commands, (session, target));
    let shown = ve_picture::Mark::new(Id::new(("sw.lasso.mark", session.0, mark.link.0)), &mark.outline, &name).lit(is_lit);
    let shown = shown.show(ctx, |_, chip| {
        if chip.hovered() {
            sw_timeline_ui::point_at(ctx, commands, (session, target));
        }
        menu(&name, chip)
    });
    let is_dropped = shown.is_some_and(|shown| shown.inner);
    if is_dropped {
        commands.drop_lasso(session, mark.link);
    }
    is_dropped
}

/// The menu of the outline called `name` under its `chip`; whether the person drops the lasso.
fn menu(name: &str, chip: &Response) -> bool {
    let chip = Tip::new(name)
        .text("The lasso an agent got as this link. Its line goes once you send the message. A click opens its menu")
        .show(chip.clone());
    let picked = Popup::menu(&chip).show(|ui| {
        let drop = Tip::new("Drop the lasso").text("Forgets its picture and what lay under it: the link leads nowhere then");
        drop.show(ui.button("Drop the lasso")).clicked()
    });
    picked.is_some_and(|picked| picked.inner)
}

/// Asks `question` at its lasso; what the person answered.
fn ask_ui(ctx: &Context, question: &Question) -> Option<Answer> {
    let bounds = question.outline.bounds();
    ve_picture::Mark::new(Id::new("sw.lasso.asked"), &question.outline, "lasso")
        .lit(true)
        .show(ctx, |_, chip| {
            Tip::new("Your lasso").text("Pick the agent that gets it").show(chip.clone());
        });
    let area = Area::new(Id::new("sw.lasso.question"))
        .order(Order::Foreground)
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(bounds.center())
        .constrain_to(ctx.content_rect());
    let answer = area.show(ctx, |ui| Frame::popup(ui.style()).show(ui, |ui| answers(ui, question)).inner).inner;
    let is_escaped = ctx.input(|input| input.key_pressed(Key::Escape));
    answer.or(is_escaped.then_some(Answer::Cancel))
}

/// The answers to `question`, one below the other.
fn answers(ui: &mut Ui, question: &Question) -> Option<Answer> {
    // the keyboard leaves the terminal it was in: Esc is for the question then
    let (id, pass) = (Id::new("sw.lasso.question.focus"), ui.ctx().cumulative_pass_nr());
    let last = ui.data_mut(|data| data.get_temp_mut_or_default::<Option<u64>>(id).replace(pass));
    let mut is_new = last.is_none_or(|last| last + 1 < pass);
    let mut answer = None;
    let mut offer = |ui: &mut Ui, name: &str, does: &str, gives: Answer| {
        let button = Tip::new(name).text(does).show(ui.button(name));
        if std::mem::take(&mut is_new) {
            button.request_focus();
        }
        if button.clicked() {
            answer = Some(gives);
        }
    };
    if question.agents.is_empty() {
        ui.label("No agent works in this project");
        offer(ui, "Open an agent", "Opens a tile to start one in; the lasso waits here for it", Answer::Open);
    } else {
        ui.label("Give the lasso to");
        for (tile, name) in &question.agents {
            let does = "Puts a link to the lasso on its prompt; you add the question and press Enter";
            ui.push_id(tile.0, |ui| offer(ui, name, does, Answer::Give(*tile)));
        }
    }
    offer(ui, "Cancel", "No agent gets the lasso", Answer::Cancel);
    if let Some(why) = &question.refused {
        ui.muted_label(format!("Not given: {why}"));
    }
    answer
}
