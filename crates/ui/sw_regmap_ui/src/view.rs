//! The editor's drawing: the registers with their values, and the room of the one picked beside or below them.

use crate::editor::{RegisterEditor, Shelf};
use crate::words::{address, digits, short, unit};
use egui::{Align, Atom, Button, Id, Layout, Rect, Response, ScrollArea, Separator, Ui, UiBuilder, pos2, vec2};
use std::sync::Arc;
use sw_regmap::{ChipMap, ChipRegister};
use ve_device::{PanelButton, Section, State, Value, sign};
use ve_theme::{Tip, UiExt as _};

/// Width of the list of registers, in points.
const LIST_WIDTH: f32 = 330.0;
/// Most height of the list above the register picked, in points.
const LIST_HEIGHT: f32 = 210.0;
/// Room of the digits of a value, in points; a longer value takes more.
const DIGITS_WIDTH: f32 = 62.0;
/// Room of one digit of a longer value, in points.
const DIGIT_WIDTH: f32 = 8.0;
/// Room of the unit behind the digits, with the space before it, in points; a longer unit takes more.
const UNIT_WIDTH: f32 = 62.0;
/// Room of one letter of a longer unit, in points.
const LETTER_WIDTH: f32 = 7.0;
/// Room around a longer unit: the space before it and the sign of trouble behind it, in points.
const AROUND_UNIT: f32 = 24.0;
/// Room of the line between the list and the register picked, in points.
const DIVIDER: f32 = 1.0;
/// Up to this many registers each is drawn in every frame; of a longer list only the ones in view.
const DRAWN_MAX: usize = 512;

/// What a panel adds to the detail of the register picked.
pub(crate) type Beside<'a> = &'a mut dyn FnMut(&mut Ui, &ChipRegister);

impl RegisterEditor {
    /// From this width on, in points, the list stands beside the register picked and both scroll in the height there
    /// is. Under it the list stands above.
    pub const WIDE_MIN: f32 = 560.0;

    /// Draws the registers and takes what the person asks for; the panel then sends [Self::take_request].
    pub fn ui(&mut self, ui: &mut Ui) {
        self.ui_with(ui, &mut |_, _| ());
    }

    /// As [Self::ui], with what `beside` draws in the detail of the register picked, between its value and its bits:
    /// the place of a control of the panel's own, such as reading again on a timer.
    pub fn ui_with(&mut self, ui: &mut Ui, beside: &mut dyn FnMut(&mut Ui, &ChipRegister)) {
        self.chip(ui);
        if ui.available_width() < Self::WIDE_MIN {
            self.list(ui, LIST_HEIGHT);
            ui.separator();
            return self.detail(ui, beside);
        }
        ui.horizontal_top(|ui| {
            // the lines over the sections reach the divider; within the sections the spacing is the usual one
            let spacing = std::mem::take(&mut ui.spacing_mut().item_spacing);
            ui.vertical(|ui| {
                ui.set_width(LIST_WIDTH);
                ui.spacing_mut().item_spacing = spacing;
                self.list(ui, f32::INFINITY);
            });
            ui.add(Separator::default().spacing(DIVIDER));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = spacing;
                self.detail(ui, beside);
            });
        });
    }

    /// The chip's name and Read all.
    fn chip(&mut self, ui: &mut Ui) {
        let state = match (self.chip_state(), self.left()) {
            (State::Ready, 0) => State::Ready,
            (State::Ready, left) => State::busy(format!("{left} left")),
            (state, _) => state,
        };
        let map = Arc::clone(self.map());
        let beside = |ui: &mut Ui| {
            let about = "Reads every register of the chip once. Registers that follow each other may be read in one transfer";
            let is_clicked = ui.add(PanelButton::new("Read all", about).state(state)).clicked();
            let count = match map.registers.len() {
                1 => "1 register".to_owned(),
                count => format!("{count} registers"),
            };
            let count = ui.muted_label(count);
            Tip::new(&*map.chip).text(&*map.description).show(count);
            is_clicked
        };
        let (is_clicked, ()) = Section::new(sign::CHIP, &map.chip).show_with(ui, beside, |_| ());
        if is_clicked {
            self.read_all();
        }
    }

    /// The registers under the names of their groups, in at most `height`.
    fn list(&mut self, ui: &mut Ui, height: f32) {
        let (map, shelves) = (Arc::clone(self.map()), Arc::clone(&self.shelves));
        let mut picked = None;
        ScrollArea::vertical()
            .id_salt("registers")
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for shelf in &*shelves {
                    let sign = if shelf.is_measured { sign::METER } else { sign::CHIP };
                    Section::new(sign, &shelf.title).show(ui, |ui| picked = self.shelf(ui, &map, shelf).or(picked));
                }
            });
        if let Some(register) = picked {
            self.pick(register);
        }
    }

    /// The registers of `shelf`; the one clicked.
    fn shelf<'a>(&self, ui: &mut Ui, map: &'a ChipMap, shelf: &Shelf) -> Option<&'a ChipRegister> {
        let is_long = map.registers.len() > DRAWN_MAX;
        let mut picked = None;
        for register in shelf.places.iter().filter_map(|&place| map.registers.get(place)) {
            let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
            if is_long && !ui.is_rect_visible(Rect::from_min_size(ui.next_widget_position(), size)) {
                ui.allocate_space(size);
                continue;
            }
            let line = ui.push_id(register.address, |ui| self.line(ui, map, register)).inner;
            if line.clicked() {
                picked = Some(register);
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
        let kept = Atom::custom(Id::new("room of the value"), vec2(value_width, 0.0));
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
