//! What a file says of a table: where it lies, and the recipe that made it, with its settings and what it found.

use crate::{OpenError, Origin, about};
use core::fmt::Write as _;
use eventfull_dataset::Columns;
use eventfull_export_host::Cell;
use eventfull_export_host::api::{FACTS_MAX, FactOwned, ScalarOwned};
use eventfull_export_module::text::Wording;
use eventfull_store::Store;
use sw_api_types::DataPathOwned;
use sw_items::recipe::{
    RecipeAboutOwned, RecipeBandOwned, RecipeInputOwned, RecipeLevel, RecipeLimitOwned, RecipeMarkOwned, RecipeMeasure, RecipeOwned,
    RecipeResultOwned, RecipeStepDoneOwned, RecipeTableOwned,
};
use ww_si::Bytes;

/// Most bytes of the texts of all facts: a recipe of many steps with long settings has more.
const TEXT_LEN_MAX: Bytes<usize> = Bytes::new(512 * 1024);
/// The facts that stand at the end of every list.
const LAST: usize = 2;

/// The facts of a table, as many as an export takes.
pub(super) struct Facts {
    list: Vec<FactOwned>,
    /// The bytes of their names and texts
    text_len: Bytes<usize>,
    left_out: u64,
}

impl Facts {
    /// Where the table at `path` is from.
    pub(super) fn begin(origin: &Origin, path: &DataPathOwned) -> Self {
        let mut facts = Self { list: Vec::new(), text_len: Bytes::new(0), left_out: 0 };
        facts.add(about::text("Project", &origin.project));
        facts.add(about::text("Table", &path.0));
        facts
    }

    /// Adds `fact` where there is room for it, else counts it.
    pub(super) fn add(&mut self, fact: FactOwned) {
        let text = match &fact.value {
            ScalarOwned::Text(text) => text.len(),
            _ => 0,
        };
        let text_len = Bytes::new(self.text_len.get().saturating_add(fact.name.len()).saturating_add(text));
        if self.list.len() + LAST < FACTS_MAX && text_len <= TEXT_LEN_MAX {
            self.text_len = text_len;
            self.list.push(fact);
        } else {
            self.left_out += 1;
        }
    }

    pub(super) fn add_all(&mut self, facts: impl IntoIterator<Item = FactOwned>) {
        facts.into_iter().for_each(|fact| self.add(fact));
    }

    /// The recipe that made the table at `path`, where one did, with what its steps found; `columns` are the table's.
    pub(super) fn add_recipe(&mut self, store: &Store, path: &DataPathOwned, columns: &Columns) -> Result<(), OpenError> {
        let Some(result) = sw_recipes::result(store, &path.0)? else {
            return Ok(());
        };
        self.add_how(store, path, &result);
        for done in result.done.iter() {
            self.add_found(done, &Units(columns));
        }
        Ok(())
    }

    /// The recipe, what it read, and its steps with their settings.
    pub(super) fn add_how(&mut self, store: &Store, path: &DataPathOwned, result: &RecipeResultOwned) {
        let at = result.at.as_ref().map_or("given with the call, kept at no path", |at| at.as_str());
        self.add(about::text("Recipe", at));
        if !result.recipe.note.is_empty() {
            self.add(about::text("Recipe note", &result.recipe.note));
        }
        self.add_all(sw_recipes::stale(store, &path.0).map(|why| about::text("Recipe stale", &why)));
        for read in result.reads.iter() {
            self.add(about::text("Read from", &format!("{}, {} rows", read.path.as_str(), read.rows.get())));
        }
        for done in result.done.iter() {
            self.add_step(done, &result.recipe);
        }
    }

    /// The step `done` of `recipe`: what it was, its settings and what it took.
    fn add_step(&mut self, done: &RecipeStepDoneOwned, recipe: &RecipeOwned) {
        let name = step_name(done);
        let step = recipe.steps.get(usize::from(done.step.get()));
        let id = step.map(|step| format!(", {}/{}", step.module.as_str(), step.step.as_str())).unwrap_or_default();
        self.add(about::text(&name, &format!("{}{id} {}", done.says_label.as_str(), done.says_version.as_str())));
        if !done.says_settings.is_empty() {
            self.add(about::text(&format!("{name} settings"), &done.says_settings));
        } else if let Some(step) = step.filter(|step| !step.settings.is_empty()) {
            self.add(about::text(&format!("{name} settings that were set"), &step.settings));
        }
        for input in step.into_iter().flat_map(|step| step.inputs.iter()) {
            self.add(about::text(&format!("{name} input {}", input.input.get() + 1), &input_text(input)));
        }
    }

    /// What the step `done` said and found.
    fn add_found(&mut self, done: &RecipeStepDoneOwned, units: &Units<'_>) {
        let name = step_name(done);
        for note in done.notes.iter() {
            let level = match note.level {
                RecipeLevel::Told => "note",
                RecipeLevel::Failed => "failure",
                RecipeLevel::Doubtful | RecipeLevel::Unknown(_) => "doubt",
            };
            let of = of(&note.about, done);
            self.add(about::text(&format!("{name} {level}{of}"), &note.says_text));
        }
        for figure in done.figures.iter() {
            let of = of(&figure.about, done);
            self.add(about::text(
                &format!("{name} {}{of}", figure.says_name.as_str()),
                &measured(figure.number, &figure.says_unit),
            ));
        }
        for (at, band) in done.bands.iter().enumerate() {
            self.add(about::text(&format!("{name} {}", band_name(band, at)), &band_text(band, units)));
        }
        for limit in done.limits.iter() {
            let of = of(&limit.about, done);
            self.add(about::text(&format!("{name} {}{of}", limit.says_name.as_str()), &limit_text(limit)));
        }
        for mark in done.marks.iter() {
            self.add(about::text(&format!("{name} mark {}", mark.says_name.as_str()), &mark_text(mark, units)));
        }
        if done.left_out.get() > 0 {
            self.add(about::fact(&format!("{name} findings not kept"), ScalarOwned::Int(done.left_out.get().into())));
        }
    }

    /// All of them, with how many had no room and the version of the app.
    pub(super) fn end(mut self, origin: &Origin) -> Vec<FactOwned> {
        if self.left_out > 0 {
            self.list.push(about::fact("Facts left out", ScalarOwned::Int(self.left_out.into())));
        }
        self.list.push(about::text("Scopewright", &origin.app));
        self.list
    }
}

/// What a step is called: its place among those of the recipe, from 1.
fn step_name(done: &RecipeStepDoneOwned) -> String {
    format!("Step {}", done.step.get() + 1)
}

/// The table that goes into a step, and its columns.
fn input_text(input: &RecipeInputOwned) -> String {
    let table = match &input.table {
        RecipeTableOwned::OnHand => "the table before",
        RecipeTableOwned::At(path) => path.as_str(),
        RecipeTableOwned::Unknown(_) => "a table of a kind this version does not know",
    };
    let columns: Vec<&str> = input.columns.iter().map(|column| column.name.as_str()).collect();
    if columns.is_empty() {
        table.to_owned()
    } else {
        format!("{table}: {}", columns.join(", "))
    }
}

/// What a number or a note is about, behind its name.
fn of(about: &RecipeAboutOwned, done: &RecipeStepDoneOwned) -> String {
    let name = subject(about, done);
    if name.is_empty() { name } else { format!(" of {name}") }
}

/// What a number or a note is about; empty for all of the result.
pub(super) fn subject(about: &RecipeAboutOwned, done: &RecipeStepDoneOwned) -> String {
    match about {
        RecipeAboutOwned::Column { says_name } => says_name.as_str().to_owned(),
        RecipeAboutOwned::Band(at) => {
            let at = usize::from(at.get());
            done.bands.get(at).map_or_else(|| format!("band {}", at + 1), |band| band_name(band, at))
        }
        RecipeAboutOwned::All | RecipeAboutOwned::Unknown(_) => String::new(),
    }
}

/// The name of `band`, the one at `at` of its step.
pub(super) fn band_name(band: &RecipeBandOwned, at: usize) -> String {
    match band.says_name.as_str() {
        "" => format!("band {}", at + 1),
        name => name.to_owned(),
    }
}

/// The units of the columns of the table made, which those of a band are.
pub(super) struct Units<'t>(pub(super) &'t Columns);

impl Units<'_> {
    /// That of the column `name`; `None` where the table made has no such column.
    pub(super) fn of(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|column| column.name == name).map(|column| column.unit.symbol())
    }

    /// That of the area of `band`, from those of its height and its width.
    pub(super) fn of_area(&self, band: &RecipeBandOwned) -> Option<String> {
        let (up, across) = (self.of(&band.says_of)?, self.of(&band.says_across)?);
        Some([up, across].into_iter().filter(|unit| !unit.is_empty()).collect::<Vec<_>>().join("·"))
    }
}

/// `number` in `unit`, with its standard error behind ±.
fn measured(number: RecipeMeasure, unit: &str) -> String {
    let text = |value: f64| Wording::of_export().text(Cell::F64(value)).unwrap_or_default();
    let mut all = text(number.value);
    if let Some(error) = number.error {
        write!(all, " ± {}", text(error)).expect("a String takes every write");
    }
    if !unit.is_empty() {
        write!(all, " {unit}").expect("a String takes every write");
    }
    all
}

fn band_text(band: &RecipeBandOwned, units: &Units<'_>) -> String {
    let across = units.of(&band.says_across).unwrap_or_default();
    format!(
        "at {}, width {}, height {}, area {}",
        measured(band.place, across),
        measured(band.width, across),
        measured(band.height, units.of(&band.says_of).unwrap_or_default()),
        measured(band.area, &units.of_area(band).unwrap_or_default())
    )
}

fn limit_text(limit: &RecipeLimitOwned) -> String {
    let most = measured(RecipeMeasure { value: limit.at_most, error: None }, &limit.says_unit);
    format!("at most {most} ({} %)", percent(limit))
}

/// The chance that `limit` holds.
pub(super) fn percent(limit: &RecipeLimitOwned) -> f64 {
    f64::from(limit.confidence.get()) / 10_000.0
}

fn mark_text(mark: &RecipeMarkOwned, units: &Units<'_>) -> String {
    let unit = units.of(&mark.says_across).unwrap_or_default();
    let at = |value| measured(RecipeMeasure { value, error: None }, unit);
    match mark.to {
        Some(to) => format!("{} to {}", at(mark.from), at(to)),
        None => format!("at {}", at(mark.from)),
    }
}
