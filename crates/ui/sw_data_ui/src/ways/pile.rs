//! The card of several files that wait to be taken in.

use super::{card, size};
use egui::{Context, ScrollArea, Ui};
use sw_data::disk::Weighs;
use ve_theme::{ActionButton, Tip, Tokens, UiExt as _};

/// The names that show at once; the rest is folded.
const NAMES_SHOWN: usize = 6;
/// The height of the names unfolded, before they scroll.
const NAMES_POINTS_MAX: f32 = 220.0;

/// What is known of the size of the files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Weighed {
    /// Their sizes are being read.
    Yet,
    /// All of them together.
    Is(Weighs),
    /// Why it is not known, in words.
    Failed(String),
}

/// What the person wants done with the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PileAnswer {
    /// Keep each as it is, by its own name.
    KeepAll,
    /// Take tables of all of them in, with the settings set once.
    Together,
    /// Look at one after the other in the import window.
    Look,
    /// Take none of them in.
    Leave,
}

/// A frame of the card of the files called `names`, as they are `weighed` together; the answer. Never waits.
pub fn pile_ui(ctx: &Context, names: &[String], weighed: &Weighed) -> Option<PileAnswer> {
    let title = match names {
        [_] => "1 file waits to be taken in".to_owned(),
        names => format!("{} files wait to be taken in", names.len()),
    };
    card::show(ctx, "sw_data_ui.pile", title, |ui| {
        names_ui(ui, names);
        let space = Tokens::of_ui(ui).space;
        ui.add_space(space.s);
        match weighed {
            Weighed::Yet => ui.muted_label("Their sizes are being read"),
            Weighed::Is(weighs) => ui.scope(|ui| size::says_ui(ui, weighs)).response,
            Weighed::Failed(why) => ui.label(format!("Their sizes are not known: {why}")),
        };
        ui.add_space(space.m);
        answers(ui, weighed)
    })
}

fn names_ui(ui: &mut Ui, names: &[String]) {
    let each = |ui: &mut Ui, names: &[String]| {
        for name in names {
            ui.label(sw_panels::shown_name(name));
        }
    };
    let (first, rest) = names.split_at_checked(NAMES_SHOWN).unwrap_or((names, &[]));
    each(ui, first);
    if !rest.is_empty() {
        let (header, _) = ve_basics::fold_rest(ui, "sw_data_ui.pile.rest", format!("{} other files", rest.len()), |ui| {
            let names = ScrollArea::vertical().id_salt("sw_data_ui.pile.names").max_height(NAMES_POINTS_MAX);
            names.show(ui, |ui| each(ui, rest));
        });
        Tip::new("Other files").text("Shows or hides their names").show(header);
    }
}

fn answers(ui: &mut Ui, weighed: &Weighed) -> Option<PileAnswer> {
    let off = match weighed {
        Weighed::Yet => Some("Their sizes are being read".to_owned()),
        Weighed::Is(weighs) => size::lacks(weighs),
        Weighed::Failed(_) => Some("Their sizes are not known. Look at each instead".to_owned()),
    };
    let keep = ActionButton::new("Keep all as they are", "Takes each in byte for byte, under files/ by its own name").primary();
    let together = ActionButton::new(
        "Import together",
        "Opens one import window for all of them: the settings of a reader hold for all its files",
    );
    let look = ActionButton::new("Look at each", "Opens one after the other in the import window, which finds tables in them");
    let leave = ActionButton::new("Leave them out", "Takes none of them in. The files stay where they are");
    ui.horizontal_wrapped(|ui| {
        let mut answer = None;
        for (button, means) in [
            (keep.disabled_because(off), PileAnswer::KeepAll),
            (together, PileAnswer::Together),
            (look, PileAnswer::Look),
            (leave, PileAnswer::Leave),
        ] {
            if ui.add(button).clicked() {
                answer = Some(means);
            }
        }
        answer
    })
    .inner
}
