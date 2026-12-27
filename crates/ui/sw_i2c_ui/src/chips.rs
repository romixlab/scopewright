//! The chips of the bus: what each may be, its check, its name, one added by hand (I2C-4).
//!
//! A chip's address only tells what it may be. A check asks it, and only an answer that fits makes it "checked". A check
//! can write to the chip, so it starts with a click alone and never by itself. What it found is not kept: another board
//! may be plugged in by the next start.

mod check;

use self::check::{Check, Stage, Told, about_check, told};
use crate::bus::TileBus;
use crate::named::name;
use crate::state::BusState;
use egui::{Button, RichText, TextEdit, Ui, WidgetType, vec2};
use std::collections::BTreeMap;
use sw_api::sw_library_api::NAME_MAX;
use sw_i2c::bench::{BusChip, BusFile};
use sw_i2c::control::BusAnswer;
use sw_i2c::text::parse_address;
use sw_regmap::addresses::{ADDRESS_MAX, ADDRESS_MIN};
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_i2c::I2cAddress;

/// Width of the field of a chip's name, in points.
const NAME_WIDTH: f32 = 120.0;
/// Width of the field of an address, in points.
const ADDRESS_WIDTH: f32 = 48.0;
/// Most chips shown before the rest goes under a fold.
const SHOWN_MAX: usize = 12;

/// Why no chip at an address can be checked.
const NO_CHECK: &str = "No map with an ID register is there for this address";

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct Chips {
    /// The address typed for a chip to add.
    typed: String,
    /// The chip whose name is being typed, and what was typed.
    naming: Option<(u8, String)>,
    /// The last check of each chip.
    checks: BTreeMap<u8, Check>,
    /// The chip taken out of the file last.
    removed: Option<BusChip>,
    /// Why the last change of the file was not taken.
    failure: Option<String>,
}

/// What a row does, once the person clicked it.
enum Act {
    Pick,
    Check(Told),
    Remove,
}

impl Chips {
    /// Takes the answers of this frame and draws it.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        self.follow(bus);
        let addresses = addresses(bus);
        heading(ui, bus, &addresses);
        let (first, rest) = addresses.split_at(addresses.len().min(SHOWN_MAX));
        for &address in first {
            self.row(ui, bus, address);
        }
        if !rest.is_empty() {
            let more = format!("Chips from {} on: {}", hex(rest[0]), rest.len());
            let (fold, _) = ve_basics::fold_rest(ui, "sw_i2c_ui::chips::rest", more, |ui| {
                for &address in rest {
                    self.row(ui, bus, address);
                }
            });
            Tip::new("More chips").text("Shows or hides the chips with the higher addresses").show(fold);
        }
        if let Some(address) = bus.picked() {
            fits(ui, bus, address);
        }
        self.add(ui, bus, &addresses);
        if let Some(why) = &self.failure {
            notice(ui, Tone::Crit, format!("Not kept: {why}"));
        }
    }

    /// Takes the answers to the checks on their way, and sends the read of one whose question was taken.
    fn follow(&mut self, bus: &mut TileBus) {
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

    /// The row of the chip at `address`.
    fn row(&mut self, ui: &mut Ui, bus: &mut TileBus, address: u8) {
        let act = ui.push_id(("sw_i2c_ui::chips", address), |ui| {
            ui.horizontal_wrapped(|ui| {
                let picked = pick_button(ui, bus, address);
                self.name_field(ui, bus, address);
                self.guess(ui, bus, address);
                let checked = self.check_buttons(ui, bus, address);
                let removed = remove_button(ui, bus, address);
                picked.or(checked).or(removed)
            })
            .inner
        });
        match act.inner {
            None => {}
            Some(Act::Pick) => bus.pick(Some(address)),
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
            notice(ui, Tone::Warn, format!("{} is not checked as {}: {why}", hex(address), map.chip));
        }
    }

    /// The name of the chip at `address`, kept in the project once the field is left.
    fn name_field(&mut self, ui: &mut Ui, bus: &mut TileBus, address: u8) {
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
        name(&field, WidgetType::TextEdit, &format!("Name of {}", hex(address)));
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
    fn guess(&self, ui: &mut Ui, bus: &mut TileBus, address: u8) {
        let check = self.checks.get(&address);
        if let Some(Check { map, stage: Stage::Met }) = check {
            ui.label(&map.chip);
            ui.badge("checked", Tone::Good, format!("The chip answered as a {} does", map.chip));
            return;
        }
        ui.label(may_be(bus, address));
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
    fn check_buttons(&self, ui: &mut Ui, bus: &mut TileBus, address: u8) -> Option<Act> {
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
                name(&button, WidgetType::Button, &format!("Check {}", hex(address)));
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
                format!("Check {}", hex(address))
            } else {
                format!("Check {} for {}", hex(address), map.chip)
            };
            name(&button, WidgetType::Button, &named);
            let tip = Tip::new(label).text(about_check(&map)).off_because(off.clone());
            if tip.show(button).clicked() {
                asked = Some(Act::Check(map));
            }
        }
        asked
    }

    /// The line that adds a chip by its address, and puts back the one removed last.
    fn add(&mut self, ui: &mut Ui, bus: &mut TileBus, listed: &[u8]) {
        ui.horizontal_wrapped(|ui| {
            let edit = TextEdit::singleline(&mut self.typed)
                .hint_text("0x4a")
                .min_size(vec2(ADDRESS_WIDTH, 0.0))
                .desired_width(ADDRESS_WIDTH);
            let field = ui.add(edit);
            name(&field, WidgetType::TextEdit, "Address of a chip to add");
            let is_entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            Tip::new("Address").text(format!("The chip's address, {}", range())).show(field);
            let address = to_add(&self.typed, listed);
            let why = file_off(bus).or_else(|| address.as_ref().err().cloned());
            let is_off = why.is_some();
            let button = ActionButton::new("Add a chip", "For a chip that refuses the read of a scan. Nothing is sent to it.");
            let is_clicked = ui.add(button.disabled_because(why)).clicked();
            ui.muted_label(range());
            if let (Ok(address), true, false) = (address, is_clicked || is_entered, is_off) {
                self.change(bus, |file| {
                    file.chip_mut(address);
                });
                if self.failure.is_none() {
                    bus.pick(Some(address));
                    self.typed.clear();
                }
            }
            self.undo(ui, bus);
        });
    }

    /// The way back for the chip removed last.
    fn undo(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        let about = match &self.removed {
            Some(chip) => format!("Puts {} back with its name and its map", hex(chip.address)),
            None => String::new(),
        };
        let why = if self.removed.is_none() {
            Some("No chip was removed".to_owned())
        } else {
            file_off(bus)
        };
        let undo = ActionButton::new("Put the chip back", about).disabled_because(why);
        if ui.add(undo).clicked()
            && let Some(chip) = self.removed.take()
        {
            let address = chip.address;
            self.change(bus, |file| *file.chip_mut(address) = chip);
        }
    }
}

/// How many chips there are, and what is not among them.
fn heading(ui: &mut Ui, bus: &TileBus, addresses: &[u8]) {
    let about = "Each address that answered the last scan, and each chip the project keeps for this bus";
    ui.section_header("Chips", about);
    match bus.found() {
        None if addresses.is_empty() => drop(ui.muted_label("No scan yet. Turn the bus on and scan it, or add a chip by its address.")),
        None => drop(ui.muted_label("No scan yet. These chips are kept in the project.")),
        Some(found) => {
            let answered = match found.len() {
                1 => "1 chip answered".to_owned(),
                count => format!("{count} chips answered"),
            };
            Tip::new(answered.as_str())
                .text("A chip that is not listed did not answer: it has no power, sits on another bus, or refuses reads.")
                .show(ui.label(&answered));
        }
    }
}

/// The address of a chip, which picks it.
fn pick_button(ui: &mut Ui, bus: &TileBus, address: u8) -> Option<Act> {
    let is_picked = bus.picked() == Some(address);
    let button = ui.selectable_label(is_picked, RichText::new(hex(address)).monospace());
    let label = format!("Chip {}", hex(address));
    name(&button, WidgetType::SelectableLabel, &label);
    let about = "Picks the chip: its registers show, and the line for one transaction takes its address. Nothing is sent.";
    let is_clicked = Tip::new(label).text(about).show(button).clicked();
    is_clicked.then_some(Act::Pick)
}

/// Takes a chip out of the project's file.
fn remove_button(ui: &mut Ui, bus: &TileBus, address: u8) -> Option<Act> {
    let is_kept = bus.file().is_some_and(|file| file.chip(address).is_some());
    let why = file_off(bus).or_else(|| (!is_kept).then(|| "The project keeps nothing of this chip".to_owned()));
    // spirit-level: allow(ui-destructive-unconfirmed) Put the chip back below the list undoes it
    let button = ui.add_enabled(why.is_none(), Button::new("Remove"));
    let label = format!("Remove {}", hex(address));
    name(&button, WidgetType::Button, &label);
    let about = "Takes the chip's name and its choice of a map out of the project. It stays listed if it answered the scan.";
    let is_clicked = Tip::new(label).text(about).off_because(why).show(button).clicked();
    is_clicked.then_some(Act::Remove)
}

/// Every chip that may be at `address`, for the picked one.
fn fits(ui: &mut Ui, bus: &mut TileBus, address: u8) {
    let Some(Ok(chips)) = bus.chips_at(address) else { return };
    if chips.len() < 2 {
        return;
    }
    let names: Vec<&str> = chips.iter().map(|chip| chip.chip.as_str()).collect();
    let line = ui.muted_label(format!("{} may be: {}", hex(address), names.join(", ")));
    Tip::new("Chips of this address")
        .text("From the app's list of common chips, each address taken from the chip's datasheet. It can be another chip too.")
        .show(line);
}

/// Whether a scan was answered in this frame.
fn is_scanned(bus: &TileBus) -> bool {
    bus.answers().iter().any(|answered| matches!(answered.answer, Ok(BusAnswer::Found(_))))
}

/// The 7-bit addresses the last scan found.
fn found(bus: &TileBus) -> impl Iterator<Item = u8> + '_ {
    bus.found().unwrap_or_default().iter().filter_map(|address| match address {
        I2cAddress::Seven(address) => Some(address.value()),
        I2cAddress::Ten(_) => None,
    })
}

/// Whether the chip at `address` answered the last scan.
fn has_answered(bus: &TileBus, address: u8) -> bool {
    found(bus).any(|found| found == address)
}

/// The addresses of the chips found and of those kept in the project, by rising address.
fn addresses(bus: &TileBus) -> Vec<u8> {
    let kept = bus.file().map(|file| file.chips.as_slice()).unwrap_or_default();
    let mut all: Vec<u8> = found(bus).chain(kept.iter().map(|chip| chip.address)).collect();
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

/// What the chip at `address` may be, in words.
fn may_be(bus: &mut TileBus, address: u8) -> String {
    let chosen = bus.file().and_then(|file| file.chip(address)?.map.clone());
    if let Some(id) = chosen {
        let maps = bus.maps().unwrap_or_default();
        let chip = maps.iter().find(|map| map.id.as_str() == id).map(|map| map.chip.to_string());
        return format!("may be {}", chip.unwrap_or(id));
    }
    match bus.chips_at(address) {
        None => "looking up its address".to_owned(),
        Some(Err(why)) => format!("not looked up: {why}"),
        Some(Ok(chips)) => match chips.as_slice() {
            [] => "no usual chip of this address".to_owned(),
            [one] => format!("may be {}", one.chip.as_str()),
            many => format!("{} chips fit", many.len()),
        },
    }
}

/// The address typed for a chip to add, or why it cannot be added.
fn to_add(typed: &str, listed: &[u8]) -> Result<u8, String> {
    if typed.trim().is_empty() {
        return Err(format!("Type the chip's address, {}", range()));
    }
    let address = match parse_address(typed) {
        Ok(I2cAddress::Seven(address)) => address.value(),
        Ok(I2cAddress::Ten(_)) => return Err(format!("A chip has an address of {}", range())),
        Err(why) => return Err(format!("This is no address: {why}")),
    };
    if !(ADDRESS_MIN..=ADDRESS_MAX).contains(&address) {
        return Err(format!("A chip has an address of {}", range()));
    }
    if listed.contains(&address) {
        return Err(format!("{} is listed already", hex(address)));
    }
    Ok(address)
}

/// The addresses a chip can have, in words.
fn range() -> String {
    format!("{} to {}, as 7 bits", hex(ADDRESS_MIN), hex(ADDRESS_MAX))
}

/// `address` as the tile writes it: 0x4a.
pub(crate) fn hex(address: u8) -> String {
    format!("{address:#04x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_to_add_is_one_a_chip_can_have_and_new() {
        assert_eq!(to_add("0x4a", &[0x08]), Ok(0x4a));
        assert_eq!(to_add(" 0x08 ", &[]), Ok(ADDRESS_MIN));
        assert_eq!(to_add("0x77", &[]), Ok(ADDRESS_MAX));
        for refused in ["", "0x07", "0x78", "0x1ff", "chip"] {
            assert!(to_add(refused, &[]).is_err(), "{refused}");
        }
        assert_eq!(to_add("0x08", &[0x08]), Err("0x08 is listed already".to_owned()));
    }
}
