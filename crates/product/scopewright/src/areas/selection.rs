//! What becomes of a drawing: its picture and what lay under it are kept as an area, its menu opens beside it, and what
//! the person chose is done with it. There is one selection over all windows. What took it, such as a comment, a report,
//! an agent's link or a wait, holds the area itself.

use std::sync::Arc;

use eframe::egui;
use egui::{ColorImage, Context, Id, Rect};
use im_promise::{Failure, Promise, Runtime};
use sw_across::WindowId;
use sw_agent::TileId;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_picture_api::{PictureError, PictureOwned};
use sw_areas_ui::menu::{Choice, Offer};
use sw_commands::{AreaHold, Commands, PICTURE_TASK};
use sw_timeline_ui::{AreaWanted, HostOffer};
use ve_picture::Outline;

use super::board::{self, Did, DrawingId, Fresh, Mark, Note, Picked, Spot};
use super::kept::area_of;
use super::wait::{self, Next, Seen, WAITS_MAX, Wait, WaitId, Watch, What};
use crate::context::Under;
use crate::pictures::Pictures;
use crate::scene::{self, Shown, Tile};

/// The title of the notice about a selection no agent got.
const NOT_GIVEN: &str = "The selection was not given";

/// Why a comment has nowhere to be saved.
const NO_PROJECT: &str = "Open or record a project first: a comment is saved in it";

/// Why there is no second comment.
const IS_WRITING: &str = "Finish the comment you are writing first";

/// How often the app looks whether an agent's prompt is ready.
const LOOK_EVERY: ww_si::Millis<u32> = ww_si::Millis::new(200);

/// What the app has for the areas.
pub(crate) struct Around<'a> {
    /// The main window, whose frame it is.
    pub(crate) ctx: &'a Context,
    pub(crate) commands: &'a Commands,
    pub(crate) pictures: &'a Pictures,
    /// Runs the work on a picture.
    pub(crate) calls: &'a Runtime,
}

/// What the app does for the areas in its windows.
pub(crate) enum Act {
    /// Opens the tile of that number to start an agent in, on the desk of the project.
    OpenAgent(SessionId, TileId),
    /// Brings the tile of the agent of the project to the front.
    Front(SessionId, TileId),
    /// Opens the composer of a comment.
    Comment(Commented),
}

/// A comment to be written.
pub(crate) struct Commented {
    pub(crate) window: WindowId,
    /// The project it is saved in.
    pub(crate) session: SessionId,
    pub(crate) area: AreaHold,
    /// The bounds of the drawing.
    pub(crate) drawing: Rect,
}

/// The picture of a drawing.
enum Photo {
    /// It is on its way.
    Coming(Promise<PictureOwned, String>),
    /// It is there; what the widgets tell is still to come.
    Taken(PictureOwned),
    /// The area is kept.
    Kept(AreaHold),
    /// There is none, and why.
    Failed(String),
}

/// The drawing just made.
struct Selection {
    id: DrawingId,
    spot: Spot,
    session: SessionId,
    /// What was picked, in one line.
    head: String,
    photo: Photo,
    /// No timeline takes it as its own selection.
    is_area: bool,
    has_menu: bool,
    /// What the person chose, until the area is kept.
    chosen: Option<Choice>,
}

/// The areas between their drawing and what takes them.
#[derive(Default)]
pub(crate) struct Areas {
    selection: Option<Selection>,
    waits: Vec<Wait>,
    /// A picture being made ready for the clipboard of its window.
    copying: Option<(WindowId, Promise<ColorImage, String>)>,
    /// The last number of a drawing or a wait.
    last: u64,
}

impl Areas {
    /// Follows the drawings, before the main window draws; what the app has to do for them.
    pub(crate) fn follow(&mut self, around: &Around<'_>) -> Vec<Act> {
        let ctx = around.ctx;
        board::follow_marks(ctx);
        let windows = scene::windows(ctx);
        let mut acts = Vec::new();
        self.take_up(around, &windows);
        self.follow_photo(around, &windows);
        self.follow_did(around, &windows);
        if let Some(act) = self.follow_chosen(around) {
            acts.push(act);
        }
        self.follow_copying(ctx, &windows);
        if let Some((session, what)) = sw_timeline_ui::take_agent_wanted(ctx) {
            acts.extend(self.start(ctx, WindowId::of(ctx), (What::Selection(session, what), None)));
        }
        self.follow_waits(around, &windows);
        self.show(around, &windows);
        acts
    }

    /// Takes up the drawing just made, in place of the one before.
    fn take_up(&mut self, around: &Around<'_>, windows: &[Shown]) {
        if let Some(Fresh { window, outline, is_first }) = board::take_drawn(around.ctx) {
            let selected = self.selected(around, windows, (window, outline));
            self.selection = Some(Selection { has_menu: is_first, ..selected });
        }
        if let Some(AreaWanted { session, window, outline, choice }) = sw_timeline_ui::take_area_wanted(around.ctx) {
            board::want_told(around.ctx, window, outline.clone());
            let selected = self.selected(around, windows, (window, outline));
            self.selection = Some(Selection { session, is_area: true, chosen: Some(choice), ..selected });
        }
    }

    /// The next number of a drawing or a wait.
    fn number(&mut self) -> u64 {
        self.last = self.last.wrapping_add(1);
        self.last
    }

    /// The drawing `outline` in the project its `window` shows, its picture on the way.
    fn selected(&mut self, around: &Around<'_>, windows: &[Shown], (window, outline): (WindowId, Outline)) -> Selection {
        let shown = windows.iter().find(|shown| shown.id == window);
        let under = shown.and_then(|shown| shown.under(&outline));
        // a window of tiles shows the project of its tile
        let session = shown.and_then(|shown| shown.session.or_else(|| shown.tiles.iter().find_map(|tile| tile.seen.project)));
        let ground = under.and_then(Tile::ground).or(shown.map(|shown| shown.page));
        let commands = around.commands.clone();
        let pixels = around.pictures.lasso(around.ctx, (window, outline.clone()));
        let picture = Promise::spawn(around.calls, "area", async move {
            // the app went away with the drawing
            let develop = pixels.await.unwrap_or(Err(PictureError::Late)).map_err(|why| why.to_string())?;
            let developed = commands.blocking(PICTURE_TASK, develop).await.map_err(|why| why.to_string())?;
            developed.map_err(|why| why.to_string())
        });
        Selection {
            id: DrawingId(self.number()),
            session: session.unwrap_or_else(|| around.commands.focused()),
            head: under.map_or_else(|| "Selection".to_owned(), |tile| tile.seen.title.clone()),
            spot: Spot { window, outline, ground: ground.unwrap_or(Id::NULL) },
            photo: Photo::Coming(picture),
            is_area: false,
            has_menu: false,
            chosen: None,
        }
    }

    /// Follows the picture of the selection and what lay under it. It is over when a timeline took it, or when what it
    /// was drawn on is no longer shown and nothing was chosen.
    fn follow_photo(&mut self, around: &Around<'_>, windows: &[Shown]) {
        let Some(selection) = &mut self.selection else { return };
        if !selection.is_area {
            match sw_timeline_ui::drawing_taken(around.ctx) {
                Some(true) => return self.selection = None,
                Some(false) => selection.is_area = true,
                // a closed window answers nothing; its selection ends below
                None => {}
            }
        }
        if selection.chosen.is_none() && !is_shown(&selection.spot, windows) {
            self.selection = None;
            return;
        }
        selection.develop();
        if matches!(selection.photo, Photo::Taken(_)) {
            let open: Vec<WindowId> = windows.iter().map(|shown| shown.id).collect();
            if let Some(under) = board::take_told(around.ctx, &open) {
                selection.keep(around.commands, under);
            }
        }
    }

    /// Follows what the person did with the selection in its window.
    fn follow_did(&mut self, around: &Around<'_>, windows: &[Shown]) {
        let did = board::take_did(around.ctx, self.selection.as_ref().map(|selection| selection.id));
        let Some(selection) = &mut self.selection else { return };
        match did {
            Some(Did::Chose(choice)) => {
                // what could be done when the menu was drawn may be off now
                let offer = offer(around, selection, windows);
                let is_on = sw_areas_ui::menu::entries(&offer).iter().any(|entry| entry.choice == choice && entry.off.is_none());
                if is_on {
                    selection.chosen = Some(choice);
                    selection.has_menu = false;
                }
            }
            Some(Did::Menu { is_open }) => selection.has_menu = is_open,
            Some(Did::Ended) => self.selection = None,
            None => {}
        }
    }

    /// Does what the person chose, once the area is kept.
    fn follow_chosen(&mut self, around: &Around<'_>) -> Option<Act> {
        let selection = self.selection.take_if(|selection| selection.chosen.is_some() && !selection.is_waiting())?;
        let choice = selection.chosen?;
        let area = match &selection.photo {
            Photo::Kept(area) => area.clone(),
            Photo::Failed(why) => {
                let title = "The selection has no picture";
                board::tell(around.ctx, selection.spot.window, Note { title, why: why.clone() });
                return None;
            }
            Photo::Coming(_) | Photo::Taken(_) => return None,
        };
        match choice {
            Choice::Give(tile) => self.give(around, selection, (tile, area)),
            Choice::StartAgent => {
                let window = selection.spot.window;
                self.start(around.ctx, window, (What::Area(area), Some(selection.spot)))
            }
            Choice::Comment => Some(Act::Comment(Commented {
                window: selection.spot.window,
                session: selection.session,
                area,
                drawing: selection.spot.outline.bounds(),
            })),
            Choice::Report => {
                crate::report::open(around.ctx, Some(area));
                None
            }
            Choice::CopyPicture => {
                self.copying = Some((selection.spot.window, copied(around, area)));
                None
            }
        }
    }

    /// Gives `selection`, kept as `area`, to the agent in `tile`. One whose prompt is not ready gets it once it is.
    fn give(&mut self, around: &Around<'_>, mut selection: Selection, (tile, area): (TileId, AreaHold)) -> Option<Act> {
        let (ctx, session, window) = (around.ctx, selection.session, selection.spot.window);
        match wait::next(around.commands.give_area(area.id(), tile)) {
            Next::Given(link) => {
                mark(around, (session, tile, link), selection.spot);
                board::send_keys(ctx, tile);
                // a tile that floats or has an OS window of its own is seen already
                Some(Act::Front(session, tile))
            }
            Next::Wait if around.commands.agents().seats().iter().any(|seat| seat.tile == tile) => {
                self.wait(ctx, window, (tile, What::Area(area), Some(selection.spot)));
                None
            }
            Next::Wait => {
                self.reopen(&mut selection);
                self.selection = Some(selection);
                refuse(ctx, window, "The agent has ended".to_owned());
                None
            }
            Next::Refused(why) => {
                self.reopen(&mut selection);
                self.selection = Some(selection);
                refuse(ctx, window, why);
                None
            }
        }
    }

    /// Opens the menu of `selection` again: another agent may get it.
    fn reopen(&mut self, selection: &mut Selection) {
        selection.id = DrawingId(self.number());
        selection.chosen = None;
        selection.has_menu = true;
    }

    /// Opens a tile to start an agent in, which `what`, drawn at the spot in `window`, waits for.
    #[cfg(not(target_arch = "wasm32"))]
    fn start(&mut self, ctx: &Context, window: WindowId, (what, spot): (What, Option<Spot>)) -> Option<Act> {
        let session = match &what {
            What::Area(area) => area.kept().area.project?,
            What::Selection(session, _) => *session,
        };
        match TileId::random() {
            Ok(tile) => self.wait(ctx, window, (tile, what, spot)).then_some(Act::OpenAgent(session, tile)),
            Err(error) => {
                refuse(ctx, window, format!("The system gives no random number: {error}"));
                None
            }
        }
    }

    /// A browser starts no program: its menus say so.
    #[cfg(target_arch = "wasm32")]
    fn start(&mut self, ctx: &Context, window: WindowId, _what: (What, Option<Spot>)) -> Option<Act> {
        refuse(ctx, window, NO_PROGRAMS.to_owned());
        None
    }

    /// Lets `what` wait for the agent in `tile`; whether there was room.
    fn wait(&mut self, ctx: &Context, window: WindowId, (tile, what, spot): (TileId, What, Option<Spot>)) -> bool {
        if self.waits.len() >= WAITS_MAX {
            refuse(ctx, window, format!("{WAITS_MAX} selections wait for an agent already"));
            return false;
        }
        let id = WaitId(self.number());
        self.waits.push(Wait { id, tile, window, what, spot, watch: Watch::default() });
        true
    }

    /// Gives what waits to the agents whose prompt is ready, and tells of what no agent will get.
    fn follow_waits(&mut self, around: &Around<'_>, windows: &[Shown]) {
        let ctx = around.ctx;
        let stopped = board::take_stopped(ctx);
        self.waits.retain(|wait| !stopped.contains(&wait.id));
        if self.waits.is_empty() {
            return;
        }
        let agents = around.commands.agents();
        let mut is_missing = false;
        let waits = std::mem::take(&mut self.waits);
        for mut wait in waits {
            let is_open = windows.iter().flat_map(|shown| &shown.tiles).any(|tile| tile.agent() == Some(wait.tile));
            let next = match wait.watch.frame(is_open || agents.is_shown_once(wait.tile)) {
                Seen::Open => wait::next(wait.give(around.commands)),
                Seen::Missing => {
                    is_missing = true;
                    Next::Wait
                }
                Seen::Closed => Next::Refused("The agent's tile closed before its prompt was ready".to_owned()),
            };
            match next {
                Next::Wait => self.waits.push(wait),
                // the person may be at work elsewhere: neither the front nor the keyboard moves
                Next::Given(link) => {
                    if let (What::Area(area), Some(spot)) = (&wait.what, wait.spot)
                        && let Some(session) = area.kept().area.project
                    {
                        mark(around, (session, wait.tile, link), spot);
                    }
                }
                Next::Refused(why) => refuse(ctx, open_one(ctx, wait.window, windows), why),
            }
        }
        if is_missing {
            ctx.request_repaint();
        } else if !self.waits.is_empty() {
            ctx.request_repaint_after(core::time::Duration::from(LOOK_EVERY));
        }
    }

    /// Puts the picture asked for on the clipboard, once it is ready.
    fn follow_copying(&mut self, ctx: &Context, windows: &[Shown]) {
        let Some((window, copying)) = &mut self.copying else { return };
        let Some(copied) = copying.take() else { return };
        let window = open_one(ctx, *window, windows);
        match copied {
            Ok(image) => board::copy(ctx, window, image),
            Err(why) => board::tell(ctx, window, Note { title: "The picture was not copied", why: text(why) }),
        }
        self.copying = None;
    }

    /// Tells the windows what to draw.
    fn show(&self, around: &Around<'_>, windows: &[Shown]) {
        let picked = self.selection.as_ref().filter(|selection| selection.is_area && selection.chosen.is_none());
        let picked = picked.map(|selection| Picked {
            id: selection.id,
            spot: selection.spot.clone(),
            head: selection.head.clone(),
            offer: offer(around, selection, windows),
            has_menu: selection.has_menu,
        });
        board::show_picked(around.ctx, picked);
        let waits = self.waits.iter().filter_map(|wait| Some((wait.id, wait.spot.clone()?)));
        board::show_waits(around.ctx, waits.collect());
        let offer = HostOffer { start_agent: can_start(), report: Ok(()), picture: can_copy() };
        sw_timeline_ui::offer_on_selections(around.ctx, offer);
    }
}

impl Selection {
    /// Whether the area is still on its way.
    fn is_waiting(&self) -> bool {
        matches!(self.photo, Photo::Coming(_) | Photo::Taken(_))
    }

    /// Takes the picture once it is there.
    fn develop(&mut self) {
        if let Photo::Coming(coming) = &mut self.photo
            && let Some(taken) = coming.take()
        {
            self.photo = match taken {
                Ok(picture) => Photo::Taken(picture),
                Err(why) => Photo::Failed(text(why)),
            };
        }
    }

    /// Keeps the area with its picture and with what lay `under` it.
    fn keep(&mut self, commands: &Commands, under: Under) {
        let photo = core::mem::replace(&mut self.photo, Photo::Failed(String::new()));
        let Photo::Taken(picture) = photo else {
            self.photo = photo;
            return;
        };
        if let Some(head) = head_of(&under) {
            self.head = head;
        }
        let area = area_of(&self.spot.outline, Some(self.session), (&picture.about, under));
        self.photo = Photo::Kept(commands.keep_area(area, Arc::new(picture)));
    }
}

/// What the widgets `under` a drawing say was picked, in one line: "Event table: 3 rows, 2 columns".
fn head_of(under: &Under) -> Option<String> {
    let first = under.widgets.iter().find(|widget| !widget.title.as_str().is_empty())?;
    let (title, line) = (first.title.as_str(), first.line.as_str());
    let head = if line.is_empty() { title.to_owned() } else { format!("{title}: {line}") };
    let told = u32::try_from(under.widgets.len()).unwrap_or(u32::MAX);
    match told.saturating_add(under.left_out.get()).saturating_sub(1) {
        0 => Some(head),
        1 => Some(format!("{head}, and 1 more widget")),
        more => Some(format!("{head}, and {more} more widgets")),
    }
}

/// What can be done with `selection` now.
fn offer(around: &Around<'_>, selection: &Selection, windows: &[Shown]) -> Offer {
    let has_picture = match &selection.photo {
        Photo::Failed(why) => Err(format!("There is no picture of it: {why}")),
        // what needs it waits
        Photo::Coming(_) | Photo::Taken(_) | Photo::Kept(_) => Ok(()),
    };
    let agents = around.commands.agents_in(selection.session);
    let agents = if agents.is_empty() { can_start().map(|()| agents) } else { Ok(agents) };
    let open: Vec<WindowId> = windows.iter().map(|shown| shown.id).collect();
    let comment = if board::is_writing(around.ctx, &open) {
        Err(IS_WRITING.to_owned())
    } else {
        can_comment(around.commands, selection.session)
    };
    Offer {
        agents: has_picture.clone().and(agents),
        comment: has_picture.clone().and(comment),
        report: has_picture.clone(),
        picture: has_picture.and_then(|()| can_copy()),
    }
}

/// Whether the project `session` takes a comment.
fn can_comment(commands: &Commands, session: SessionId) -> Result<(), String> {
    let info = commands.session_info(session).filter(|_| !commands.is_demo(session));
    match info {
        Some(info) if info.read_only => Err("The project is open read-only: another process writes it".to_owned()),
        Some(info) if info.path.is_some() || info.unsaved => Ok(()),
        _ => Err(NO_PROJECT.to_owned()),
    }
}

/// Why no agent can be started in a browser.
#[cfg(target_arch = "wasm32")]
const NO_PROGRAMS: &str = "A browser starts no programs. The desktop app does";

/// Whether an agent can be started here.
fn can_start() -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    return Err(NO_PROGRAMS.to_owned());
    #[cfg(not(target_arch = "wasm32"))]
    Ok(())
}

/// Whether a picture can be copied here.
fn can_copy() -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    return Err("Only the desktop app copies a picture".to_owned());
    #[cfg(not(target_arch = "wasm32"))]
    Ok(())
}

/// The pixels of the picture of `area`, for the clipboard.
#[cfg(not(target_arch = "wasm32"))]
fn copied(around: &Around<'_>, area: AreaHold) -> Promise<ColorImage, String> {
    let commands = around.commands.clone();
    Promise::spawn(around.calls, "copy picture", async move {
        let unpack = move || pixels(&area.kept().picture.png);
        commands.blocking(PICTURE_TASK, unpack).await.map_err(|why| why.to_string())?
    })
}

/// A browser copies none: its menus say so.
#[cfg(target_arch = "wasm32")]
fn copied(_around: &Around<'_>, _area: AreaHold) -> Promise<ColorImage, String> {
    Promise::error(can_copy().err().unwrap_or_default(), "copy picture")
}

/// The pixels of the file `png`.
#[cfg(not(target_arch = "wasm32"))]
fn pixels(png: &[u8]) -> Result<ColorImage, String> {
    let image = eframe::icon_data::from_png_bytes(png).map_err(|why| why.to_string())?;
    let side = |pixels: u32| usize::try_from(pixels).map_err(|why| why.to_string());
    Ok(ColorImage::from_rgba_unmultiplied([side(image.width)?, side(image.height)?], &image.rgba))
}

/// What a call that failed says.
fn text(why: Failure<String>) -> String {
    match why {
        Failure::Failed { error, .. } => error,
        failed => failed.to_string(),
    }
}

/// Whether what `spot` was drawn on is shown in one of `windows`.
fn is_shown(spot: &Spot, windows: &[Shown]) -> bool {
    let window = windows.iter().find(|shown| shown.id == spot.window);
    window.is_some_and(|shown| shown.page == spot.ground || shown.tiles.iter().any(|tile| tile.ground() == Some(spot.ground)))
}

/// `window` while it is among `windows`, else the main one, which `ctx` draws.
fn open_one(ctx: &Context, window: WindowId, windows: &[Shown]) -> WindowId {
    if windows.iter().any(|shown| shown.id == window) { window } else { WindowId::of(ctx) }
}

/// Tells in `window` why no agent got the selection.
fn refuse(ctx: &Context, window: WindowId, why: String) {
    board::tell(ctx, window, Note { title: NOT_GIVEN, why });
}

/// Leaves the outline at `spot` on its window until the person sends the message with the `link`.
fn mark(around: &Around<'_>, (session, tile, link): (SessionId, TileId, sw_api::sw_view_api::LinkId), spot: Spot) {
    if let Some(card) = around.commands.link_card(session, link) {
        board::add_mark(around.ctx, Mark { session, link, target: card.link.target, tile, spot });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{Holds, WidgetContextOwned, cut_list, cut_text};
    use ww_si::Count;

    fn widget(title: &str, line: &str) -> WidgetContextOwned {
        WidgetContextOwned {
            tile: None,
            kind: cut_text("event table"),
            title: cut_text(title),
            source: None,
            holds: Holds::Recorded,
            line: cut_text(line),
            fields: cut_list([]),
            cells: None,
        }
    }

    fn head(widgets: Vec<WidgetContextOwned>, left_out: u32) -> Option<String> {
        head_of(&Under { widgets, left_out: Count::new(left_out), time: None })
    }

    #[test]
    fn the_head_says_what_was_picked_in_one_line() {
        let table = || widget("Event table", "3 rows, 2 columns");
        assert_eq!(head(vec![table()], 0).as_deref(), Some("Event table: 3 rows, 2 columns"));
        assert_eq!(head(vec![widget("Devices", "")], 0).as_deref(), Some("Devices"));
        let several = head(vec![table(), widget("Devices", "")], 1);
        assert_eq!(several.as_deref(), Some("Event table: 3 rows, 2 columns, and 2 more widgets"));
        assert_eq!(head(Vec::new(), 0), None, "the tile's title stays");
    }

    #[test]
    fn a_picture_that_is_no_png_is_refused() {
        assert!(pixels(b"not a picture").is_err());
    }
}
