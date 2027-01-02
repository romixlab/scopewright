//! The dialog of a track's keep rule (REC-27): what always stays, what stays around, and the four settings of the rule.

use super::calls::Call;
use super::form::{AGE_FIRST, Around, BYTES_FIRST, Form, What, first, on_disk, room, what_counts};
use super::sign;
use egui::{Button, ComboBox, Context, DragValue, Id, RadioButton, Response, TextEdit, Ui};
use sw_api::sw_session_api::{
    KEEP_AROUND_MAX, KEEP_KIND_MAX, KEEP_MARGIN_MAX, KeepDisk, KeepFull, KeepHung, KeepRuleInfoOwned, KeepRuleOwned,
};
use sw_api_types::TrackId;
use sw_api_types::ww_si::units::Byte;
use sw_api_types::ww_si::{Count, Nanos};
use ve_theme::icons::ph;
use ve_theme::{Tip, Tone, UiExt as _};

/// The width of the dialog, in points.
const WIDTH: f32 = 460.0;
/// The bytes of a MiB.
const MIB: u64 = 1 << 20;
/// The ns of a second and of a millisecond.
const SECOND: f64 = 1e9;
const MILLI: f64 = 1e6;
/// The longest time and the largest size typed: a day, a TiB.
const TIME_MAX: Nanos<i64> = Nanos::new(86_400_000_000_000);
const MIB_MAX: u64 = 1 << 20;

/// What became of the dialog in a frame.
pub(super) enum Went {
    On,
    Closed,
    Asked(Call),
}

/// The dialog while it is open.
pub(super) struct Dialog {
    pub(super) track: TrackId,
    /// What the track is called.
    name: String,
    form: Form,
    /// The track has a rule, which can be taken off.
    has_rule: bool,
    /// The tracks that decoders made, each with its name.
    decoded: Vec<(TrackId, String)>,
    /// The decoders attached to the track, by name.
    readers: Vec<String>,
    /// The project lies in a file, which holds all that stays.
    lies_in_file: bool,
    /// Why the session refused the rule.
    refused: Option<String>,
}

impl Dialog {
    /// The dialog of the track `track` called `name`, which has `rule` now.
    pub(super) fn new((track, name): (TrackId, String), rule: Option<KeepRuleOwned>, decoded: Vec<(TrackId, String)>) -> Self {
        Self {
            track,
            name,
            has_rule: rule.is_some(),
            form: Form::of(&rule.unwrap_or_else(first)),
            decoded,
            readers: Vec::new(),
            lies_in_file: false,
            refused: None,
        }
    }

    /// Takes `readers` for the decoders attached to the track now, and whether the project `lies_in_file`.
    pub(super) fn read_by(&mut self, readers: Vec<String>, lies_in_file: bool) {
        self.readers = readers;
        self.lies_in_file = lies_in_file;
    }

    /// Says `why` the session did not take the rule.
    pub(super) fn refuse(&mut self, why: String) {
        self.refused = Some(why);
    }

    /// Draws it with how the rule stands, `info`; `is_busy` while the session answers.
    pub(super) fn show(&mut self, ctx: &Context, info: Option<&KeepRuleInfoOwned>, is_busy: bool) -> Went {
        let mut is_open = true;
        let title = format!("Keep rule of {}", self.name);
        let window = egui::Window::new(title).id(Id::unique("sw_timeline_ui.keep_rule")).open(&mut is_open);
        let window = window.collapsible(false).resizable(false).default_width(WIDTH);
        let went = window.show(ctx, |ui| {
            ui.set_width(WIDTH);
            self.contents(ui, info, is_busy)
        });
        match went.and_then(|shown| shown.inner) {
            _ if !is_open => Went::Closed,
            Some(went) => went,
            None => Went::On,
        }
    }

    fn contents(&mut self, ui: &mut Ui, info: Option<&KeepRuleInfoOwned>, is_busy: bool) -> Went {
        let about = "While this track records, its old data goes for good: no undo brings it back. What is recorded already stays, and so do tracks computed from it.";
        ve_theme::props::notice(ui, Tone::Warn, about);
        ui.separator();
        self.newest(ui);
        ui.separator();
        self.around(ui);
        ui.separator();
        self.settings(ui);
        if let Some(info) = info {
            ui.separator();
            ui.muted_label(sign::told(info).trim_end_matches("\nA click changes it."));
        }
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Crit, format!("The rule was not set: {why}"));
        }
        ui.separator();
        self.buttons(ui, is_busy)
    }

    /// What always stays.
    fn newest(&mut self, ui: &mut Ui) {
        ui.strong("The newest data always stays");
        let about = "The newest part of the track, this long, is never let go of. With a size too, the one reached first counts.";
        bound(ui, ("For a time", about), (&mut self.form.age, AGE_FIRST), |ui, age| {
            number(ui, ("Time that stays", about), |ui| seconds(ui, age))
        });
        let about = "The newest part of the track, this large, is never let go of. With a time too, the one reached first counts.";
        bound(ui, ("Up to a size", about), (&mut self.form.bytes, BYTES_FIRST), |ui, size| {
            number(ui, ("Size that stays", about), |ui| mebibytes(ui, size, 1))
        });
    }

    /// What else stays: a line for each kind of items.
    fn around(&mut self, ui: &mut Ui) {
        ui.strong("Older data stays around");
        let mut gone = None;
        for (at, around) in self.form.around.iter_mut().enumerate() {
            ui.push_id(("keep_rule.around", at), |ui| {
                if line(ui, around, &self.decoded) {
                    gone = Some(at);
                }
            });
        }
        if let Some(at) = gone {
            self.form.around.remove(at);
        }
        if self.form.around.is_empty() {
            ui.muted_label("Nothing: only the newest data stays.");
        }
        if let Some(about) = what_counts(&self.form, &self.readers) {
            ui.muted_label(about);
        }
        let is_full = self.form.around.len() >= KEEP_AROUND_MAX;
        let add = ui.add_enabled(!is_full, Button::new(format!("{} Add", ph::PLUS)));
        let tip = Tip::new("Add a kind of items").text("Another kind of items that the data stays around.");
        let full = is_full.then_some("A rule names at most 8 kinds of items. Remove one first.");
        if tip.off_because(full).show(add).clicked() {
            self.form.around.push(Around::first());
        }
    }

    /// The four settings.
    fn settings(&mut self, ui: &mut Ui) {
        let form = &mut self.form;
        ui.strong("When a decoder hangs");
        number(
            ui,
            (
                "Data that may wait for it",
                "Data older than the newest part waits here until every decoder has read it.",
            ),
            |ui| mebibytes(ui, &mut form.wait_max, 1),
        );
        let about = "The oldest data goes unread. Its hole on the lane and a notice say so, and the recording goes on.";
        choice(ui, &mut form.hung, KeepHung::DropAndTell, ("Drop unread data and tell me", about));
        let about = "Nothing goes unread, but all that would come after is not recorded.";
        choice(ui, &mut form.hung, KeepHung::StopRecording, ("Stop the recording", about));

        ui.strong("When the kept parts are full");
        number(
            ui,
            ("Data kept around items", "All that stays around items together takes at most this much."),
            |ui| mebibytes(ui, &mut form.kept_max, 0),
        );
        let about = "The first errors of a fault often say the most. Later ones are counted, and their data goes.";
        choice(ui, &mut form.full, KeepFull::KeepFirst, ("Keep the first", about));
        let about = "The oldest part kept goes to make room for a new one.";
        choice(ui, &mut form.full, KeepFull::KeepNewest, ("Keep the newest", about));

        ui.strong("What went");
        let check = ui.checkbox(&mut form.overview, "Keep a thin overview of it");
        Tip::new("Thin overview")
            .text("The lane still draws roughly what was there: how many items, or the lowest and the highest value. It is an overview and no data: nothing reads, decodes or exports it.")
            .show(check);

        self.disk(ui);
    }

    /// What of it the disk holds, and how much room that takes.
    fn disk(&mut self, ui: &mut Ui) {
        let form = &mut self.form;
        ui.strong("On the disk");
        let about = "The newest data stays in RAM and goes to the disk once the recording is saved or closed. Least work for the disk, but a crash loses the newest data.";
        choice(ui, &mut form.disk, KeepDisk::KeptWhileRecording, ("The kept parts, while recording to disk", about));
        let nothing = ui.add_enabled(!self.lies_in_file, RadioButton::new(form.disk == KeepDisk::Nothing, "Nothing"));
        let tip =
            Tip::new("Nothing").text("This track is never written by itself. Once the project lies in a file, all of the track stays.");
        let off = self.lies_in_file.then_some("The project lies in a file, where the kept parts are on the disk.");
        if tip.off_because(off).show(nothing).clicked() {
            form.disk = KeepDisk::Nothing;
        }
        let about =
            "In a project file the newest data goes to the disk at once too, and is deleted from there as it goes. A crash loses little.";
        choice(ui, &mut form.disk, KeepDisk::Everything, ("The newest data too", about));
        ui.muted_label(on_disk(form, self.lies_in_file));
        ui.muted_label(room(form));
    }

    fn buttons(&self, ui: &mut Ui, is_busy: bool) -> Went {
        let asked = self.form.asked();
        let mut went = Went::On;
        ui.horizontal(|ui| {
            let set = ui.add_enabled(asked.is_ok() && !is_busy, Button::new("Set the rule"));
            let busy = is_busy.then_some("The session is answering.");
            let off = asked.as_ref().err().map(String::as_str).or(busy);
            let tip = Tip::new("Set the rule").text("From now on old data of this track goes for good while it records.");
            if tip.off_because(off).show(set).clicked()
                && let Ok(rule) = asked
            {
                went = Went::Asked(Call::Set(self.track, rule));
            }
            let off = ui.add_enabled(self.has_rule && !is_busy, Button::new("Take the rule off"));
            let none = (!self.has_rule).then_some("The track has no rule.");
            let tip = Tip::new("Take the rule off").text("All that the track holds now and all that comes stays.");
            if tip.off_because(none.or(busy)).show(off).clicked() {
                went = Went::Asked(Call::Clear(self.track));
            }
            if Tip::new("Cancel").text("Closes this and changes nothing.").show(ui.button("Cancel")).clicked() {
                went = Went::Closed;
            }
        });
        went
    }
}

/// A line of what the track is kept around; whether it is to go.
fn line(ui: &mut Ui, around: &mut Around, decoded: &[(TrackId, String)]) -> bool {
    let is_gone = ui.horizontal_wrapped(|ui| {
        let what = ComboBox::from_id_salt("what").selected_text(around.what.name()).show_ui(ui, |ui| {
            for what in What::ALL {
                ui.selectable_value(&mut around.what, what, what.name());
            }
        });
        let about = "Errors: what a decoder attached to this track marks as one, such as a framing error. Warnings: what is not as asked, such as a command cancelled. A kind: items named alike on their card. Markers: those you set while it records.";
        Tip::new("What the data stays around").text(about).show(what.response);
        match around.what {
            What::Kind => {
                let field = TextEdit::singleline(&mut around.kind).hint_text("0x50").char_limit(KEEP_KIND_MAX).desired_width(90.0);
                let field = ui.add(field);
                field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Kind of the items"));
                Tip::new("Kind of the items").text("As a card of the lane names it, such as 0x50, or the name of its type, such as I2cCall.").show(field);
                on(ui, &mut around.on, decoded);
            }
            What::Errors | What::Warnings => on(ui, &mut around.on, decoded),
            What::Markers => {}
        }
        let remove = Tip::new("Remove").text("The data no longer stays around these.").show(ui.button(ph::X));
        remove.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Remove the kind of items"));
        remove.clicked()
    });
    ui.horizontal(|ui| {
        number(ui, ("Before", "How much of the track before such an item stays, an hour at most."), |ui| {
            millis(ui, &mut around.before)
        });
        let about = "How much of it after the item stays, an hour at most, and never less than the item is long.";
        number(ui, ("After", about), |ui| millis(ui, &mut around.after));
    });
    is_gone.inner
}

/// The choice of the track whose items count.
fn on(ui: &mut Ui, on: &mut Option<TrackId>, decoded: &[(TrackId, String)]) {
    const EVERY: &str = "of every decoder";
    let name = |track: TrackId| {
        decoded
            .iter()
            .find(|(of, _)| *of == track)
            .map_or("of a track that is gone", |(_, name)| name.as_str())
    };
    let shown = ComboBox::from_id_salt("on").selected_text(on.map_or(EVERY, name)).show_ui(ui, |ui| {
        ui.selectable_value(on, None, EVERY);
        for (track, name) in decoded {
            ui.selectable_value(on, Some(*track), name.as_str());
        }
    });
    Tip::new("Whose items")
        .text("The track of a decoder that reads this one, or all of them.")
        .show(shown.response);
}

/// A bound that a check turns on, `first` at first, with its number drawn by `field`.
fn bound<T: Copy>(ui: &mut Ui, (name, about): (&str, &str), (value, first): (&mut Option<T>, T), field: impl FnOnce(&mut Ui, &mut T)) {
    ui.horizontal(|ui| {
        let mut is_on = value.is_some();
        let check = Tip::new(name).text(about).show(ui.checkbox(&mut is_on, name));
        if check.changed() {
            *value = is_on.then_some(first);
        }
        if let Some(value) = value {
            field(ui, value);
        }
    });
}

/// A number with its name before it.
fn number(ui: &mut Ui, (name, about): (&str, &str), field: impl FnOnce(&mut Ui) -> Response) {
    ui.horizontal(|ui| {
        let label = ui.label(name);
        let field = field(ui).labelled_by(label.id);
        Tip::new(name).text(about).show(field);
    });
}

fn choice<T: PartialEq>(ui: &mut Ui, value: &mut T, this: T, (name, about): (&str, &str)) {
    let radio = ui.radio_value(value, this, name);
    Tip::new(name).text(about).show(radio);
}

fn seconds(ui: &mut Ui, time: &mut Nanos<i64>) -> Response {
    scaled(ui, time, (SECOND, 0.001, TIME_MAX), " s")
}

fn millis(ui: &mut Ui, time: &mut Nanos<i64>) -> Response {
    scaled(ui, time, (MILLI, 0.0, KEEP_MARGIN_MAX), " ms")
}

/// A field for `time` in units of `unit` ns, `least` of them at least and `most` at most; a time that nobody changes stays to the
/// nanosecond.
fn scaled(ui: &mut Ui, time: &mut Nanos<i64>, (unit, least, most): (f64, f64, Nanos<i64>), suffix: &str) -> Response {
    let mut shown = time.get() as f64 / unit;
    let field = ui.add(
        DragValue::new(&mut shown)
            .range(least..=most.get() as f64 / unit)
            .clamp_existing_to_range(false)
            .suffix(suffix),
    );
    if field.changed() {
        // at most a day, so it fits
        *time = Nanos::new((shown * unit).round() as i64);
    }
    field
}

/// A field for `size` in MiB, `least` at least; a size that nobody changes stays to the byte.
fn mebibytes(ui: &mut Ui, size: &mut Count<Byte, u64>, least: u64) -> Response {
    let mut shown = size.get() / MIB; // spirit-level: allow(C0036) a field takes a plain number
    let field = ui.add(DragValue::new(&mut shown).range(least..=MIB_MAX).clamp_existing_to_range(false).suffix(" MiB"));
    if field.changed() {
        *size = Count::new(shown * MIB);
    }
    field
}
