//! The choice of the chip whose registers show, out of every register map the app has.

use egui::{ComboBox, Ui, WidgetInfo, WidgetType};
use sw_regmap::{MAPS, RegisterMap};
use ve_theme::Tip;

/// What the choice says before a chip was chosen.
const NONE_YET: &str = "Choose a chip";

/// Draws the choice of a chip, `chosen` so far; the chip the person picks now.
pub fn chip_choice(ui: &mut Ui, chosen: Option<&'static RegisterMap>) -> Option<&'static RegisterMap> {
    let mut picked = None;
    let shown = chosen.map_or(NONE_YET, |map| map.chip);
    let combo = ComboBox::from_id_salt("regmap-chip")
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for map in MAPS {
                let is_chosen = chosen.is_some_and(|chosen| chosen.id == map.id);
                let option = ui.selectable_label(is_chosen, map.chip);
                if Tip::new(map.chip).text(map.description).show(option).clicked() && !is_chosen {
                    picked = Some(*map);
                }
            }
        })
        .response;
    combo.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, combo.enabled(), "Chip"));
    let about = "Which chip's registers show; the app asks no chip before one is chosen here";
    Tip::new("Chip").value(shown).text(about).show(combo);
    picked
}
