//! The table that a step of a recipe gets: what the steps before it make, run on a thread of their own.
//!
//! One run goes at a time. The newest question takes the place of it: the run is told to stop, and the new one follows.

use eventfull_core::RunId;
use eventfull_dataset::{HeldTable, RowCount};
use eventfull_store::Store;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::RecipesErrorOwned;
use sw_api::sw_items::recipe::{RecipeOwned, RecipeStepOwned, RecipeTableOwned};
use sw_data_ui::{OpenTable, Reader, Reading};
use sw_modules::{InUse, StepModule, Stopping};
use sw_recipe_ui::StepName;
use sw_recipes::Ready;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The table a recipe runs on, as a question names it.
pub(super) struct On<'a> {
    pub(super) path: &'a DataPathOwned,
    /// Which of the tables that lay there, by a number: one that takes the place of another has the next.
    pub(super) which: u64,
    pub(super) rows: RowCount,
}

/// What a run is asked. The same question has the same answer.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Question {
    on: DataPathOwned,
    which: u64,
    rows: RowCount,
    before: RecipeOwned,
    /// The runs that made the further tables the steps read.
    reads: Vec<(String, Vec<RunId>)>,
}

impl Question {
    /// What the steps `before` make of the table `on` of `store`.
    pub(super) fn new(store: &Store, on: &On<'_>, before: &[RecipeStepOwned]) -> Self {
        let inputs = before.iter().filter(|step| step.is_on).flat_map(|step| step.inputs.iter());
        let paths = inputs.filter_map(|input| match &input.table {
            RecipeTableOwned::At(path) => Some(path.as_str()),
            RecipeTableOwned::OnHand | RecipeTableOwned::Unknown(_) => None,
        });
        let runs = |path: &str| store.path_value(path).map(|value| value.runs).unwrap_or_default();
        Self {
            on: on.path.clone(),
            which: on.which,
            rows: on.rows,
            reads: paths.map(|path| (path.to_owned(), runs(path))).collect(),
            before: RecipeOwned {
                note: MaxLen::default(),
                steps: MaxLen::new(before.to_vec()).expect("they are steps of one recipe, which holds no more"),
            },
        }
    }

    /// Whether only rows came since `other`.
    fn is_grown_from(&self, other: &Self) -> bool {
        self.rows != other.rows && Self { rows: other.rows, ..self.clone() } == *other
    }
}

/// The end of a run.
struct Answer {
    question: Arc<Question>,
    /// The table, or why there is none, in a sentence.
    made: Result<OpenTable, String>,
}

/// How far the answer to a question is.
pub(super) enum State<'a> {
    Made(&'a OpenTable),
    Failed(&'a str),
    Running,
    /// Nobody asked it yet.
    Unasked,
}

/// The run asked for last.
struct Newest {
    question: Arc<Question>,
    is_stopped: Arc<AtomicBool>,
}

/// The runs of the steps before one, one at a time.
pub(super) struct Before {
    /// `None` for one that was told to stop.
    reading: Reading<Option<Answer>>,
    newest: Option<Newest>,
    ended: Option<Answer>,
}

impl Drop for Before {
    /// A run nobody waits for ends soon.
    fn drop(&mut self) {
        self.stop();
    }
}

impl Before {
    pub(super) fn new(reader: Reader) -> Self {
        Self { reading: Reading::new(reader), newest: None, ended: None }
    }

    /// Tells the run that goes to stop.
    pub(super) fn stop(&mut self) {
        if let Some(newest) = self.newest.take() {
            newest.is_stopped.store(true, Ordering::Relaxed);
        }
    }

    /// Takes the run that ended since the last call. Never waits; call it once a frame.
    pub(super) fn poll(&mut self) {
        match self.reading.poll() {
            Some(Ok(Some(answer))) => self.ended = Some(answer),
            // the thread did not start, or a module broke down in it
            Some(Err(why)) => {
                let newest = self.newest.as_ref().map(|newest| Arc::clone(&newest.question));
                self.ended = newest.map(|question| Answer { question, made: Err(format!("The run broke down: {why}")) });
            }
            Some(Ok(None)) | None => {}
        }
    }

    /// How far the answer to `question` is. A run goes on while only rows come: a table that grows would stop every run.
    pub(super) fn state(&self, question: &Question) -> State<'_> {
        if let Some(answer) = self.ended.as_ref().filter(|answer| *answer.question == *question) {
            return match &answer.made {
                Ok(table) => State::Made(table),
                Err(why) => State::Failed(why),
            };
        }
        let is_it = |newest: &Newest| *newest.question == *question || question.is_grown_from(&newest.question);
        if self.reading.is_reading() && self.newest.as_ref().is_some_and(is_it) {
            State::Running
        } else {
            State::Unasked
        }
    }

    /// Runs the steps of `question`, which are of `modules`, in the place of the run that goes.
    pub(super) fn ask(&mut self, question: Question, store: Arc<Store>, modules: &[StepModule]) {
        self.stop();
        let (question, is_stopped) = (Arc::new(question), Arc::new(AtomicBool::new(false)));
        self.newest = Some(Newest {
            question: Arc::clone(&question),
            is_stopped: Arc::clone(&is_stopped),
        });
        let modules = modules.to_vec();
        self.reading.ask(move || {
            let stopping: Stopping = Arc::new(move || is_stopped.load(Ordering::Relaxed));
            let made = made(&store, &question, modules, &stopping);
            Ok(made.map(|made| Answer { made: made.map(|table| open(&question.on, table)), question }))
        });
    }
}

/// What the steps of `question` make, or why nothing, in a sentence. `None` where they were told to stop. It takes as long as
/// the steps do.
fn made(store: &Store, question: &Question, modules: Vec<StepModule>, stopping: &Stopping) -> Option<Result<HeldTable, String>> {
    let in_use = InUse {
        steps: modules,
        readers: Vec::new(),
        pipelines: Vec::new(),
        calls: Vec::new(),
        waiting: Count::new(0),
        waiting_pipelines: Count::new(0),
        waiting_calls: Count::new(0),
        waiting_readers: Vec::new(),
    };
    let ready = Ready::new(&in_use, question.before.clone(), None);
    match ready.and_then(|ready| ready.on_hand(store, question.on.0.as_str(), stopping)) {
        Ok(table) => Some(Ok(table)),
        Err(RecipesErrorOwned::Stopped) => None,
        Err(RecipesErrorOwned::Step { step, why }) => {
            let name = name(&question.before, usize::from(step.get()), &in_use.steps);
            Some(Err(format!("{name}: {}.", sw_panels::shown(&why.to_string()))))
        }
        Err(error) => Some(Err(format!("{}.", sw_panels::shown(&error.to_string())))),
    }
}

/// The step at `at` of `recipe` as its panel calls it: `2. Fit bands`.
fn name(recipe: &RecipeOwned, at: usize, modules: &[StepModule]) -> String {
    let Some(step) = recipe.steps.get(at) else {
        return format!("Step {}", at + 1);
    };
    let id = StepName {
        module: step.module.as_str().to_owned(),
        step: step.step.as_str().to_owned(),
    };
    let info = id.among(modules).and_then(|(module, at)| module.offers.get(at));
    let label = info.map_or(id.step.as_str(), |info| info.label.as_str());
    format!("{}. {}", at + 1, sw_panels::shown_name(label))
}

/// `table`, made of the one at `on`, at a path of its own: rows picked in one are not those of the other.
fn open(on: &DataPathOwned, table: HeldTable) -> OpenTable {
    let path = MaxLen::new(format!("{} before the step", on.0.as_str())).map_or_else(|_too_long| on.clone(), DataPathOwned);
    OpenTable::new(DataRefOwned { place: DataPlaceOwned::Project, path }, Arc::new(table))
}
