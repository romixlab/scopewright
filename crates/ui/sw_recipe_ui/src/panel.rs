//! The panel of a recipe: what lies at its path, the draft a person changes, and what its tries and runs come to.
//!
//! Nothing runs by itself: neither when the panel opens nor when a table or a setting changes. Only while a person has the
//! plot of a step open do the steps before it run for it, and one of a program with the network by a click alone.

use crate::draft::Draft;
use crate::drawn::DrawnSettings;
use crate::menu::StepName;
use crate::read::{self, Lies, Read};
use crate::series::Series;
use crate::tables::Tables;
use crate::target::Target;
use crate::work::{RecipeWork, Refusal, kept_at};
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{NewRecipeRunOwned, NewRecipeTryOwned, RecipeAnswerOwned, RecipeFromOwned, RecipeTableMadeOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_modules::StepModule;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Promise, Spec};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Millis};

mod draw;

/// How soon a read that failed is made again.
const RETRY: Millis<u32> = Millis::new(3_000);
/// How often the modules in use are asked again, in seconds: the person may allow a program or take it back meanwhile.
const LIST_AGAIN: f64 = 1.0;

/// Tells the modules of steps in use now.
type Modules = Box<dyn Fn() -> Vec<StepModule> + Send>;

/// What the last try, run or keeping came to.
enum Told {
    /// It was tried; what it would make, a line per table.
    Tried(Vec<String>),
    /// The result lies there.
    Kept(DataPathOwned),
    /// The recipe lies there.
    Saved(DataPathOwned),
    /// It came to nothing, at the step with this number where it was one.
    Refused(Option<u64>, String),
}

/// A recipe at one path of the project, or the one that made the table there, or a new one on that table.
pub struct RecipePanel {
    api: Api,
    modules: Modules,
    /// The modules in use, and when they were asked.
    in_use: Option<(f64, Vec<StepModule>)>,
    at: DataRefOwned,
    feed: Feed<Read, Failed, Changes>,
    failed: Option<String>,
    lies: Option<Lies>,
    draft: Draft,
    /// What draws the settings of a step that a person draws.
    drawn: Box<dyn DrawnSettings>,
    /// The person changed the draft since it was read or kept.
    is_changed: bool,
    /// Another recipe lies there than the one the person changes.
    is_newer: bool,
    /// The draft or the table changed since the steps found what stands at them.
    is_found_old: bool,
    tables: Tables,
    work: RecipeWork,
    /// The steps that the try or the run began with.
    began: Vec<u64>,
    /// What the steps of the last run found, on its way.
    finding: Option<(Promise<Lies, Failed>, Vec<u64>)>,
    /// The name of the result.
    result: Target,
    /// The name of the recipe.
    recipe: Target,
    saving: Option<(Promise<Result<(), Refusal>, Failed>, DataPathOwned)>,
    told: Option<Told>,
    /// A result or a recipe kept that nobody took yet.
    kept: Option<DataPathOwned>,
    /// The run on many tables, where that made the table there: it takes the place of the steps.
    series: Option<Series>,
}

impl RecipePanel {
    /// The recipe at `path` of the project of `api`, with the steps that `modules` has in use. What a person draws for a step
    /// is drawn by `drawn`.
    pub fn new(
        api: Api,
        modules: impl Fn() -> Vec<StepModule> + Send + 'static,
        drawn: Box<dyn DrawnSettings>,
        path: DataPathOwned,
    ) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Data)),
            work: RecipeWork::new(api.clone()),
            api,
            modules: Box::new(modules),
            in_use: None,
            at: DataRefOwned { place: DataPlaceOwned::Project, path },
            failed: None,
            lies: None,
            draft: Draft::default(),
            drawn,
            is_changed: false,
            is_newer: false,
            is_found_old: false,
            tables: Tables::default(),
            began: Vec::new(),
            finding: None,
            result: Target::default(),
            recipe: Target::default(),
            saving: None,
            told: None,
            kept: None,
            series: None,
        }
    }

    /// The path of what the panel shows.
    pub const fn at(&self) -> &DataPathOwned {
        &self.at.path
    }

    /// Where a result or a recipe was kept since the last call.
    pub fn take_kept(&mut self) -> Option<DataPathOwned> {
        self.kept.take().or_else(|| self.series.as_mut().and_then(Series::take_kept))
    }

    /// Takes what came since the last frame; never waits.
    fn poll(&mut self, ctx: &egui::Context) {
        self.look_up(ctx);
        let (api, at) = (&self.api, &self.at);
        let read = || {
            let at = at.clone();
            sw_panels::run(api, Spec::read("data.recipes.get"), move |caller| read::read(caller, at.clone()))
        };
        let came = self.feed.poll(ctx, read).into_iter().filter_map(Result::ok).next_back();
        if let Some(read) = came {
            self.failed = None;
            self.take(read);
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.failed = Some(why);
        }
        self.went_on(ctx);
        self.was_saved();
        self.was_found();
    }

    /// Asks from time to time which modules are in use, and has the steps follow them.
    fn look_up(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|input| input.time);
        if self.in_use.as_ref().is_none_or(|(at, _)| now - at >= LIST_AGAIN) {
            let modules = (self.modules)();
            self.draft.follow(&modules);
            self.in_use = Some((now, modules));
        }
    }

    fn in_use(&self) -> &[StepModule] {
        self.in_use.as_ref().map_or(&[], |(_, modules)| modules)
    }

    /// Takes what lies at the path now. What the person changed stays.
    fn take(&mut self, read: Read) {
        self.tables.take(read.tables, read.has_more);
        let before = self.lies.replace(read.lies);
        let Some(lies) = &self.lies else { return };
        if before.is_none() {
            self.tables.chosen = runs_on(lies, &self.at.path);
            (self.result, self.recipe) = names(lies, &self.at.path);
            if let Lies::Result(recipe, made) = lies {
                self.series = Series::again(&self.api, &self.at.path, (recipe, made));
            }
        }
        let is_as_before = before.as_ref().is_some_and(|before| before.recipe() == lies.recipe());
        let is_as_drafted = lies.recipe().is_some_and(|recipe| self.draft.recipe().ok().as_ref() == Some(recipe));
        if is_as_drafted {
            (self.is_changed, self.is_newer) = (false, false);
        } else if !is_as_before && self.is_changed {
            self.is_newer = true;
            return;
        } else if !is_as_before {
            self.read_again();
            return;
        }
        let done = |lies: &Lies| match lies {
            Lies::Result(_, made) => Some(made.done.clone()),
            Lies::Nothing | Lies::Table | Lies::Recipe(_) => None,
        };
        let is_another = before.as_ref().and_then(done) != done(lies);
        if is_another && !self.is_changed {
            self.show_made();
        }
    }

    /// Takes the recipe that lies there in the place of the draft.
    fn read_again(&mut self) {
        // the steps are numbered anew
        self.drawn.close();
        let recipe = self.lies.as_ref().and_then(Lies::recipe);
        self.draft = recipe.map_or_else(Draft::default, |recipe| Draft::of(recipe, self.in_use()));
        (self.is_changed, self.is_newer, self.told) = (false, false, None);
        self.show_made();
    }

    /// Puts at each step what it found when the table there was made.
    fn show_made(&mut self) {
        if let Some(Lies::Result(_, made)) = &self.lies {
            let keys = self.draft.keys();
            self.draft.take_found(&keys, made.done.iter().cloned());
            self.is_found_old = false;
        }
    }

    /// Notes that the person changed the draft.
    fn changed(&mut self) {
        self.is_changed = true;
        self.outdated();
    }

    /// Notes that another run would find something else.
    fn outdated(&mut self) {
        self.is_found_old = self.draft.steps.iter().any(|step| step.found.is_some());
        self.told = None;
    }

    /// Has the name of the result follow the table that the recipe runs on.
    fn name_result(&mut self) {
        if let (Some(lies), Some(on)) = (&self.lies, &self.tables.chosen) {
            self.result.follow(&result_of(lies, &self.at.path, on));
        }
    }

    /// Adds the step `name` at the end.
    fn add(&mut self, name: &StepName) {
        let modules = self.in_use.take();
        let added = self.draft.add(name, modules.as_ref().map_or(&[], |(_, modules)| modules));
        self.in_use = modules;
        match added {
            Ok(()) => self.changed(),
            Err(why) => self.told = Some(Told::Refused(None, why)),
        }
    }

    /// Why nothing can be tried or run now.
    fn off_to_run(&self) -> Option<&'static str> {
        let busy = (self.work.is_running() || self.saving.is_some()).then_some("the last one has not ended yet");
        busy.or_else(|| self.draft.off_to_run()).or_else(|| self.tables.off())
    }

    /// Why the recipe cannot be kept now.
    fn off_to_save(&self) -> Option<&'static str> {
        let busy = self.saving.is_some().then_some("it is being kept");
        busy.or_else(|| self.draft.steps.is_empty().then_some("it has no step")).or_else(|| {
            self.draft
                .steps
                .iter()
                .any(|step| step.unset.is_some())
                .then_some("a step has settings that do not count")
        })
    }

    /// Runs the draft and keeps nothing.
    fn try_it(&mut self) {
        let rows = Count::new(0);
        let new = self.asked().map(|(recipe, table)| NewRecipeTryOwned { recipe, table, rows });
        match new {
            Ok(new) => {
                self.begin();
                self.work.try_it(new);
            }
            Err(why) => self.told = Some(Told::Refused(None, why)),
        }
    }

    /// Runs the draft and keeps its result under the name typed.
    fn run(&mut self) {
        let new = self.asked().and_then(|(recipe, table)| {
            Ok(NewRecipeRunOwned {
                recipe,
                table,
                path: self.result.path()?,
                replace: self.result.is_replacing,
                note: MaxLen::default(),
            })
        });
        match new {
            Ok(new) => {
                self.begin();
                self.work.run(new);
            }
            Err(why) => self.told = Some(Told::Refused(None, why)),
        }
    }

    fn begin(&mut self) {
        self.began = self.draft.keys();
        self.told = None;
    }

    /// The recipe and the table of a try or a run. A recipe that lies there unchanged is named, so its result knows where it
    /// came from.
    fn asked(&self) -> Result<(RecipeFromOwned, DataRefOwned), String> {
        let path = self.tables.chosen.clone().ok_or("choose a table to run on first")?;
        let is_kept = matches!(self.lies, Some(Lies::Recipe(_))) && !self.is_changed && !self.is_newer;
        let recipe = if is_kept {
            RecipeFromOwned::Kept(self.at.clone())
        } else {
            RecipeFromOwned::Given(self.draft.recipe()?)
        };
        Ok((recipe, DataRefOwned { place: DataPlaceOwned::Project, path }))
    }

    /// Takes the end of a try or a run.
    fn went_on(&mut self, ctx: &egui::Context) {
        let Some(ended) = self.work.poll(ctx) else { return };
        let began = core::mem::take(&mut self.began);
        self.told = Some(match ended {
            Ok(RecipeAnswerOwned::Tried(tried)) => {
                self.draft.take_found(&began, tried.done.into_inner());
                self.is_found_old = false;
                Told::Tried(tried.tables.iter().map(table_line).collect())
            }
            Ok(answer) => match kept_at(answer) {
                Ok(path) => {
                    self.find(&path, began);
                    self.kept = Some(path.clone());
                    Told::Kept(path)
                }
                Err(why) => Told::Refused(None, why),
            },
            Err(refusal) => {
                let key = refusal.step.and_then(|step| began.get(usize::from(step)).copied());
                Told::Refused(key, refusal.beside(draw::RESULT.replace))
            }
        });
    }

    /// Reads what the steps that made the table at `path` found; `began` are the steps of its run.
    fn find(&mut self, path: &DataPathOwned, began: Vec<u64>) {
        let at = DataRefOwned { place: DataPlaceOwned::Project, path: path.clone() };
        let read = move |caller: sw_api::Caller| {
            let at = at.clone();
            async move { read::lies(&caller, at).await }
        };
        self.finding = Some((sw_panels::run(&self.api, Spec::read("data.recipes.made"), read), began));
    }

    /// Puts at each step what it found in the last run, once that is read. Without it the result still says so itself.
    fn was_found(&mut self) {
        let Some((mut promise, began)) = self.finding.take() else { return };
        if promise.is_waiting() {
            self.finding = Some((promise, began));
        } else if let Some(Ok(Lies::Result(_, made))) = promise.take() {
            self.draft.take_found(&began, made.done.into_inner());
            self.is_found_old = false;
        }
    }

    /// Keeps the draft as a recipe under the name typed.
    fn save(&mut self) {
        let named = self.draft.recipe().and_then(|recipe| Ok((recipe, self.recipe.path()?)));
        let (recipe, path) = match named {
            Ok(named) => named,
            Err(why) => {
                self.told = Some(Told::Refused(None, why));
                return;
            }
        };
        let (at, replace) = (path.clone(), self.recipe.is_replacing);
        let put = sw_panels::spawn(&self.api, "data.recipes.put", |api| async move {
            let put = api.data().recipes().put(&api.cx(), at, recipe, replace).await;
            Ok(put.map_err(|error| Refusal::of(&error)))
        });
        (self.saving, self.told) = (Some((put, path)), None);
        self.began = self.draft.keys();
    }

    /// Takes the end of keeping the recipe.
    fn was_saved(&mut self) {
        let Some((mut promise, path)) = self.saving.take() else { return };
        if promise.is_waiting() {
            self.saving = Some((promise, path));
            return;
        }
        let began = core::mem::take(&mut self.began);
        self.told = match promise.take() {
            Some(Ok(Ok(()))) => {
                if path == self.at.path {
                    // the feed reads it again and finds it as it is drafted
                    self.recipe.is_replacing = true;
                }
                self.kept = Some(path.clone());
                Some(Told::Saved(path))
            }
            Some(Ok(Err(refusal))) => {
                let key = refusal.step.and_then(|step| began.get(usize::from(step)).copied());
                Some(Told::Refused(key, refusal.beside(draw::RECIPE.replace)))
            }
            Some(Err(failed)) => Some(Told::Refused(None, failed.to_string())),
            None => Some(Told::Refused(None, "the app gave no answer".to_owned())),
        };
    }
}

/// The table that the recipe runs on first, where `lies` lies at `path`.
fn runs_on(lies: &Lies, path: &DataPathOwned) -> Option<DataPathOwned> {
    match lies {
        Lies::Table => Some(path.clone()),
        Lies::Result(_, made) => made.reads.iter().next().map(|read| read.path.clone()),
        Lies::Nothing | Lies::Recipe(_) => None,
    }
}

/// The names that the result and the recipe are offered. A result is made again under its own name only once a person ticks
/// that it takes the place of the one there.
fn names(lies: &Lies, path: &DataPathOwned) -> (Target, Target) {
    let path = path.0.as_str();
    match lies {
        Lies::Recipe(_) => (Target::at(&format!("{path} result"), false), Target::at(path, true)),
        Lies::Result(..) => (Target::at(path, false), Target::at(&format!("{path} steps"), false)),
        Lies::Table => (Target::at(&format!("{path} result"), false), Target::at(&format!("{path} steps"), false)),
        Lies::Nothing => (Target::default(), Target::at(path, false)),
    }
}

/// The path offered for the result of the recipe that `lies` at `path`, run on the table `on`. The result there keeps its path
/// on the table it was made of; on another table, what its path has after that of its table stays.
fn result_of(lies: &Lies, path: &DataPathOwned, on: &DataPathOwned) -> String {
    let (path, table) = (path.0.as_str(), on.0.as_str());
    let made_of = match lies {
        Lies::Result(..) => runs_on(lies, on),
        Lies::Nothing | Lies::Table | Lies::Recipe(_) => None,
    };
    let after = made_of.as_ref().and_then(|made_of| path.strip_prefix(made_of.0.as_str()));
    if made_of.as_ref() == Some(on) {
        return path.to_owned();
    }
    match after.filter(|after| after.starts_with([' ', '/', '_', '-', '.'])) {
        Some(after) => format!("{table}{after}"),
        None => format!("{table} result"),
    }
}

/// `table` in a line: its rows and its columns.
fn table_line(table: &RecipeTableMadeOwned) -> String {
    let name = if table.says_name.is_empty() {
        "The result".to_owned()
    } else {
        sw_panels::shown_name(&table.says_name)
    };
    let rows = u64::try_from(table.rows.len()).unwrap_or(u64::MAX).saturating_add(table.rows_left_out.get());
    let names: Vec<String> = table.columns.iter().map(|column| sw_panels::shown_name(&column.says_name)).collect();
    let more = match table.columns_left_out.get() {
        0 => String::new(),
        // spirit-level: allow(ui-more-count) the answer of a try holds no more names; a run keeps the table with all of them
        more => format!(" and {more} more"),
    };
    format!("{name}: {rows} rows with {}{more}", names.join(", "))
}
