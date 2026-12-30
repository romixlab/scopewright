//! The level of a microphone and the choice of one, for a voice outside a recording, such as that of a film (PLAT-82).

use crate::meter;
use egui::{ComboBox, Ui, WidgetInfo};
use ve_theme::Tip;
use ww_si::Percent;

/// The choice of the card, for a person and a screen reader.
const CARD: &str = "Microphone card";

/// What the choice shows while no card is picked.
const NONE_PICKED: &str = "Pick a card";

/// What it shows on a PC without one.
const NO_CARD: &str = "No sound card";

/// Draws the `level` of the microphone called `name`, its loudest sample against full scale, as the Record panel draws one,
/// over the width there is.
pub fn level_bar(ui: &mut Ui, level: Percent<u8>, name: &str) {
    let bar = meter::voice(ui, level);
    bar.widget_info(|| {
        let mut info = WidgetInfo::labeled(egui::Role::ProgressIndicator, true, format!("Level of {name}"));
        info.value = Some(f64::from(level.get()));
        info
    });
    Tip::new(name)
        .text("Level now, against the loudest the card can take.\nThe marked zone is where the loudest sounds should land.")
        .show(bar);
}

/// Draws the choice among `cards`, each its key and its name, and puts the key of the one the person picks in `picked`.
pub fn card_choice(ui: &mut Ui, cards: &[(String, String)], picked: &mut Option<String>) {
    let of_picked = cards.iter().find(|(key, _)| Some(key) == picked.as_ref());
    let shown = of_picked.map_or(if cards.is_empty() { NO_CARD } else { NONE_PICKED }, |(_, name)| name.as_str());
    let choice = ui.add_enabled_ui(!cards.is_empty(), |ui| {
        ComboBox::from_id_salt(CARD).selected_text(shown).truncate().show_ui(ui, |ui| {
            for (key, name) in cards {
                let row = ui.selectable_value(picked, Some(key.clone()), name);
                Tip::new(name).text("Listens to this card").show(row);
            }
        })
    });
    let choice = choice.inner.response;
    choice.widget_info(|| {
        let mut info = WidgetInfo::labeled(egui::Role::ComboBox, !cards.is_empty(), CARD);
        info.current_text_value = Some(shown.to_owned());
        info
    });
    let why = cards.is_empty().then_some("This PC has no sound card to listen to. Plug one in");
    Tip::new(CARD).value(shown).text("The card the voice comes from").off_because(why).show(choice);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    fn cards() -> Vec<(String, String)> {
        [("sound:a", "Desk microphone"), ("sound:b", "Headset")]
            .map(|(key, name)| (key.to_owned(), name.to_owned()))
            .to_vec()
    }

    fn choice(cards: Vec<(String, String)>) -> Harness<'static, Option<String>> {
        let draw = move |ui: &mut Ui, picked: &mut Option<String>| card_choice(ui, &cards, picked);
        let mut h = Harness::builder()
            .with_context_setup(ve_theme::setup)
            .with_size(egui::vec2(300.0, 200.0))
            .build_ui_state(draw, None);
        h.run_steps(2);
        h
    }

    #[test]
    fn the_card_a_person_clicks_is_picked() {
        let mut h = choice(cards());
        h.get_by_role_and_label(Role::ComboBox, CARD).click();
        h.run_steps(3);
        h.get_by_label("Headset").click();
        h.run_steps(3);
        assert_eq!(h.state().as_deref(), Some("sound:b"));
    }

    #[test]
    fn without_a_card_the_choice_stays_and_is_off() {
        let h = choice(Vec::new());
        assert!(h.get_by_role_and_label(Role::ComboBox, CARD).accesskit_node().is_disabled());
    }

    #[test]
    fn the_level_is_told_to_a_screen_reader() {
        let mut h = Harness::builder()
            .with_context_setup(ve_theme::setup)
            .build_ui(|ui| level_bar(ui, Percent::new(50), "Headset"));
        h.run_steps(2);
        let bar = h.get_by_label("Level of Headset");
        assert_eq!(bar.accesskit_node().numeric_value(), Some(50.0));
    }
}
