//! The register picked: what it is, its value, what can be done with it, and its bits.

use crate::cells::BitCells;
use crate::editor::RegisterEditor;
use crate::view::{Beside, digits_room, link};
use crate::words::{address, digits, fact, hex, parse, short};
use egui::{Grid, ScrollArea, Ui};
use std::sync::Arc;
use sw_regmap::{Access, ChipField, ChipRegister, ChipValue};
use ve_device::{Number, PanelButton, Section, TextEntry, Value, sign};
use ve_theme::{Tip, Tone, UiExt as _};

/// Width of the buttons, in points.
const BUTTON_WIDTH: f32 = 72.0;

impl RegisterEditor {
    /// The register picked, or the request to pick one; `beside` draws the panel's own part of it.
    pub(crate) fn detail(&mut self, ui: &mut Ui, beside: Beside<'_>) {
        let map = Arc::clone(self.map());
        let picked = self.picked().map(|picked| picked.address).and_then(|address| map.register(address));
        ScrollArea::vertical().id_salt("fields").auto_shrink([false, true]).show(ui, |ui| {
            let Some(register) = picked else {
                ui.muted_label("Pick a register to see its value and its bits. Nothing is read before you press Read.");
                return;
            };
            let place = format!("at {}", address(&map, register));
            Section::new(sign::CHIP, &register.name).fact(&place).show(ui, |ui| {
                ui.push_id(register.address, |ui| self.register(ui, register, beside));
            });
        });
    }

    fn register(&mut self, ui: &mut Ui, register: &ChipRegister, beside: Beside<'_>) {
        ui.muted_label(&*register.description);
        if let Some(why) = self.refused(register) {
            ve_theme::props::notice(ui, Tone::Crit, format!("Refused: {why}"));
        }
        self.held_value(ui, register);
        self.new_value(ui, register);
        if let Some(why) = &self.mistyped {
            ve_theme::props::notice(ui, Tone::Warn, why.as_str());
        }
        beside(ui, register);
        if !register.fields().is_empty() {
            self.bits(ui, register);
            self.wide_fields(ui, register);
        }
    }

    /// The value in the chip and Read.
    fn held_value(&mut self, ui: &mut Ui, register: &ChipRegister) {
        let (raw, state) = (self.raw(register), self.value_state(register));
        if matches!(register.value, ChipValue::Number(_)) {
            let room = digits(register, raw).map_or(0.0, |digits| digits_room(&digits));
            // the digits are larger here than in the list
            let value = Value::new("Value", "As last read from the chip", short(register, raw))
                .digits_width(2.0 * room)
                .big();
            ui.add(value.state(state.clone()).link(link(register)));
        }
        ui.horizontal_wrapped(|ui| {
            Tip::new("In the chip")
                .text("The register's value as last read")
                .show(ui.muted_label("in the chip"));
            let text = raw.map(|raw| hex(register, raw));
            let room = digits_room(text.as_deref().unwrap_or_default());
            let value = Value::new("Raw value", "The register's bits as last read, in hex", Number::text(text, ""));
            ui.add(value.digits_width(room).state(state).link(link(register)));
            let read = PanelButton::new("Read", "Reads this register from the chip").width(BUTTON_WIDTH);
            if ui.add(read.state(self.control_state(register))).clicked() {
                self.read(register);
            }
        });
    }

    /// The value to write, Take back and Write.
    fn new_value(&mut self, ui: &mut Ui, register: &ChipRegister) {
        let is_clearing = register.access == Access::ClearBits;
        ui.horizontal_wrapped(|ui| {
            let said = if is_clearing { "to clear" } else { "to write" };
            Tip::new("New value")
                .text("What Write sends to the chip; nothing is sent before")
                .show(ui.muted_label(said));
            let current = self.draft.or_else(|| self.start(register)).map(|raw| hex(register, raw)).unwrap_or_default();
            let about = if is_clearing {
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
            let take_back = PanelButton::new("Take back", "Goes back to the value in the chip; nothing is sent").width(BUTTON_WIDTH);
            if ui.add(take_back.state(self.take_back_state(register))).clicked() {
                self.edit(None);
            }
            let write = PanelButton::new("Write", "Writes the new value to the chip, then reads it back").width(BUTTON_WIDTH);
            if ui.add(write.state(self.write_state(register))).clicked()
                && let Some(raw) = self.draft
            {
                self.write(register, raw);
            }
            self.meaning(ui, register);
        });
    }

    /// What a changed number stands for.
    fn meaning(&self, ui: &mut Ui, register: &ChipRegister) {
        if let (ChipValue::Number(_), Some(draft)) = (&register.value, self.draft) {
            let words = ui.muted_label(format!("reads as {}", register.text(draft)));
            Tip::new("New value").text("The value to write as a number with its unit").show(words);
        }
    }

    /// The bits as cells; a click changes the value to write.
    fn bits(&mut self, ui: &mut Ui, register: &ChipRegister) {
        let cells = BitCells {
            register,
            shown: self.after(register),
            changed: self.changed(register),
            is_live: !self.value_state(register).is_dim(),
            state: self.edit_state(register),
        };
        if let Some(mask) = cells.show(ui) {
            self.flip(register, mask);
        }
    }

    /// The fields of more than one bit, whose values have a meaning as a whole.
    fn wide_fields(&self, ui: &mut Ui, register: &ChipRegister) {
        let (raw, after) = (self.raw(register), self.after(register));
        let is_wide = |field: &&ChipField| !field.is_one_bit();
        Grid::new("wide fields").show(ui, |ui| {
            for field in register.fields().iter().filter(is_wide) {
                let about = format!("{}\nBits {} to {}", field.description, field.high, field.low);
                Tip::new(&*field.name).text(about).show(ui.label(&*field.name));
                let is_changed = self.changed(register) & field.mask() != 0;
                let said = if is_changed {
                    ui.label(format!("{} instead of {}", fact(field, after), fact(field, raw)))
                } else {
                    ui.muted_label(fact(field, raw))
                };
                let about = if is_changed {
                    "The value to write, then the one in the chip"
                } else {
                    "This field as last read"
                };
                Tip::new(&*field.name).text(about).show(said);
                ui.end_row();
            }
        });
    }
}
