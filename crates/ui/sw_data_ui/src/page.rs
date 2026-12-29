//! The page as a panel and as a widget of the app's tiles: the bar, the list, the middle and the Inspector's place.

use crate::acts::Act;
use crate::edit::{Copy, Editor, Show};
use crate::finder::{self, Look, Place};
use crate::inspect::{AskedAgain, Inspector};
use crate::list::{self, Group};
use crate::picks::Picks;
use crate::reads::{self, ListAsked, ReadDetail, ReadEntries, Shown};
use crate::settings::Said;
use crate::ways::{Came, Pasting};
use crate::wish::{self, DataWish, SessionInFront, TimelineWish};
use crate::{bar, detail, empty};
use egui::{EventFilter, Id, Key, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use sw_api::sw_api_types::{DataPathOwned, DataRefOwned};
use sw_api::sw_data_api::{ENTRIES_PAGE_MAX, EntryInfoOwned, EntryKindOwned, PlaceInfoOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::{ActionButton, Tone, UiExt as _};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};
use ww_si::Millis;

/// The list's title, also its tab's name.
pub const DATA_TITLE: &str = "Data";

/// The menu's entry of the page.
pub const DATA_INFO: WidgetInfo = WidgetInfo {
    base_title: DATA_TITLE,
    group_path: "",
    tags: &["data", "files", "tables", "scripts", "pictures", "notes"],
    spawn_fn: || Box::new(DataWidget::default()),
};
inventory::submit!(DATA_INFO);

/// How long after a read that failed the list reads again.
const RETRY: Millis<u32> = Millis::new(1_000);
/// Most entries the list reads at first, and with each "Show more".
const LISTED_MAX: usize = 50 * ENTRIES_PAGE_MAX;
/// The width of the list beside the middle.
const LIST_POINTS: f32 = 264.0;
/// The width of the Inspector's place.
const INSPECTOR_POINTS: f32 = 284.0;
/// The least width of the middle; a narrower page gives it up, since the tiles beside the page are the middle then.
const MIDDLE_POINTS_MIN: f32 = 300.0;
/// The share of a narrow page's height that the list takes.
const NARROW_LIST_SHARE: f32 = 0.6;

/// Whether `widget` is the list of the Data page.
pub fn is_data(widget: &dyn Widget) -> bool {
    widget.base_title() == DATA_INFO.base_title
}

/// Where the parts of the page stand.
struct Parts {
    list: Rect,
    /// `None` where the page is too narrow for it.
    middle: Option<Rect>,
    inspector: Rect,
}

impl Parts {
    /// The parts of `area`, which the bar is over. It says nothing of what they hold, so nothing moves as entries come.
    fn of(area: Rect) -> Self {
        let from = pos2(area.left() + LIST_POINTS, area.top());
        if area.width() < LIST_POINTS + MIDDLE_POINTS_MIN {
            let split = area.top() + area.height() * NARROW_LIST_SHARE;
            return Self {
                list: area.with_max_y(split),
                middle: None,
                inspector: area.with_min_y(split),
            };
        }
        let list = area.with_max_x(from.x);
        if area.width() < LIST_POINTS + MIDDLE_POINTS_MIN + INSPECTOR_POINTS {
            let split = area.top() + area.height() * NARROW_LIST_SHARE;
            let right = area.with_min_x(from.x);
            return Self {
                list,
                middle: Some(right.with_max_y(split)),
                inspector: right.with_min_y(split),
            };
        }
        let to = area.right() - INSPECTOR_POINTS;
        Self {
            list,
            middle: Some(Rect::from_min_max(from, pos2(to, area.bottom()))),
            inspector: area.with_min_x(to),
        }
    }
}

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
    pasting: Pasting,
    wish: Option<DataWish>,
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
        }
    }

    /// The entries listed, as last read.
    pub fn entries(&self) -> usize {
        self.shown.as_ref().map_or(0, |shown| shown.entries.len())
    }

    /// The path of the entry picked in the list; of several, the one the Inspector's place tells of.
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
                self.awaited = Some(path);
                self.show_place(Place::Pc);
            }
            None => {}
        }
    }

    /// A frame of the page: reads when something changed, and draws; never blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        self.edited(ui.ctx());
        if let Some(came) = self.pasting.poll(ui.ctx(), has_keys(ui)) {
            self.wish = Some(DataWish::Paste(match came {
                Came::Text(text) => Some(text),
                Came::NoText => None,
            }));
        }
        let mut act = bar::ui(ui);
        let gap = ui.tokens().space.xs;
        ui.add_space(gap);
        let area = ui.available_rect_before_wrap();
        let parts = Parts::of(area);
        act = act.or(within(ui, "data.list", parts.list, |ui| self.list_ui(ui)));
        let is_empty = self.is_empty_project();
        if let Some(middle) = parts.middle {
            act = act.or(within(ui, "data.middle", middle, |ui| self.middle_ui(ui)));
        }
        let picked = self.entry_picked().cloned();
        let (none, here) = (Said::default(), Place::default());
        let (said, place) = self.shown.as_ref().map_or((&none, &here), |shown| (&shown.settings, &shown.place));
        let all: Vec<&EntryInfoOwned> = self.shown.as_ref().map(|shown| shown.picked(&self.picks)).unwrap_or_default();
        let asked = place.asked();
        self.inspector.poll(ui.ctx(), picked.as_ref().map(|entry| (entry, &asked)));
        act = act.or(within(ui, "data.inspector", parts.inspector, |ui| {
            // a narrow page has no middle: the starts stand here until there is an entry to look at
            if parts.middle.is_none() && is_empty && !self.editor.is_open() {
                empty::ui(ui)
            } else {
                detail::ui(
                    ui,
                    &mut self.editor,
                    &mut self.inspector,
                    picked.as_ref().map(|entry| detail::Of { entry, all: &all, place, said }),
                )
            }
        }));
        if let Some(made) = self.inspector.take_recipe() {
            self.wish = Some(DataWish::Recipe(made));
        }
        lines(ui, area, &parts);
        ui.advance_cursor_after_rect(area);
        if let Some(act) = act {
            self.follow(ui.ctx(), act);
        }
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
        let draw = list::Draw {
            picks: &self.picks,
            reveals: std::mem::take(&mut self.reveals),
            old: self.shown.as_ref().map(|shown| shown.old).unwrap_or_default(),
            says: self.says(),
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
            ui.memory_mut(|memory| memory.request_focus(keys_id()));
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

    /// Moves the pick by the keyboard while the list has it: the arrows, Home and End; Enter opens.
    fn keys(&mut self, ui: &Ui, is_entered: bool) -> Option<Act> {
        let id = keys_id();
        ui.interact(ui.available_rect_before_wrap(), id, Sense::focusable_noninteractive());
        if is_entered {
            ui.memory_mut(|memory| memory.request_focus(id));
        } else if !ui.memory(|memory| memory.has_focus(id)) {
            return None;
        }
        let filter = EventFilter { vertical_arrows: true, ..EventFilter::default() };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
        let key = [Key::ArrowDown, Key::ArrowUp, Key::Home, Key::End, Key::Enter]
            .into_iter()
            .find(|&key| ui.input(|input| input.key_pressed(key)))?;
        if key == Key::Enter {
            return self.picks.main().is_some().then_some(Act::Open);
        }
        self.picks.step(key, &open_paths(&self.groups, &self.look));
        self.reveals = true;
        None
    }

    /// Does `act`, or keeps it as a wish for the app.
    fn follow(&mut self, ctx: &egui::Context, act: Act) {
        if !self.edit(ctx, act) {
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
        match act {
            Act::SetSetting => Some(DataWish::Settings),
            Act::NewScript => Some(DataWish::Script(None)),
            Act::Import => Some(DataWish::Import),
            Act::FromSelection => Some(DataWish::OnTimeline(TimelineWish::Selection)),
            Act::KeepFile => Some(DataWish::KeepFile),
            Act::Example => Some(DataWish::Example),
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

/// What holds the keyboard while the list has it.
fn keys_id() -> Id {
    Id::new("sw_data_ui.list.keys")
}

/// Whether a paste by the keyboard is the page's: no window asks something, and no field or tile has the keyboard.
fn has_keys(ui: &Ui) -> bool {
    ui.memory(|memory| memory.top_modal_layer().is_none() && memory.focused().is_none_or(|id| id == keys_id()))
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

/// The lines between the parts.
fn lines(ui: &Ui, area: Rect, parts: &Parts) {
    let tokens = ve_theme::Tokens::of_ui(ui);
    let line = Stroke::new(tokens.stroke.thin, tokens.colors.line);
    ui.painter().hline(area.x_range(), area.top(), line);
    if parts.middle.is_some() {
        ui.painter().vline(parts.list.right(), area.y_range(), line);
    }
    if parts.inspector.top() > area.top() {
        ui.painter().hline(parts.inspector.x_range(), parts.inspector.top(), line);
    } else {
        ui.painter().vline(parts.inspector.left(), area.y_range(), line);
    }
}

/// The page in a tile. Its place, grouping, order and folds are saved; what it lists is read again at each start.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DataWidget {
    look: Look,
    #[serde(skip)]
    panel: Option<DataPanel>,
    #[serde(skip)]
    in_front: Option<SessionInFront>,
    #[serde(skip)]
    home: sw_panels::Home,
}

#[typetag::serde]
impl Widget for DataWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.panel = sw_panels::api(cx, &self.home).map(|api| {
            let mut panel = DataPanel::new(api);
            if let Some(commands) = sw_panels::commands(cx) {
                panel = panel.making_again(Arc::new(move |path| commands.derived_again(path)));
            }
            panel.look = self.look.clone();
            panel.arrange();
            panel
        });
        self.in_front = sw_panels::commands(cx).map(|commands| Box::new(move || commands.focused()) as SessionInFront);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        DATA_INFO.base_title
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        if let (Some(panel), Some(in_front)) = (&mut self.panel, &self.in_front)
            && let Some(made) = wish::take_made(ui.ctx(), in_front())
        {
            panel.show_entry(made);
        }
        sw_panels::tile::show(self, ui, |widget| widget.panel.as_mut(), DataPanel::ui);
        let Some(panel) = &mut self.panel else { return };
        if self.look != panel.look {
            self.look = panel.look.clone();
        }
        if let (Some(wish), Some(in_front)) = (panel.take_wish(), &self.in_front) {
            wish::tell(ui.ctx(), in_front(), wish);
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "What the project keeps beside its recordings: tables, pictures, files, scripts, notes and settings.".to_owned(),
            stats: self.panel.iter().map(|panel| ("entries".to_owned(), panel.entries().to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
