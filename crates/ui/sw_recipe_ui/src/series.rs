//! A recipe run on many tables from the window: which tables, which recipe, and what its summary is to have.
//!
//! Nothing runs without a click, also where a step belongs to a program with the network.

mod asked;
mod draw;

use crate::draft::Draft;
use crate::read::{self, ReadRecipes};
use crate::target::Target;
use crate::work::{RecipeWork, Refusal};
use asked::{Again, Matching};
use egui::Ui;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, DataRoot};
use sw_api::sw_data_api::{
    NewRecipeSeriesOwned, RECIPE_SERIES_MAX, RecipeAnswerOwned, RecipeFromOwned, RecipeMadeOwned, RecipeSeriesKeptOwned,
};
use sw_api::sw_items::recipe::RecipeOwned;
use sw_api::sw_session_api::ChangeKind;
use sw_modules::StepModule;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// How soon a read that failed is made again.
const RETRY: Millis<u32> = Millis::new(3_000);
/// How often the modules in use are asked again, in seconds: the person may allow a program or take it back meanwhile.
const LIST_AGAIN: f64 = 1.0;

/// The recipe that runs.
#[derive(Debug, Clone, PartialEq)]
enum Chosen {
    /// The one kept there.
    Kept(DataPathOwned),
    /// The one that an earlier summary was made with, which is kept nowhere.
    Given(RecipeOwned),
}

/// The steps of the recipe chosen.
enum Steps {
    /// They are being read.
    Reading,
    /// No recipe lies there.
    Gone,
    /// These.
    Are(Draft),
}

/// What the last run came to.
enum Told {
    /// It is kept, for the tables that were done.
    Kept(Box<RecipeSeriesKeptOwned>),
    /// Nothing is kept, for this reason.
    Refused(String),
}

/// A run of a recipe on many tables, as a person sets it up.
pub(crate) struct Series {
    api: Api,
    feed: Feed<ReadRecipes, Failed, Changes>,
    failed: Option<String>,
    recipes: Vec<DataPathOwned>,
    has_more: bool,
    chosen: Option<Chosen>,
    steps: Steps,
    tables: Vec<DataPathOwned>,
    /// Where the summary goes. That it takes the place of what lies there holds for the results too.
    summary: Target,
    is_keeping_each: bool,
    /// The folder of the results.
    folder: Target,
    matching: Matching,
    work: RecipeWork,
    told: Option<Told>,
    /// A summary kept that nobody took yet.
    kept: Option<DataPathOwned>,
}

/// The folder that all of `tables` lie in, else that of all data; with its `/`.
fn folder_of(tables: &[DataPathOwned]) -> String {
    let folder = |path: &DataPathOwned| path.0.rsplit_once('/').map(|(folder, _)| format!("{folder}/"));
    let first = tables.first().and_then(folder);
    let is_shared = tables.iter().all(|path| folder(path) == first);
    first.filter(|_| is_shared).unwrap_or_else(|| DataRoot::Data.prefix().to_owned())
}

/// The paths offered for the summary of `tables` and for the folder of their results.
fn names(tables: &[DataPathOwned]) -> (String, String) {
    let folder = folder_of(tables);
    (format!("{folder}summary"), format!("{folder}results"))
}

impl Series {
    /// A run on `tables` of the project of `api`.
    pub(crate) fn new(api: Api, tables: Vec<DataPathOwned>) -> Self {
        let (summary, folder) = names(&tables);
        Self {
            feed: following(&api),
            work: RecipeWork::new(api.clone()),
            api,
            failed: None,
            recipes: Vec::new(),
            has_more: false,
            chosen: None,
            steps: Steps::Reading,
            tables,
            summary: Target::at(&summary, false),
            is_keeping_each: true,
            folder: Target::at(&folder, false),
            matching: Matching::default(),
            told: None,
            kept: None,
        }
    }

    /// The run that made the summary at `path` with `recipe`, as `made` tells it, to be asked for again; `None` where no such
    /// run made the table there.
    pub(crate) fn again(api: &Api, path: &DataPathOwned, (recipe, made): (&RecipeOwned, &RecipeMadeOwned)) -> Option<Self> {
        let again = Again::of(made.done.iter().next_back()?.says_settings.as_str())?;
        let mut series = Self::new(api.clone(), again.tables);
        series.summary = Target::at(path.0.as_str(), false).chosen();
        series.is_keeping_each = again.results.is_some();
        if let Some(folder) = again.results {
            series.folder = Target::at(&folder, false).chosen();
        }
        series.matching = again.matching;
        series.chosen = Some(match &made.recipe {
            Some(at) => Chosen::Kept(at.clone()),
            None => Chosen::Given(recipe.clone()),
        });
        Some(series)
    }

    /// Leaves the table at `path` out. The names offered follow the tables that are left.
    fn leave_out(&mut self, path: &DataPathOwned) {
        self.tables.retain(|table| table != path);
        if !self.tables.is_empty() {
            let (summary, folder) = names(&self.tables);
            self.summary.follow(&summary);
            self.folder.follow(&folder);
        }
    }

    /// Where a summary was kept since the last call.
    pub(crate) fn take_kept(&mut self) -> Option<DataPathOwned> {
        self.kept.take()
    }

    /// Takes what came since the last frame, with the steps of `modules` in use; never waits.
    fn poll(&mut self, ctx: &egui::Context, modules: &[StepModule]) {
        let (api, chosen) = (&self.api, &self.chosen);
        let read = || {
            let at = match chosen {
                Some(Chosen::Kept(path)) => Some(path.clone()),
                Some(Chosen::Given(_)) | None => None,
            };
            sw_panels::run(api, Spec::read("data.list"), move |caller| read::recipes(caller, at.clone()))
        };
        let came = self.feed.poll(ctx, read).into_iter().filter_map(Result::ok).next_back();
        if let Some(came) = came {
            self.failed = None;
            self.take(came, modules);
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.failed = Some(why);
        }
        if let Steps::Are(draft) = &mut self.steps {
            draft.follow(modules);
        }
        if let Some(ended) = self.work.poll(ctx) {
            self.ended(ended);
        }
    }

    /// Takes the recipes there are now, and the steps of the one chosen.
    fn take(&mut self, came: ReadRecipes, modules: &[StepModule]) {
        (self.recipes, self.has_more) = (came.all, came.has_more);
        let recipe = match &self.chosen {
            Some(Chosen::Given(recipe)) => Some(recipe),
            // each choice reads anew, so this is the one chosen
            Some(Chosen::Kept(_)) => came.recipe.as_ref(),
            None => return,
        };
        self.steps = recipe.map_or(Steps::Gone, |recipe| Steps::Are(Draft::of(recipe, modules)));
    }

    /// Takes the recipe at `path` for the run, and reads its steps.
    fn choose(&mut self, path: DataPathOwned) {
        self.chosen = Some(Chosen::Kept(path));
        self.steps = Steps::Reading;
        self.told = None;
        self.feed = following(&self.api);
    }

    /// Why it cannot run now.
    fn off_to_run(&self) -> Option<&'static str> {
        if self.work.is_running() {
            return Some("the last one has not ended yet");
        }
        if self.tables.is_empty() {
            return Some("it has no table: pick some on the Data page, then Run a recipe on each");
        }
        if self.tables.len() > RECIPE_SERIES_MAX {
            return Some("it runs on 256 tables at most: take some out");
        }
        if self.chosen.is_none() {
            return Some("choose a recipe first");
        }
        match &self.steps {
            Steps::Reading => Some("the recipe is being read"),
            Steps::Gone => Some("the recipe is not in the project any more: choose another"),
            Steps::Are(draft) if draft.steps.iter().any(|step| step.kept.is_on && why_off(step).is_some()) => {
                Some("a step of the recipe cannot run: it says why. Open the recipe to change it")
            }
            Steps::Are(draft) => draft.off_to_run(),
        }
    }

    /// What is asked, or the first field that does not read.
    fn asked(&self) -> Result<NewRecipeSeriesOwned, String> {
        let at = |path: &DataPathOwned| DataRefOwned { place: DataPlaceOwned::Project, path: path.clone() };
        let recipe = match self.chosen.as_ref().ok_or("choose a recipe first.")? {
            Chosen::Kept(path) => RecipeFromOwned::Kept(at(path)),
            Chosen::Given(recipe) => RecipeFromOwned::Given(recipe.clone()),
        };
        let tables = MaxLen::new(self.tables.iter().map(at).collect());
        Ok(NewRecipeSeriesOwned {
            recipe,
            tables: tables.map_err(|_too_many| format!("it runs on {RECIPE_SERIES_MAX} tables at most."))?,
            path: self.summary.path()?,
            results: self.is_keeping_each.then(|| self.folder.path()).transpose()?,
            replace: self.summary.is_replacing,
            note: MaxLen::default(),
            matching: self.matching.asked()?,
        })
    }

    fn run(&mut self) {
        match self.asked() {
            Ok(new) => {
                self.told = None;
                self.work.run_each(new);
            }
            Err(why) => self.told = Some(Told::Refused(why)),
        }
    }

    /// Takes the end of a run.
    fn ended(&mut self, ended: Result<RecipeAnswerOwned, Refusal>) {
        self.told = Some(match ended {
            Ok(RecipeAnswerOwned::Series(kept)) => {
                self.kept = Some(kept.summary.clone());
                Told::Kept(Box::new(kept))
            }
            Ok(_) => Told::Refused("the app did not tell of a summary that is kept.".to_owned()),
            Err(refusal) => Told::Refused(refusal.beside(draw::SUMMARY.replace)),
        });
    }
}

const _: () = assert!(RECIPE_SERIES_MAX == 256, "the text above says how many");

/// Why `step` cannot run.
fn why_off(step: &crate::draft::Step) -> Option<String> {
    if step.form.is_none() {
        return Some("its module is not in use".to_owned());
    }
    step.unset.clone()
}

/// The feed that has the recipes read again with each change of the project's data.
fn following(api: &Api) -> Feed<ReadRecipes, Failed, Changes> {
    sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Data))
}

/// The panel that runs a recipe on many tables and keeps a summary with a row for each.
pub struct SeriesPanel {
    modules: Box<dyn Fn() -> Vec<StepModule> + Send>,
    /// The modules in use, and when they were asked.
    in_use: Option<(f64, Vec<StepModule>)>,
    series: Series,
}

impl SeriesPanel {
    /// A run on `tables` of the project of `api`, with the steps that `modules` has in use.
    pub fn new(api: Api, modules: impl Fn() -> Vec<StepModule> + Send + 'static, tables: Vec<DataPathOwned>) -> Self {
        Self {
            modules: Box::new(modules),
            in_use: None,
            series: Series::new(api, tables),
        }
    }

    /// Where a summary was kept since the last call.
    pub fn take_kept(&mut self) -> Option<DataPathOwned> {
        self.series.take_kept()
    }

    /// A frame of the panel in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        let now = ui.input(|input| input.time);
        if self.in_use.as_ref().is_none_or(|(at, _)| now - at >= LIST_AGAIN) {
            self.in_use = Some((now, (self.modules)()));
        }
        let modules = self.in_use.as_ref().map_or(&[][..], |(_, modules)| modules);
        self.series.ui(ui, modules);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_is_named_by_the_folder_its_tables_share() {
        let paths = |paths: &[&str]| -> Vec<DataPathOwned> {
            let path = |path: &&str| DataPathOwned(MaxLen::new((*path).to_owned()).expect("short"));
            paths.iter().map(path).collect()
        };
        assert_eq!(folder_of(&paths(&["data/oven/a", "data/oven/b"])), "data/oven/");
        assert_eq!(folder_of(&paths(&["data/oven/a", "data/b"])), "data/");
        assert_eq!(folder_of(&[]), "data/");
    }
}
