//! The kinds of export and the formats that take each: what `session.exports.offers` lists for the track.

use crate::model::Loaded;
use egui::{Align, Layout, Ui};
use sw_api::sw_exports_api::{ExportFormatOwned, ExportKind, ExportOfferOwned};
use ve_theme::props::Segmented;

/// Most formats in one row; more take the next one.
const SEGMENTS_MAX: usize = 8;
/// What a window can export of a track, in the order it lists them.
const OF_TRACK: [Kind; 8] = [
    Kind::Picture,
    Kind::Film,
    Kind::Data(ExportKind::Series),
    Kind::Data(ExportKind::Items),
    Kind::Data(ExportKind::Frames),
    Kind::Data(ExportKind::Levels),
    Kind::Data(ExportKind::Spectrum),
    Kind::Data(ExportKind::Spectrogram),
];
/// What a window can export of a table of the project.
const OF_TABLE: [Kind; 4] = [
    Kind::Picture,
    Kind::Film,
    Kind::Data(ExportKind::Table),
    Kind::Data(ExportKind::Findings),
];
/// The kinds a source has its own data in, the one that says most of it first.
const OWN_KINDS: [ExportKind; 6] = [
    ExportKind::Table,
    ExportKind::Spectrogram,
    ExportKind::Series,
    ExportKind::Frames,
    ExportKind::Levels,
    ExportKind::Items,
];
/// What the app's own formats start with, before their names.
const BUILT_IN: &str = "tech.vhrd.scopewright/";
/// Why a kind without a single format is off.
const NO_FORMAT: &str = "This version of the app writes no format for it";

/// What is exported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The view itself.
    Picture,
    /// A film of the view, its playhead moving over the span.
    Film,
    /// Data of the track.
    Data(ExportKind),
}

/// The kind a track or a table is exported as at first: one of its own data, else its picture.
pub(crate) fn of_track(offers: &[ExportOfferOwned]) -> Kind {
    let can = |kind: &ExportKind| off(offers, Some(*kind)).is_none();
    OWN_KINDS.into_iter().find(can).map_or(Kind::Picture, Kind::Data)
}

/// The kind a source is exported as at first in the format `id`: one of its own data that the format takes, else any that it
/// takes, else one that it is listed for, which says why it is off.
pub(crate) fn of_format(offers: &[ExportOfferOwned], id: &str) -> Kind {
    let listed = || offers.iter().filter(|offer| offer.format.as_str() == id);
    let takes = |kind: &ExportKind| listed().any(|offer| offer.kind == *kind && offer.off.is_none());
    let any = || listed().find(|offer| offer.off.is_none()).or_else(|| listed().next()).map(|offer| offer.kind);
    OWN_KINDS.into_iter().find(takes).or_else(any).map_or_else(|| of_track(offers), Kind::Data)
}

/// The sort of track the last format is kept for, and the app's own format first offered for it. A sound is a sort of its
/// own among the samples.
pub(crate) const fn sort(kind: ExportKind, is_sound: bool) -> (&'static str, &'static str) {
    match kind {
        ExportKind::Series if is_sound => ("sound", "wav"),
        ExportKind::Series => ("samples", "csv"),
        ExportKind::Items => ("items", "csv"),
        ExportKind::Frames => ("frames", "candump"),
        ExportKind::Levels => ("levels", "vcd"),
        ExportKind::Spectrum => ("spectrum", "csv"),
        ExportKind::Spectrogram => ("spectrogram", "csv"),
        ExportKind::Table => ("table", "csv"),
        ExportKind::Findings => ("findings", "csv"),
        ExportKind::Unknown(_) => ("unknown", "csv"),
    }
}

/// The app's own format `name` as the commands call it.
pub(crate) fn built_in(name: &str) -> String {
    format!("{BUILT_IN}{name}")
}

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
        Some(ExportKind::Spectrogram) => ("Spectrogram", "How much of each frequency there is over time, as the lane was computed"),
        Some(ExportKind::Table) => ("Table", "Every row, with the units and the conditions, and the recipe where one made it"),
        Some(ExportKind::Findings) => ("Findings", "The bands, figures and limits the steps found, a row a number with its error"),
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

/// Whether the format `id` is listed for `kind`, also as one that is off.
pub(crate) fn is_listed(offers: &[ExportOfferOwned], kind: Option<ExportKind>, id: &str) -> bool {
    of(offers, kind).any(|offer| offer.format.as_str() == id)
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

/// The kinds of a source side by side, `picked` the one chosen; one that cannot be chosen says why: `off` knows. `is_table`:
/// the source is a table of the project.
pub(crate) fn kind_ui(ui: &mut Ui, is_table: bool, off: &dyn Fn(Kind) -> Option<String>, picked: &mut Kind) {
    let choice = Segmented::new(picked).id_salt("sw_export_ui.kind");
    let kinds: &[Kind] = if is_table { &OF_TABLE } else { &OF_TRACK };
    let choice = kinds.iter().fold(choice, |choice, &kind| {
        let (label, about) = match kind {
            Kind::Picture => ("Picture", "The view as an image, for a report or a bug"),
            Kind::Film => crate::film::WORDS,
            Kind::Data(kind) => words(Some(kind)),
        };
        choice.item_if(kind, label, about, off(kind))
    });
    choice.show(ui);
}

/// The `formats`, `picked` the id of the one chosen: side by side, in rows once they are many.
pub(crate) fn format_ui(ui: &mut Ui, formats: &[Listed<'_>], picked: &mut String) {
    ui.vertical(|ui| {
        for (row, formats) in formats.chunks(SEGMENTS_MAX).enumerate() {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| row_ui(ui, row, formats, picked));
        }
    });
}

/// Row `row` of the formats, none of them on where `picked` is in another.
fn row_ui(ui: &mut Ui, row: usize, formats: &[Listed<'_>], picked: &mut String) {
    let choice = Segmented::new(picked).id_salt(("sw_export_ui.format", row));
    let choice = formats.iter().fold(choice, |choice, (format, off)| {
        let id = format.id.as_str().to_owned();
        choice.item_if(id, format.says_label.as_str(), format.says_about.as_str(), off.map(str::to_owned))
    });
    choice.show(ui);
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
    fn a_track_starts_with_what_it_is() {
        let can = |kind| offer(kind, "csv", None);
        assert_eq!(
            of_track(&[can(ExportKind::Items), can(ExportKind::Frames)]),
            Kind::Data(ExportKind::Frames),
            "a bus"
        );
        assert_eq!(of_track(&[can(ExportKind::Items)]), Kind::Data(ExportKind::Items));
        assert_eq!(of_track(&[offer(ExportKind::Items, "csv", Some("None"))]), Kind::Picture, "nothing of it is data");
    }

    #[test]
    fn a_format_asked_for_starts_with_the_data_that_it_takes() {
        let offers = [
            offer(ExportKind::Items, "csv", None),
            offer(ExportKind::Items, "log", None),
            offer(ExportKind::Frames, "log", Some("No frames")),
            offer(ExportKind::Levels, "wave", Some("No pin")),
        ];
        assert_eq!(of_format(&offers, "log"), Kind::Data(ExportKind::Items));
        assert_eq!(of_format(&offers, "wave"), Kind::Data(ExportKind::Levels), "its reason is shown");
        assert_eq!(of_format(&offers, "gone"), of_track(&offers));
        assert!(is_listed(&offers, Some(ExportKind::Levels), "wave") && !is_listed(&offers, Some(ExportKind::Items), "wave"));
    }

    #[test]
    fn a_table_starts_with_its_rows_and_what_was_found_is_off_without_a_recipe() {
        let offers = [
            offer(ExportKind::Table, "csv", None),
            offer(ExportKind::Findings, "csv", Some("No recipe")),
        ];
        assert_eq!(of_track(&offers), Kind::Data(ExportKind::Table));
        assert_eq!(off(&offers, Some(ExportKind::Findings)).as_deref(), Some("No recipe"));
        assert_ne!(sort(ExportKind::Table, false).0, sort(ExportKind::Items, false).0, "the last format is its own");
    }

    #[test]
    fn a_sound_starts_as_a_sound_file_and_other_samples_as_a_table() {
        assert_eq!(sort(ExportKind::Series, true), ("sound", "wav"));
        assert_eq!(sort(ExportKind::Series, false), ("samples", "csv"));
        assert_ne!(sort(ExportKind::Items, true).0, sort(ExportKind::Series, true).0);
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
