//! The kinds of export and the formats that take each: what `session.exports.offers` lists for the track.

use crate::model::Loaded;
use egui::Ui;
use sw_api::sw_session_api::{ExportFormatOwned, ExportKind, ExportOfferOwned, ExportWhatOwned};
use ve_theme::Tip;
use ve_theme::props::Segmented;

/// Most formats shown side by side; more are a list that opens.
const SEGMENTS_MAX: usize = 6;
/// Why a kind without a single format is off.
const NO_FORMAT: &str = "This version of the app writes no format for it";

/// A format as the window lists it: what it is, and why it cannot be chosen.
pub(crate) type Listed<'f> = (&'f ExportFormatOwned, Option<&'f str>);

/// What a kind is called, and what a file of it holds.
const fn words(kind: Option<ExportKind>) -> (&'static str, &'static str) {
    match kind {
        Some(ExportKind::Spectrum) => ("Spectrum", "How much of each frequency there is, a row per frequency"),
        Some(ExportKind::Series) => ("Samples", "Every sample as it was recorded, a row or a frame per instant"),
        Some(ExportKind::Items) => ("Items", "The track's items, a row each, with a column per field"),
        Some(ExportKind::Frames) => ("Frames", "The frames of the bus as a log other CAN programs replay"),
        Some(ExportKind::Levels) => ("Levels", "The pin's level over time, for a waveform viewer"),
        Some(ExportKind::Unknown(_)) | None => ("Unknown", "A newer app knows this kind"),
    }
}

/// The offers of `kind`.
fn of(offers: &[ExportOfferOwned], kind: Option<ExportKind>) -> impl Iterator<Item = &ExportOfferOwned> {
    offers.iter().filter(move |offer| Some(offer.kind) == kind)
}

/// Why nothing of `kind` can be exported; `None` once one format takes it.
pub(crate) fn off(offers: &[ExportOfferOwned], kind: Option<ExportKind>) -> Option<String> {
    let mut why = None;
    for offer in of(offers, kind) {
        let off = offer.off.as_ref()?;
        why.get_or_insert_with(|| off.as_str().to_owned());
    }
    Some(why.unwrap_or_else(|| NO_FORMAT.to_owned()))
}

/// Why the format `id` does not take `kind`; `None`: it does.
pub(crate) fn format_off(offers: &[ExportOfferOwned], kind: Option<ExportKind>, id: &str) -> Option<String> {
    match of(offers, kind).find(|offer| offer.format.as_str() == id) {
        Some(offer) => offer.off.as_ref().map(|why| why.as_str().to_owned()),
        None => Some(NO_FORMAT.to_owned()),
    }
}

/// The format to choose for `kind`: the one `chosen` where it takes it, else the first that does, else the first
/// listed.
pub(crate) fn fitting(offers: &[ExportOfferOwned], kind: Option<ExportKind>, chosen: &str) -> String {
    let can = |offer: &&ExportOfferOwned| offer.off.is_none();
    let found = of(offers, kind)
        .filter(can)
        .find(|offer| offer.format.as_str() == chosen)
        .or_else(|| of(offers, kind).find(can))
        .or_else(|| of(offers, kind).next());
    found.map(|offer| offer.format.as_str().to_owned()).unwrap_or_default()
}

/// The formats that go with `kind`, in their order.
pub(crate) fn formats(loaded: &Loaded, kind: Option<ExportKind>) -> Vec<Listed<'_>> {
    let mut listed = Vec::new();
    for offer in of(&loaded.offers, kind) {
        let known = loaded.formats.iter().find(|known| known.id.as_str() == offer.format.as_str());
        listed.extend(known.map(|format| (format, offer.off.as_ref().map(|why| why.as_str()))));
    }
    listed
}

/// The kinds of `whats` side by side, `picked` the place of the one chosen; one without a format says why.
pub(crate) fn kind_ui(ui: &mut Ui, (whats, offers): (&[ExportWhatOwned], &[ExportOfferOwned]), picked: &mut usize) {
    let choice = Segmented::new(picked).id_salt("sw_export_ui.kind");
    let choice = whats.iter().enumerate().fold(choice, |choice, (at, what)| {
        let (label, about) = words(what.kind());
        choice.item_if(at, label, about, off(offers, what.kind()))
    });
    choice.show(ui);
}

/// The `formats`, `picked` the id of the one chosen: side by side, or a list once they are many.
pub(crate) fn format_ui(ui: &mut Ui, formats: &[Listed<'_>], picked: &mut String) {
    if formats.len() <= SEGMENTS_MAX {
        let choice = Segmented::new(picked).id_salt("sw_export_ui.format");
        let choice = formats.iter().fold(choice, |choice, (format, off)| {
            let id = format.id.as_str().to_owned();
            choice.item_if(id, format.says_label.as_str(), format.says_about.as_str(), off.map(str::to_owned))
        });
        choice.show(ui);
        return;
    }
    let chosen = formats.iter().find(|(format, _)| format.id.as_str() == picked);
    egui::ComboBox::from_id_salt("sw_export_ui.format")
        .selected_text(chosen.map_or("", |(format, _)| format.says_label.as_str()).to_owned())
        .show_ui(ui, |ui| {
            for (format, off) in formats {
                let is_it = format.id.as_str() == picked;
                let option = ui.add_enabled(off.is_none(), egui::Button::selectable(is_it, format.says_label.as_str()));
                if option.clicked() {
                    format.id.as_str().clone_into(picked);
                }
                Tip::new(format.says_label.as_str()).text(format.says_about.as_str()).off_because(*off).show(option);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;

    fn offer(kind: ExportKind, format: &str, off: Option<&str>) -> ExportOfferOwned {
        ExportOfferOwned {
            kind,
            format: MaxLen::new(format.to_owned()).expect("a short id"),
            off: off.map(|why| MaxLen::new(why.to_owned()).expect("a short reason")),
        }
    }

    #[test]
    fn a_kind_is_off_only_when_no_format_takes_it() {
        let offers = [
            offer(ExportKind::Series, "csv", None),
            offer(ExportKind::Series, "wav", Some("Too fast")),
            offer(ExportKind::Items, "csv", Some("No items")),
        ];
        assert_eq!(off(&offers, Some(ExportKind::Series)), None);
        assert_eq!(off(&offers, Some(ExportKind::Items)).as_deref(), Some("No items"));
        assert_eq!(off(&offers, Some(ExportKind::Frames)).as_deref(), Some(NO_FORMAT));
    }

    #[test]
    fn the_last_format_stays_chosen_where_it_takes_the_kind() {
        let offers = [
            offer(ExportKind::Series, "csv", None),
            offer(ExportKind::Series, "npy", None),
            offer(ExportKind::Series, "wav", Some("Too fast")),
            offer(ExportKind::Levels, "vcd", Some("No pin")),
        ];
        assert_eq!(fitting(&offers, Some(ExportKind::Series), "npy"), "npy");
        assert_eq!(fitting(&offers, Some(ExportKind::Series), "wav"), "csv", "one that cannot is not chosen");
        assert_eq!(fitting(&offers, Some(ExportKind::Levels), "npy"), "vcd", "its reason is shown");
        assert_eq!(fitting(&offers, Some(ExportKind::Frames), "npy"), "");
    }
}
