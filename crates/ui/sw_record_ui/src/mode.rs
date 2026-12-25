//! How the recordings of a sound card use it (REC-23): alone, with exact samples, or shared with other programs through
//! the system.

use crate::model::Ask;
use crate::parts::Input;
use egui::Ui;
use sw_api::sw_session_api::{InputInfoOwned, InputMode};
use ve_theme::props::{PropertyRow, Segmented};
use ve_theme::{ActionButton, UiExt as _};

/// The row's name.
const USE: &str = "Use";
/// The segment of a recording that has the card alone.
const EXCLUSIVE: &str = "Exclusive";
/// What it means.
const EXCLUSIVE_TIP: &str = "The recording has the card alone and keeps every sample exactly as the card gives it. Other programs get \
                             the card back when it ends";
/// The segment of a recording beside other programs.
const SHARED: &str = "Shared";
/// What a shared recording costs, said beside the choice.
const COSTS: &str = "Shared is fit for voice notes, not for measurements.";
/// Why a card is not recorded shared.
const NOT_SHARED: &str = "The system does not share this card now";
/// Why an input is not recorded alone.
const ONLY_SHARED: &str = "This input is one of the system's own: no program can have it alone";
/// The button that asks a card for its rates.
const ASK: &str = "Show rates";
/// What it does.
const ASK_TIP: &str = "Asks the card which rates and bits it takes. That opens it alone for a moment, so another program may drop out";

/// Draws how the next recording uses the sound card `input`; the use a click asks for. Nothing for another input.
pub(crate) fn mode(ui: &mut Ui, input: Input<'_>) -> Option<Ask> {
    let info = input.info.filter(|info| info.listens_when_asked)?;
    let mut picked = info.mode;
    let is_only = info.sharing.as_ref().is_some_and(|sharing| sharing.is_only);
    let alone_off = input.off.or(is_only.then_some(ONLY_SHARED));
    let shared_off = input.off.or(info.sharing.is_none().then_some(NOT_SHARED));
    let about = "Whether the next recording has the card alone or shares it with other programs";
    PropertyRow::new(USE).tooltip(about).inline().show(ui, |ui| {
        Segmented::new(&mut picked)
            .item_if(InputMode::Exclusive, EXCLUSIVE, EXCLUSIVE_TIP, alone_off)
            .item_if(InputMode::Shared, SHARED, shared_tip(info), shared_off)
            .show(ui)
    });
    if info.mode != InputMode::Shared && info.sharing.is_some() {
        // once it is chosen, the input's own line says it
        ui.muted_label(COSTS);
    }
    (picked != info.mode).then(|| Ask::SetMode(input.source.source.clone(), picked))
}

/// What a shared recording of `info` costs.
fn shared_tip(info: &InputInfoOwned) -> String {
    let runs = info.sharing.as_ref().map_or_else(String::new, |sharing| {
        let rate = sharing.rate.get() as f64 / 1e6;
        format!(" {} runs the card at {rate} kHz.", sharing.engine.as_str())
    });
    format!(
        "Records beside other programs, which keep the card. The system may resample and change the samples, so they are not exact.{runs}"
    )
}

/// The button that asks the sound card `input` for its rates; nothing for one that told them, or whose recordings are
/// made at the system's.
pub(crate) fn ask_rates(ui: &mut Ui, input: Input<'_>) -> Option<Ask> {
    input.info.filter(|info| info.asks_rates && info.mode == InputMode::Exclusive)?;
    let button = ActionButton::new(ASK, ASK_TIP).disabled_because(input.off);
    ui.add(button).clicked().then(|| Ask::AskRates(input.source.source.clone()))
}
