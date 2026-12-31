//! The fields under the channels: the rate, the depth, the samples before the trigger and the threshold, each with what is
//! wrong with it right under it.

use crate::draft::Draft;
use crate::lines;
use crate::refusal::{Field, Refusal};
use crate::words::{length_text, memory_text, rate_max, rate_text, rates, read_samples, read_threshold, threshold_text};
use egui::{Button, ComboBox, Id, Role, Ui, WidgetInfo};
use std::collections::BTreeMap;
use ve_theme::props::{PropertyRow, TextField};
use ve_theme::{Tip, Tokens, UiExt as _};
use ww_logic_analyzer::LaCapabilitiesOwned;
use ww_si::Count;
use ww_si::units::Sample;

/// The width of the list of rates and of a number.
const FIELD_WIDTH: f32 = 140.0;

/// What was typed into fields and cannot be read, by field.
#[derive(Debug, Default)]
pub(crate) struct Typed(BTreeMap<Field, String>);

impl Typed {
    /// The first of them.
    pub(crate) fn refusal(&self) -> Option<Refusal> {
        self.0.iter().next().map(|(field, why)| Refusal::new(*field, why.as_str()))
    }
}

/// What the fields draw from and change.
pub(crate) struct Sheet<'a> {
    pub(crate) can: &'a LaCapabilitiesOwned,
    pub(crate) draft: &'a mut Draft,
    pub(crate) typed: &'a mut Typed,
    /// Why the settings are not sent as they are.
    pub(crate) refusal: Option<&'a Refusal>,
    /// The panel, which its links on hover belong to.
    pub(crate) link: Id,
}

/// The key that ties what is wrong with a field to the control it turns off.
pub(crate) fn cause(link: Id, field: Field) -> (Id, Field) {
    (link, field)
}

/// What is wrong with `field`, under it.
pub(crate) fn note(ui: &mut Ui, sheet: &Sheet<'_>, field: Field) {
    let Some(refusal) = sheet.refusal.filter(|refusal| refusal.field == field) else {
        return;
    };
    let warn = Tokens::of_ui(ui).colors.warn;
    let shown = ui.colored_label(warn, refusal.why.as_str());
    let shown = Tip::new("Not sent").text("Nothing is asked of the analyzer until this is changed").show(shown);
    ve_basics::hover_link(ui, cause(sheet.link, field), &shown);
}

/// Draws the fields.
pub(crate) fn ui(ui: &mut Ui, sheet: &mut Sheet<'_>) {
    rate(ui, sheet);
    note(ui, sheet, Field::Rate);
    depth(ui, sheet);
    note(ui, sheet, Field::Depth);
    before(ui, sheet);
    note(ui, sheet, Field::Before);
    threshold(ui, sheet);
    note(ui, sheet, Field::Threshold);
}

fn rate(ui: &mut Ui, sheet: &mut Sheet<'_>) {
    const NAME: &str = "Sample rate";
    const ABOUT: &str = "The samples of each channel in a second. Fewer channels may allow a higher one. The device may set another \
                         rate near it, and the capture tells which.";
    let channels = sheet.draft.ticked().count();
    let max = rate_max(sheet.can, channels);
    let mut picked = None;
    PropertyRow::new("Rate").tooltip(ABOUT).inline().show(ui, |ui| {
        let now = sheet.draft.rate.map_or_else(|| "none".to_owned(), rate_text);
        let list = ComboBox::from_id_salt((sheet.link, "rate")).width(FIELD_WIDTH).selected_text(now);
        let shown = list.show_ui(ui, |ui| {
            for rate in rates(sheet.can) {
                let text = rate_text(rate);
                let off = (!max.is_some_and(|max| rate <= max)).then(|| too_fast(channels, max.map(rate_text)));
                let choice = ui.add_enabled(off.is_none(), Button::selectable(sheet.draft.rate == Some(rate), text.as_str()));
                if choice.clicked() {
                    picked = Some(rate);
                }
                Tip::new(text).text("Samples of each channel in a second").off_because(off).show(choice);
            }
        });
        let shown = shown.response;
        shown.widget_info(|| WidgetInfo::labeled(Role::ComboBox, shown.enabled(), NAME));
        Tip::new(NAME).text(ABOUT).show(shown);
    });
    if picked.is_some() {
        sheet.draft.rate = picked;
    }
}

/// Why a rate cannot be chosen for `channels` channels, whose highest is `max`.
fn too_fast(channels: usize, max: Option<String>) -> String {
    match max {
        Some(max) => format!("{channels} channels sample at up to {max}: untick some for a higher rate"),
        None => format!("The analyzer does not sample {channels} channels at once: untick some"),
    }
}

fn depth(ui: &mut Ui, sheet: &mut Sheet<'_>) {
    let about = format!(
        "The samples of each channel. The analyzer keeps a capture in {} of memory. Thousands and millions can be typed as 64k and 2M.",
        memory_text(sheet.can.memory)
    );
    let number = Number {
        field: Field::Depth,
        row: "Depth",
        name: "Samples",
        about: &about,
        hint: "10000",
        off: None,
    };
    let now = sheet.draft.samples;
    if let Some(samples) = samples(ui, sheet, &number, now) {
        sheet.draft.samples = samples;
    }
}

fn before(ui: &mut Ui, sheet: &mut Sheet<'_>) {
    let number = Number {
        field: Field::Before,
        row: "Before",
        name: "Samples before the trigger",
        about: "How many of the samples are from before the trigger, to see what led to it",
        hint: "0",
        off: lines::no_trigger(sheet.draft),
    };
    let now = sheet.draft.before;
    if let Some(before) = samples(ui, sheet, &number, now) {
        sheet.draft.before = before;
    }
}

fn threshold(ui: &mut Ui, sheet: &mut Sheet<'_>) {
    let has_one = |number: u8| sheet.can.channels.get(usize::from(number)).is_some_and(|info| info.threshold.is_some());
    let can_be_set = sheet.draft.ticked().any(|line| has_one(line.channel.get()));
    // one kept from another analyzer can still be cleared
    let is_off = !can_be_set && sheet.draft.threshold.is_none();
    let number = Number {
        field: Field::Threshold,
        row: "Threshold",
        name: "Input threshold",
        about: "The voltage from which an input is high. Empty leaves it as the device has it.",
        hint: "as it is",
        off: is_off.then_some("No ticked channel has a threshold that can be set"),
    };
    let now = sheet.draft.threshold.map(threshold_text).unwrap_or_default();
    PropertyRow::new(number.row).tooltip(number.about).inline().show(ui, |ui| {
        if let Some(threshold) = number.show(ui, sheet, &now, read_threshold) {
            sheet.draft.threshold = threshold;
        }
    });
}

/// A number of samples and how long they last; the new one once it was typed.
fn samples(ui: &mut Ui, sheet: &mut Sheet<'_>, number: &Number<'_>, now: Count<Sample, u32>) -> Option<Count<Sample, u32>> {
    let row = PropertyRow::new(number.row).tooltip(number.about).inline();
    let shown = row.show(ui, |ui| {
        ui.horizontal(|ui| {
            let typed = number.show(ui, sheet, &now.get().to_string(), read_samples);
            if let Some(length) = sheet.draft.rate.and_then(|rate| length_text(now, rate)) {
                let shown = ui.muted_label(length);
                Tip::new("Length").text("How long these samples last at the chosen rate").show(shown);
            }
            typed
        })
        .inner
    });
    shown.inner
}

/// A field a number is typed into.
struct Number<'a> {
    field: Field,
    /// The name of its row.
    row: &'a str,
    /// Its own name, for a screen reader and a test.
    name: &'a str,
    about: &'a str,
    /// What it says while empty.
    hint: &'a str,
    /// Why it cannot be used.
    off: Option<&'static str>,
}

impl Number<'_> {
    /// Draws the field with `now` in it. Gives what `read` made of a text once it was typed; a text it refuses stays in the
    /// field, and why is kept in the sheet.
    fn show<T>(&self, ui: &mut Ui, sheet: &mut Sheet<'_>, now: &str, read: impl FnOnce(&str) -> Result<T, String>) -> Option<T> {
        let field = TextField::new(now)
            .label(self.name)
            .hint(self.hint)
            .tooltip(self.about)
            .width(FIELD_WIDTH)
            .id_salt((sheet.link, self.field))
            .trim()
            .disabled_because(self.off);
        let shown = field.show(ui);
        // a field turned off drops its text, and one that is typed into is read once it is left
        if self.off.is_some() || shown.taken_back || shown.response.changed() {
            sheet.typed.0.remove(&self.field);
        }
        let read = read(shown.committed.as_deref()?);
        match read {
            Ok(value) => {
                sheet.typed.0.remove(&self.field);
                Some(value)
            }
            Err(why) => {
                shown.refuse(ui.ctx());
                sheet.typed.0.insert(self.field, why);
                None
            }
        }
    }
}
