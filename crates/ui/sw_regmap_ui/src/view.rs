//! The editor's drawing: the registers with their values, and beside them the fields of the one picked.

use crate::editor::RegisterEditor;
use egui::{Grid, ScrollArea, Ui};
use sw_regmap::{Access, Field, Register, Value as Reads};
use ve_device::{Number, PanelButton, State, TextEntry, Tick, Value};
use ve_theme::{Tone, UiExt as _};

/// Width of the list of registers, in points.
const LIST_WIDTH: f32 = 330.0;
/// Width of a field's tick with its name, in points.
const TICK_WIDTH: f32 = 150.0;
/// Width of the buttons, in points.
const BUTTON_WIDTH: f32 = 72.0;
/// The base of the numbers a person types.
const HEX: u32 = 16;

impl RegisterEditor {
    /// Draws the registers and takes what the person asks for; the panel then sends [Self::take_request].
    pub fn ui(&mut self, ui: &mut Ui) {
        self.chip(ui);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LIST_WIDTH);
                self.list(ui);
            });
            ui.separator();
            ui.vertical(|ui| {
                if let Some(register) = self.picked {
                    self.detail(ui, register);
                }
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
        ui.horizontal(|ui| {
            ui.label(self.map.chip).on_hover_text(self.map.description);
            let all = PanelButton::new("Read all", "Reads every register of the chip once, one after the other");
            if ui.add(all.state(state)).clicked() {
                self.read_all();
            }
        });
    }

    fn list(&mut self, ui: &mut Ui) {
        let mut picked = None;
        ScrollArea::vertical().id_salt("registers").auto_shrink([false, true]).show(ui, |ui| {
            Grid::new("registers").striped(true).show(ui, |ui| {
                for register in self.map.registers {
                    let name = ui.selectable_label(self.is_picked(register), register.name);
                    if name.on_hover_text(register.description).clicked() {
                        picked = Some(register);
                    }
                    let label = format!("{} value", register.name);
                    let shown = self.raw(register).map(|raw| short(register, raw));
                    let value = Value::new(&label, "As last read from the chip", Number::text(shown, ""));
                    ui.add(value.state(self.value_state(register)).link(link(register)));
                    ui.end_row();
                }
            });
        });
        if let Some(register) = picked {
            self.pick(register);
        }
    }

    /// The register picked: what it is, its value, what can be done with it and its fields.
    fn detail(&mut self, ui: &mut Ui, register: &'static Register) {
        ScrollArea::vertical().id_salt("fields").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong(register.name).on_hover_text("The register picked in the list");
                ui.muted_label(format!("at 0x{:02x}", register.address))
                    .on_hover_text("The address of its first byte in the chip");
            });
            ui.muted_label(register.description);
            if let Some(why) = self.refused(register) {
                ve_theme::props::notice(ui, Tone::Crit, format!("Refused: {why}"));
            }
            self.actions(ui, register);
            if let Some(why) = &self.mistyped {
                ve_theme::props::notice(ui, Tone::Warn, why.as_str());
            }
            self.fields(ui, register);
        });
    }

    /// The raw value, Read, the value to write and Write.
    fn actions(&mut self, ui: &mut Ui, register: &'static Register) {
        ui.horizontal(|ui| {
            let raw = Number::text(self.raw(register).map(|raw| hex(register, raw)), "");
            let value = Value::new("Raw value", "The register's bits as last read, in hex", raw);
            ui.add(value.state(self.value_state(register)).link(link(register)));
            let read = PanelButton::new("Read", "Reads this register from the chip").width(BUTTON_WIDTH);
            if ui.add(read.state(self.control_state(register))).clicked() {
                self.read(register);
            }
        });
        ui.horizontal(|ui| {
            let new = self.draft.or_else(|| self.start(register));
            let current = new.map(|raw| hex(register, raw)).unwrap_or_default();
            let about = if register.access == Access::ClearBits {
                "The bits to clear, in hex: a 1 clears its bit"
            } else {
                "The value to write, in hex"
            };
            let typed = TextEntry::new("New value", about, &current).state(self.edit_state(register)).show(ui);
            if let Some(text) = typed.wanted {
                match parse(&text, register) {
                    Ok(raw) => self.edit(Some(raw)),
                    Err(why) => self.mistyped = Some(why),
                }
            }
            let write = PanelButton::new("Write", "Writes the new value to the chip, then reads it back").width(BUTTON_WIDTH);
            if ui.add(write.state(self.write_state(register))).clicked()
                && let Some(raw) = self.draft
            {
                self.write(register, raw);
            }
        });
    }

    fn fields(&mut self, ui: &mut Ui, register: &'static Register) {
        if register.access == Access::Read {
            return self.facts(ui, register);
        }
        let shown = self.draft.or_else(|| self.start(register));
        let state = self.edit_state(register);
        for field in register.fields() {
            let raw = shown.unwrap_or_default();
            if field.is_one_bit() {
                let is_on = field.of(raw) == 1;
                let tick = Tick::new(field.name, field.description, is_on).width(TICK_WIDTH);
                if tick.state(state.clone()).show(ui).wanted.is_some() {
                    self.edit(Some(raw ^ field.mask()));
                }
            } else {
                ui.label(format!("{} {}", field.name, fact(field, shown))).on_hover_text(field.description);
            }
        }
    }

    /// The fields of a register that is only read.
    fn facts(&self, ui: &mut Ui, register: &'static Register) {
        let raw = self.raw(register);
        let is_live = self.value_state(register) == State::Ready;
        Grid::new("facts").show(ui, |ui| {
            for field in register.fields() {
                ui.label(field.name).on_hover_text(field.description);
                let is_clear = raw.is_none_or(|raw| field.of(raw) == 0);
                let text = fact(field, raw);
                let said = if is_live && !is_clear {
                    ui.label(text)
                } else {
                    ui.muted_label(text)
                };
                said.on_hover_text("This field as last read");
                ui.end_row();
            }
        });
    }
}

/// What lights up together: the values of one register.
fn link(register: &Register) -> (&'static str, u8) {
    ("register", register.address)
}

/// `raw` as the list shows it: a number with its unit, bits in hex.
fn short(register: &Register, raw: u16) -> String {
    match register.value {
        Reads::Number(_) => register.text(raw),
        Reads::Bits(_) => hex(register, raw),
    }
}

/// `raw` in hex, as many digits as `register` has.
fn hex(register: &Register, raw: u16) -> String {
    let digits = 2 * register.width.takes();
    format!("0x{raw:0digits$x}")
}

/// What `field` says in the register's value `raw`; a dash before it was read.
fn fact(field: &Field, raw: Option<u16>) -> String {
    match raw {
        None => "–".to_owned(),
        Some(raw) if !field.is_one_bit() => field.value_text(raw),
        Some(raw) if field.of(raw) == 1 => "set".to_owned(),
        Some(_) => "clear".to_owned(),
    }
}

/// The value for `register` that `text` names in hex. Its reserved bits must stay 0.
fn parse(text: &str, register: &Register) -> Result<u16, String> {
    let (highest, known) = (register.highest(), register.known_bits());
    let digits = text.trim().trim_start_matches("0x");
    match u16::from_str_radix(digits, HEX) {
        Ok(raw) if raw > highest => Err(format!("{text} is too large: at most 0x{highest:x}")),
        Ok(raw) if raw & !known != 0 => Err(format!("{text} sets bits the chip reserves: 0x{:x}", raw & !known)),
        Ok(raw) => Ok(raw),
        Err(why) => Err(format!("{text} is no hex number: {why}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{hex, parse, short};
    use sw_regmap::BQ769X2;

    #[test]
    fn a_value_is_typed_in_hex_within_the_register() {
        let register = |address| BQ769X2.register(address).expect("a register of the map");
        assert_eq!(parse("0xF804", register(0x66)), Ok(0xf804));
        assert_eq!(parse(" 84 ", register(0x03)), Ok(0x84));
        assert!(parse("1ff", register(0x03)).is_err_and(|why| why.contains("at most 0xff")));
        assert!(parse("coffee", register(0x66)).is_err());
    }

    #[test]
    fn a_reserved_bit_cannot_be_typed() {
        let enable = BQ769X2.register(0x66).expect("a register of the map");
        assert_eq!(parse("ff00", enable), Err("ff00 sets bits the chip reserves: 0x100".to_owned()));
    }

    #[test]
    fn the_list_shows_numbers_with_units_and_bits_in_hex() {
        let register = |address| BQ769X2.register(address).expect("a register of the map");
        assert_eq!(short(register(0x14), 3700), "3.700 V");
        assert_eq!(short(register(0x62), 0x82), "0x0082");
        assert_eq!(hex(register(0x02), 0x4), "0x04");
    }
}
