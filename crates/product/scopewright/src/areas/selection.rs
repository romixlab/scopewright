//! What becomes of a drawing: its picture and what lay under it are kept as an area, its menu opens beside it, and what
//! the person chose is done with it. There is one selection over all windows. What took it, such as a comment, a report,
//! an agent's link or a wait, holds the area itself.

use eframe::egui;
use egui::{ColorImage, Context, Id, Rect};
use im_promise::{Promise, Runtime};
use sw_across::WindowId;
use sw_agent::TileId;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_picture_api::PictureError;
use sw_api::sw_view_api::LinkId;
use sw_areas_ui::menu::{Choice, Offer};
use sw_commands::{AreaHold, Commands, PICTURE_TASK};
use sw_timeline_ui::{AreaMade, AreaWanted, HostOffer};
use ve_picture::Outline;

use super::asks::{self, AskId};
use super::board::{self, Did, DrawingId, Fresh, Mark, Note, Picked, Spot};
use super::drawing::{Photo, Selection, is_shown, text};
use super::made::MadeList;
use super::offers;
use super::wait::{self, Next, Seen, WAITS_MAX, Wait, WaitId, Watch, What};
use sw_scene_ui::pictures::{Lasso, Pictures};
use sw_scene_ui::scene::{self, Shown, Tile};
use sw_scene_ui::videos::shown;

/// The title of the notice about a selection no agent got.
const NOT_GIVEN: &str = "The selection was not given";

/// Most drawings whose picture is still on its way to what the person chose.
const ACTING_MAX: usize = 8;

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
    #[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a browser page starts no agent"))]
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

/// The areas between their drawing and what takes them.
#[derive(Default)]
pub(crate) struct Areas {
    /// The drawing just made, until the person chose something.
    selection: Option<Selection>,
    /// Those something was chosen for, until their areas are kept. A new drawing leaves them alone.
    acting: Vec<Selection>,
    /// The selections of the timelines.
    made: MadeList,
    waits: Vec<Wait>,
    /// A picture being made ready for the clipboard of its window.
    copying: Option<(WindowId, Promise<ColorImage, String>)>,
    /// The films of areas that are about to begin.
    filming: Vec<(WindowId, shown::Starting)>,
    /// The microphones of those dragged with the film tool, until their films begin.
    voices: Vec<(DrawingId, sw_video_ui::Chosen)>,
    /// The last number of a drawing or a wait.
    last: u64,
}

/// Marks the area `wait` gave as `link`, where it was drawn.
fn mark_given(around: &Around<'_>, wait: Wait, link: LinkId) {
    if let (What::Area(area), Some(spot)) = (&wait.what, wait.spot)
        && let Some(session) = area.kept().area.project
    {
        mark(around, (session, wait.tile, link), spot);
    }
}

impl Areas {
    /// Follows the drawings, before the main window draws; what the app has to do for them.
    pub(crate) fn follow(&mut self, around: &Around<'_>) -> Vec<Act> {
        let ctx = around.ctx;
        board::follow_marks(ctx);
        let windows = scene::windows(ctx);
        board::follow_writing(ctx, &ids(&windows));
        sw_scene_ui::note_tiles::keep_windows(ctx, &ids(&windows));
        // before a new drawing takes its place
        self.follow_did(around);
        if sw_timeline_ui::selected_elsewhere(ctx) {
            self.leave_area();
        }
        self.take_up(around, &windows);
        let told = (sw_timeline_ui::take_area_made(ctx), sw_timeline_ui::take_area_wanted(ctx));
        self.follow_made(around, &windows, told);
        self.take_up_filmed(around, &windows);
        self.follow_photo(around, &windows);
        let mut acts = self.follow_chosen(around);
        self.follow_copying(ctx, &windows);
        self.follow_filming(ctx, &windows);
        if let Some((session, what)) = sw_timeline_ui::take_agent_wanted(ctx) {
            let window = WindowId::of(ctx);
            match self.start(window, (What::Selection(session, what), None)) {
                Ok(act) => acts.push(act),
                Err(why) => refuse(ctx, window, why),
            }
        }
        self.follow_waits(around, &windows);
        self.show(around);
        let live = self.selection.iter().chain(&self.acting).chain(self.made.all());
        board::keep_asks(ctx, live.map(|drawing| drawing.ask).collect());
        acts
    }

    /// Takes up the drawing just made, in place of the one before.
    fn take_up(&mut self, around: &Around<'_>, windows: &[Shown]) {
        let ctx = around.ctx;
        if let Some(Fresh { window, outline, is_first, ask }) = board::take_drawn(ctx) {
            for drawing in &mut self.acting {
                drawing.is_left = true;
            }
            let selected = self.selected(around, windows, (window, outline, ask), None);
            self.selection = Some(Selection { has_menu: is_first, ..selected });
        }
    }

    /// Takes up what the person dragged with the film tool: it is filmed once its area is kept.
    fn take_up_filmed(&mut self, around: &Around<'_>, windows: &[Shown]) {
        let Some(shown::Dragged { window, outline, voice }) = shown::take_dragged(around.ctx) else {
            return;
        };
        let drawing = self.aside(around, windows, (None, window, outline));
        self.voices.extend(voice.map(|voice| (drawing.id, voice)));
        self.act_on(around.ctx, drawing, Choice::RecordVideo);
    }

    /// Lets go of the area: a selection on a timeline is the only one now. What was chosen for an area is still done.
    fn leave_area(&mut self) {
        // one a timeline may yet take is newer than that selection
        self.selection.take_if(|selection| selection.is_area);
        for drawing in &mut self.acting {
            drawing.is_left = true;
        }
    }

    /// Takes the picture of a selection a timeline just made, and notes what the person wants of one: of the picture of
    /// its release, else of one taken now.
    fn follow_made(&mut self, around: &Around<'_>, windows: &[Shown], told: (Option<AreaMade>, Option<AreaWanted>)) {
        let (made, wanted) = told;
        // of the one before, when another was made since
        let wanted = wanted.and_then(|wanted| self.want(around.ctx, wanted));
        if let Some(AreaMade { session, window, outline, number }) = made {
            let drawing = self.aside(around, windows, (Some(session), window, outline));
            self.made.add(number, drawing);
        }
        let Some(wanted) = wanted.and_then(|wanted| self.want(around.ctx, wanted)) else {
            return;
        };
        let AreaWanted { session, window, outline, choice, .. } = wanted;
        let drawing = self.aside(around, windows, (Some(session), window, outline));
        self.act_on(around.ctx, drawing, choice);
    }

    /// Notes what is `wanted` of a selection made before; it comes back when there is none of its number.
    fn want(&mut self, ctx: &Context, wanted: AreaWanted) -> Option<AreaWanted> {
        if !self.made.has(wanted.number) {
            return Some(wanted);
        }
        if self.is_full() {
            too_many(ctx, wanted.window);
        } else {
            self.made.want(wanted.number, wanted.choice);
        }
        None
    }

    /// What a timeline of the project `session` selected at `outline` in `window`, or the film tool took there: never the
    /// app's own selection. Its picture is on the way.
    fn aside(&mut self, around: &Around<'_>, windows: &[Shown], of: (Option<SessionId>, WindowId, Outline)) -> Selection {
        let (session, window, outline) = of;
        let ask = asks::want_told(around.ctx, window, outline.clone());
        let selected = self.selected(around, windows, (window, outline, ask), session);
        // it never comes back as the app's selection
        Selection { is_area: true, is_left: true, ..selected }
    }

    /// The next number of a drawing or a wait.
    fn number(&mut self) -> u64 {
        self.last = self.last.wrapping_add(1);
        self.last
    }

    /// The drawing `outline` in the project `of`, else in the one its `window` shows, its picture on the way. Its widgets
    /// tell on `ask`.
    fn selected(&mut self, around: &Around<'_>, windows: &[Shown], drawn: (WindowId, Outline, AskId), of: Option<SessionId>) -> Selection {
        let (window, outline, ask) = drawn;
        let shown = windows.iter().find(|shown| shown.id == window);
        let under = shown.and_then(|shown| shown.under(&outline));
        // a window of tiles shows the project of its tile
        let of_window = || shown.and_then(|shown| shown.session.or_else(|| shown.tiles.iter().find_map(|tile| tile.seen.project)));
        let session = of.or_else(of_window).unwrap_or_else(|| around.commands.focused());
        let ground = under.and_then(Tile::ground).or(shown.map(|shown| shown.page));
        let commands = around.commands.clone();
        let pixels = around.pictures.lasso(around.ctx, Lasso { window, outline: outline.clone() });
        let picture = Promise::spawn(around.calls, "area", async move {
            // the app went away with the drawing
            let develop = pixels.await.unwrap_or(Err(PictureError::Late)).map_err(|why| why.to_string())?;
            let developed = commands.blocking(PICTURE_TASK, develop).await.map_err(|why| why.to_string())?;
            developed.map_err(|why| why.to_string())
        });
        Selection {
            id: DrawingId(self.number()),
            session,
            head: under.map_or_else(|| "Selection".to_owned(), |tile| tile.seen.title.clone()),
            spot: Spot { window, outline, ground: ground.unwrap_or(Id::NULL) },
            photo: Photo::Coming(picture),
            ask,
            is_area: false,
            has_menu: false,
            chosen: None,
            is_left: false,
        }
    }

    /// Whether as many are on their way as may be.
    fn is_full(&self) -> bool {
        self.acting.len() + self.made.wanted() >= ACTING_MAX
    }

    /// Lets `choice` be done with `drawing` once its area is kept.
    fn act_on(&mut self, ctx: &Context, drawing: Selection, choice: Choice) {
        if self.is_full() {
            too_many(ctx, drawing.spot.window);
            return self.come_back(drawing);
        }
        self.acting.push(Selection { chosen: Some(choice), has_menu: false, ..drawing });
    }

    /// Makes `drawing` the selection again, its menu open, unless the person selected something else since.
    fn come_back(&mut self, drawing: Selection) {
        if !drawing.is_left {
            let id = DrawingId(self.number());
            self.selection = Some(Selection { id, chosen: None, has_menu: true, ..drawing });
        }
    }

    /// Follows the pictures of the drawings and what lay under them, and keeps their areas.
    fn follow_photo(&mut self, around: &Around<'_>, windows: &[Shown]) {
        self.follow_selection(around.ctx, windows);
        let open = ids(windows);
        self.made.keep_windows(&open);
        self.made.all_mut().for_each(Selection::develop);
        for drawing in self.selection.iter_mut().chain(&mut self.acting).chain(self.made.wanted_mut()) {
            drawing.develop();
            if matches!(drawing.photo, Photo::Taken(_))
                && let Some(under) = asks::take_told(around.ctx, drawing.ask, &open)
            {
                drawing.keep(around.commands, under);
            }
        }
    }

    /// The selection is over when a timeline took it, or when what it was drawn on is no longer shown.
    fn follow_selection(&mut self, ctx: &Context, windows: &[Shown]) {
        let Some(selection) = &mut self.selection else { return };
        if !selection.is_area {
            match sw_timeline_ui::drawing_taken(ctx) {
                Some(true) => return self.selection = None,
                Some(false) => {
                    selection.is_area = true;
                    // the timelines let their selections go
                    self.made.let_go();
                }
                // a closed window answers nothing; its selection ends below
                None => {}
            }
        }
        if !is_shown(&selection.spot, windows) {
            self.selection = None;
        }
    }

    /// Follows what the person did with the selection in its window.
    fn follow_did(&mut self, around: &Around<'_>) {
        let did = board::take_did(around.ctx, self.selection.as_ref().map(|selection| selection.id));
        match did {
            Some(Did::Chose(choice)) => {
                // what could be done when the menu was drawn may be off now
                let writing = self.writing_in(around.ctx);
                let is_on = |selection: &mut Selection| {
                    let entries = sw_areas_ui::menu::entries(&offer(around, selection, writing));
                    entries.iter().any(|entry| entry.choice == choice && entry.off.is_none())
                };
                if let Some(selection) = self.selection.take_if(is_on) {
                    self.act_on(around.ctx, selection, choice);
                }
            }
            Some(Did::Menu { is_open }) => {
                if let Some(selection) = &mut self.selection {
                    selection.has_menu = is_open;
                }
            }
            Some(Did::Ended) => self.selection = None,
            None => {}
        }
    }

    /// The project the person writes a comment on an area in, or is about to.
    fn writing_in(&self, ctx: &Context) -> Option<SessionId> {
        let coming = || {
            self.acting
                .iter()
                .find(|drawing| drawing.chosen == Some(Choice::Comment))
                .map(|drawing| drawing.session)
        };
        board::writing_in(ctx).or_else(coming)
    }

    /// Does what the person chose for the drawings whose areas are kept.
    fn follow_chosen(&mut self, around: &Around<'_>) -> Vec<Act> {
        let mut ready: Vec<Selection> = self.acting.extract_if(.., |drawing| !drawing.is_waiting()).collect();
        ready.extend(self.made.take_ready());
        let acts = ready.into_iter().filter_map(|drawing| self.do_chosen(around, drawing)).collect();
        // the microphone of one that was not kept is let go
        let acting = &self.acting;
        self.voices.retain(|(id, _)| acting.iter().any(|drawing| drawing.id == *id));
        acts
    }

    /// Does what the person chose for `selection`, whose area is kept or failed.
    fn do_chosen(&mut self, around: &Around<'_>, selection: Selection) -> Option<Act> {
        let choice = selection.chosen?;
        let area = match &selection.photo {
            Photo::Kept(area) => area.clone(),
            Photo::Failed(why) => {
                let title = "The selection was not kept";
                board::tell(around.ctx, selection.spot.window, Note { title, why: why.clone() });
                return None;
            }
            Photo::Coming(_) | Photo::Taken(_) => return None,
        };
        match choice {
            Choice::Give(tile) => self.give(around, selection, (tile, area)),
            Choice::StartAgent => self.start_for(around, selection, area),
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
                self.copying = Some((selection.spot.window, offers::copied((around.commands, around.calls), area)));
                None
            }
            // off in the menu of an area
            Choice::CopyLink | Choice::CopyLinkHere => {
                let note = Note { title: "Link not copied", why: offers::NO_PLACE.to_owned() };
                board::tell(around.ctx, selection.spot.window, note);
                None
            }
            Choice::RecordVideo => {
                let at = self.voices.iter().position(|(id, _)| *id == selection.id);
                let voice = at.map(|at| self.voices.swap_remove(at).1);
                let starting = shown::film_area(around.ctx, (around.commands, around.calls), area, voice);
                self.filming.push((selection.spot.window, starting));
                None
            }
        }
    }

    /// Opens a tile to start an agent in that gets `selection`, kept as `area`.
    fn start_for(&mut self, around: &Around<'_>, selection: Selection, area: AreaHold) -> Option<Act> {
        let spot = selection.spot.clone();
        match self.start(spot.window, (What::Area(area), Some(spot))) {
            Ok(act) => Some(act),
            Err(why) => self.give_back(around.ctx, selection, why),
        }
    }

    /// Gives `selection`, kept as `area`, to the agent in `tile`. One whose prompt is not ready gets it once it is.
    fn give(&mut self, around: &Around<'_>, selection: Selection, (tile, area): (TileId, AreaHold)) -> Option<Act> {
        let (ctx, session, window) = (around.ctx, selection.session, selection.spot.window);
        match wait::next(around.commands.give_area(area.id(), tile)) {
            Next::Given(link) => {
                mark(around, (session, tile, link), selection.spot);
                board::send_keys(ctx, tile);
                // a tile that floats or has an OS window of its own is seen already
                Some(Act::Front(session, tile))
            }
            Next::Wait if around.commands.agents().seats().iter().any(|seat| seat.tile == tile) => {
                match self.wait(window, (tile, What::Area(area), Some(selection.spot.clone()))) {
                    Ok(()) => None,
                    Err(why) => self.give_back(ctx, selection, why),
                }
            }
            Next::Wait => self.give_back(ctx, selection, "The agent has ended".to_owned()),
            Next::Refused(why) => self.give_back(ctx, selection, why),
        }
    }

    /// Tells why no agent got `selection`, whose menu opens again: another one may get it.
    fn give_back(&mut self, ctx: &Context, selection: Selection, why: String) -> Option<Act> {
        refuse(ctx, selection.spot.window, why);
        self.come_back(selection);
        None
    }

    /// Opens a tile to start an agent in, which `what`, drawn at the spot in `window`, waits for; the reason when it
    /// cannot.
    #[cfg(not(target_arch = "wasm32"))]
    fn start(&mut self, window: WindowId, (what, spot): (What, Option<Spot>)) -> Result<Act, String> {
        let session = match &what {
            What::Area(area) => area.kept().area.project.ok_or("The selection is in no project")?,
            What::Selection(session, _) => *session,
        };
        let tile = TileId::random().map_err(|error| format!("The system gives no random number: {error}"))?;
        self.wait(window, (tile, what, spot))?;
        Ok(Act::OpenAgent(session, tile))
    }

    /// A browser starts no program: its menus say so.
    #[cfg(target_arch = "wasm32")]
    fn start(&mut self, _window: WindowId, _what: (What, Option<Spot>)) -> Result<Act, String> {
        Err(offers::NO_PROGRAMS.to_owned())
    }

    /// Lets `what` wait for the agent in `tile`; the reason when there is no room.
    fn wait(&mut self, window: WindowId, (tile, what, spot): (TileId, What, Option<Spot>)) -> Result<(), String> {
        if self.waits.len() >= WAITS_MAX {
            return Err(format!("{WAITS_MAX} selections wait for an agent already"));
        }
        let id = WaitId(self.number());
        self.waits.push(Wait { id, tile, window, what, spot, watch: Watch::default() });
        Ok(())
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
                Next::Given(link) => mark_given(around, wait, link),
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

    /// Tells why a film of an area did not begin; one that did has its chip.
    fn follow_filming(&mut self, ctx: &Context, windows: &[Shown]) {
        self.filming.retain_mut(|(window, starting)| {
            let Some(begun) = starting.take() else { return true };
            if let Err(why) = begun {
                let title = shown::NOT_STARTED;
                board::tell(ctx, open_one(ctx, *window, windows), Note { title, why: text(why) });
            }
            false
        });
    }

    /// Tells the windows what to draw.
    fn show(&self, around: &Around<'_>) {
        let picked = self.selection.as_ref().filter(|selection| selection.is_area);
        let picked = picked.map(|selection| Picked {
            id: selection.id,
            spot: selection.spot.clone(),
            head: selection.head.clone(),
            offer: offer(around, selection, self.writing_in(around.ctx)),
            has_menu: selection.has_menu,
        });
        board::show_picked(around.ctx, picked);
        let waits = self.waits.iter().filter_map(|wait| Some((wait.id, wait.spot.clone()?)));
        board::show_waits(around.ctx, waits.collect());
        let offer = HostOffer {
            start_agent: offers::can_start(),
            report: Ok(()),
            picture: offers::can_copy(),
            video: offers::can_film(),
        };
        sw_timeline_ui::offer_on_selections(around.ctx, offer);
    }
}

/// What can be done with `selection` now, while the person writes a comment in the project `writing` or none.
fn offer(around: &Around<'_>, selection: &Selection, writing: Option<SessionId>) -> Offer {
    let has_picture = match &selection.photo {
        Photo::Failed(why) => Err(format!("It was not kept: {why}")),
        // what needs it waits
        Photo::Coming(_) | Photo::Taken(_) | Photo::Kept(_) => Ok(()),
    };
    offers::offer(around.commands, selection.session, (has_picture, writing))
}

/// The ids of `windows`.
fn ids(windows: &[Shown]) -> Vec<WindowId> {
    windows.iter().map(|shown| shown.id).collect()
}

/// `window` while it is among `windows`, else the main one, which `ctx` draws.
fn open_one(ctx: &Context, window: WindowId, windows: &[Shown]) -> WindowId {
    if windows.iter().any(|shown| shown.id == window) {
        window
    } else {
        WindowId::of(ctx)
    }
}

/// Tells in `window` that nothing was done with the selection: too many are on their way.
fn too_many(ctx: &Context, window: WindowId) {
    let why = format!("{ACTING_MAX} selections are on their way already: try again in a moment");
    board::tell(ctx, window, Note { title: "Nothing was done with the selection", why });
}

/// Tells in `window` why no agent got the selection.
fn refuse(ctx: &Context, window: WindowId, why: String) {
    board::tell(ctx, window, Note { title: NOT_GIVEN, why });
}

/// Leaves the outline at `spot` on its window until the person sends the message with the `link`.
fn mark(around: &Around<'_>, (session, tile, link): (SessionId, TileId, LinkId), spot: Spot) {
    if let Some(card) = around.commands.link_card(session, link) {
        board::add_mark(around.ctx, Mark { session, link, target: card.link.target, tile, spot });
    }
}

#[cfg(test)]
mod tests;
