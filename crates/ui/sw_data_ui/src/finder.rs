//! What stands over the list: the places, the search field, and how the entries are grouped and sorted.

use crate::acts::Act;
use crate::list::{By, Folds};
use egui::{Key, Ui};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::{DATA_PLACE_NAME_MAX, DataPlaceOwned};
use sw_api::sw_data_api::{EntrySort, PlaceInfoOwned, SEARCH_MAX};
use ve_theme::icons::ph;
use ve_theme::props::filter_field;
use ve_theme::segments::{Segment, Segments};
use ve_theme::{ActionButton, Tip};
use ww_api::prelude::MaxLen;

/// The search field's name.
pub(crate) const SEARCH: &str = "Name, column or condition";
/// Most characters searched for: the longest take four bytes each.
const SEARCH_CHARS_MAX: usize = SEARCH_MAX / 4;

/// Where the entries listed are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Place {
    /// The project of the window.
    #[default]
    Project,
    /// This PC, for every project.
    Pc,
    /// The folder or the project attached under this name.
    Attached(MaxLen<String, DATA_PLACE_NAME_MAX>),
}

impl Place {
    /// The place `asked`; `None` for one this version does not know.
    pub(crate) fn of(asked: &DataPlaceOwned) -> Option<Self> {
        match asked {
            DataPlaceOwned::Project => Some(Self::Project),
            DataPlaceOwned::Pc => Some(Self::Pc),
            DataPlaceOwned::Attached(name) => Some(Self::Attached(name.clone())),
            DataPlaceOwned::Unknown(_) => None,
        }
    }

    /// What it is called in a sentence and in the title of a tile.
    pub(crate) fn title(&self) -> String {
        match self {
            Self::Project => "The project in front".to_owned(),
            Self::Pc => "This PC".to_owned(),
            Self::Attached(name) => sw_panels::shown_name(name),
        }
    }

    pub(crate) fn asked(&self) -> DataPlaceOwned {
        match self {
            Self::Project => DataPlaceOwned::Project,
            Self::Pc => DataPlaceOwned::Pc,
            Self::Attached(name) => DataPlaceOwned::Attached(name.clone()),
        }
    }
}

/// The order within a group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Order {
    /// By name.
    #[default]
    Name,
    /// The one changed last first.
    Newest,
    /// The largest first.
    Largest,
}

impl Order {
    pub(crate) const fn asked(self) -> EntrySort {
        match self {
            Self::Name => EntrySort::Path,
            Self::Newest => EntrySort::Newest,
            Self::Largest => EntrySort::Largest,
        }
    }
}

/// How the list looks: what a layout saves of the page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Look {
    pub(crate) place: Place,
    pub(crate) by: By,
    pub(crate) order: Order,
    pub(crate) folds: Folds,
}

/// What happened over the list.
#[derive(Default)]
pub(crate) struct Did {
    /// Another place, order or text: the entries are asked for again.
    pub(crate) asks_again: bool,
    /// Another grouping of the same entries.
    pub(crate) arranges: bool,
    /// The arrow down in the search field: the keyboard goes to the list.
    pub(crate) enters_list: bool,
    pub(crate) act: Option<Act>,
}

/// Draws the places with those of `attached`, the search field over `text`, and the menus.
pub(crate) fn ui(ui: &mut Ui, look: &mut Look, attached: &[PlaceInfoOwned], text: &mut String) -> Did {
    let mut did = Did::default();
    places(ui, look, attached, &mut did);
    search(ui, text, &mut did);
    ui.horizontal_wrapped(|ui| {
        grouping(ui, look, &mut did);
        order(ui, look, &mut did);
        let act = Act::SearchFiles;
        let button = ActionButton::new(act.label(), act.help()).disabled_because(act.off());
        if ui.add(button).clicked() {
            did.act = Some(act);
        }
    });
    did
}

fn places(ui: &mut Ui, look: &mut Look, attached: &[PlaceInfoOwned], did: &mut Did) {
    ui.horizontal_wrapped(|ui| {
        let mut items = vec![
            (
                Place::Project,
                Segment::text("This project", "What this project keeps; it goes along when the project is sent"),
            ),
            (
                Place::Pc,
                Segment::text("This PC", "What this PC keeps for every project, and what is attached from elsewhere"),
            ),
        ];
        items.extend(attached.iter().filter_map(segment));
        // one saved as the place shown, and let go since: it stays in sight until another is picked
        if !items.iter().any(|(place, _)| *place == look.place)
            && let Place::Attached(name) = &look.place
        {
            let gone = Segment::text(sw_panels::shown_name(name), "It is not attached any more");
            items.push((look.place.clone(), gone));
        }
        let out = Segments::new("data.places").choice(&look.place, items).show(ui);
        if let Some(place) = out.picked {
            look.place = place;
            did.asks_again = true;
        }
        let is_attached = matches!(look.place, Place::Attached(_));
        for (act, icon) in [(Act::Attach, ph::PLUS), (Act::Detach, ph::X)] {
            let nothing = (act == Act::Detach && !is_attached).then_some("Pick an attached place first");
            let button = ActionButton::icon(icon, act.label(), act.help()).disabled_because(act.off().or(nothing));
            if ui.add(button).clicked() {
                did.act = Some(act);
            }
        }
    });
}

/// The control of `place`, where it is attached.
fn segment(place: &PlaceInfoOwned) -> Option<(Place, Segment)> {
    let DataPlaceOwned::Attached(name) = &place.place else {
        return None;
    };
    let shown = sw_panels::shown_name(name);
    let path = place.path.as_ref().map(|path| sw_panels::shown(&path.0)).unwrap_or_default();
    let segment = if place.is_here {
        Segment::text(shown, format!("Attached, to read: {path}"))
    } else {
        Segment::text(format!("{shown}, not here"), format!("Its drive or its file is not here now: {path}"))
    };
    Some((Place::Attached(name.clone()), segment))
}

fn search(ui: &mut Ui, text: &mut String, did: &mut Did) {
    let field = filter_field(ui, text, SEARCH);
    if text.chars().count() > SEARCH_CHARS_MAX {
        *text = text.chars().take(SEARCH_CHARS_MAX).collect();
    }
    did.asks_again |= field.changed();
    if field.has_focus() && ui.input(|input| input.key_pressed(Key::ArrowDown)) {
        did.enters_list = true;
    }
    if field.lost_focus() && ui.input(|input| input.key_pressed(Key::Escape)) && !text.is_empty() {
        text.clear();
        did.asks_again = true;
    }
    Tip::new("Search")
        .text("Finds entries by name, column, unit, condition and note. The arrow down goes to the list, Escape clears the text.")
        .show(field);
}

fn grouping(ui: &mut Ui, look: &mut Look, did: &mut Did) {
    let items = [
        (By::Kind, "Kind", "Tables, pictures, files, scripts, notes and settings apart"),
        (By::Folder, "Folder", "By the folder each entry lies in"),
        (By::Maker, "Maker", "By the person or the agent who changed it last"),
    ];
    let said = items.iter().find(|(by, ..)| *by == look.by).map_or("", |(_, said, _)| *said);
    let menu = ui.menu_button(format!("By {} {}", said.to_lowercase(), ph::CARET_DOWN), |ui| {
        let picked = choices(ui, look.by, &items);
        let why = "Not built yet: the list does not read the conditions of its entries in this version";
        let condition = ActionButton::new("Condition", "By a condition the entries share").disabled_because(Some(why));
        let is_off = ui.add(condition).clicked();
        debug_assert!(!is_off, "a control that is off is not clicked");
        picked
    });
    Tip::new("Grouping").text("What the list is grouped by").show(menu.response);
    if let Some(by) = menu.inner.flatten() {
        look.by = by;
        did.arranges = true;
    }
}

fn order(ui: &mut Ui, look: &mut Look, did: &mut Did) {
    let items = [
        (Order::Name, "Name", "From A to Z"),
        (Order::Newest, "Newest", "The one changed last first"),
        (Order::Largest, "Largest", "The one that takes most room first"),
    ];
    let said = items.iter().find(|(order, ..)| *order == look.order).map_or("", |(_, said, _)| *said);
    let menu = ui.menu_button(format!("{said} {}", ph::CARET_DOWN), |ui| choices(ui, look.order, &items));
    Tip::new("Order").text("The order of the entries within a group").show(menu.response);
    if let Some(order) = menu.inner.flatten() {
        look.order = order;
        did.asks_again = true;
    }
}

/// The items of a menu that picks one; the pick.
fn choices<T: Copy + PartialEq>(ui: &mut Ui, now: T, items: &[(T, &str, &str)]) -> Option<T> {
    let mut picked = None;
    for &(value, label, help) in items {
        let item = ui.selectable_label(value == now, label);
        if Tip::new(label).text(help).show(item).clicked() {
            picked = Some(value);
            ui.close();
        }
    }
    picked
}
