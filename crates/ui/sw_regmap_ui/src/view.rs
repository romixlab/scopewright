//! The editor's drawing: the registers with their values, and beside them the fields of the one picked.

use crate::editor::RegisterEditor;
use egui::{Align, Atom, Button, Grid, Layout, Rect, Response, ScrollArea, Separator, Ui, UiBuilder, pos2, vec2};
use sw_regmap::{Access, Field, Group, Register, RegisterMap, Value as Reads};
use ve_device::{Number, PanelButton, Section, State, TextEntry, Tick, Value, sign};
use ve_theme::segments::Picture;
use ve_theme::{Tip, Tone, UiExt as _};

/// Width of the list of registers, in points.
const LIST_WIDTH: f32 = 330.0;
/// Room of a value with its unit at the right end of the list, in points.
const VALUE_WIDTH: f32 = 124.0;
/// Room of the line between the list and the register picked, in points.
const DIVIDER: f32 = 1.0;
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
            // the lines over the sections reach the divider; within the sections the spacing is the usual one
            let spacing = std::mem::take(&mut ui.spacing_mut().item_spacing);
            ui.vertical(|ui| {
                ui.set_width(LIST_WIDTH);
                ui.spacing_mut().item_spacing.x = spacing.x;
                self.list(ui);
            });
            ui.add(Separator::default().spacing(DIVIDER));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = spacing;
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
        let beside = |ui: &mut Ui| {
            let all = PanelButton::new("Read all", "Reads every register of the chip once, one after the other");
            let is_clicked = ui.add(all.state(state)).clicked();
            let count = ui.muted_label(format!("{} registers", self.map.registers.len()));
            Tip::new(self.map.chip).text(self.map.description).show(count);
            is_clicked
        };
        let (is_clicked, ()) = Section::new(sign::CHIP, self.map.chip).show_with(ui, beside, |_| ());
        if is_clicked {
            self.read_all();
        }
    }

    /// The registers under the names of their groups.
    fn list(&mut self, ui: &mut Ui) {
        let mut picked = None;
        ScrollArea::vertical().id_salt("registers").auto_shrink([false, true]).show(ui, |ui| {
            for group in self.map.groups {
                Section::new(sign_of(self.map, group), group.name).show(ui, |ui| {
                    for register in self.map.registers_of(group) {
                        if self.line(ui, register).clicked() {
                            picked = Some(register);
                        }
                    }
                });
            }
        });
        if let Some(register) = picked {
            self.pick(register);
        }
    }

    /// One register of the list, as wide as the list: its name, and its value over the right end.
    fn line(&self, ui: &mut Ui, register: &'static Register) -> Response {
        let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
        let name = Button::selectable(self.is_picked(register), (register.name, Atom::grow())).min_size(size);
        let name = Tip::new(register.name).text(register.description).show(ui.add(name));
        let place = Rect::from_min_max(pos2(name.rect.right() - VALUE_WIDTH, name.rect.top()), name.rect.max);
        let builder = UiBuilder::new().max_rect(place).layout(Layout::left_to_right(Align::Center));
        let label = format!("{} value", register.name);
        let value = Value::new(&label, "As last read from the chip", short(register, self.raw(register)));
        ui.new_child(builder).add(value.state(self.value_state(register)).link(link(register)));
        name
    }

    /// The register picked: what it is, its value, what can be done with it and its fields.
    fn detail(&mut self, ui: &mut Ui, register: &'static Register) {
        ScrollArea::vertical().id_salt("fields").auto_shrink([false, true]).show(ui, |ui| {
            let address = format!("at 0x{:02x}", register.address);
            Section::new(sign::CHIP, register.name).fact(&address).show(ui, |ui| {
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
                Tip::new(field.name)
                    .text(field.description)
                    .show(ui.label(format!("{} {}", field.name, fact(field, shown))));
            }
        }
    }

    /// The fields of a register that is only read.
    fn facts(&self, ui: &mut Ui, register: &'static Register) {
        let raw = self.raw(register);
        let is_live = self.value_state(register) == State::Ready;
        Grid::new("facts").show(ui, |ui| {
            for field in register.fields() {
                Tip::new(field.name).text(field.description).show(ui.label(field.name));
                let is_clear = raw.is_none_or(|raw| field.of(raw) == 0);
                let text = fact(field, raw);
                let said = if is_live && !is_clear {
                    ui.label(text)
                } else {
                    ui.muted_label(text)
                };
                Tip::new(field.name).text("This field as last read").show(said);
                ui.end_row();
            }
        });
    }
}

/// What lights up together: the values of one register.
fn link(register: &Register) -> (&'static str, u8) {
    ("register", register.address)
}

/// The sign of `group`: a meter where its registers are measurements.
fn sign_of(map: &RegisterMap, group: &'static Group) -> Picture {
    let is_measured = map.registers_of(group).all(|register| matches!(register.value, Reads::Number(_)));
    if is_measured { sign::METER } else { sign::CHIP }
}

/// `raw` as the list shows it: a number with its unit, bits in hex; a dash before it was read.
fn short(register: &Register, raw: Option<u16>) -> Number {
    match &register.value {
        Reads::Number(scale) => {
            let text = raw.map(|raw| register.text(raw));
            let digits = text.as_deref().map(|text| text.trim_end_matches(scale.unit).trim_end());
            Number::text(digits, scale.unit)
        }
        Reads::Bits(_) => Number::text(raw.map(|raw| hex(register, raw)), ""),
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
        assert_eq!(short(register(0x14), Some(3700)).to_string(), "3.700 V");
        assert_eq!(short(register(0x14), None).to_string(), "– V");
        assert_eq!(short(register(0x3a), Some(5)).to_string(), "5 userA");
        assert_eq!(short(register(0x62), Some(0x82)).to_string(), "0x0082");
        assert_eq!(hex(register(0x02), 0x4), "0x04");
    }
}
