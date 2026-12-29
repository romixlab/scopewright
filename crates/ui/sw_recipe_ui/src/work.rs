//! A try or a run of a recipe: begun, asked how far it is, stopped, and what it came to.

use core::time::Duration;
use egui::Ui;
use sw_api::Caller;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::{
    DataError, NewRecipeRunOwned, NewRecipeSeriesOwned, NewRecipeTryOwned, PathError, RecipeAnswerOwned, RecipesErrorOwned,
};
use sw_api::sw_session_api::JobId;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Promise;
use ve_theme::{ActionButton, UiExt as _};
use wire_weaver::call::CallError;
use ww_si::Permille;

/// How often a run is asked how far it is.
const ASK_AGAIN: Duration = Duration::from_millis(150);

/// Why a try or a run came to nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The step at fault, 0 the first; `None` where it is none of them.
    pub step: Option<u16>,
    /// Why, in a sentence.
    pub why: String,
    /// Something lies under the name already, and it was not to be replaced.
    is_name_taken: bool,
}

impl Refusal {
    /// `why`, which is about no step.
    pub fn new(why: impl Into<String>) -> Self {
        Self { step: None, why: why.into(), is_name_taken: false }
    }

    pub(crate) fn of(error: &CallError<RecipesErrorOwned>) -> Self {
        match error {
            CallError::Api(RecipesErrorOwned::Step { step, why }) => Self { step: Some(step.get()), ..Self::new(why.to_string()) },
            CallError::Api(RecipesErrorOwned::Data { why: DataError::Path { why: PathError::Taken } }) => {
                Self { is_name_taken: true, ..Self::new(error.to_string()) }
            }
            other => Self::new(other.to_string()),
        }
    }

    /// Why, for the person at a window whose box `replace` lets a result take the place of what lies there.
    #[must_use]
    pub fn beside(self, replace: &str) -> String {
        if self.is_name_taken {
            return format!(
                "the name is in use already. Tick \"{replace}\" to replace what is there, which stays as an older version, or \
                 give another name."
            );
        }
        self.why
    }
}

/// What a try or a run answers when it is begun or asked.
type Answered = Result<RecipeAnswerOwned, Refusal>;

/// Where the work stands.
struct Stage {
    /// The call on its way: the start, or how far it is.
    asked: Option<Promise<Answered, Failed>>,
    /// The job, once it runs as one.
    job: Option<JobId>,
    done: Permille<u16>,
    /// When it is asked again.
    again: f64,
}

/// A try or a run of a recipe, one at a time.
pub struct RecipeWork {
    api: Api,
    stage: Option<Stage>,
    /// Ends asked for, held until they are answered.
    stops: Vec<Promise<(), Failed>>,
}

impl RecipeWork {
    /// Nothing runs yet; what does goes through `api`.
    pub const fn new(api: Api) -> Self {
        Self { api, stage: None, stops: Vec::new() }
    }

    /// Whether one runs.
    pub const fn is_running(&self) -> bool {
        self.stage.is_some()
    }

    /// Runs the recipe and keeps its result.
    pub fn run(&mut self, new: NewRecipeRunOwned) {
        self.begin("data.recipes.run", |api| async move {
            let begun = api.data().recipes().run(&api.cx(), new).await;
            Ok(begun.map(working).map_err(|error| Refusal::of(&error)))
        });
    }

    /// Runs the recipe on each of many tables and keeps a summary of them.
    pub fn run_each(&mut self, new: NewRecipeSeriesOwned) {
        self.begin("data.recipes.run_each", |api| async move {
            let begun = api.data().recipes().run_each(&api.cx(), new).await;
            Ok(begun.map(working).map_err(|error| Refusal::of(&error)))
        });
    }

    /// Runs the recipe and keeps nothing.
    pub fn try_it(&mut self, new: NewRecipeTryOwned) {
        self.begin("data.recipes.try_recipe", |api| async move {
            let begun = api.data().recipes().try_recipe(&api.cx(), new).await;
            Ok(begun.map_err(|error| Refusal::of(&error)))
        });
    }

    fn begin<F>(&mut self, name: &'static str, call: impl FnOnce(Caller) -> F)
    where
        F: Future<Output = Result<Answered, Failed>> + Send + 'static,
    {
        self.stage = Some(Stage {
            asked: Some(sw_panels::spawn(&self.api, name, call)),
            job: None,
            done: Permille::new(0),
            again: 0.0,
        });
    }

    /// Asks the work to stop; how it ended is told by [Self::poll].
    pub fn stop(&mut self) {
        if let Some(job) = self.stage.as_ref().and_then(|stage| stage.job) {
            self.stops.push(sw_panels::spawn(&self.api, "session.jobs.cancel", |api| async move {
                Ok(api.session().jobs().cancel(&api.cx(), job).await?)
            }));
        }
    }

    /// What the work came to, once it has ended. Never waits; call it once a frame.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Result<RecipeAnswerOwned, Refusal>> {
        self.stops.retain_mut(Promise::is_waiting);
        let now = ctx.input(|input| input.time);
        let mut stage = self.stage.take()?;
        let mut ended = None;
        if let Some(mut asked) = stage.asked.take() {
            if asked.is_waiting() {
                stage.asked = Some(asked);
            } else {
                let answer = asked.take().map(|answer| answer.map_err(|failure| failure.to_string()));
                ended = stage.take(answer, now);
            }
        } else if let Some(job) = stage.job.filter(|_| now >= stage.again) {
            stage.asked = Some(self.ask(job));
        }
        if ended.is_none() {
            self.stage = Some(stage);
            ctx.request_repaint_after(ASK_AGAIN);
        }
        ended
    }

    /// Asks how far `job` is.
    fn ask(&self, job: JobId) -> Promise<Answered, Failed> {
        sw_panels::spawn(&self.api, "data.recipes.tried", |api| async move {
            let tried = api.data().recipes().tried(&api.cx(), job).await;
            Ok(tried.map_err(|error| Refusal::of(&error)))
        })
    }

    /// How far the work is, which is `doing`, with the button `stop` that ends it; nothing while none runs.
    pub fn progress(&mut self, ui: &mut Ui, doing: &str, stop: ActionButton) {
        let Some(stage) = &self.stage else { return };
        ui.muted_label(format!("{doing}: {} %", stage.done.get() / 10));
        let off = stage.job.is_none().then_some("it only begins");
        if ui.add(stop.disabled_because(off)).clicked() {
            self.stop();
        }
    }
}

impl Stage {
    /// Takes the `answer` of a call; what the work came to, where that ended it.
    fn take(&mut self, answer: Option<Result<Answered, String>>, now: f64) -> Option<Answered> {
        match answer {
            Some(Ok(Ok(RecipeAnswerOwned::Working { job, done }))) => {
                // a job is asked at once the first time: a short one has ended by then
                self.again = if self.job.is_some() { now + ASK_AGAIN.as_secs_f64() } else { now };
                (self.job, self.done) = (Some(job), done);
                None
            }
            Some(Ok(answer)) => Some(answer),
            Some(Err(failed)) => Some(Err(Refusal::new(failed))),
            None => Some(Err(Refusal::new("the app gave no answer"))),
        }
    }
}

/// The answer of a run that only began as `job`.
const fn working(job: JobId) -> RecipeAnswerOwned {
    RecipeAnswerOwned::Working { job, done: Permille::new(0) }
}

/// Where the result lies that `answer` tells of.
///
/// # Errors
///
/// It tells of none that is kept.
pub fn kept_at(answer: RecipeAnswerOwned) -> Result<DataPathOwned, String> {
    let RecipeAnswerOwned::Kept(kept) = answer else {
        return Err("the app did not tell of a result that is kept".to_owned());
    };
    let first = kept.paths.into_inner().into_iter().next();
    first.ok_or_else(|| "the steps made no table to keep".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_in_use_is_told_by_the_box_of_the_window() {
        let taken = RecipesErrorOwned::Data { why: DataError::Path { why: PathError::Taken } };
        let told = Refusal::of(&CallError::Api(taken)).beside("Replace the table there");
        assert!(told.contains("Tick \"Replace the table there\""), "{told}");
        assert!(!told.contains('`'), "no parameter of a command: {told}");
        let gone = RecipesErrorOwned::Data { why: DataError::Path { why: PathError::NothingThere } };
        assert!(Refusal::of(&CallError::Api(gone)).beside("Replace").contains("Nothing lies at that path"));
    }
}
