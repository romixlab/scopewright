//! The question about what is large, or takes from the room kept free (`data.ask_above`, `data.keep_free`).

use super::card;
use egui::{Context, Key, Ui};
use sw_data::disk::Weighs;
use ve_basics::trim::bytes_text;
use ve_theme::ActionButton;

/// What the person answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeAnswer {
    /// Take it in, also into the room that is kept free.
    TakeIn,
    /// Take nothing in, and show the choices again.
    Back,
}

/// A frame of the card that asks whether what is called `name` is taken in, as it `weighs`; the answer. Never waits.
pub fn size_ui(ctx: &Context, name: &str, weighs: &Weighs) -> Option<SizeAnswer> {
    let is_escape = ctx.input(|input| input.key_pressed(Key::Escape));
    let answer = card::show(ctx, "sw_data_ui.size", format!("Take {} in?", sw_panels::shown_name(name)), |ui| {
        says_ui(ui, weighs);
        ui.add_space(ve_theme::Tokens::of_ui(ui).space.m);
        ui.horizontal(|ui| {
            let take = ActionButton::new("Take it in", "Takes it into the project as chosen").primary();
            let is_taken = ui.add(take.disabled_because(lacks(weighs))).clicked();
            let back = ActionButton::new("Back", "Takes nothing in, and shows the choices again").key("Esc");
            let is_back = ui.add(back).clicked();
            (is_taken, is_back)
        })
        .inner
    });
    match answer {
        (true, _) => Some(SizeAnswer::TakeIn),
        (_, true) => Some(SizeAnswer::Back),
        _ => is_escape.then_some(SizeAnswer::Back),
    }
}

/// Says how large it is and what the drive has left after it.
pub(super) fn says_ui(ui: &mut Ui, weighs: &Weighs) {
    ui.label(size(weighs));
    if let Some(left) = left(weighs) {
        ui.label(left);
    }
}

/// Why it does not fit on the drive.
pub(super) fn lacks(weighs: &Weighs) -> Option<String> {
    let lacks = weighs.lacks()?;
    Some(format!("The drive lacks {} for it. Free that much first", bytes_text(lacks.get())))
}

fn size(weighs: &Weighs) -> String {
    let size = bytes_text(weighs.size.get());
    if weighs.is_large() {
        format!("It takes {size}. Above {} the app asks first.", bytes_text(weighs.ask_above.get()))
    } else {
        format!("It takes {size}.")
    }
}

fn left(weighs: &Weighs) -> Option<String> {
    if let Some(lacks) = lacks(weighs) {
        return Some(format!("{lacks}."));
    }
    let left = bytes_text(weighs.left()?.get());
    let keeps = bytes_text(weighs.keep_free.get());
    Some(if weighs.fills() {
        format!("It leaves {left} free on the drive, less than the {keeps} that are kept free.")
    } else {
        format!("It leaves {left} free on the drive.")
    })
}
