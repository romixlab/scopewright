//! How a run on many tables is drawn.

use super::asked::Band;
use super::{Chosen, Series, Steps, Told, why_off};
use crate::list::listed;
use crate::target::TargetWords;
use egui::{Button, ScrollArea, TextEdit, Ui};
use sw_api::sw_api_types::{DATA_PATH_MAX, DataPathOwned, DataRoot};
use sw_api::sw_data_api::{RECIPE_BAND_NAME_MAX, RecipeSeriesKeptOwned, RecipeSeriesTableOwned, RecipeSeriesWentOwned};
use sw_modules::StepModule;
use ve_theme::icons::ph;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// The row of the summary's name.
pub(super) const SUMMARY: TargetWords = TargetWords {
    label: "Summary as",
    help: "The name of the table with a row for each table. A / makes a folder: series/summary",
    replace: "Replace what is there",
};
/// The width of the field of a number, in points.
const NUMBER_WIDTH: f32 = 90.0;
/// The width of the field of a name, in points.
const NAME_WIDTH: f32 = 160.0;
/// The width of the menu of recipes, in points.
const MENU_WIDTH: f32 = 280.0;
/// The most height that menu gives to the recipes, in points.
const MENU_HEIGHT: f32 = 320.0;
/// Most characters of a number typed.
const NUMBER_MAX: usize = 32;

/// A field labelled `label` over `text`, `width` wide and with at most `max` characters; `help` says what it is for.
fn field(ui: &mut Ui, (label, help): (&str, &str), text: &mut String, (width, max): (f32, usize)) {
    let named = ui.label(label);
    let edit = TextEdit::singleline(text).id_salt(("series", label)).char_limit(max).desired_width(width);
    let field = ui.add(edit).labelled_by(named.id);
    Tip::new(label).text(help).show(field);
}

impl Series {
    /// A frame in the room `ui` has, with the steps of `modules` in use; never waits.
    pub(crate) fn ui(&mut self, ui: &mut Ui, modules: &[StepModule]) {
        self.poll(ui.ctx(), modules);
        if let Some(why) = &self.failed {
            notice(ui, Tone::Crit, sw_panels::shown(why));
        }
        ScrollArea::vertical().id_salt("series").auto_shrink([false; 2]).show(ui, |ui| {
            self.tables_ui(ui);
            self.recipe_ui(ui);
            self.bands_ui(ui);
            self.names_ui(ui);
            ui.separator();
            self.run_ui(ui);
            self.told_ui(ui);
        });
    }

    /// The tables it runs on, each with the way to leave it out.
    fn tables_ui(&mut self, ui: &mut Ui) {
        ui.section_header(
            format!("Runs on {} tables", self.tables.len()),
            "The recipe runs on each of them by itself. The tables themselves never change",
        );
        if self.tables.is_empty() {
            ui.muted_label("None. Pick several tables on the Data page, then choose Run a recipe on each.");
        }
        let mut out = None;
        listed(ui, "tables", &self.tables, |ui, path| {
            ui.horizontal_wrapped(|ui| {
                let name = sw_panels::shown(&path.0);
                ui.label(name.as_str());
                let leave = ActionButton::icon(ph::X, format!("Leave {name} out"), "Takes it off this list. It stays in the project.");
                if ui.add(leave).clicked() {
                    out = Some(path.clone());
                }
            });
        });
        if let Some(out) = out {
            self.leave_out(&out);
        }
    }

    /// The recipe and its steps.
    fn recipe_ui(&mut self, ui: &mut Ui) {
        ui.section_header("The recipe", "The steps that run on each table, in their order");
        let now = match &self.chosen {
            Some(Chosen::Kept(path)) => sw_panels::shown(&path.0),
            Some(Chosen::Given(_)) => "the one this summary was made with".to_owned(),
            None => "choose one".to_owned(),
        };
        let mut chosen = None;
        let button = ui.menu_button(format!("Recipe: {now} {}", ph::CARET_DOWN), |ui| {
            chosen = self.recipes_ui(ui);
            if chosen.is_some() {
                ui.close();
            }
        });
        Tip::new("The recipe").text("Opens the recipes of the project.").show(button.response);
        if let Some(path) = chosen {
            self.choose(path);
        }
        if self.chosen.is_some() {
            self.steps_ui(ui);
        }
    }

    /// The recipes of the project; the one that was clicked.
    fn recipes_ui(&self, ui: &mut Ui) -> Option<DataPathOwned> {
        ui.set_min_width(MENU_WIDTH);
        if self.recipes.is_empty() {
            ui.muted_label("The project has no recipe yet. At a table choose Steps, then Several steps, and keep the recipe.");
        }
        let row = ui.spacing().interact_size.y;
        let mut chosen = None;
        ScrollArea::vertical().max_height(MENU_HEIGHT).show_rows(ui, row, self.recipes.len(), |ui, rows| {
            for path in self.recipes.get(rows).unwrap_or_default() {
                let title = sw_panels::shown(&path.0);
                let is_chosen = matches!(&self.chosen, Some(Chosen::Kept(now)) if now == path);
                let button = ui.add(Button::selectable(is_chosen, title.as_str()));
                if Tip::new(title).text("Runs this recipe on each table.").show(button).clicked() {
                    chosen = Some(path.clone());
                }
            }
        });
        if self.has_more {
            ui.muted_label("The project has more recipes than are listed here.");
        }
        chosen
    }

    /// The steps of the recipe chosen, each with why it cannot run.
    fn steps_ui(&self, ui: &mut Ui) {
        let draft = match &self.steps {
            Steps::Reading => {
                ui.muted_label("Reading its steps…");
                return;
            }
            Steps::Gone => {
                notice(ui, Tone::Warn, "No recipe lies there any more. Choose another.");
                return;
            }
            Steps::Are(draft) => draft,
        };
        for (at, step) in draft.steps.iter().enumerate() {
            let name = format!("{}. {}", at + 1, sw_panels::shown_name(&step.offered.label));
            if !step.kept.is_on {
                ui.muted_label(format!("{name}, off"));
                continue;
            }
            ui.label(name.as_str());
            if let Some(why) = why_off(step) {
                notice(ui, Tone::Warn, format!("{name} cannot run: {}.", sw_panels::shown(&why)));
            }
        }
        if draft.sends() {
            notice(
                ui,
                Tone::Warn,
                "A step that is on belongs to a program with the network: Run on each gives it columns of every table.",
            );
        }
    }

    /// The bands that the summary is to have.
    fn bands_ui(&mut self, ui: &mut Ui) {
        ui.section_header(
            "The bands of the summary",
            "How the same band is found in every table. A table that lacks one has an empty cell there",
        );
        if self.matching.bands.is_empty() {
            ui.muted_label("All that the steps find: those at the same place count as one band.");
        }
        let mut out = None;
        for (at, Band { name, place }) in self.matching.bands.iter_mut().enumerate() {
            let number = at + 1;
            ui.horizontal_wrapped(|ui| {
                let label = format!("Name of band {number}");
                let help = "What its columns are called: D gives D, height and D, area";
                field(ui, (label.as_str(), help), name, (NAME_WIDTH, RECIPE_BAND_NAME_MAX));
                let label = format!("Place of band {number}");
                field(
                    ui,
                    (label.as_str(), "Where it is, in the unit of the places in the tables"),
                    place,
                    (NUMBER_WIDTH, NUMBER_MAX),
                );
                let remove = ActionButton::icon(ph::TRASH, format!("Remove band {number}"), "Takes it off the bands asked for.");
                if ui.add(remove).clicked() {
                    out = Some(at);
                }
            });
        }
        if let Some(at) = out {
            self.matching.bands.remove(at);
        }
        let off = self.matching.is_full();
        let add = ActionButton::new("Ask for a band", "Adds a band by its name and place. The summary then has only those asked for.");
        if ui.add(add.disabled_because(off)).clicked() {
            self.matching.bands.push(Band::default());
        }
        ui.horizontal_wrapped(|ui| {
            let help = "How far a band may lie from its place, in the unit of the places. Empty: half the median width of the bands. \
                        The summary tells the one it used";
            field(ui, ("Tolerance", help), &mut self.matching.tolerance, (NUMBER_WIDTH, NUMBER_MAX));
            let help = "The place of the band by whose height and area those of the others are divided. Empty: no ratios";
            field(ui, ("Ratios to the band at", help), &mut self.matching.ratios_to, (NUMBER_WIDTH, NUMBER_MAX));
        });
    }

    /// Where the summary and the results go.
    fn names_ui(&mut self, ui: &mut Ui) {
        ui.section_header("What is kept", "The summary, and the result of each table where that is wanted");
        ui.horizontal_wrapped(|ui| self.summary.ui(ui, &SUMMARY));
        ui.horizontal_wrapped(|ui| {
            let each = ui.check(&mut self.is_keeping_each, "Keep the result of each table");
            Tip::new("Keep the result of each table")
                .text("On, each result is a table of its own, named after its table. Off, only the summary is kept.")
                .show(each);
            ui.add_enabled_ui(self.is_keeping_each, |ui| {
                let label = ui.label("in the folder");
                ui.muted_label(DataRoot::Data.prefix());
                let edit = TextEdit::singleline(&mut self.folder.name)
                    .id_salt("series-folder")
                    .char_limit(DATA_PATH_MAX)
                    .desired_width(NAME_WIDTH);
                let off = (!self.is_keeping_each).then_some("the results are not kept");
                let field = ui.add(edit).labelled_by(label.id);
                if field.changed() {
                    self.folder.typed();
                }
                Tip::new("The folder of the results")
                    .text("Each result lies there under the name of its table.")
                    .off_because(off)
                    .show(field);
            });
        });
    }

    /// The run, how far all of it is, and its stop.
    fn run_ui(&mut self, ui: &mut Ui) {
        let off = self.off_to_run();
        ui.horizontal_wrapped(|ui| {
            let run = ActionButton::new(
                "Run on each",
                "Runs the recipe on one table after the other and keeps the summary. A table that fails stops no other.",
            );
            if ui.add(run.disabled_because(off)).clicked() {
                self.run();
            }
            let stop = ActionButton::new("Stop", "Ends the run. The tables that are done are kept, and the summary has a row for each.");
            self.work.progress(ui, "Running on all tables", stop);
        });
    }

    /// What the last run came to.
    fn told_ui(&self, ui: &mut Ui) {
        match &self.told {
            Some(Told::Kept(kept)) => kept_ui(ui, kept),
            Some(Told::Refused(why)) => drop(notice(ui, Tone::Crit, format!("Nothing is kept: {}", sw_panels::shown(why)))),
            None => {}
        }
    }
}

/// The summary `kept` and what became of each table.
fn kept_ui(ui: &mut Ui, kept: &RecipeSeriesKeptOwned) {
    let (failed, left) = (kept.failed.get(), kept.not_reached.get());
    let tone = if failed + left > 0 { Tone::Warn } else { Tone::Good };
    let is = if kept.is_stopped { "It was stopped. The" } else { "The" };
    notice(ui, tone, format!("{is} summary is kept as {}.", sw_panels::shown(&kept.summary.0)));
    ui.label(format!("{} tables done, {failed} failed, {left} not reached.", kept.done.get()));
    listed(ui, "tables of the run", &kept.tables, |ui, table| {
        ui.label(line(table));
    });
    if kept.tables_left_out.get() > 0 {
        ui.muted_label(format!("{} tables are told of in the summary alone.", kept.tables_left_out.get()));
    }
}

/// What became of `table`, in a line.
fn line(table: &RecipeSeriesTableOwned) -> String {
    let name = sw_panels::shown(&table.table.0);
    match &table.went {
        RecipeSeriesWentOwned::Done { result, has_notes } => {
            let kept = result.as_ref().map(|path| format!(", kept as {}", sw_panels::shown(&path.0))).unwrap_or_default();
            let notes = if *has_notes { ". Its row has notes" } else { "" };
            format!("{name}: done{kept}{notes}")
        }
        RecipeSeriesWentOwned::Failed { says_why } => format!("{name}: failed. {}", sw_panels::shown(says_why)),
        RecipeSeriesWentOwned::NotReached => format!("{name}: not reached"),
        RecipeSeriesWentOwned::Unknown(_) => format!("{name}: this version does not know how it ended"),
    }
}
