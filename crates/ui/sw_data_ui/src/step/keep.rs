//! The result of a step kept in the project (DATA-17): the step runs once more as a recipe of one step, so what is kept
//! names the table it read, the module's version, the settings and what was found, as every recipe's result does.

use super::StepMade;
use core::time::Duration;
use sw_api::sw_api_types::{DataPathOwned, DataRefOwned};
use sw_api::sw_data_api::{NewRecipeRunOwned, RecipeAnswerOwned, RecipeFromOwned};
use sw_api::sw_items::recipe::{RecipeColumnOwned, RecipeInputOwned, RecipeOwned, RecipeStepOwned, RecipeTableOwned};
use sw_api::sw_session_api::JobId;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Promise;
use ww_api::prelude::MaxLen;
use ww_si::{Index, Permille};

/// How often a run is asked how far it is.
const ASK_AGAIN: Duration = Duration::from_millis(150);

/// `text` as a field of a command, or that it is too long for one.
fn short<const MAX: usize>(text: &str) -> Result<MaxLen<String, MAX>, String> {
    MaxLen::new(text.to_owned())
        .map_err(|_too_long| format!("\"{}\" is longer than the {MAX} bytes it may have.", sw_panels::shown_name(text)))
}

/// `list` as a field of a command, or that it has too many.
fn few<T, const MAX: usize>(list: Vec<T>) -> Result<MaxLen<Vec<T>, MAX>, String> {
    let count = list.len();
    MaxLen::new(list).map_err(|_too_many| format!("The step takes {count} columns or tables, and a result keeps {MAX} at most."))
}

/// What `input` took of its table, as an input of a recipe.
fn input_of(input: &super::StepInput) -> Result<RecipeInputOwned, String> {
    let columns = input.columns.iter();
    let columns = columns.map(|(name, need)| Ok(RecipeColumnOwned { name: short(name)?, need: Index::new(*need) }));
    Ok(RecipeInputOwned {
        input: Index::new(input.input),
        table: RecipeTableOwned::OnHand,
        columns: few(columns.collect::<Result<_, String>>()?)?,
    })
}

/// The recipe of the one step that `made` tells of.
///
/// # Errors
///
/// A name or a setting is too long to keep, in a sentence.
pub(super) fn recipe(made: &StepMade) -> Result<RecipeOwned, String> {
    let inputs = made.inputs.iter().map(input_of).collect::<Result<_, String>>()?;
    let step = RecipeStepOwned {
        module: short(&made.by.module)?,
        step: short(&made.by.entry)?,
        says_version: short(&made.by.version)?,
        is_on: true,
        settings: short(&made.settings)?,
        inputs: few(inputs)?,
    };
    Ok(RecipeOwned { note: MaxLen::default(), steps: few(vec![step])? })
}

/// Where a run stands.
enum Stage {
    /// Its start is asked for.
    Sent(Promise<JobId, Failed>),
    /// It runs; `asks` how far it is, and once that is answered the next question waits until `again`.
    Runs {
        job: JobId,
        done: Permille<u16>,
        asks: Option<Promise<RecipeAnswerOwned, Failed>>,
        again: f64,
    },
}

/// A run that keeps the result of a step, one at a time.
pub(super) struct Keeping {
    api: Api,
    stage: Option<Stage>,
    /// Ends asked for, held until they are answered.
    stops: Vec<Promise<(), Failed>>,
}

impl Keeping {
    pub(super) const fn new(api: Api) -> Self {
        Self { api, stage: None, stops: Vec::new() }
    }

    pub(super) const fn is_running(&self) -> bool {
        self.stage.is_some()
    }

    /// How much of the run is done, once it tells.
    pub(super) fn done(&self) -> Option<Permille<u16>> {
        match &self.stage {
            Some(Stage::Runs { done, .. }) => Some(*done),
            _ => None,
        }
    }

    /// Runs `recipe` on `table` and keeps the result at `path`; `replace` takes the place of what lies there.
    pub(super) fn begin(&mut self, recipe: RecipeOwned, table: DataRefOwned, (path, replace): (DataPathOwned, bool)) {
        let new = NewRecipeRunOwned {
            recipe: RecipeFromOwned::Given(recipe),
            table,
            path,
            replace,
            note: MaxLen::default(),
        };
        let sent = sw_panels::spawn(&self.api, "data.recipes.run", |api| async move {
            let begun = api.data().recipes().run(&api.cx(), new).await;
            begun.map_err(|error| Failed::new(error.to_string()))
        });
        self.stage = Some(Stage::Sent(sent));
    }

    /// Asks the run to stop; how it ended is told by [Self::poll].
    pub(super) fn stop(&mut self) {
        if let Some(Stage::Runs { job, .. }) = &self.stage {
            let job = *job;
            self.stops.push(sw_panels::spawn(&self.api, "session.jobs.cancel", |api| async move {
                Ok(api.session().jobs().cancel(&api.cx(), job).await?)
            }));
        }
    }

    /// Where the result lies once the run has ended, or why nothing was kept. Never waits; call it once a frame.
    pub(super) fn poll(&mut self, ctx: &egui::Context) -> Option<Result<DataPathOwned, String>> {
        self.stops.retain_mut(Promise::is_waiting);
        let now = ctx.input(|input| input.time);
        let ended = match self.stage.take()? {
            Stage::Sent(mut sent) => match answer(&mut sent) {
                None => Err(Stage::Sent(sent)),
                Some(Ok(job)) => Err(Stage::Runs { job, done: Permille::new(0), asks: None, again: now }),
                Some(Err(why)) => Ok(Err(why)),
            },
            Stage::Runs { job, done, asks: Some(mut asked), again } => match answer(&mut asked) {
                None => Err(Stage::Runs { job, done, asks: Some(asked), again }),
                Some(Ok(RecipeAnswerOwned::Working { done, .. })) => {
                    let again = now + ASK_AGAIN.as_secs_f64();
                    Err(Stage::Runs { job, done, asks: None, again })
                }
                Some(answered) => Ok(answered.and_then(kept)),
            },
            Stage::Runs { job, done, asks: None, again } => {
                let asks = (now >= again).then(|| self.ask(job));
                Err(Stage::Runs { job, done, asks, again })
            }
        };
        match ended {
            Ok(ended) => Some(ended),
            Err(goes_on) => {
                self.stage = Some(goes_on);
                ctx.request_repaint_after(ASK_AGAIN);
                None
            }
        }
    }

    /// Asks how far `job` is.
    fn ask(&self, job: JobId) -> Promise<RecipeAnswerOwned, Failed> {
        sw_panels::spawn(&self.api, "data.recipes.tried", |api| async move {
            let tried = api.data().recipes().tried(&api.cx(), job).await;
            tried.map_err(|error| Failed::new(error.to_string()))
        })
    }
}

/// Where the result lies that `answer` tells of.
fn kept(answer: RecipeAnswerOwned) -> Result<DataPathOwned, String> {
    let RecipeAnswerOwned::Kept(kept) = answer else {
        return Err("the app did not tell of a result that is kept".to_owned());
    };
    let first = kept.paths.into_inner().into_iter().next();
    first.ok_or_else(|| "the step made no table to keep".to_owned())
}

/// The answer of `promise`, once it is there.
fn answer<T: Send + 'static>(promise: &mut Promise<T, Failed>) -> Option<Result<T, String>> {
    if promise.is_waiting() {
        return None;
    }
    promise.take().map(|answer| answer.map_err(|failure| failure.to_string()))
}
