//! The chips of the bus: what each may be, its check, its name, one added by hand (I2C-4).
//!
//! A chip's address only tells what it may be. A check asks it, and only an answer that fits makes it "checked". A check
//! can write to the chip, so it starts with a click alone and never by itself. What it found is not kept: another board
//! may be plugged in by the next start.

mod check;

use self::check::{Check, Stage, Told, about_check, told};
use crate::bus::TileBus;
use crate::editor::Registers;
use crate::named::name;
use crate::pick::{self, Pick};
use crate::state::BusState;
use egui::{Align, Button, Layout, RichText, TextEdit, Ui, WidgetType, vec2};
use std::collections::BTreeMap;
use sw_api::sw_library_api::NAME_MAX;
use sw_i2c::ChipAddress;
use sw_i2c::bench::{BusChip, BusFile};
use sw_i2c::control::BusAnswer;
use sw_i2c::text::parse_address;
use ve_theme::props::{hint, notice};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Width of the field of a chip's name, in points.
const NAME_WIDTH: f32 = 120.0;
/// Width of the field of an address, in points.
const ADDRESS_WIDTH: f32 = 48.0;
/// Most chips shown before the rest goes under a fold.
const SHOWN_MAX: usize = 12;
/// Height of the row of the picked chip, in points: that of the parts of its registers.
const ROW_HEIGHT: f32 = 24.0;
/// Room the buttons in the row of the picked chip leave free at least, in points; with less they go below its name.
const WIDE_ROW: f32 = 560.0;

/// What an address can be, in words.
const RANGE: &str = "as 7 bits, such as 0x4a, or as 10 bits with three digits, such as 0x04a. 0x00 to 0x07 and 0x78 to 0x7f are reserved, \
    and few chips use them";
/// Why no chip at an address can be checked.
const NO_CHECK: &str = "No map with an ID register is there for this address";

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct Chips {
    /// Whether the row that adds a chip shows.
    is_adding: bool,
    /// The address typed for a chip to add.
    typed: String,
    /// The chip whose name is being typed, and what was typed.
    naming: Option<(ChipAddress, String)>,
    /// The last check of each chip.
    checks: BTreeMap<ChipAddress, Check>,
    /// The chip taken out of the file last.
    removed: Option<BusChip>,
    /// Why the last change of the file was not taken.
    failure: Option<String>,
}

/// What the row of the picked chip asks for, once the person clicked in it.
enum Act {
    Check(Told),
    Remove,
}

impl Chips {
    /// How many chips answered, for the bar.
    pub(crate) fn count(&self, ui: &mut Ui, bus: &TileBus) {
        let answered = match bus.found().map(<[_]>::len) {
            None => "not scanned".to_owned(),
            Some(1) => "1 chip answered".to_owned(),
            Some(count) => format!("{count} chips answered"),
        };
        Tip::new(answered.as_str())
            .text("A chip that is not listed did not answer: it has no power, sits on another bus, or refuses reads.")
            .show(ui.muted_label(&answered));
    }

    /// Add a chip, for the bar: it shows the row that takes the address.
    pub(crate) fn add_button(&mut self, ui: &mut Ui) {
        let button = ActionButton::new("Add a chip", "For a chip that refuses the read of a scan. Nothing is sent to it.");
        if ui.add(button).clicked() {
            self.is_adding = !self.is_adding;
        }
    }

    /// The chips to pick from while none is, else the row of the picked one: its name, what it may be and what can be
    /// done with it. In a narrow tile the wires are the list to pick from.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus, of_chip: (&mut Pick, &mut Registers), is_narrow: bool) {
        let addresses = addresses(bus);
        match bus.picked() {
            Some(address) => self.picked(ui, bus, address, of_chip),
            None if addresses.is_empty() => {
                if bus.found().is_none() {
                    hint(ui, "No scan yet. Turn the bus on and scan it, or add a chip by its address.");
                }
            }
            None => list(ui, bus, &addresses, is_narrow),
        }
        if let Some(why) = &self.failure {
            notice(ui, Tone::Crit, format!("Not kept: {why}"));
        }
    }

    /// Takes the answers to the checks on their way, and sends the read of one whose question was taken.
    pub(crate) fn follow(&mut self, bus: &mut TileBus) {
        if !matches!(bus.state(), BusState::On { .. } | BusState::Stuck { .. }) || is_scanned(bus) {
            // the chip may be another one by now
            self.checks.retain(|_, check| !matches!(check.stage, Stage::Met));
        }
        let mut fitting = Vec::new();
        for (&address, check) in &mut self.checks {
            if check.follow(bus, address) {
                fitting.push((address, check.map.id.clone()));
            }
        }
        for (address, id) in fitting {
            self.change(bus, |file| {
                file.chip_mut(address).map.get_or_insert(id);
            });
        }
    }

    /// Changes the bus's file and keeps why it was not taken.
    fn change(&mut self, bus: &mut TileBus, change: impl FnOnce(&mut BusFile)) {
        self.failure = bus.change_file(change).err().map(|why| why.to_string());
    }

    /// The row of the chip at `address`, which is picked, its buttons at the right end where there is room.
    fn picked(&mut self, ui: &mut Ui, bus: &mut TileBus, address: ChipAddress, (pick, registers): (&mut Pick, &mut Registers)) {
        ui.spacing_mut().interact_size.y = ROW_HEIGHT;
        let size = vec2(ui.available_width(), ROW_HEIGHT);
        let mut buttons = |chips: &Self, ui: &mut Ui, bus: &mut TileBus| {
            registers.read_all_button(ui, bus);
            pick.button(ui, bus);
            let checked = chips.check_buttons(ui, bus, address);
            checked.or(remove_button(ui, bus, address))
        };
        let row = Layout::left_to_right(Align::Center).with_main_wrap(true);
        let act = if size.x < WIDE_ROW {
            ui.allocate_ui_with_layout(size, row, |ui| self.identity(ui, bus, address));
            ui.allocate_ui_with_layout(size, row, |ui| buttons(self, ui, bus)).inner
        } else {
            let from_the_right = |ui: &mut Ui| {
                let act = buttons(self, ui, bus);
                let rest = vec2(ui.available_width(), ROW_HEIGHT);
                ui.allocate_ui_with_layout(rest, row, |ui| self.identity(ui, bus, address));
                act
            };
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Min), from_the_right).inner
        };
        match act {
            None => {}
            Some(Act::Check(map)) => {
                self.checks.insert(address, Check::start(bus, address, map));
            }
            Some(Act::Remove) => {
                let removed = bus.file().and_then(|file| file.chip(address)).cloned();
                self.change(bus, |file| file.chips.retain(|chip| chip.address != address));
                (self.removed, self.naming) = (removed, None);
            }
        }
        if let Some(Check { map, stage: Stage::Failed(why) }) = self.checks.get(&address) {
            notice(ui, Tone::Warn, format!("{address} is not checked as {}: {why}", map.chip));
        }
    }

    /// Which chip it is: its address, its name and what it may be.
    fn identity(&mut self, ui: &mut Ui, bus: &mut TileBus, address: ChipAddress) {
        let shown = ui.label(RichText::new(address.to_string()).monospace().strong());
        Tip::new("Address")
            .text("The address of the picked chip. Another one is picked at the wires.")
            .show(shown);
        self.name_field(ui, bus, address);
        self.guess(ui, bus, address);
        pick::no_map(ui, bus, address);
    }

    /// What the chip at `address` is or may be, in a few words, for its box on the wires.
    pub(crate) fn said(&self, bus: &mut TileBus, address: ChipAddress) -> String {
        match self.checks.get(&address) {
            Some(Check { map, stage: Stage::Met }) => map.chip.clone(),
            _ => may_be(bus, address, 1),
        }
    }

    /// The name of the chip at `address`, kept in the project once the field is left.
    fn name_field(&mut self, ui: &mut Ui, bus: &mut TileBus, address: ChipAddress) {
        let kept = bus.file().and_then(|file| file.chip(address)).map(|chip| chip.name.clone()).unwrap_or_default();
        let is_typed = self.naming.as_ref().is_some_and(|(of, _)| *of == address);
        let mut text = match &self.naming {
            Some((_, typed)) if is_typed => typed.clone(),
            _ => kept.clone(),
        };
        let why = file_off(bus);
        let edit = TextEdit::singleline(&mut text)
            .hint_text("no name")
            .char_limit(NAME_MAX)
            .min_size(vec2(NAME_WIDTH, 0.0))
            .desired_width(NAME_WIDTH);
        let field = ui.add_enabled(why.is_none(), edit);
        name(&field, WidgetType::TextEdit, &format!("Name of {address}"));
        let (is_changed, is_left) = (field.changed(), field.lost_focus());
        Tip::new("Name")
            .text("What this chip is on your board, such as main supply. Kept in the project.")
            .off_because(why)
            .show(field);
        if is_changed {
            text.truncate(text.floor_char_boundary(NAME_MAX));
            self.naming = Some((address, text.clone()));
        }
        if is_left && (is_typed || is_changed) {
            self.naming = None;
            let text = text.trim().to_owned();
            if text != kept {
                self.change(bus, |file| file.chip_mut(address).name = text);
            }
        }
    }

    /// What the chip at `address` may be, or is.
    fn guess(&self, ui: &mut Ui, bus: &mut TileBus, address: ChipAddress) {
        let check = self.checks.get(&address);
        if let Some(Check { map, stage: Stage::Met }) = check {
            ui.label(&map.chip);
            ui.badge("checked", Tone::Good, format!("The chip answered as a {} does", map.chip));
            return;
        }
        let label = ui.label(may_be(bus, address, usize::MAX));
        let chosen = bus.file().and_then(|file| file.chip(address)?.map.as_deref());
        let map = chosen.and_then(|id| bus.maps().ok()?.iter().find(|map| map.id.as_str() == id));
        let from_list = "From the app's list of common chips, each address taken from the chip's datasheet. It can be another chip too.";
        let about = map.map_or_else(|| from_list.to_owned(), pick::about);
        Tip::new("What it may be").text(about).show(label);
        match check.map(|check| &check.stage) {
            Some(Stage::Asking(_) | Stage::Reading(_)) => ui.badge("checking", Tone::Accent, "The check is on its way"),
            Some(Stage::Failed(_)) => ui.badge("does not fit", Tone::Warn, "The last check failed; what came back stands below"),
            _ => ui.badge("by its address", Tone::Neutral, "Not checked: other chips can have this address too"),
        };
        if !has_answered(bus, address) {
            let about = "It did not answer the last scan, or there was none. It was added by hand, or an earlier scan found it.";
            ui.badge("kept in the project", Tone::Neutral, about);
        }
    }

    /// Check, once for each map that says how a chip at `address` is told.
    fn check_buttons(&self, ui: &mut Ui, bus: &mut TileBus, address: ChipAddress) -> Option<Act> {
        let is_running = self.checks.get(&address).is_some_and(Check::is_running);
        let off = bus.state().why_not().or_else(|| is_running.then(|| "The check is on its way".to_owned()));
        let maps = match told(bus, address) {
            Ok(maps) if maps.is_empty() => Err(NO_CHECK.to_owned()),
            other => other,
        };
        let maps = match maps {
            Ok(maps) => maps,
            Err(why) => {
                let button = ui.add_enabled(false, Button::new("Check"));
                name(&button, WidgetType::Button, &format!("Check {address}"));
                Tip::new("Check").off_because(Some(why)).show(button);
                return None;
            }
        };
        let is_one = maps.len() == 1;
        let mut asked = None;
        for map in maps {
            let label = if is_one {
                "Check".to_owned()
            } else {
                format!("Check for {}", map.chip)
            };
            let button = ui.add_enabled(off.is_none(), Button::new(label.as_str()));
            let named = if is_one {
                format!("Check {address}")
            } else {
                format!("Check {address} for {}", map.chip)
            };
            name(&button, WidgetType::Button, &named);
            let tip = Tip::new(label).text(about_check(&map)).off_because(off.clone());
            if tip.show(button).clicked() {
                asked = Some(Act::Check(map));
            }
        }
        asked
    }

    /// The row that adds a chip by its address, once asked for, and puts back the one removed last.
    pub(crate) fn add_row(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        if !self.is_adding && self.removed.is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if self.is_adding {
                self.add(ui, bus);
            }
            if self.removed.is_some() {
                self.undo(ui, bus);
            }
        });
    }

    fn add(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        let edit = TextEdit::singleline(&mut self.typed)
            .hint_text("0x4a")
            .min_size(vec2(ADDRESS_WIDTH, 0.0))
            .desired_width(ADDRESS_WIDTH);
        let field = ui.add(edit);
        name(&field, WidgetType::TextEdit, "Address of a chip to add");
        let is_entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        Tip::new("Address").text(format!("The chip's address, {RANGE}.")).show(field);
        let address = to_add(&self.typed, &addresses(bus));
        let why = file_off(bus).or_else(|| address.as_ref().err().cloned());
        let is_off = why.is_some();
        let button = ActionButton::new("Add", "Lists the chip and picks it. Nothing is sent to it.");
        let is_clicked = ui.add(button.disabled_because(why)).clicked();
        if ui.add(ActionButton::new("Cancel", "Adds no chip")).clicked() {
            self.is_adding = false;
        }
        if let (Ok(address), true, false) = (address, is_clicked || is_entered, is_off) {
            self.change(bus, |file| {
                file.chip_mut(address);
            });
            if self.failure.is_none() {
                bus.pick(Some(address));
                self.typed.clear();
                self.is_adding = false;
            }
        }
    }

    /// The way back for the chip removed last.
    fn undo(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        let removed = self.removed.as_ref().map(|chip| chip.address.to_string()).unwrap_or_default();
        let about = format!("Puts {removed} back with its name and its map");
        let why = file_off(bus);
        let undo = ActionButton::new("Put the chip back", about).disabled_because(why);
        if ui.add(undo).clicked()
            && let Some(chip) = self.removed.take()
        {
            let address = chip.address;
            self.change(bus, |file| *file.chip_mut(address) = chip);
        }
    }
}

/// The chips at `addresses`, to pick one: what each may be, and whether it has a register map.
fn list(ui: &mut Ui, bus: &mut TileBus, addresses: &[ChipAddress], is_narrow: bool) {
    ui.strong("Pick a chip to see its registers");
    ui.muted_label(if bus.found().is_some() {
        "Nothing was read from them but one byte each."
    } else {
        "They are kept in the project. The bus was not scanned yet."
    });
    if is_narrow {
        // the wires stand above as a list already
        return;
    }
    let (first, rest) = addresses.split_at(addresses.len().min(SHOWN_MAX));
    for &address in first {
        to_pick(ui, bus, address);
    }
    if !rest.is_empty() {
        let more = format!("Chips from {} on: {}", rest[0], rest.len());
        let (fold, _) = ve_basics::fold_rest(ui, "sw_i2c_ui::chips::rest", more, |ui| {
            for &address in rest {
                to_pick(ui, bus, address);
            }
        });
        Tip::new("More chips").text("Shows or hides the chips with the higher addresses").show(fold);
    }
}

/// A chip to pick.
fn to_pick(ui: &mut Ui, bus: &mut TileBus, address: ChipAddress) {
    ui.push_id(("sw_i2c_ui::chips", address), |ui| {
        ui.horizontal_wrapped(|ui| {
            let button = ui.button(RichText::new(address.to_string()).monospace());
            let label = format!("Chip {address}");
            name(&button, WidgetType::Button, &label);
            let about = "Picks the chip: its registers show, and the line for one transaction takes its address. Nothing is sent.";
            if Tip::new(label).text(about).show(button).clicked() {
                bus.pick(Some(address));
            }
            let kept = bus.file().and_then(|file| file.chip(address)).map(|chip| (chip.name.clone(), chip.map.is_some()));
            let (called, has_map) = kept.unwrap_or_default();
            if !called.is_empty() {
                Tip::new("Name").text("What this chip is on your board").show(ui.strong(called));
            }
            ui.label(may_be(bus, address, usize::MAX));
            let has_map = has_map || matches!(bus.chips_at(address), Some(Ok(chips)) if chips.iter().any(|chip| chip.map.is_some()));
            let said = if has_map { "has a register map" } else { "no register map yet" };
            let about = "With a register map the registers show by name; without one as a grid of bytes, to name as you learn them";
            Tip::new("Register map").text(about).show(ui.muted_label(said));
        });
    });
}

/// Takes a chip out of the project's file.
fn remove_button(ui: &mut Ui, bus: &TileBus, address: ChipAddress) -> Option<Act> {
    let is_kept = bus.file().is_some_and(|file| file.chip(address).is_some());
    let why = file_off(bus).or_else(|| (!is_kept).then(|| "The project keeps nothing of this chip".to_owned()));
    // spirit-level: allow(ui-destructive-unconfirmed) Put the chip back below the list undoes it
    let button = ui.add_enabled(why.is_none(), Button::new("Remove"));
    let label = format!("Remove {address}");
    name(&button, WidgetType::Button, &label);
    let about = "Takes the chip's name and its choice of a map out of the project. It stays listed if it answered the scan.";
    let is_clicked = Tip::new(label).text(about).off_because(why).show(button).clicked();
    is_clicked.then_some(Act::Remove)
}

/// Whether a scan was answered in this frame.
fn is_scanned(bus: &TileBus) -> bool {
    bus.answers().iter().any(|answered| matches!(answered.answer, Ok(BusAnswer::Found(_))))
}

/// The addresses the last scan found.
fn found(bus: &TileBus) -> impl Iterator<Item = ChipAddress> + '_ {
    bus.found().unwrap_or_default().iter().copied().map(ChipAddress::from)
}

/// Whether the chip at `address` answered the last scan.
pub(crate) fn has_answered(bus: &TileBus, address: ChipAddress) -> bool {
    found(bus).any(|found| found == address)
}

/// The addresses of the chips found and of those kept in the project, by rising address.
pub(crate) fn addresses(bus: &TileBus) -> Vec<ChipAddress> {
    let kept = bus.file().map(|file| file.chips.as_slice()).unwrap_or_default();
    let mut all: Vec<ChipAddress> = found(bus).chain(kept.iter().map(|chip| chip.address)).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Why the project's file cannot be changed now.
pub(crate) fn file_off(bus: &TileBus) -> Option<String> {
    if bus.file().is_some() {
        return None;
    }
    let why = bus.file_failure().map(|why| format!("The bus's file cannot be read: {why}"));
    Some(why.unwrap_or_else(|| "The bus's file is not read yet".to_owned()))
}

/// What the chip at `address` may be, in words: by their names up to `names_max` chips, more as their count.
fn may_be(bus: &mut TileBus, address: ChipAddress, names_max: usize) -> String {
    let chosen = bus.file().and_then(|file| file.chip(address)?.map.clone());
    if let Some(id) = chosen {
        let maps = bus.maps().unwrap_or_default();
        let chip = maps.iter().find(|map| map.id.as_str() == id).map(|map| map.chip.to_string());
        return format!("may be {}", chip.unwrap_or(id));
    }
    match bus.chips_at(address) {
        None => "looking up its address".to_owned(),
        Some(Err(why)) => format!("not looked up: {why}"),
        Some(Ok(chips)) => {
            let names: Vec<_> = chips.iter().map(|chip| chip.chip.as_str()).collect();
            one_of(&names, names_max)
        }
    }
}

/// A chip that may be each of `names`: by its name for up to `names_max` of them. It is a guess until its ID was read.
fn one_of(names: &[&str], names_max: usize) -> String {
    match names.len() {
        0 => "unknown chip".to_owned(),
        count if count <= names_max => format!("may be {}", names.join(", ")),
        count => format!("{count} chips fit"),
    }
}

/// The address typed for a chip to add, or why it cannot be added.
fn to_add(typed: &str, listed: &[ChipAddress]) -> Result<ChipAddress, String> {
    if typed.trim().is_empty() {
        return Err(format!("Type the chip's address, {RANGE}"));
    }
    let address = parse_address(typed).map(ChipAddress::from).map_err(|why| format!("This is no address: {why}"))?;
    if listed.contains(&address) {
        return Err(format!("{address} is listed already"));
    }
    Ok(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_to_add_is_any_of_the_bus_that_is_new() {
        let seven = |number| ChipAddress::seven(number).expect("7-bit");
        assert_eq!(to_add("0x4a", &[seven(0x08)]), Ok(seven(0x4a)));
        assert_eq!(to_add(" 0x07 ", &[]), Ok(seven(0x07)), "reserved, and some chips sit there");
        assert_eq!(to_add("0x1ff", &[]), Ok(ChipAddress::ten(0x1ff).expect("10-bit")));
        assert_eq!(
            to_add("0x04a", &[seven(0x4a)]),
            Ok(ChipAddress::ten(0x4a).expect("10-bit")),
            "another chip than 0x4a"
        );
        for refused in ["", "0x80", "0x400", "chip"] {
            assert!(to_add(refused, &[]).is_err(), "{refused}");
        }
        assert_eq!(to_add("0x08", &[seven(0x08)]), Err("0x08 is listed already".to_owned()));
    }

    #[test]
    fn several_chips_at_one_address_are_no_guess() {
        let known = ["TI BQ76952", "TI INA226"];
        assert_eq!(one_of(&known[..1], 1), "may be TI BQ76952");
        assert_eq!(one_of(&known, 1), "2 chips fit");
        assert_eq!(one_of(&known, usize::MAX), "may be TI BQ76952, TI INA226");
        assert_eq!(one_of(&[], 1), "unknown chip");
    }
}
