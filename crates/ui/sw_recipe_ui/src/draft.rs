//! A recipe as a person changes it: its steps with their forms, in an order that a drag changes.

use crate::drawn::drawn_of;
use crate::menu::StepName;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_items::recipe::{
    RECIPE_INPUTS_MAX, RECIPE_STEPS_MAX, RecipeInputOwned, RecipeOwned, RecipeStepDoneOwned, RecipeStepOwned, RecipeTableOwned,
};
use sw_module_form::{Groups, ModuleForm};
use sw_modules::StepModule;
use sw_recipes::Lack;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// An input of a step.
pub(crate) struct Takes {
    pub(crate) label: String,
    /// The most tables it takes.
    tables_max: Count<Item, u16>,
}

/// What is known of the module of a step.
pub(crate) struct Offered {
    /// What the module calls the step, else its id.
    pub(crate) label: String,
    /// What the module says of the step.
    pub(crate) about: String,
    /// The module's name, else its id.
    pub(crate) module: String,
    pub(crate) is_program: bool,
    pub(crate) has_network: bool,
    /// Its version; empty where it is not in use.
    pub(crate) version: String,
    /// What goes into the step; empty where it is not in use.
    pub(crate) takes: Vec<Takes>,
}

/// A step of the recipe.
pub(crate) struct Step {
    /// Its number, the same wherever it is moved.
    pub(crate) key: u64,
    /// It as it is kept, its settings those of the form.
    pub(crate) kept: RecipeStepOwned,
    pub(crate) offered: Offered,
    /// Its settings; `None` where no module in use has it, which leaves them as they are.
    pub(crate) form: Option<ModuleForm>,
    /// Why its settings do not count.
    pub(crate) unset: Option<String>,
    /// What it found when it ran last.
    pub(crate) found: Option<Box<RecipeStepDoneOwned>>,
}

/// `table` for the input at `input`, with the columns that suit.
fn input_of(input: u16, table: RecipeTableOwned) -> RecipeInputOwned {
    RecipeInputOwned { input: Index::new(input), table, columns: MaxLen::default() }
}

/// What was set, as a recipe keeps it.
fn groups_of(settings: &str) -> Result<Groups, String> {
    if settings.trim().is_empty() {
        return Ok(Groups::new());
    }
    serde_json::from_str(settings).map_err(|error| format!("its settings do not read: {error}"))
}

impl Step {
    fn new(key: u64, kept: RecipeStepOwned, modules: &[StepModule]) -> Self {
        let mut step = Self {
            key,
            offered: Offered {
                label: kept.step.as_str().to_owned(),
                about: String::new(),
                module: kept.module.as_str().to_owned(),
                is_program: false,
                has_network: false,
                version: String::new(),
                takes: Vec::new(),
            },
            kept,
            form: None,
            unset: None,
            found: None,
        };
        step.look_up(modules);
        step
    }

    /// Takes what `modules` offer for it now.
    fn look_up(&mut self, modules: &[StepModule]) {
        let (id, at) = (self.kept.step.as_str().to_owned(), self.kept.module.as_str().to_owned());
        let name = StepName { module: at.clone(), step: id.clone() };
        let found = name.among(modules).and_then(|(module, at)| Some((module, module.offers.get(at)?)));
        let Some((module, info)) = found else {
            (self.form, self.unset) = (None, None);
            self.offered = Offered {
                label: id,
                about: String::new(),
                module: at,
                is_program: false,
                has_network: false,
                version: String::new(),
                takes: Vec::new(),
            };
            return;
        };
        let takes = info.inputs.iter().map(|input| Takes {
            label: input.label.clone(),
            tables_max: Count::new(input.tables_max),
        });
        self.offered = Offered {
            label: info.label.clone(),
            about: info.about.clone(),
            module: module.label.clone(),
            is_program: module.is_program,
            has_network: module.has_network,
            version: module.version.clone(),
            takes: takes.collect(),
        };
        let form = ModuleForm::new(&module.groups, &info.settings);
        // a person draws these: a row of the form would show them as text
        let mut form = drawn_of(info).fold(form, |form, drawn| form.drawn(&drawn.group, &drawn.field));
        self.unset = match groups_of(&self.kept.settings) {
            Ok(own) => {
                form.set_own(own);
                form.values().err()
            }
            Err(why) => Some(why),
        };
        self.form = Some(form);
    }

    /// Whether `modules` offer it as they did when it was looked up last.
    fn is_as_in(&self, modules: &[StepModule]) -> bool {
        let name = StepName {
            module: self.kept.module.as_str().to_owned(),
            step: self.kept.step.as_str().to_owned(),
        };
        match name.among(modules) {
            Some((module, _)) => {
                self.form.is_some() && module.version == self.offered.version && module.has_network == self.offered.has_network
            }
            None => self.form.is_none(),
        }
    }

    /// The tables that go in: those named, or else the one on hand.
    fn inputs(&self) -> Vec<RecipeInputOwned> {
        if self.kept.inputs.is_empty() {
            vec![input_of(0, RecipeTableOwned::OnHand)]
        } else {
            self.kept.inputs.to_vec()
        }
    }

    /// Why the input at `at` takes no further table.
    pub(crate) fn off_to_add(&self, at: usize) -> Option<String> {
        let most = usize::from(self.offered.takes.get(at)?.tables_max.get());
        let inputs = self.inputs();
        let count = inputs.iter().filter(|input| usize::from(input.input.get()) == at).count();
        if count >= most {
            let tables = if most == 1 {
                "one table".to_owned()
            } else {
                format!("{most} tables at most")
            };
            return Some(format!("it takes {tables}, and has that already."));
        }
        (inputs.len() >= RECIPE_INPUTS_MAX).then(|| format!("a step of a recipe takes {RECIPE_INPUTS_MAX} tables at most."))
    }

    /// Why the table at `path` can't go into the input at `at`.
    pub(crate) fn off_to_take(&self, at: usize, path: &DataPathOwned) -> Option<&'static str> {
        let is_it = |input: &RecipeInputOwned| {
            usize::from(input.input.get()) == at && matches!(&input.table, RecipeTableOwned::At(other) if other.as_str() == path.0.as_str())
        };
        self.kept.inputs.iter().any(is_it).then_some("the step has it already.")
    }

    /// Lets the table at `path` go into the input at `at` beside what goes in now, with the columns that suit. Whether there
    /// was room.
    pub(crate) fn add_table(&mut self, at: usize, path: &DataPathOwned) -> bool {
        let (Ok(at), Ok(path)) = (u16::try_from(at), MaxLen::new(path.0.as_str().to_owned())) else {
            return false;
        };
        let mut inputs = self.inputs();
        inputs.push(input_of(at, RecipeTableOwned::At(path)));
        let Ok(inputs) = MaxLen::new(inputs) else {
            return false;
        };
        self.kept.inputs = inputs;
        true
    }

    /// Takes the table at `place` of those named out. Whether there was one.
    pub(crate) fn take_out(&mut self, place: usize) -> bool {
        let mut inputs = self.kept.inputs.to_vec();
        if place >= inputs.len() {
            return false;
        }
        inputs.remove(place);
        // the table on hand alone, with the columns that suit, is what a step without names takes
        if inputs == [input_of(0, RecipeTableOwned::OnHand)] {
            inputs.clear();
        }
        let Ok(inputs) = MaxLen::new(inputs) else {
            return false;
        };
        self.kept.inputs = inputs;
        true
    }

    /// Takes what the form holds now.
    pub(crate) fn take_settings(&mut self) {
        let Some(form) = &self.form else { return };
        match MaxLen::new(form.text()) {
            Ok(text) => {
                self.kept.settings = text;
                self.unset = form.values().err();
                self.kept.says_version = MaxLen::new(self.offered.version.clone()).unwrap_or_default();
            }
            Err(_too_long) => self.unset = Some("its settings are longer than a recipe keeps".to_owned()),
        }
    }

    /// What it lacks among `modules` to run as it did, or as it was set.
    pub(crate) fn lack(&self, modules: &[StepModule]) -> Option<Lack> {
        let ran = self.found.as_ref().map(|found| found.says_version.as_str());
        Lack::of(modules, &self.kept, ran.unwrap_or(self.kept.says_version.as_str()))
    }
}

/// A recipe being changed.
#[derive(Default)]
pub(crate) struct Draft {
    pub(crate) note: String,
    pub(crate) steps: Vec<Step>,
    next_key: u64,
}

impl Draft {
    /// `recipe` with the steps that `modules` offer.
    pub(crate) fn of(recipe: &RecipeOwned, modules: &[StepModule]) -> Self {
        let mut draft = Self { note: recipe.note.as_str().to_owned(), ..Self::default() };
        for step in recipe.steps.iter() {
            draft.push(step.clone(), modules);
        }
        draft
    }

    fn push(&mut self, step: RecipeStepOwned, modules: &[StepModule]) {
        self.steps.push(Step::new(self.next_key, step, modules));
        self.next_key += 1;
    }

    /// Looks the steps up again whose module came, went or is another one.
    pub(crate) fn follow(&mut self, modules: &[StepModule]) {
        for step in self.steps.iter_mut().filter(|step| !step.is_as_in(modules)) {
            step.look_up(modules);
        }
    }

    /// Why no step can be added.
    pub(crate) fn is_full(&self) -> Option<&'static str> {
        (self.steps.len() >= RECIPE_STEPS_MAX).then_some("the recipe has as many steps as one can have")
    }

    /// Adds the step `name` of `modules` at the end, with the module's own settings, on the columns that suit best.
    pub(crate) fn add(&mut self, name: &StepName, modules: &[StepModule]) -> Result<(), String> {
        let (module, _) = name.among(modules).ok_or("the step is not in use any more")?;
        let long = |_too_long| "the module has a longer name than a recipe keeps".to_owned();
        let step = RecipeStepOwned {
            module: MaxLen::new(name.module.clone()).map_err(long)?,
            step: MaxLen::new(name.step.clone()).map_err(long)?,
            says_version: MaxLen::new(module.version.clone()).unwrap_or_default(),
            is_on: true,
            settings: MaxLen::default(),
            inputs: MaxLen::default(),
        };
        self.push(step, modules);
        Ok(())
    }

    /// Puts the step `key` before the one that is at `to` now, at the end for the number of steps. Whether that changed the
    /// order.
    pub(crate) fn put_before(&mut self, key: u64, to: usize) -> bool {
        let Some(from) = self.steps.iter().position(|step| step.key == key) else {
            return false;
        };
        let to = if to > from { to - 1 } else { to };
        if to == from || to >= self.steps.len() {
            return false;
        }
        let step = self.steps.remove(from);
        self.steps.insert(to, step);
        true
    }

    /// The numbers of the steps in their order: what a run began with.
    pub(crate) fn keys(&self) -> Vec<u64> {
        self.steps.iter().map(|step| step.key).collect()
    }

    /// Puts what the steps of a run found at them; `keys` are the steps it began with.
    pub(crate) fn take_found(&mut self, keys: &[u64], done: impl IntoIterator<Item = RecipeStepDoneOwned>) {
        self.steps.iter_mut().for_each(|step| step.found = None);
        for done in done {
            let key = keys.get(usize::from(done.step.get()));
            if let Some(step) = self.steps.iter_mut().find(|step| Some(&step.key) == key) {
                step.found = Some(Box::new(done));
            }
        }
    }

    /// The recipe as it is set.
    pub(crate) fn recipe(&self) -> Result<RecipeOwned, String> {
        let note = MaxLen::new(self.note.clone()).map_err(|_too_long| "the note is longer than a recipe keeps".to_owned())?;
        let steps = self.steps.iter().map(|step| step.kept.clone()).collect();
        let steps = MaxLen::new(steps).map_err(|_too_many| "it has more steps than a recipe can have".to_owned())?;
        Ok(RecipeOwned { note, steps })
    }

    /// Why it cannot run.
    pub(crate) fn off_to_run(&self) -> Option<&'static str> {
        let mut on = self.steps.iter().filter(|step| step.kept.is_on).peekable();
        if on.peek().is_none() {
            return Some("no step is on");
        }
        let is_whole = |step: &Step| step.form.is_some() && step.unset.is_none();
        (!on.all(is_whole)).then_some("a step that is on cannot run: it says why. Switch it off, or set it anew")
    }

    /// Whether a step that is on sends its columns to a program with the network.
    pub(crate) fn sends(&self) -> bool {
        self.steps.iter().any(|step| step.kept.is_on && step.offered.has_network)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_modules::InUse;
    use ww_si::{Count, Index};

    /// The usual three steps of the app, as a recipe.
    fn draft(modules: &[StepModule]) -> Draft {
        let mut draft = Draft::default();
        for step in ["spikes", "baseline", "fit"] {
            let name = StepName { module: modules[0].id.clone(), step: step.to_owned() };
            draft.add(&name, modules).expect("in use");
        }
        draft
    }

    fn order(draft: &Draft) -> Vec<&str> {
        draft.steps.iter().map(|step| step.kept.step.as_str()).collect()
    }

    fn done(step: u16) -> RecipeStepDoneOwned {
        RecipeStepDoneOwned {
            step: Index::new(step),
            says_label: MaxLen::default(),
            says_version: MaxLen::default(),
            says_settings: MaxLen::default(),
            notes: MaxLen::default(),
            figures: MaxLen::default(),
            bands: MaxLen::default(),
            marks: MaxLen::default(),
            left_out: Count::new(0),
            limits: MaxLen::default(),
            band_pairs: MaxLen::default(),
        }
    }

    #[test]
    fn a_step_goes_before_the_one_it_is_dropped_on() {
        let modules = InUse::own().steps;
        let mut draft = draft(&modules);
        let keys = draft.keys();
        assert!(draft.put_before(keys[2], 0));
        assert_eq!(order(&draft), ["fit", "spikes", "baseline"]);
        assert!(draft.put_before(keys[2], 3), "to the end");
        assert_eq!(order(&draft), ["spikes", "baseline", "fit"]);
        assert!(!draft.put_before(keys[1], 1), "before itself");
        assert!(!draft.put_before(keys[1], 2), "after itself");
        assert!(!draft.put_before(99, 0), "no such step");
        assert_eq!(draft.keys(), keys);
    }

    #[test]
    fn what_a_step_found_stays_with_it_when_the_order_changes() {
        let modules = InUse::own().steps;
        let mut draft = draft(&modules);
        let keys = draft.keys();
        assert!(draft.put_before(keys[2], 0));
        draft.take_found(&keys, [done(2), done(40)]);
        let found: Vec<bool> = draft.steps.iter().map(|step| step.found.is_some()).collect();
        assert_eq!(found, [true, false, false], "the fit was the third when the run began");
    }

    #[test]
    fn a_step_without_its_module_keeps_its_settings_and_comes_back() {
        let modules = InUse::own().steps;
        let mut draft = draft(&modules);
        let settings = format!(r#"{{"{}.spikes": {{"width": "1 row"}}}}"#, modules[0].id);
        draft.steps[0].kept.settings = MaxLen::new(settings.clone()).expect("short");
        let before = draft.recipe().expect("it fits");
        assert_eq!(draft.off_to_run(), None);
        draft.follow(&[]);
        assert!(draft.steps[0].form.is_none());
        assert!(draft.steps[0].lack(&[]).is_some_and(|lack| lack.is_gone()));
        assert!(draft.off_to_run().is_some(), "it is on and cannot run");
        assert_eq!(draft.recipe().expect("it fits"), before, "nothing of it is lost");
        draft.follow(&modules);
        let form = draft.steps[0].form.as_ref().expect("its module is in use again");
        assert_eq!(groups_of(&form.text()), groups_of(&settings));
        draft.steps.iter_mut().for_each(|step| step.kept.is_on = false);
        assert_eq!(draft.off_to_run(), Some("no step is on"));
    }
}
