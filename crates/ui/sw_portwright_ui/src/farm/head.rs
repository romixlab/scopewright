//! The row above the tiles: how many dongles stand how, which ones show, and the buttons for all or the picked ones.

use super::ask::{dongles, verb};
use super::tile::tone_ink;
use super::{Look, Row};
use egui::{RichText, Ui, vec2};
use sw_portwright_farm::{Act, Filter, Standing, Target};
use ve_dash::{Status, StatusLight};
use ve_device::{Choice, Number, PanelButton, State};
use ve_theme::{Tip, UiExt as _, number_font};

/// The filters in their order, each with its word and what it shows.
const FILTERS: [(Filter, &str, &str); 3] = [
    (Filter::All, "all", "Every dongle."),
    (Filter::Drawing, "drawing", "Those whose device draws current."),
    (Filter::Trouble, "trouble", "Tripped, gone, failed, or with an old firmware."),
];
/// The room of the sum's digits, points: it does not move while they change.
const SUM_WIDTH: f32 = 52.0;
/// The width of a button, points.
const BUTTON_WIDTH: f32 = 84.0;

/// A button of the row: the dongles it reaches, or why it is off.
pub(super) struct Reach {
    pub act: Act,
    pub targets: Vec<Target>,
    /// What a press does, or why it does nothing.
    pub about: Result<String, String>,
}

/// How many dongles stand so, in the order they are told.
fn counts(rows: &[Row]) -> [(Status, usize, &'static str, bool); 7] {
    let count = |is: fn(&Standing) -> bool| rows.iter().filter(|row| is(&row.standing)).count();
    let failed = count(|s| matches!(s, Standing::Failed(_)));
    let apart = count(|s| matches!(s, Standing::Unconnected | Standing::Busy(_)));
    [
        (Status::Good, count(|s| *s == Standing::Live), "live", true),
        (Status::Crit, count(Standing::is_cut), "tripped", true),
        (Status::Crit, count(|s| *s == Standing::Gone), "gone", true),
        (Status::Warn, count(|s| *s == Standing::Old), "too old", true),
        (Status::Info, count(|s| *s == Standing::Reading), "reading", true),
        // these two only show when there are some
        (Status::Crit, failed, "failed", failed > 0),
        (Status::Off, apart, "not connected", apart > 0),
    ]
}

/// Draws the row; `sum` is the power of all live dongles. Answers the button that was pressed.
pub(super) fn show(ui: &mut Ui, rows: &[Row], sum: Number, look: &mut Look, buttons: (usize, Vec<Reach>)) -> Option<Reach> {
    let t = ui.tokens();
    ui.horizontal_wrapped(|ui| {
        ui.add_space(t.space.s);
        ui.label(RichText::new(dongles(rows)).strong());
        for (tone, count, word, shows) in counts(rows) {
            if shows {
                // without colour at none
                tally(ui, if count == 0 { Status::Off } else { tone }, &format!("{count} {word}"), word);
            }
        }
        ui.muted_label("sum");
        let sum = sum.written(ui, ui.scope_id().with("sum"));
        let digits = RichText::new(sum.digits()).font(number_font(ui.ctx(), 13.0));
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let shown = ui.allocate_ui_with_layout(vec2(SUM_WIDTH, ui.spacing().interact_size.y), layout, |ui| ui.label(digits));
        Tip::new("Power of all dongles").text("The sum over every live one.").show(shown.response);
        ui.muted_label(sum.unit());
        choices(ui, look);
        let (picked, buttons) = buttons;
        if picked == 0 {
            Tip::new("All")
                .text("The buttons act on every dongle. A click on a tile picks it.")
                .show(ui.muted_label("all"));
        } else {
            Tip::new("Picked")
                .text("The buttons act on the picked dongles.")
                .show(ui.strong(format!("{picked} picked")));
        }
        // the buttons stand at the right end where the row has the room
        let taken = buttons.len() as f32 * (BUTTON_WIDTH + ui.spacing().item_spacing.x);
        ui.add_space((ui.available_size_before_wrap().x - taken).max(0.0));
        let mut pressed = None;
        for reach in buttons {
            let label = format!("{} {}", verb(reach.act), reach.targets.len());
            let (about, state) = match &reach.about {
                Ok(about) => (about.as_str(), State::Ready),
                Err(why) => ("", State::not_now(why.as_str())),
            };
            if ui.add(PanelButton::new(&label, about).width(BUTTON_WIDTH).state(state)).clicked() {
                pressed = Some(reach);
            }
        }
        pressed
    })
    .inner
}

/// A light in `tone` and `said`, how many dongles are `word`.
fn tally(ui: &mut Ui, tone: Status, said: &str, word: &str) {
    let t = ui.tokens();
    ui.add(StatusLight::dot_only(tone).theme(ve_dash::Theme::from_tokens(&t)));
    let shown = ui.label(RichText::new(said).color(tone_ink(&t, tone)));
    Tip::new(word).text(format!("Dongles that are {word}.")).show(shown);
}

fn choices(ui: &mut Ui, look: &mut Look) {
    let picked = FILTERS.iter().position(|(filter, ..)| *filter == look.filter);
    let mut choice = Choice::new("Show", "Which tiles show. The buttons act on the others too.", picked);
    for (_, word, about) in FILTERS {
        choice = choice.item(word, about);
    }
    if let Some((filter, ..)) = choice.show(ui).wanted.and_then(|index| FILTERS.get(index)) {
        look.filter = *filter;
    }
    let size = Choice::new("Size", "How much a tile shows.", Some(usize::from(look.is_small)))
        .item("tiles", "With the trace and the console.")
        .item("small", "Only the value and the switch.");
    if let Some(index) = size.show(ui).wanted {
        look.is_small = index == 1;
    }
}
