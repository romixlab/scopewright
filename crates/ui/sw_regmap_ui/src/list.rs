//! The list of the registers with their values: a filter by name or address, and the groups, each under a fold.

use crate::editor::{RegisterEditor, Shelf};
use crate::words::{address, digits, short, unit};
use egui::collapsing_header::paint_default_icon;
use egui::{Align, Atom, Button, IdSalt, Layout, Rect, Response, RichText, ScrollArea, TextEdit, Ui, UiBuilder, WidgetInfo};
use egui::{Role, pos2, vec2};
use std::sync::Arc;
use sw_regmap::{ChipMap, ChipRegister};
use ve_device::Value;
use ve_theme::{Tip, UiExt as _};

/// Room of the digits of a value, in points; a longer value takes more.
const DIGITS_WIDTH: f32 = 62.0;
/// Room of one digit of a longer value, in points.
const DIGIT_WIDTH: f32 = 8.0;
/// Room of the unit behind the digits, with the space before it, in points; a longer unit takes more.
const UNIT_WIDTH: f32 = 50.0;
/// Room of one letter of a longer unit, in points.
const LETTER_WIDTH: f32 = 7.0;
/// Room around a longer unit: the space before it and the sign of trouble behind it, in points.
const AROUND_UNIT: f32 = 24.0;
/// Room of the triangle of a fold, in points.
const FOLD_WIDTH: f32 = 12.0;
/// Width of the field of the filter, in points.
const FILTER_WIDTH: f32 = 130.0;
/// Most characters of the filter.
const FILTER_CHARS_MAX: usize = 64;
/// Up to this many registers each is drawn in every frame; of a longer list only the ones in view.
const DRAWN_MAX: usize = 512;

/// What a click in the list asks for.
enum Asked {
    /// To show this register, by its place in the map.
    Pick(usize),
    /// To fold or unfold the group at this place.
    Fold(usize, bool),
}

impl RegisterEditor {
    /// The filter, then the registers under the names of their groups, in at most `height`.
    pub(crate) fn list(&mut self, ui: &mut Ui, height: f32) {
        let map = Arc::clone(self.map());
        let shelves = self.filtered();
        let shown = shelves.iter().map(|(_, shelf)| shelf.places.len()).sum();
        self.filter_field(ui, &map, shown);
        if shown == 0 {
            ui.muted_label("No register has this name or address.");
        }
        let mut asked = None;
        ScrollArea::vertical()
            .id_salt("registers")
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (at, shelf) in &shelves {
                    let is_open = self.is_open(*at);
                    if self.fold(ui, &map, shelf, is_open).clicked() {
                        asked = Some(Asked::Fold(*at, !is_open));
                    }
                    if is_open {
                        asked = self.shelf(ui, &map, shelf).map(Asked::Pick).or(asked.take());
                    }
                }
            });
        match asked {
            Some(Asked::Pick(place)) => map.registers.get(place).into_iter().for_each(|register| self.pick(register)),
            Some(Asked::Fold(at, is_open)) => self.set_open(at, is_open),
            None => {}
        }
    }

    /// The groups with the registers the filter leaves, each with its place among the groups.
    fn filtered(&self) -> Vec<(usize, Shelf)> {
        let wanted = self.filter.trim().to_lowercase();
        let has =
            |register: &ChipRegister| register.name.to_lowercase().contains(&wanted) || address(self.map(), register).contains(&wanted);
        let keep = |(at, shelf): (usize, &Shelf)| {
            let of = |place: &&usize| wanted.is_empty() || self.map().registers.get(**place).is_some_and(has);
            let places: Vec<usize> = shelf.places.iter().filter(of).copied().collect();
            (!places.is_empty()).then(|| (at, Shelf { title: shelf.title.clone(), places }))
        };
        self.shelves.iter().enumerate().filter_map(keep).collect()
    }

    /// The field of the filter, and how many registers there are.
    fn filter_field(&mut self, ui: &mut Ui, map: &ChipMap, shown: usize) {
        ui.horizontal(|ui| {
            let edit = TextEdit::singleline(&mut self.filter)
                .hint_text("name or address")
                .char_limit(FILTER_CHARS_MAX)
                .min_size(vec2(FILTER_WIDTH, 0.0))
                .desired_width(FILTER_WIDTH);
            let field = ui.add(edit);
            field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Filter of the registers"));
            Tip::new("Filter")
                .text("Shows only the registers with this in their name or address, those of folded groups too")
                .show(field);
            let count = match (map.registers.len(), shown) {
                (1, 1) => "1 register".to_owned(),
                (all, shown) if all == shown => format!("{all} registers"),
                (all, shown) => format!("{shown} of {all} registers"),
            };
            Tip::new(&*map.chip).text(&*map.description).show(ui.muted_label(count));
        });
    }

    /// The head of `shelf`: its name, how many registers it has and how many of them were read. A click folds it.
    fn fold(&self, ui: &mut Ui, map: &ChipMap, shelf: &Shelf, is_open: bool) -> Response {
        let all = shelf.places.len();
        let is_read = |place: &&usize| map.registers.get(**place).is_some_and(|register| self.raw(register).is_some());
        let count = match shelf.places.iter().filter(is_read).count() {
            0 => format!("{all}, none read"),
            read if read == all => format!("{all} read"),
            read => format!("{read} of {all} read"),
        };
        let t = ui.tokens();
        let quiet = |text: &str| RichText::new(text).font(t.type_scale.small.font_id()).color(t.colors.text_muted);
        let icon = Atom::custom(IdSalt::new("the triangle"), vec2(FOLD_WIDTH, 0.0));
        let end = Atom::custom(IdSalt::new("the room at the end"), vec2(t.space.xs, 0.0));
        let head = Button::new((icon, quiet(&shelf.title), Atom::grow(), quiet(&count), end))
            .frame(false)
            .min_size(vec2(ui.available_width(), ui.spacing().interact_size.y));
        // an id that what shows above the list does not change: a click whose press and release have different ids is lost
        let own = UiBuilder::new().scope_id(ui.make_persistent_id(("group", &shelf.title)));
        let head = ui.scope_builder(own, |ui| ui.add(head)).inner;
        head.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, is_open, &shelf.title));
        let at = pos2(head.rect.left() + FOLD_WIDTH / 2.0, head.rect.center().y);
        let icon = Rect::from_center_size(at, vec2(FOLD_WIDTH, FOLD_WIDTH));
        paint_default_icon(ui, if is_open { 1.0 } else { 0.0 }, &head.clone().with_new_rect(icon));
        let about = "A click shows or hides the registers of this group. One nothing was read of starts folded.";
        Tip::new(shelf.title.as_str()).value(count).text(about).show(head)
    }

    /// The registers of `shelf`; the place of the one clicked.
    fn shelf(&self, ui: &mut Ui, map: &ChipMap, shelf: &Shelf) -> Option<usize> {
        let is_long = map.registers.len() > DRAWN_MAX;
        let mut picked = None;
        for &place in &shelf.places {
            let Some(register) = map.registers.get(place) else { continue };
            let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
            if is_long && !ui.is_rect_visible(Rect::from_min_size(ui.next_widget_position(), size)) {
                ui.allocate_space(size);
                continue;
            }
            if ui.push_id(register.address, |ui| self.line(ui, map, register)).inner.clicked() {
                picked = Some(place);
            }
        }
        picked
    }

    /// One register of the list, as wide as the list: its name, and its value over the right end.
    fn line(&self, ui: &mut Ui, map: &ChipMap, register: &ChipRegister) -> Response {
        let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
        let raw = self.raw(register);
        let room = digits_room(digits(register, raw).as_deref().unwrap_or_default());
        let value_width = room + (room_of(unit(register), LETTER_WIDTH) + AROUND_UNIT).max(UNIT_WIDTH);
        let kept = Atom::custom(IdSalt::new("room of the value"), vec2(value_width, 0.0));
        let name = Button::selectable(self.is_picked(register), (&*register.name, Atom::grow(), kept))
            .truncate()
            .min_size(size);
        let name = Tip::new(&*register.name)
            .value(address(map, register))
            .text(&*register.description)
            .show(ui.add(name));
        let place = Rect::from_min_max(pos2(name.rect.right() - value_width, name.rect.top()), name.rect.max);
        let builder = UiBuilder::new().max_rect(place).layout(Layout::left_to_right(Align::Center));
        let label = format!("{} value", register.name);
        let value = Value::new(&label, "As last read from the chip", short(register, raw)).digits_width(room);
        ui.new_child(builder).add(value.state(self.value_state(register)).link(link(register)));
        name
    }
}

/// What lights up together: the values of one register.
pub(crate) fn link(register: &ChipRegister) -> (&'static str, u16) {
    ("register", register.address)
}

/// The room `text` takes at `letter` points a letter.
fn room_of(text: &str, letter: f32) -> f32 {
    text.chars().count() as f32 * letter
}

/// The room of the digits `text` in a value; the same for all but the longest.
pub(crate) fn digits_room(text: &str) -> f32 {
    room_of(text, DIGIT_WIDTH).max(DIGITS_WIDTH)
}
