//! The list of the parts that can be added while a panel is unlocked: the plain ones, and for each item of a connected
//! device those that fit it. A click adds one at the next free place.

use crate::ask::Ask;
use crate::hands::{INSIDE, NO_BOARD, REMOVE};
use crate::nest::name_of;
use crate::seats::Seats;
use crate::stock::Stock;
use crate::view::PanelView;
use egui::{Button, DragValue, Role, ScrollArea, Ui, UiBuilder, WidgetInfo};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_fields_ui::DeviceItem;
use sw_panel_files::Position;
use sw_panel_files::add::{Addition, Item};
use sw_panel_files::name::new_device;
use sw_panel_files::offer::{Group, Offered, Offers, fitting};
use sw_panel_files::step::Step;
use sw_panel_files::word::Word;
use sw_tree::device::Connected;
use ve_basics::FoldRest;
use ve_device::Choice;
use ve_theme::Tip;
use ve_theme::props::hint;
use ww_self::ApiBundleOwned;

/// The parts of `ww_panel` that a file of a project cannot have: what is on the button, its name, and what the part is.
const OF_MODULES: [(&str, &str, &str); 2] = [
    ("settings", "Add settings", "The settings of a module as a form"),
    ("canvas", "Add a canvas", "A picture that a module draws"),
];
/// Why not.
const NO_MODULE: &str = "It shows what a module sends, and no module stands behind a panel file";
/// The height of the list in points, whatever is in it. The parts stand under it: a list that grew as the API of a device
/// came, or as a part was picked, would move them away from the pointer.
const LIST_HEIGHT: f32 = 240.0;
/// Why nothing is done to a part while none is picked.
const NONE_PICKED: &str = "No part is picked: click one first";

/// What the list shows, and the APIs it is made of.
#[derive(Default)]
pub(crate) struct Palette {
    stock: Stock,
    /// The role of the device whose items are listed, once the person chose one.
    role: Option<String>,
    /// The element of each array whose items are added, by the path of the array; 0 where none was chosen.
    elements: BTreeMap<String, u32>,
    /// The items of the API listed last, until it or an element is another one.
    listed: Option<(Arc<ApiBundleOwned>, Arc<Offers>)>,
}

impl Palette {
    /// Takes the APIs that came since the last frame; it never blocks.
    pub(crate) fn poll(&mut self, seats: &Seats) {
        self.stock.poll(seats);
    }

    /// The part that an item dragged from a device's panel gets, and its device.
    ///
    /// # Errors
    ///
    /// Why the panel does not take it, as a sentence.
    pub(crate) fn fitting(&mut self, seats: &Seats, item: &DeviceItem) -> Result<(Word, Connected), String> {
        let device = seats.connected()?.iter().find(|device| device.role == item.role);
        let device = device.ok_or_else(|| format!("{} is no device that is connected by itself", item.role))?;
        let model = self.stock.model(seats, &item.role).ok_or("The API of the device is being read")??;
        let word = fitting(&item.path, &model)?.into_iter().next();
        word.map(|word| (word, device.clone())).ok_or_else(|| "No part fits it".to_owned())
    }

    /// What the device with the API `model` offers.
    fn offers(&mut self, model: &Arc<ApiBundleOwned>) -> Arc<Offers> {
        if let Some((_, offers)) = self.listed.as_ref().filter(|(listed, _)| Arc::ptr_eq(listed, model)) {
            return Arc::clone(offers);
        }
        let element = |array: &str| self.elements.get(array).copied().unwrap_or(0);
        let offers = Arc::new(Offers::of(model, &element));
        self.listed = Some((Arc::clone(model), Arc::clone(&offers)));
        offers
    }

    /// The field that picks the element of `array`.
    fn element(&mut self, ui: &mut Ui, array: &str) {
        let mut element = self.elements.get(array).copied().unwrap_or(0);
        let field = ui.add(DragValue::new(&mut element).speed(0.1));
        let about = format!("Which element of {array} the parts show: drag or type its index");
        if Tip::new("Element").text(about).show(field).changed() {
            self.elements.insert(array.to_owned(), element);
            self.listed = None;
        }
    }
}

/// The new part `word` of the item `path` of a device, in the container and at the place `to`.
pub(crate) fn addition(
    view: &PanelView,
    word: Word,
    (device, path): (&Connected, &str),
    (into, near): (Option<String>, Option<Position>),
) -> Ask {
    let id = view.seats.id_of(&device.role, &device.api);
    let item = Item {
        device: id.map_or_else(|| new_device(&view.panel, &device.api), str::to_owned),
        api: device.api.clone(),
        path: path.to_owned(),
    };
    let new = Addition { word, item: Some(item), label: String::new(), into, near };
    Ask::Add { new: Box::new(new), role: Some(device.role.clone()) }
}

/// A frame of the list.
pub(crate) fn ui(ui: &mut Ui, palette: &mut Palette, view: &PanelView, asks: &mut Vec<Ask>) {
    // an id that does not count what stands above: a line that comes there would take a click from the button it is on
    let builder = UiBuilder::new().scope_id(ui.scope_id().with("parts to add"));
    ui.scope_builder(builder, |ui| {
        let area = ScrollArea::vertical().max_height(LIST_HEIGHT).min_scrolled_height(LIST_HEIGHT);
        area.auto_shrink(false).show(ui, |ui| list(ui, palette, view, asks));
    });
}

fn list(ui: &mut Ui, palette: &mut Palette, view: &PanelView, asks: &mut Vec<Ask>) {
    in_hand(ui, view, asks);
    let into = view.container();
    hint(
        ui,
        match into {
            Some(node) => format!("A click adds a part to {}, at the next free place.", name_of(node)),
            None => "A click adds a part at the end of the panel. In a grid or a free area it can be moved by hand.".to_owned(),
        },
    );
    let into = into.map(|node| node.id.clone());
    plain(ui, into.as_deref(), asks);
    let devices = match view.seats.connected() {
        Ok(devices) => devices,
        Err(why) => return drop(hint(ui, why)),
    };
    if let Some(device) = chosen(ui, palette, view, devices) {
        items(ui, palette, view, (device, into.as_deref()), asks);
    }
}

/// What can be done to the part that is picked, and the way back from a board inside a part.
fn in_hand(ui: &mut Ui, view: &PanelView, asks: &mut Vec<Ask>) {
    let picked = view.arranging.picked().and_then(|id| view.find(id));
    let node = picked.and_then(|at| view.node(at)).map(|(node, _)| node);
    ui.horizontal_wrapped(|ui| {
        ui.label(node.map_or_else(|| "No part is picked".to_owned(), |node| format!("Picked: {}", name_of(node))));
        let about = "Takes the part and what stands in it out of the file. Delete does the same, and an undo brings it back.";
        if button(ui, (REMOVE, "Remove the picked part"), about, node.is_none().then_some(NONE_PICKED))
            && let Some(node) = node
        {
            asks.push(Ask::Step(Step::Remove(node.id.clone())));
        }
        let board = picked
            .and_then(|at| view.room_in(at))
            .filter(|board| view.arranging.inside() != Some(board.id.as_str()));
        let off = match (node, board) {
            (None, _) => Some(NONE_PICKED),
            (_, None) if view.arranging.inside().is_some() => Some("Its parts are in the hand already, or it has none with a place"),
            (_, None) => Some(NO_BOARD),
            _ => None,
        };
        let about = "The parts in the picked part are moved, resized, added and removed then.";
        if button(ui, (INSIDE, "Arrange inside the picked part"), about, off) {
            asks.extend(board.map(|board| Ask::Inside(Some(board.id.clone()))));
        }
        let about = "The parts of the panel itself are in the hand again, and what stands in them rests.";
        let off = view.arranging.inside().is_none().then_some("The parts of the panel itself are in the hand now");
        if button(ui, ("Back", "Back to the whole panel"), about, off) {
            asks.push(Ask::Inside(None));
        }
    });
}

/// The parts that show nothing of a device.
fn plain(ui: &mut Ui, into: Option<&str>, asks: &mut Vec<Ask>) {
    ui.horizontal_wrapped(|ui| {
        for word in Word::PLAIN {
            if button(ui, (word.noun(), &format!("Add {}", word.named())), word.about(), None) {
                let into = into.map(str::to_owned);
                let new = Addition { word, item: None, label: String::new(), into, near: None };
                asks.push(Ask::Add { new: Box::new(new), role: None });
            }
        }
        for (noun, name, about) in OF_MODULES {
            button(ui, (noun, name), about, Some(NO_MODULE));
        }
    });
}

/// The device whose items are listed: the one chosen, else the first of the panel, else the first connected.
fn chosen<'d>(ui: &mut Ui, palette: &mut Palette, view: &PanelView, devices: &'d [Connected]) -> Option<&'d Connected> {
    if devices.is_empty() {
        hint(ui, "No device is connected. Its items are listed here once it is.");
        return None;
    }
    let of_panel = || view.seats.iter().find_map(|seat| seat.role());
    let at = |role: &str| devices.iter().position(|device| device.role == role);
    let shown = palette.role.as_deref().and_then(at).or_else(|| of_panel().and_then(at)).unwrap_or(0);
    let about = "The connected device whose items are listed here";
    let choice = devices
        .iter()
        .fold(Choice::new("Items of", about, Some(shown)), |choice, device| choice.item(&device.role, &device.api));
    if let Some(device) = choice.show(ui).wanted.and_then(|at| devices.get(at)) {
        palette.role = Some(device.role.clone());
        palette.elements.clear();
        palette.listed = None;
        return Some(device);
    }
    devices.get(shown)
}

/// The items of `device` in the groups it has them in.
fn items(ui: &mut Ui, palette: &mut Palette, view: &PanelView, (device, into): (&Connected, Option<&str>), asks: &mut Vec<Ask>) {
    let model = match palette.stock.model(&view.seats, &device.role) {
        None => return drop(hint(ui, "The API of the device is being read.")),
        Some(Err(why)) => return drop(hint(ui, why)),
        Some(Ok(model)) => model,
    };
    let offers = palette.offers(&model);
    for (at, group) in offers.groups.iter().enumerate() {
        let title = title_of(group, &device.role);
        let salt = (&device.role, group.array.as_ref().unwrap_or(&group.path));
        let mut fold = FoldRest::new(ui, salt).default_open(ui, at == 0);
        let header = fold.header(ui, title);
        Tip::new("Group")
            .text("The items as the device groups them. A click shows or folds them.")
            .show(header);
        fold.body(ui, |ui| {
            if let Some(array) = &group.array {
                palette.element(ui, array);
            }
            for item in &group.items {
                if let Some(word) = item_ui(ui, palette, item) {
                    let to = (into.map(str::to_owned), None);
                    asks.push(addition(view, word, (device, &item.path), to));
                }
            }
        });
    }
    if offers.is_cut {
        hint(ui, "The device has more items than are listed here. Any of them can be written in the file.");
    }
}

fn title_of(group: &Group, role: &str) -> String {
    let name = if group.path.is_empty() { role } else { &group.path };
    format!("{name}: {} items", group.items.len())
}

/// A row of the list: the item, which a click adds as the part that fits it best, and the other parts that fit it. The part
/// that was clicked.
fn item_ui(ui: &mut Ui, palette: &mut Palette, item: &Offered) -> Option<Word> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        let (words, off) = match &item.words {
            Ok(words) => (words.as_slice(), None),
            Err(why) => (&[][..], Some(why.as_str())),
        };
        let usual = words
            .first()
            .map_or_else(String::new, |word| format!("A click adds {}. {}.", word.named(), word.about()));
        let about = format!("{}\n{usual}", item.docs);
        if button(ui, (&item.name, &format!("Add {}", item.path)), about.trim(), off) {
            clicked = words.first().copied();
        }
        for word in words.iter().skip(1) {
            if button(ui, (word.noun(), &format!("Add {} of {}", word.named(), item.path)), word.about(), None) {
                clicked = Some(*word);
            }
        }
        if let Some(array) = &item.array {
            palette.element(ui, array);
        }
    });
    clicked
}

/// A small button with `text` on it, called `name`; whether it was clicked. `off` says why it cannot be.
fn button(ui: &mut Ui, (text, name): (&str, &str), about: &str, off: Option<&str>) -> bool {
    let shown = ui.add_enabled(off.is_none(), Button::new(text).small());
    shown.widget_info(|| WidgetInfo::labeled(Role::Button, off.is_none(), name));
    Tip::new(name).text(about).off_because(off).show(shown).clicked()
}
