//! The page as a panel and as a widget of the app's tiles: the bar, the list, the middle and the details of the entry picked.

mod details;
mod module_entries;
mod parts;
mod widget;

pub use widget::{DATA_INFO, DATA_TITLE, DataWidget, is_data};

use crate::acts::Act;
use crate::edit::{Copy, Editor, Show};
use crate::finder::{self, Look, Place};
use crate::inspect::{AskedAgain, Inspector};
use crate::list::{self, Group};
use crate::module_menu::ModuleMenu;
use crate::picks::Picks;
use crate::reads::{self, ListAsked, ReadDetail, ReadEntries, Shown};
use crate::settings::Said;
use crate::ways::{Came, Pasting};
use crate::wish::{DataWish, TimelineWish};
use crate::{bar, detail, empty};
use details::{Drawn, Tells, list_id};
use egui::{Rect, ScrollArea, Ui, UiBuilder};
use parts::{Parts, lines};
use std::cell::RefCell;
use sw_api::sw_api_types::{DataPathOwned, DataRefOwned};
use sw_api::sw_data_api::{ENTRIES_PAGE_MAX, EntryInfoOwned, EntryKindOwned, PlaceInfoOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed, inspected};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::{ActionButton, Tone, UiExt as _};
use ww_si::Millis;

/// How long after a read that failed the list reads again.
const RETRY: Millis<u32> = Millis::new(1_000);
/// Most entries the list reads at first, and with each "Show more".
const LISTED_MAX: usize = 50 * ENTRIES_PAGE_MAX;

/// The Data page.
pub struct DataPanel {
    api: Api,
    read_entries: ReadEntries,
    feed: Feed<Shown, Failed, Changes>,
    look: Look,
    /// Transient: what the search field holds.
    text: String,
    entries_max: usize,
    shown: Option<Shown>,
    /// Every place there is, as last read; kept while a list is not read.
    places: Vec<PlaceInfoOwned>,
    places_feed: Feed<Vec<PlaceInfoOwned>, Failed, Changes>,
    groups: Vec<Group>,
    failed: Option<String>,
    picks: Picks,
    /// The keyboard moved the pick: the list scrolls to it.
    reveals: bool,
    /// Transient: the entry picked by the app, not listed yet. The list scrolls to it once it is.
    awaited: Option<DataPathOwned>,
    inspector: Inspector,
    editor: Editor,
    /// Transient: where the details stand and what they wait for.
    details: Drawn,
    pasting: Pasting,
    wish: Option<DataWish>,
    /// The entries that modules have for a table.
    module_menu: Option<ModuleMenu>,
}

impl DataPanel {
    /// The page over `api`, the command API behind its gate.
    pub fn new(api: Api) -> Self {
        Self::reading(api, reads::listed(), reads::described())
    }

    /// The page over `api`, its entries read through `read_entries` and the one picked through `read_detail`.
    pub fn reading(api: Api, read_entries: ReadEntries, read_detail: ReadDetail) -> Self {
        Self {
            feed: following(&api),
            places_feed: sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Data)),
            inspector: Inspector::new(api.clone(), read_detail),
            editor: Editor::new(api.clone()),
            details: Drawn::default(),
            pasting: Pasting::default(),
            api,
            read_entries,
            look: Look::default(),
            text: String::new(),
            entries_max: LISTED_MAX,
            shown: None,
            places: Vec::new(),
            groups: list::arranged(&[], &Said::default(), list::By::default()),
            failed: None,
            picks: Picks::default(),
            reveals: false,
            awaited: None,
            wish: None,
            module_menu: None,
        }
    }

    /// The entries listed, as last read.
    pub fn entries(&self) -> usize {
        self.shown.as_ref().map_or(0, |shown| shown.entries.len())
    }

    /// The path of the entry picked in the list; of several, the one the Inspector tells of.
    pub fn picked(&self) -> Option<&str> {
        self.picks.main().map(|path| path.0.as_str())
    }

    /// What was asked of the app since the last call.
    pub fn take_wish(&mut self) -> Option<DataWish> {
        self.wish
            .take()
            .or_else(|| self.inspector.take_span().map(|range| DataWish::OnTimeline(TimelineWish::Span(range))))
    }

    /// The page that also makes a table once more that was made from a track: `again` gives what makes it.
    #[must_use]
    pub fn making_again(self, again: AskedAgain) -> Self {
        Self { inspector: self.inspector.making_again(again), ..self }
    }

    /// The same page with the entries that modules have for a table in the menu of one (DATA-25).
    #[must_use]
    pub fn with_entries(self, entries: ModuleMenu) -> Self {
        Self { module_menu: Some(entries), ..self }
    }

    /// Picks the entry at `path` of the project, and scrolls to it as soon as it is listed. What hides it goes: the other
    /// place, the search and the fold of its group.
    pub fn show_entry(&mut self, path: DataPathOwned) {
        if self.look.place != Place::Project || !self.text.is_empty() {
            self.look.place = Place::Project;
            self.text.clear();
            self.entries_max = LISTED_MAX;
            self.ask_again();
        }
        self.picks.set(path.clone());
        self.tell(Tells::Picked);
        self.awaited = Some(path);
        self.reveal_awaited();
    }

    /// Lists what `place` keeps.
    fn show_place(&mut self, place: Place) {
        self.look.place = place;
        self.entries_max = LISTED_MAX;
        self.ask_again();
    }

    /// Scrolls to the entry awaited where it is listed.
    fn reveal_awaited(&mut self) {
        let Some(path) = &self.awaited else { return };
        let is_there = |group: &&Group| group.lines.iter().any(|line| line.path == *path);
        let Some(group) = self.groups.iter().find(is_there) else { return };
        if !self.look.folds.is_open(group) {
            self.look.folds.turn(group);
        }
        self.reveals = true;
        self.awaited = None;
    }

    /// Shows what the last edit made or moved.
    fn edited(&mut self, ctx: &egui::Context) {
        match self.editor.poll(ctx) {
            Some(Show::Entry(changed)) => self.show_entry(changed),
            Some(Show::Place(place)) => self.show_place(place),
            Some(Show::OnPc(path)) => {
                self.picks.set(path.clone());
                self.tell(Tells::Picked);
                self.awaited = Some(path);
                self.show_place(Place::Pc);
            }
            None => {}
        }
    }

    /// A frame of the page: reads when something changed, and draws; never blocks. In a window with an Inspector the details of
    /// the entry picked are drawn there.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        self.edited(ui.ctx());
        if let Some(came) = self.pasting.poll(ui.ctx(), self.has_keys(ui)) {
            self.wish = Some(DataWish::Paste(match came {
                Came::Text(text) => Some(text),
                Came::NoText => None,
            }));
        }
        let clicked = self.take_clicked();
        let mut act = bar::ui(ui).or(clicked);
        let gap = ui.tokens().space.xs;
        ui.add_space(gap);
        let area = ui.available_rect_before_wrap();
        let parts = if inspected::is_here(ui.ctx()) {
            Parts::beside_inspector(area, self.is_empty_project())
        } else {
            Parts::of(area)
        };
        act = act.or(within(ui, "data.list", parts.list, |ui| self.list_ui(ui)));
        if let Some(middle) = parts.middle {
            act = act.or(within(ui, "data.middle", middle, |ui| self.middle_ui(ui)));
        }
        self.poll_picked(ui.ctx());
        if let Some(details) = parts.details {
            let has_middle = parts.middle.is_some();
            act = act.or(within(ui, "data.inspector", details, |ui| self.place_ui(ui, has_middle)));
        }
        if let Some(made) = self.inspector.take_recipe() {
            self.wish = Some(DataWish::Recipe(made));
        }
        lines(ui, area, &parts);
        ui.advance_cursor_after_rect(area);
        if let Some(act) = act {
            self.follow(ui.ctx(), act);
        }
        self.tell_needs();
    }

    /// Does `act` of the entry picked, where it is on for it.
    fn change(&mut self, ctx: &egui::Context, act: Act) {
        let Some((entry, place)) = self.picked_for(act) else { return };
        match act {
            Act::Rename => self.editor.rename(&entry, &place),
            Act::Note => self.editor.note(&entry, self.inspector.note()),
            Act::KeepOnPc => self.editor.copy(&Copy::ToPc(entry.path)),
            Act::TakeIn => self.editor.copy(&Copy::IntoProject(DataRefOwned { place: place.asked(), path: entry.path })),
            Act::TakeOut => self.editor.take_out(ctx, entry.path),
            Act::OpenOutside => self.editor.open_outside(entry.path),
            _ => self.editor.remove(entry.path, &place),
        }
    }

    /// The project was read, nothing narrows the list, and there is no entry.
    fn is_empty_project(&self) -> bool {
        let is_read_empty = self.shown.as_ref().is_some_and(|shown| shown.entries.is_empty());
        is_read_empty && self.look.place == Place::Project && self.text.trim().is_empty()
    }

    /// The entry picked and its place, where `act` is on for it.
    fn picked_for(&self, act: Act) -> Option<(EntryInfoOwned, Place)> {
        let (entry, shown) = (self.entry_picked()?, self.shown.as_ref()?);
        let off = act.off_for_all(&shown.picked(&self.picks), &shown.place);
        off.is_none().then(|| (entry.clone(), shown.place.clone()))
    }

    fn entry_picked(&self) -> Option<&EntryInfoOwned> {
        let (shown, picked) = (self.shown.as_ref()?, self.picks.main()?);
        shown.entries.iter().find(|entry| entry.path == *picked)
    }

    fn middle_ui(&self, ui: &mut Ui) -> Option<Act> {
        if self.is_empty_project() {
            return empty::ui(ui);
        }
        if self.shown.is_some() {
            detail::nothing_open(ui, "Double-click an entry, or press Enter on it, to open it in a tile");
        }
        None
    }

    fn list_ui(&mut self, ui: &mut Ui) -> Option<Act> {
        let did = finder::ui(ui, &mut self.look, &self.places, &mut self.text);
        if did.asks_again {
            self.entries_max = LISTED_MAX;
            self.ask_again();
        }
        if did.arranges {
            self.arrange();
        }
        if let Some(why) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The data could not be read: {why}"));
        }
        let keyed = self.keys(ui, did.enters_list);
        let (shown, picks) = (&self.shown, &self.picks);
        let off = |act: Act, path: &DataPathOwned| match shown {
            Some(shown) => shown.off(act, path, picks),
            None => act.off_for_all(&[], &Place::default()),
        };
        let chosen = RefCell::new(None);
        let known = (self.module_menu.as_ref(), self.shown.as_ref(), &self.inspector);
        let more = |ui: &mut Ui, path: &DataPathOwned| {
            if let Some(wish) = module_entries::ui(known, ui, path) {
                chosen.replace(Some(wish));
                ui.close();
            }
        };
        let draw = list::Draw {
            picks: &self.picks,
            reveals: std::mem::take(&mut self.reveals),
            old: self.shown.as_ref().map(|shown| shown.old).unwrap_or_default(),
            says: self.says(),
            off: &off,
            more: &more,
        };
        let (groups, folds) = (&self.groups, &mut self.look.folds);
        let left_out = self.shown.as_ref().map_or(0, |shown| shown.left_out.get());
        let (listed, is_more) = ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let listed = list::ui(ui, groups, folds, &draw);
                let more = ActionButton::new("Show more", "Reads the next entries into the list; a search finds them too");
                let is_more = left_out > 0 && {
                    ui.muted_label(format!("{left_out} entries are not read yet"));
                    ui.add(more).clicked()
                };
                (listed, is_more)
            })
            .inner;
        if is_more {
            self.entries_max = self.entries_max.saturating_add(LISTED_MAX);
            self.ask_again();
        }
        if let Some((path, way)) = listed.picked {
            self.picks.click(way, path, &open_paths(&self.groups, &self.look));
            ui.memory_mut(|memory| memory.request_focus(list_id()));
            self.tell(Tells::Picked);
        }
        if let Some(wish) = chosen.into_inner() {
            self.wish = Some(wish);
        }
        did.act.or(keyed).or(listed.act)
    }

    /// What an empty group says while it is not known, or known for another reason, that nothing is there.
    fn says(&self) -> Option<&'static str> {
        if self.failed.is_some() {
            Some("Not read")
        } else if self.shown.is_none() {
            Some("Reading…")
        } else {
            (!self.text.trim().is_empty()).then_some("Nothing here fits the search")
        }
    }

    /// Does `act`, or keeps it as a wish for the app.
    fn follow(&mut self, ctx: &egui::Context, act: Act) {
        if act == Act::Details {
            self.enter_details();
        } else if !self.edit(ctx, act) {
            self.wish = self.wish_of(act).or(self.wish.take());
        }
    }

    /// Does `act` where the page does it itself; whether it does.
    fn edit(&mut self, ctx: &egui::Context, act: Act) -> bool {
        match act {
            Act::NewNote => self.editor.new_note(),
            Act::NewTable => self.editor.new_table(),
            Act::Rename | Act::Note | Act::Remove | Act::KeepOnPc | Act::TakeIn | Act::TakeOut | Act::OpenOutside => self.change(ctx, act),
            Act::BringInOld => self.editor.bring_in_old(),
            Act::Paste => self.pasting.ask(ctx),
            Act::Attach => self.editor.attach(),
            Act::Detach => {
                if let Place::Attached(name) = &self.look.place {
                    self.editor.detach(name.clone());
                }
            }
            _ => return false,
        }
        true
    }

    /// The paths of all that are picked, where `act` is on for them.
    fn all_picked_for(&self, act: Act) -> Option<Vec<DataPathOwned>> {
        let shown = self.picked_for(act).and(self.shown.as_ref())?;
        Some(shown.picked(&self.picks).into_iter().map(|entry| entry.path.clone()).collect())
    }

    /// What `act` asks of the window.
    fn wish_of(&self, act: Act) -> Option<DataWish> {
        if let Some(wish) = DataWish::of_none(act) {
            return Some(wish);
        }
        match act {
            Act::Step => self.all_picked_for(act).map(DataWish::Step),
            Act::EachRecipe => self.all_picked_for(act).map(DataWish::EachRecipe),
            Act::Export => self.picked_for(act).map(|(entry, _)| DataWish::Export(entry.path)),
            Act::Open => self.picked_for(act).map(|(entry, place)| opens(entry, &place)),
            _ => {
                debug_assert!(act.off().is_some(), "{act:?} is on, and nothing does it");
                None
            }
        }
    }

    fn ask_again(&mut self) {
        self.feed = following(&self.api);
    }

    fn arrange(&mut self) {
        self.groups = match &self.shown {
            Some(shown) => list::arranged(&shown.entries, &shown.settings, self.look.by),
            None => list::arranged(&[], &Said::default(), self.look.by),
        };
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let (api, read_entries) = (&self.api, &self.read_entries);
        let read_places = || sw_panels::run(api, Spec::read("data.places"), reads::places);
        // the last list stays where they are not read: an entry of a place that is gone says why itself
        if let Some(places) = self.places_feed.poll(ctx, read_places).into_iter().filter_map(Result::ok).next_back() {
            self.places = places;
        }
        let _unread = sw_panels::failed_read(&mut self.places_feed, ctx, RETRY);
        let asked = ListAsked::of(&self.look, &self.text, self.entries_max);
        let read = || {
            let (read_entries, asked) = (read_entries.clone(), asked.clone());
            sw_panels::run(api, Spec::read("data.list"), move |caller| reads::read(caller, read_entries.clone(), asked.clone()))
        };
        let done = self.feed.poll(ctx, read);
        if let Some(shown) = done.into_iter().filter_map(Result::ok).next_back() {
            self.shown = Some(shown);
            self.failed = None;
            self.arrange();
            self.reveal_awaited();
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            // What was listed is no longer known to be true.
            self.failed = Some(why);
            self.shown = None;
            self.arrange();
        }
    }
}

/// The paths of the lines of `groups` that are not folded, from the top down.
fn open_paths<'a>(groups: &'a [Group], look: &Look) -> Vec<&'a DataPathOwned> {
    let open = groups.iter().filter(|group| look.folds.is_open(group));
    open.flat_map(|group| group.lines.iter().map(|line| &line.path)).collect()
}

/// Where `entry` of `place` opens.
fn opens(entry: EntryInfoOwned, place: &Place) -> DataWish {
    match entry.kind {
        _ if *place != Place::Project => DataWish::Elsewhere(DataRefOwned { place: place.asked(), path: entry.path }),
        EntryKindOwned::Script { script, .. } => DataWish::Script(Some(script)),
        EntryKindOwned::Setting => DataWish::Settings,
        EntryKindOwned::Recipe { .. } => DataWish::Recipe(entry.path),
        _ => DataWish::Entry(entry.path),
    }
}

/// The feed of the page's reads: a change of the project's data or scripts makes one due.
fn following(api: &Api) -> Feed<Shown, Failed, Changes> {
    sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Data | ChangeKind::Scripts))
}

/// Draws a part of the page in `rect` with a margin, cut to it.
fn within<R>(ui: &mut Ui, id: &'static str, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let inside = rect.shrink(ui.tokens().space.s);
    ui.scope_builder(UiBuilder::new().id_salt(id).max_rect(inside), |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        add(ui)
    })
    .inner
}
