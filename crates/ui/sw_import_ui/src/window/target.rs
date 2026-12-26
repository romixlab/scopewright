//! What the entry is called, what holds for the whole of it, and its note.

use super::controls::Field;
use egui::{TextEdit, Ui};
use sw_api_types::{DATA_PATH_MAX, DataPathOwned, DataRoot};
use sw_data::names::check;
use sw_data_api::{CONDITIONS_MAX, ConditionOwned, ConditionSaysOwned, DATA_NAME_MAX, NOTE_MAX, UNIT_MAX};
use ve_theme::props::{PropertyRow, hint, notice};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// Widths of fields, in points.
const PATH_WIDTH: f32 = 420.0;
const NAME_WIDTH: f32 = 180.0;
const VALUE_WIDTH: f32 = 180.0;
const UNIT_WIDTH: f32 = 70.0;
/// Lines the note shows before it scrolls.
const NOTE_LINES: usize = 2;

/// A condition as it is typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Typed {
    name: String,
    value: String,
    unit: String,
}

impl Typed {
    /// Its value where it is a number. `0012` is the name of a board, not 12.
    fn number(&self) -> Option<f64> {
        let text = self.value.trim();
        let digits = text.trim_start_matches(['+', '-']);
        let is_name = digits.strip_prefix('0').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
        text.parse::<f64>().ok().filter(|number| number.is_finite() && !is_name)
    }

    fn says(&self) -> Result<ConditionSaysOwned, String> {
        let name = sw_panels::shown_name(&self.name);
        let long = |error: &dyn std::fmt::Display| format!("The condition \"{name}\" is too long: {error}");
        if let Some(value) = self.number() {
            let unit = MaxLen::new(self.unit.trim().to_owned()).map_err(|error| long(&error))?;
            return Ok(ConditionSaysOwned::Number { value, unit });
        }
        if self.value.trim().is_empty() {
            return Err(format!("The condition \"{name}\" has no value"));
        }
        if !self.unit.trim().is_empty() {
            return Err(format!("The condition \"{name}\" has a unit, but its value is no number"));
        }
        MaxLen::new(self.value.trim().to_owned())
            .map(ConditionSaysOwned::Text)
            .map_err(|error| long(&error))
    }
}

/// Where it goes and what is said of it.
pub(super) struct Target {
    /// Its path under `data/`, as a table.
    table: String,
    /// Its path under `files/`, as a file.
    file: String,
    /// Why the name it came with is not offered.
    name_refused: Option<String>,
    conditions: Vec<Typed>,
    note: String,
    is_replacing: bool,
    is_changed: bool,
}

impl Target {
    /// The names offered for something called `name`: a table without the ending, a file with it.
    pub fn new(name: &str) -> Self {
        let offered = |name: &str| check(name).map(|name| name.as_str().to_owned());
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| if stem.is_empty() { name } else { stem });
        let file = offered(name);
        let name_refused = match &file {
            Err(why) if !name.is_empty() => Some(format!("Its own name can't be used: {why}.")),
            _ => None,
        };
        Self {
            // a name that is refused whole is not offered in part
            table: if file.is_ok() {
                offered(stem).unwrap_or_default()
            } else {
                String::new()
            },
            file: file.unwrap_or_default(),
            name_refused,
            conditions: Vec::new(),
            note: String::new(),
            is_replacing: false,
            is_changed: false,
        }
    }

    /// The name offered for a table; empty where the name it came with is refused.
    pub const fn table_name(&self) -> &String {
        &self.table
    }

    pub const fn is_changed(&self) -> bool {
        self.is_changed
    }

    pub const fn is_replacing(&self) -> bool {
        self.is_replacing
    }

    /// How many conditions the person added, also those not typed to the end.
    pub fn condition_count(&self) -> Count<Item, u64> {
        Count::new(u64::try_from(self.conditions.len()).unwrap_or(u64::MAX))
    }

    const fn typed(&self, root: DataRoot) -> &String {
        match root {
            DataRoot::Files => &self.file,
            DataRoot::Data | DataRoot::Scripts | DataRoot::Settings => &self.table,
        }
    }

    /// Its path under `root`; the error is a sentence without its full stop.
    pub fn path(&self, root: DataRoot) -> Result<DataPathOwned, String> {
        path_of(root, self.typed(root))
    }

    /// What holds for the whole table; the error is a sentence without its full stop.
    pub fn conditions(&self) -> Result<MaxLen<Vec<ConditionOwned>, CONDITIONS_MAX>, String> {
        let mut conditions: Vec<ConditionOwned> = Vec::with_capacity(self.conditions.len());
        for (at, typed) in self.conditions.iter().enumerate() {
            let name = typed.name.trim();
            if name.is_empty() {
                return Err(format!("Condition {} has no name", at.saturating_add(1)));
            }
            if conditions.iter().any(|other| other.name.as_str() == name) {
                return Err(format!("Two conditions are named \"{}\"", sw_panels::shown_name(name)));
            }
            let name = MaxLen::new(name.to_owned()).map_err(|why| format!("The name of a condition is too long: {why}"))?;
            conditions.push(ConditionOwned { name, says: typed.says()? });
        }
        MaxLen::new(conditions).map_err(|why| format!("A table has at most {CONDITIONS_MAX} conditions: {why}"))
    }

    /// Its note under `root`, none for a file; the error is a sentence without its full stop.
    pub fn note(&self, root: DataRoot) -> Result<MaxLen<String, NOTE_MAX>, String> {
        if root == DataRoot::Files {
            return Ok(MaxLen::default());
        }
        MaxLen::new(self.note.clone()).map_err(|why| format!("The note has more than {NOTE_MAX} bytes: {why}"))
    }

    /// What keeps it from being taken in under `root`.
    pub fn problem(&self, root: DataRoot) -> Option<String> {
        let conditions = || if root == DataRoot::Data { self.conditions().err() } else { None };
        self.path(root).err().or_else(conditions).or_else(|| self.note(root).err())
    }

    /// Draws the field of its name.
    pub fn name_ui(&mut self, ui: &mut Ui, root: DataRoot) {
        let about = "Its name in the project. A / makes a folder: sweeps/efficiency";
        PropertyRow::new("Name").tooltip(about).show(ui, |ui| {
            ui.horizontal(|ui| {
                let prefix = ui.muted_label(root.prefix());
                Tip::new(root.prefix()).text("Tables lie under data/, files under files/").show(prefix);
                let field = Field {
                    id: ("sw_import_ui.path", 0),
                    label: "Name in the project".to_owned(),
                    hint: "efficiency",
                    about,
                    width: PATH_WIDTH,
                    bytes_max: DATA_PATH_MAX,
                    off: None,
                };
                if let Some(typed) = field.show(ui, self.typed(root)) {
                    self.rename(root, typed);
                }
                self.replace_ui(ui);
            });
        });
        if let Err(why) = self.path(root) {
            let own = self.name_refused.as_deref().filter(|_| self.typed(root).is_empty());
            let own = own.map(|own| format!("{own} ")).unwrap_or_default();
            notice(ui, Tone::Warn, format!("{own}{why}."));
        }
    }

    /// Draws the choice to take the place of what has the name.
    pub fn replace_ui(&mut self, ui: &mut Ui) {
        let replace = ui.check(&mut self.is_replacing, "Replace");
        self.is_changed |= replace.changed();
        Tip::new("Replace")
            .text("Takes the place of what has this name. That stays as an older version. Off, a name in use is refused")
            .show(replace);
    }

    /// Takes a name typed; one typed for a table is offered for the file too, until that has its own, and the other way.
    fn rename(&mut self, root: DataRoot, typed: String) {
        self.is_changed = true;
        let (this, other) = match root {
            DataRoot::Files => (&mut self.file, &mut self.table),
            DataRoot::Data | DataRoot::Scripts | DataRoot::Settings => (&mut self.table, &mut self.file),
        };
        if other.is_empty() || other == this {
            other.clone_from(&typed);
        }
        *this = typed;
    }

    /// Draws the conditions of a table, and its note, which is off for a file.
    pub fn about_ui(&mut self, ui: &mut Ui, is_table: bool) {
        if is_table {
            self.conditions_ui(ui);
            ui.add_space(Tokens::of_ui(ui).space.s);
        }
        PropertyRow::new("Note").tooltip("What the next person should know. Empty for none").show(ui, |ui| {
            let note = TextEdit::multiline(&mut self.note)
                .id_salt("sw_import_ui.note")
                .hint_text("How it was measured")
                .char_limit(NOTE_MAX)
                .desired_rows(NOTE_LINES)
                .desired_width(f32::INFINITY);
            let note = ui.add_enabled(is_table, note);
            ui.ctx().accesskit_node_builder(note.id, |node| node.set_label("Note of the entry"));
            self.is_changed |= note.changed();
            if is_table {
                Tip::new("Note").text("Kept with the entry. Enter begins a new line").show(note);
            } else {
                note.on_disabled_hover_text("A file has no note in this version: a table has one");
            }
        });
        if let Err(why) = self.note(DataRoot::Data) {
            notice(ui, Tone::Warn, format!("{why}."));
        }
    }

    fn conditions_ui(&mut self, ui: &mut Ui) {
        let caption = hint(ui, "Conditions: what holds for the whole table, to compare it with others later");
        Tip::new("Conditions").text("Such as temperature = 85 °C or board = B3").show(caption);
        let mut removed = None;
        for (at, typed) in self.conditions.iter_mut().enumerate() {
            let (is_changed, is_removed) = ui.horizontal(|ui| condition(ui, (at, typed))).inner;
            self.is_changed |= is_changed;
            if is_removed {
                removed = Some(at);
            }
        }
        if let Some(at) = removed.filter(|at| *at < self.conditions.len()) {
            self.conditions.remove(at);
            self.is_changed = true;
        }
        let full = (self.conditions.len() >= CONDITIONS_MAX).then(|| format!("A table has at most {CONDITIONS_MAX} conditions"));
        let add = ActionButton::new("Add a condition", "A line for a name and its value").disabled_because(full);
        if ui.add(add).clicked() {
            self.conditions.push(Typed::default());
            self.is_changed = true;
        }
        if let Err(why) = self.conditions() {
            notice(ui, Tone::Warn, format!("{why}."));
        }
    }
}

/// The path under `root` of the name `typed`; the error is a sentence without its full stop.
pub(super) fn path_of(root: DataRoot, typed: &str) -> Result<DataPathOwned, String> {
    if typed.trim().is_empty() {
        return Err("It has no name yet. Type one".to_owned());
    }
    for part in typed.split('/') {
        check(part).map_err(|why| format!("\"{}\" can't be a part of its name: {why}", sw_panels::shown_name(part)))?;
    }
    let path = format!("{}{typed}", root.prefix());
    if DataRoot::split(&path).is_none() {
        return Err(format!("Its name is too long: with its folders it has at most {DATA_PATH_MAX} bytes"));
    }
    MaxLen::new(path).map(DataPathOwned).map_err(|why| format!("Its name is too long: {why}"))
}

/// One condition; answers whether it was changed and whether it goes.
fn condition(ui: &mut Ui, (at, typed): (usize, &mut Typed)) -> (bool, bool) {
    let place = at.saturating_add(1);
    let mut is_changed = false;
    let mut field = |ui: &mut Ui, field: Field<'_>, text: &mut String| {
        if let Some(typed) = field.show(ui, text) {
            *text = typed;
            is_changed = true;
        }
    };
    let name = Field {
        id: ("sw_import_ui.condition", at),
        label: format!("Name of condition {place}"),
        hint: "temperature",
        about: "What it is called. No two have the same name",
        width: NAME_WIDTH,
        bytes_max: DATA_NAME_MAX,
        off: None,
    };
    field(ui, name, &mut typed.name);
    ui.label("=");
    let value = Field {
        id: ("sw_import_ui.value", at),
        label: format!("Value of condition {place}"),
        hint: "85",
        about: "A number, with a point before the decimals, or a text",
        width: VALUE_WIDTH,
        bytes_max: DATA_NAME_MAX,
        off: None,
    };
    field(ui, value, &mut typed.value);
    let unit = Field {
        id: ("sw_import_ui.condition_unit", at),
        label: format!("Unit of condition {place}"),
        hint: "°C",
        about: "The symbol of its unit. Only a number has one",
        width: UNIT_WIDTH,
        bytes_max: UNIT_MAX,
        off: None,
    };
    field(ui, unit, &mut typed.unit);
    let (kind, about) = match (typed.value.trim().is_empty(), typed.number().is_some()) {
        (true, _) => ("no value", "Type a number or a text"),
        (false, true) => ("number", "Other tables are compared by its size"),
        (false, false) => ("text", "It is no number, or begins with a 0 as the name of a board may"),
    };
    Tip::new(kind).text(about).show(ui.muted_label(kind));
    let remove = ActionButton::new("Remove", format!("Takes condition {place} out of the list"));
    let remove = ui.add(remove);
    super::controls::name(&remove, egui::WidgetType::Button, &format!("Remove condition {place}"));
    (is_changed, remove.clicked())
}
