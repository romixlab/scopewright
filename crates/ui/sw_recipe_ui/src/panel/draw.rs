//! How the panel of a recipe is drawn.

use super::{RecipePanel, Told};
use crate::read::Lies;
use crate::step::{self, At, Did, Shared};
use crate::target::TargetWords;
use egui::{ScrollArea, TextEdit, Ui};
use sw_api::sw_items::recipe::{RECIPE_NOTE_MAX, RecipeStepOwned};
use ve_theme::icons::ph;
use ve_theme::props::{hint, notice};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// The row of the result's name.
pub(super) const RESULT: TargetWords = TargetWords {
    label: "Result as",
    help: "The name of the table that a run makes. A / makes a folder: fits/sample 1",
    replace: "Replace the table there",
};
/// The row of the recipe's name.
pub(super) const RECIPE: TargetWords = TargetWords {
    label: "Recipe as",
    help: "The name of the recipe in the project, to run it on other tables. A / makes a folder: recipes/fit",
    replace: "Replace the recipe there",
};

impl RecipePanel {
    /// A frame of the panel in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        if let Some(why) = &self.failed {
            notice(ui, Tone::Crit, sw_panels::shown(why));
        }
        if self.lies.is_none() {
            if self.failed.is_none() {
                hint(ui, "Opening…");
            }
            return;
        }
        if self.series.is_some() {
            self.lies_ui(ui);
        }
        let modules = self.in_use.as_ref().map_or(&[][..], |(_, modules)| modules);
        if let Some(series) = &mut self.series {
            series.ui(ui, modules);
            return;
        }
        ScrollArea::vertical().id_salt("recipe").auto_shrink([false; 2]).show(ui, |ui| {
            self.lies_ui(ui);
            self.newer_ui(ui);
            self.note_ui(ui);
            self.steps_ui(ui);
            self.add_ui(ui);
            ui.separator();
            self.run_ui(ui);
            self.save_ui(ui);
            self.told_ui(ui);
        });
    }

    /// What lies at the path, and whether it is stale.
    fn lies_ui(&self, ui: &mut Ui) {
        match &self.lies {
            Some(Lies::Nothing) => drop(notice(ui, Tone::Warn, "Nothing lies at this path any more. Keep the recipe to have it again.")),
            Some(Lies::Table) => drop(hint(ui, "A new recipe on this table: add steps, try them, and keep the result or the recipe.")),
            Some(Lies::Result(_, made)) => {
                let from = made.recipe.as_ref().map(|path| format!(" of the recipe {}", sw_panels::shown(&path.0)));
                ui.label(format!("This table was made by these steps{}.", from.unwrap_or_default()));
                let reads: Vec<String> = made.reads.iter().map(|read| sw_panels::shown(&read.path.0)).collect();
                if !reads.is_empty() {
                    ui.muted_label(format!("It read {}.", reads.join(", ")));
                }
                if let Some(stale) = &made.stale {
                    notice(ui, Tone::Warn, format!("The table stays as it is: {}.", sw_panels::shown(stale)));
                }
            }
            Some(Lies::Recipe(_)) | None => {}
        }
    }

    /// That the draft is not what lies there, and the way back.
    fn newer_ui(&mut self, ui: &mut Ui) {
        if !self.is_changed && !self.is_newer {
            return;
        }
        if self.is_newer {
            notice(
                ui,
                Tone::Warn,
                "Another recipe lies here now than the one you change. Yours is kept until you leave it.",
            );
        }
        let back = ActionButton::new("Leave my changes", "Takes the steps that lie here, in the place of what was changed since.");
        if ui.add(back).clicked() {
            self.read_again();
        }
    }

    fn note_ui(&mut self, ui: &mut Ui) {
        let label = ui.label("What it is for");
        let edit = TextEdit::multiline(&mut self.draft.note)
            .id_salt("recipe-note")
            .desired_rows(1)
            .char_limit(RECIPE_NOTE_MAX)
            .desired_width(f32::INFINITY);
        let field = ui.add(edit).labelled_by(label.id);
        let is_changed = field.changed();
        Tip::new("What it is for").text("A note kept with the recipe.").show(field);
        if is_changed {
            // no step finds anything else for another note
            self.is_changed = true;
        }
    }

    /// The steps in their order, each to drag.
    fn steps_ui(&mut self, ui: &mut Ui) {
        if self.is_found_old {
            ui.muted_label("What the steps found is from before the last change. Try them again.");
        }
        let before = self.before_opened();
        let (panel, steps) = (ui.scope_id().with("recipe-steps"), self.draft.steps.len());
        let modules = self.in_use.as_ref().map_or(&[][..], |(_, modules)| modules);
        let mut did = None;
        for (at, step) in self.draft.steps.iter_mut().enumerate() {
            let fault = match &self.told {
                Some(Told::Refused(Some(key), why)) if *key == step.key => Some(why.as_str()),
                _ => None,
            };
            let is_last = at + 1 >= steps;
            let on = self.tables.chosen.as_ref();
            let of = At { panel, at, is_last, modules, fault, on, before: &before };
            let mut shared = Shared { tables: &mut self.tables.list, drawn: &mut *self.drawn };
            let done = ui.push_id(("recipe-step", step.key), |ui| step::ui(ui, step, &of, &mut shared)).inner;
            did = did.or(done);
        }
        match did {
            Some(Did::PutBefore { key, to }) if self.draft.put_before(key, to) => self.changed(),
            Some(Did::Remove(at)) => {
                self.draft.steps.remove(at);
                self.changed();
            }
            Some(Did::Changed) => self.changed(),
            Some(Did::PutBefore { .. }) | None => {}
        }
    }

    /// The steps before the one whose plot is open, for that one. A plot whose step is gone closes.
    fn before_opened(&mut self) -> Vec<RecipeStepOwned> {
        let Some(key) = self.drawn.opened() else {
            return Vec::new();
        };
        let Some(at) = self.draft.steps.iter().position(|step| step.key == key) else {
            self.drawn.close();
            return Vec::new();
        };
        self.draft.steps.iter().take(at).map(|step| step.kept.clone()).collect()
    }

    /// The menu that adds a step.
    fn add_ui(&mut self, ui: &mut Ui) {
        let off = self.draft.is_full();
        let mut chosen = None;
        let menu = ui.add_enabled_ui(off.is_none(), |ui| {
            ui.menu_button(format!("{} Add a step {}", ph::PLUS, ph::CARET_DOWN), |ui| {
                chosen = crate::menu::steps_ui(ui, self.in_use());
                if chosen.is_some() {
                    ui.close();
                }
            })
            .response
        });
        Tip::new("Add a step")
            .text("Opens the steps of every module in use. The one chosen goes to the end.")
            .off_because(off)
            .show(menu.inner);
        if let Some(name) = chosen {
            self.add(&name);
        }
    }

    /// The table it runs on, the try and the run.
    fn run_ui(&mut self, ui: &mut Ui) {
        if self.tables.ui(ui) {
            self.name_result();
            self.outdated();
        }
        if self.draft.sends() {
            notice(
                ui,
                Tone::Warn,
                "A step that is on belongs to a program with the network: Try and Run give it columns of the table.",
            );
        }
        let off = self.off_to_run();
        ui.horizontal_wrapped(|ui| {
            let try_it = ActionButton::new("Try", "Runs the steps that are on and shows what each found. Nothing is kept.");
            if ui.add(try_it.disabled_because(off)).clicked() {
                self.try_it();
            }
            let run = ActionButton::new(
                "Run and keep",
                "Runs the steps that are on and keeps the result as a new table. One undo takes it out.",
            );
            if ui.add(run.disabled_because(off)).clicked() {
                self.run();
            }
            self.result.ui(ui, &RESULT);
        });
        ui.horizontal_wrapped(|ui| {
            let stop = ActionButton::new("Stop", "Ends the steps. Nothing of them is kept.");
            self.work.progress(ui, "Running", stop);
        });
    }

    fn save_ui(&mut self, ui: &mut Ui) {
        let off = self.off_to_save();
        ui.horizontal_wrapped(|ui| {
            let save = ActionButton::new("Keep the recipe", "Keeps the steps with their settings in the project, without a result.");
            if ui.add(save.disabled_because(off)).clicked() {
                self.save();
            }
            self.recipe.ui(ui, &RECIPE);
        });
    }

    /// What the last try, run or keeping came to; one at a step stands there too.
    fn told_ui(&self, ui: &mut Ui) {
        match &self.told {
            Some(Told::Tried(tables)) => {
                notice(ui, Tone::Good, "The steps ran. Nothing is kept.");
                tables.iter().for_each(|line| drop(ui.label(line)));
            }
            Some(Told::Kept(path)) => drop(notice(ui, Tone::Good, format!("The result is kept as {}.", sw_panels::shown(&path.0)))),
            Some(Told::Saved(path)) => drop(notice(ui, Tone::Good, format!("The recipe is kept as {}.", sw_panels::shown(&path.0)))),
            Some(Told::Refused(Some(_), _)) => drop(notice(ui, Tone::Crit, "A step ended the recipe. It says why, and nothing is kept.")),
            Some(Told::Refused(None, why)) => drop(notice(ui, Tone::Crit, format!("Nothing is kept: {}", sw_panels::shown(why)))),
            None => {}
        }
    }
}
