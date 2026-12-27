//! The registers of a chip without a map, as a grid of bytes (I2C-5).
//!
//! A click on Read reads a range once; the grid keeps the bytes of each chip and marks those that changed since the
//! read before. A picked stretch of up to four bytes shows as numbers, and `naming` makes a register of it.

mod cells;
mod reading;

pub(crate) use cells::{Stretch, named_at};

use crate::bus::TileBus;
use crate::named::name;
use crate::state::BusState;
use cells::{Cell, Cells, number};
use egui::{Button, Context, Label, Response, RichText, ScrollArea, TextEdit, Ui, WidgetInfo, WidgetType, vec2};
use reading::Reading;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_i2c::ChipAddress;
use sw_i2c::text::bytes_text;
use sw_regmap::{ByteOrder, ChipMap, RegisterWidth};
use ve_theme::props::Segmented;
use ve_theme::{Tip, Tone, UiExt as _};

/// Registers in one line of the grid.
const COLUMNS: u16 = 16;
/// Width of the field of an address, in points.
const ADDRESS_WIDTH: f32 = 36.0;
/// Room between two cells, in points.
const CELL_GAP: f32 = 2.0;
/// Most characters of an address: "0x7F".
const ADDRESS_CHARS_MAX: usize = 4;

/// What the tile keeps between frames for it.
#[derive(Debug)]
pub(crate) struct Grid {
    /// The range to read, as the person typed it.
    first: String,
    last: String,
    /// What was read of each chip, by its address.
    chips: BTreeMap<ChipAddress, Cells>,
    reading: Option<Reading>,
    /// Why the last click did nothing.
    refused: Option<String>,
    /// The chip whose grid was drawn in this frame.
    shown: Option<ChipAddress>,
    /// The map whose names the cells carry.
    names: Option<Arc<ChipMap>>,
}

/// The stretch picked in the grid that shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Picked {
    /// The address of the chip.
    pub(crate) chip: ChipAddress,
    pub(crate) stretch: Stretch,
    /// How much one address of the chip holds.
    pub(crate) width: RegisterWidth,
    /// Its bytes, in bus order.
    pub(crate) data: Vec<u8>,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            first: "00".to_owned(),
            last: "7F".to_owned(),
            chips: BTreeMap::new(),
            reading: None,
            refused: None,
            shown: None,
            names: None,
        }
    }
}

/// The picked chip and how much one of its addresses holds; `None` without one, for a chip with a map, and until the
/// bus's file says whether it has one.
fn plain_chip(bus: &TileBus) -> Option<(ChipAddress, RegisterWidth)> {
    let address = bus.picked()?;
    if bus.file().is_none() && bus.file_failure().is_none() {
        return None;
    }
    match bus.file().and_then(|file| file.chip(address)) {
        None => Some((address, RegisterWidth::One)),
        Some(chip) => chip.map.is_none().then_some((address, chip.width)),
    }
}

impl Grid {
    /// Takes the answers of this frame and draws it.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        self.follow(ui.ctx(), bus);
        let before = self.shown.take();
        let Some((chip, width)) = plain_chip(bus) else { return };
        self.shown = Some(chip);
        if before != self.shown {
            self.refused = None;
        }
        self.hold_to(bus, chip, width);
        self.bar(ui, bus, chip);
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Crit, why.as_str());
        }
        self.table(ui, bus, chip);
        if let Some(cells) = self.chips.get(&chip) {
            numbers(ui, cells);
        }
    }

    /// The stretch picked in the grid drawn in this frame.
    pub(crate) fn picked(&self) -> Option<Picked> {
        let chip = self.shown?;
        let cells = self.chips.get(&chip)?;
        let (stretch, data) = cells.picked()?;
        Some(Picked { chip, stretch, width: cells.width(), data })
    }

    /// The chip whose grid was drawn in this frame.
    pub(crate) const fn shown(&self) -> Option<ChipAddress> {
        self.shown
    }

    /// Has the cells carry the names of `map`.
    pub(crate) fn show_names(&mut self, map: Option<Arc<ChipMap>>) {
        self.names = map;
    }

    /// Takes the answer of this frame to a read under way.
    fn follow(&mut self, ctx: &Context, bus: &mut TileBus) {
        let Some(reading) = self.reading.take() else { return };
        if let Some(cells) = self.chips.get_mut(&reading.chip()) {
            self.reading = reading.follow(bus, cells);
        }
        if self.reading.is_some() {
            // the next piece goes out with the next frame
            ctx.request_repaint();
        }
    }

    /// Forgets what was read of `chip` when its addresses hold another `width` now: those bytes stood elsewhere.
    fn hold_to(&mut self, bus: &mut TileBus, chip: ChipAddress, width: RegisterWidth) {
        let cells = self.chips.entry(chip).or_insert_with(|| Cells::new(width));
        if cells.width() == width {
            return;
        }
        *cells = Cells::new(width);
        if let Some(reading) = self.reading.take_if(|reading| reading.chip() == chip) {
            reading.stop(bus);
        }
    }

    /// The range, how much an address holds, Read, and what the last read came to.
    fn bar(&mut self, ui: &mut Ui, bus: &mut TileBus, chip: ChipAddress) {
        ui.horizontal_wrapped(|ui| {
            Tip::new("Registers")
                .text("The bytes of a chip without a register map, by the register's address")
                .show(ui.label("Registers"));
            let form = (ADDRESS_WIDTH, ADDRESS_CHARS_MAX);
            field(ui, &mut self.first, ("First register", "The first register to read, in hex: 00"), form);
            ui.muted_label("to");
            let last_about = "The last register to read, in hex: 7F. The highest is FF.";
            field(ui, &mut self.last, ("Last register", last_about), form);
            self.width_choice(ui, bus, chip);
            self.read_button(ui, bus, chip);
            self.outcome(ui, chip);
        });
    }

    /// One or two bytes for each address, kept with the chip in the project.
    fn width_choice(&mut self, ui: &mut Ui, bus: &mut TileBus, chip: ChipAddress) {
        let Some(before) = self.chips.get(&chip).map(Cells::width) else {
            return;
        };
        let mut width = before;
        let off = bus.file().is_none().then(|| {
            let why = bus.file_failure().unwrap_or("it is not read yet");
            format!("The choice is kept in the bus's file, and {why}")
        });
        Segmented::new(&mut width)
            .id_salt("i2c-grid-width")
            .item_if(
                RegisterWidth::One,
                "1 byte each",
                "Each address holds one byte, as in most chips. What was read is forgotten.",
                off.clone(),
            )
            .item_if(
                RegisterWidth::Two,
                "2 bytes each",
                "Each address holds two bytes, as in a TMP117. What was read is forgotten.",
                off,
            )
            .show(ui);
        if width != before {
            let kept = bus.change_file(|file| file.chip_mut(chip).width = width);
            self.refused = kept.err().map(|why| format!("Not kept: {why}"));
        }
    }

    /// Read, or Stop while this chip is read.
    fn read_button(&mut self, ui: &mut Ui, bus: &mut TileBus, chip: ChipAddress) {
        if let Some(reading) = self.reading.take_if(|reading| reading.chip() == chip) {
            let stop = Tip::new("Stop").text("Ends the read. What was read so far stays.").show(ui.button("Stop"));
            name(&stop, WidgetType::Button, "Stop reading the registers");
            if stop.clicked() {
                reading.stop(bus);
            } else {
                self.reading = Some(reading);
            }
            return;
        }
        let range = Stretch::parse(&self.first, &self.last);
        let other = self.reading.as_ref().map(|other| format!("The chip at {} is read now", other.chip()));
        let why = bus.state().why_not().or(other).or_else(|| range.as_ref().err().cloned());
        let read = ui.add_enabled(why.is_none(), Button::new("Read"));
        name(&read, WidgetType::Button, "Read the registers");
        let read = Tip::new("Read")
            .text(
                "Reads these registers from the chip once. A read can disturb a chip: some clear a flag or empty a queue \
                 when they are read.",
            )
            .off_because(why)
            .show(read);
        if let (true, Ok(range), Some(cells)) = (read.clicked(), range, self.chips.get(&chip)) {
            match Reading::start(bus, chip, range, cells.width()) {
                Ok(reading) => (self.reading, self.refused) = (Some(reading), None),
                Err(why) => self.refused = Some(format!("Not read: {why}")),
            }
            ui.ctx().request_repaint();
        }
    }

    /// What the last read came to, in a few words.
    fn outcome(&self, ui: &mut Ui, chip: ChipAddress) {
        let Some(cells) = self.chips.get(&chip) else { return };
        if self.reading.as_ref().is_some_and(|reading| reading.chip() == chip) {
            Tip::new("Reading").text("The registers are read, a piece at a time").show(ui.spinner());
            return;
        }
        if let Some(why) = cells.failed() {
            let warn = ui.tokens().colors.warn;
            Tip::new("Not all read")
                .text("Some registers could not be read; each empty one says why. This is the reason of the first.")
                .show(ui.colored_label(warn, format!("Not all read: {why}")));
        } else if cells.is_empty() {
            Tip::new("Not read yet")
                .text("Nothing is read from the chip by itself: click Read")
                .show(ui.muted_label("not read yet"));
        } else {
            Tip::new("Changed")
                .text("Registers that held something else in the read before. They are underlined.")
                .show(ui.muted_label(format!("{} changed", cells.changed())));
        }
    }

    /// The registers, sixteen in a line; a click picks.
    fn table(&mut self, ui: &mut Ui, bus: &TileBus, chip: ChipAddress) {
        let Some(cells) = self.chips.get_mut(&chip) else { return };
        let look = Look {
            is_away: matches!(bus.state(), BusState::Away { .. }),
            picked: cells.picked().map(|(stretch, _)| stretch),
            names: self.names.as_deref(),
        };
        let lines = lines(cells, Stretch::parse(&self.first, &self.last).ok());
        let mut clicked = None;
        ScrollArea::horizontal().id_salt(("i2c-grid-scroll", chip)).show(ui, |ui| {
            egui::Grid::new(("i2c-grid", chip)).spacing(vec2(CELL_GAP, CELL_GAP)).show(ui, |ui| {
                header(ui);
                for line in lines {
                    line_name(ui, line);
                    for address in line..line + COLUMNS {
                        if look.cell(ui, cells, address).clicked() {
                            clicked = Some(address);
                        }
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(address) = clicked {
            cells.click(address);
        }
    }
}

/// A text field: its name and what it is about, its width in points and the most characters it takes.
pub(crate) fn field(ui: &mut Ui, text: &mut String, (called, about): (&str, &str), (wide, most): (f32, usize)) {
    let edit = TextEdit::singleline(text).char_limit(most).min_size(vec2(wide, 0.0)).desired_width(wide);
    let edit = ui.add(edit);
    name(&edit, WidgetType::TextEdit, called);
    Tip::new(called).text(about).show(edit);
}

/// The first address of each line to draw: those of the `range` to read and of all that is known.
fn lines(cells: &Cells, range: Option<Stretch>) -> BTreeSet<u16> {
    let wanted = range.into_iter().flat_map(Stretch::addresses);
    wanted.chain(cells.addresses()).map(|address| address - address % COLUMNS).collect()
}

fn header(ui: &mut Ui) {
    ui.label("");
    for column in 0..COLUMNS {
        let digit = ui.muted_label(RichText::new(format!("{column:X}")).monospace());
        Tip::new("Last digit").text("The last hex digit of the register's address").show(digit);
    }
    ui.end_row();
}

fn line_name(ui: &mut Ui, line: u16) {
    let first = ui.muted_label(RichText::new(format!("{line:02X}")).monospace());
    Tip::new("First of the line")
        .text("The address of the first register in this line, in hex")
        .show(first);
}

/// How the cells of a grid look, beside what they hold.
struct Look<'a> {
    /// The device is away: what was read may no longer hold.
    is_away: bool,
    picked: Option<Stretch>,
    names: Option<&'a ChipMap>,
}

impl Look<'_> {
    /// The register at `address`: its bytes in hex, underlined when they changed; off while they are not known.
    fn cell(&self, ui: &mut Ui, cells: &Cells, address: u16) -> Response {
        let cell = cells.cell(address);
        let bytes = cell.and_then(Cell::bytes);
        let before = cell.and_then(Cell::changed_from).map(bytes_text);
        let named = self.names.and_then(|map| named_at(map, address));
        let mut text = RichText::new(bytes.map_or_else(|| "–".to_owned(), bytes_text)).monospace();
        if before.is_some() {
            text = text.underline().color(ui.tokens().colors.warn);
        } else if self.is_away {
            text = text.weak();
        } else if named.is_some() {
            text = text.strong();
        }
        let is_picked = self.picked.is_some_and(|picked| picked.holds(address));
        let shown = ui.add_enabled(bytes.is_some(), Button::selectable(is_picked, text));
        let called = format!("Register 0x{address:02X}");
        let says = says(bytes, before.as_deref());
        shown.widget_info(|| {
            let mut info = WidgetInfo::selected(WidgetType::Button, bytes.is_some(), is_picked, &called);
            info.current_text_value = Some(says.clone());
            info
        });
        let off = bytes.is_none().then(|| cell.and_then(Cell::failed).unwrap_or("It is not read yet"));
        let title = named.map_or_else(|| called.clone(), |register| format!("{called}, {}", register.name));
        Tip::new(title).value(says.as_str()).text(about(bytes)).off_because(off).show(shown)
    }
}

/// What a cell holds, for a reader of the screen and at the head of its card: "2C, changed from 2A".
fn says(bytes: Option<&[u8]>, before: Option<&str>) -> String {
    match (bytes, before) {
        (None, _) => "–".to_owned(),
        (Some(bytes), None) => bytes_text(bytes),
        (Some(bytes), Some(before)) => format!("{}, changed from {before}", bytes_text(bytes)),
    }
}

/// What the card of a cell says: its bytes in decimal and as bits, and what a click does.
fn about(bytes: Option<&[u8]>) -> String {
    let bytes = bytes.unwrap_or_default();
    let list = |form: fn(&u8) -> String| bytes.iter().map(form).collect::<Vec<_>>().join(" ");
    let (decimal, bits) = (list(ToString::to_string), list(|byte| format!("{byte:08b}")));
    format!("{decimal} in decimal, {bits} in bits. Click one register, or the first and the last of up to four bytes.")
}

/// The picked stretch as numbers, in both orders, without and with a sign.
fn numbers(ui: &mut Ui, cells: &Cells) {
    let Some((stretch, data)) = cells.picked() else {
        if !cells.is_empty() {
            ui.muted_label("Click a byte, or the first and the last of up to four, to see them as a number.");
        }
        return;
    };
    egui::Grid::new("i2c-grid-numbers").show(ui, |ui| {
        ui.muted_label("Picked");
        fact(ui, "Picked registers", "The registers picked in the grid", &stretch.text());
        fact(ui, "Picked bytes", "Their bytes in hex, in the order the chip sends them", &bytes_text(&data));
        ui.end_row();
        for (order, called, about) in [
            (
                ByteOrder::HighFirst,
                "High byte first",
                "The byte at the lowest address is the highest one, as most sensors send it",
            ),
            (
                ByteOrder::LowFirst,
                "Low byte first",
                "The byte at the lowest address is the lowest one, as TI's battery chips send it",
            ),
        ] {
            Tip::new(called).text(about).show(ui.muted_label(called));
            for (signed, sign, about) in [
                (false, "unsigned", "The number from 0 up"),
                (true, "signed", "The number in two's complement"),
            ] {
                let number = number(&data, order, signed).map_or_else(|| "–".to_owned(), |number| number.to_string());
                fact(ui, &format!("{called}, {sign}"), about, &number);
            }
            ui.end_row();
        }
    });
}

/// The value `value`, named `called` for its card, for a reader of the screen and for tests.
pub(crate) fn fact(ui: &mut Ui, called: &str, about: &str, value: &str) {
    let shown = ui.add(Label::new(RichText::new(value).monospace()));
    shown.widget_info(|| {
        let mut info = WidgetInfo::labeled(WidgetType::Other, true, called);
        info.current_text_value = Some(value.to_owned());
        info
    });
    Tip::new(called).text(about).show(shown);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_are_those_of_the_range_and_of_what_was_read() {
        let mut cells = Cells::new(RegisterWidth::One);
        cells.take(Stretch::one(0x75), &[0x71]);
        let lines = |range| lines(&cells, range).into_iter().collect::<Vec<_>>();
        assert_eq!(lines(Some(Stretch { first: 0x08, last: 0x1f })), [0x00, 0x10, 0x70]);
        assert_eq!(lines(None), [0x70], "a range that is none hides nothing that was read");
        assert_eq!(lines(Some(Stretch::one(0xff))), [0x70, 0xf0]);
    }

    #[test]
    fn a_cell_says_what_it_held_before() {
        assert_eq!(says(None, None), "–");
        assert_eq!(says(Some(&[0x0c, 0xd3]), None), "0C D3");
        assert_eq!(says(Some(&[0x2c]), Some("2A")), "2C, changed from 2A");
    }
}
