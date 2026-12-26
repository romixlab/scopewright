//! `data.recipes`: steps in their order, kept in the project, tried and run (DATA-20).
//!
//! [sw_recipes] keeps, checks and runs them. Here are who may, on which project, and the job of a run, which has its place
//! among the tries of steps.

use crate::data_import::InSession;
use crate::data_steps::{AT_ONCE_WAIT_MAX, Tried, is_let};
use crate::data_tables::{TABLE_TASK, check_place};
use crate::gate::BindingKey;
use crate::process::Process;
use crate::sending::SENDS_NOW;
use crate::state::Session;
use core::ops::ControlFlow;
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_actors::{FarRefusal, Refusal};
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind, DataPathOwned, DataRefOwned, Effects};
use sw_capture::eventfull_store::Store;
use sw_data_api::{
    NewRecipeRunOwned, NewRecipeTryOwned, RecipeAnswerOwned, RecipeFromOwned, RecipeMadeOwned, RecipesErrorOwned, TRY_ROWS_SHOWN_MAX,
};
use sw_data_jobs::{NewTry, NotBegun, Stands, caller_of};
use sw_imports::ImportHost;
use sw_items::recipe::RecipeOwned;
use sw_modules::{InUse, StartedBy, Stopping};
use sw_recipes::{NewResult, Ready, Runs};
use sw_session_api::JobId;
use sw_session_host::calls::connection;
use sw_session_host::host::blocking;
use sw_step_tries::{Caller, Done, Room, Tell};
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Item;

/// What a command on recipes answers.
type Reply<T> = Result<T, CallError<RecipesErrorOwned>>;
/// What a try or a run comes to.
pub(crate) type Outcome = Result<RecipeAnswerOwned, RecipesErrorOwned>;

const TRYING: &str = "data.recipes.try_recipe";
const RUNNING: &str = "data.recipes.run";
/// The name of the work of either, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-recipe";
/// Why the job failed; the words of a module are in `data.recipes.tried` alone.
pub(crate) const FAILED: &str = "the recipe made nothing: `data.recipes.tried` says why";
/// What a run says of its work once its steps ran.
const KEEPING: &str = "writing the result";
const BROKE_OFF: &str = "the recipe broke off, which is a fault of the app or of a module";

/// Whether the command at `path` runs a recipe, and so may start a program with the data.
pub(crate) fn is_one(path: &str) -> bool {
    path == TRYING || path == RUNNING
}

/// To which modules with the network the recipe of the call at `path` with `args` gives data of `session`, as the name its
/// leave has: empty for none, `None` for a call that runs no recipe. One that cannot be read may go to any.
pub(crate) fn sent_to<'a>(
    process: &Process,
    session: Option<&Session>,
    path: &str,
    args: impl FnOnce() -> Option<Cow<'a, str>>,
) -> Option<String> {
    is_one(path).then(|| {
        let modules = process.modules_in_use();
        let named = args().and_then(|args| modules_named(session, &args));
        with_network(&modules, |id| named.as_ref().is_none_or(|named| named.contains(id)))
    })
}

/// `effects`, and outbound where a recipe sends data to the modules `sent_to`.
pub(crate) fn judged(effects: Effects, sent_to: Option<&str>) -> Effects {
    if sent_to.is_some_and(|modules| !modules.is_empty()) {
        effects.union(Effects::OUTBOUND)
    } else {
        effects
    }
}

/// The ids of the modules of steps in use that have the network and that `is_meant` takes, a line each, always in one order.
fn with_network(modules: &InUse, is_meant: impl Fn(&str) -> bool) -> String {
    let all = modules.steps.iter().filter(|module| module.has_network && is_meant(&module.id));
    let ids: BTreeSet<&str> = all.map(|module| module.id.as_str()).collect();
    ids.into_iter().collect::<Vec<_>>().join("\n")
}

/// The modules whose steps the recipe that `args` name would run; `None` where they do not say it.
fn modules_named(session: Option<&Session>, args: &str) -> Option<BTreeSet<String>> {
    let args: serde_json::Value = serde_json::from_str(args).ok()?;
    let from = args.get("new")?.get("recipe")?;
    if let Some(at) = from.get("Kept") {
        let store = Arc::clone(session?.tapes().captures().store());
        // one that is not there runs nothing, and one put there meanwhile is compared again before it runs
        let recipe = sw_recipes::get(&store, at.get("path")?.as_str()?).ok();
        let steps = recipe.iter().flat_map(|recipe| recipe.steps.iter()).filter(|step| step.is_on);
        return Some(steps.map(|step| step.module.as_str().to_owned()).collect());
    }
    let steps = from.get("Given")?.get("steps")?.as_array()?.iter();
    let steps = steps.filter(|step| step.get("is_on").and_then(serde_json::Value::as_bool) != Some(false));
    steps.map(|step| Some(step.get("module")?.as_str()?.to_owned())).collect()
}

/// Where a try or a run stands, as `data.recipes` answers it.
fn answer(stands: Stands<Tried>) -> Reply<RecipeAnswerOwned> {
    match stands {
        Stands::Working(job, done) => Ok(RecipeAnswerOwned::Working { job, done }),
        Stands::Came(Tried::Recipe(outcome)) => outcome.map_err(CallError::Api),
        Stands::Came(Tried::BrokeOff) => {
            let why = MaxLen::new(BROKE_OFF.to_owned()).expect("a short sentence");
            Err(CallError::Api(RecipesErrorOwned::NotKept { why }))
        }
        // `data.steps.tried` answers that one
        Stands::Came(Tried::Step(_)) => Err(CallError::Api(RecipesErrorOwned::UnknownTry)),
    }
}

fn not_begun(error: &NotBegun) -> CallError<RecipesErrorOwned> {
    match error {
        NotBegun::Busy => CallError::Api(RecipesErrorOwned::Busy),
        NotBegun::Stopped => Error::denied(Refusal::Stopped.to_string()).into(),
        NotBegun::Thread(_) => Error::unavailable(error.to_string()).into(),
    }
}

/// The path `at` names in the project; no other place has recipes or tables yet.
fn in_project(at: DataRefOwned) -> Result<String, RecipesErrorOwned> {
    check_place(&at).map_err(|why| RecipesErrorOwned::Data { why })?;
    Ok(at.path.0.into_inner())
}

/// The recipe `from` names, and where it lies.
fn recipe(store: &Store, from: RecipeFromOwned) -> Result<(RecipeOwned, Option<String>), RecipesErrorOwned> {
    match from {
        RecipeFromOwned::Kept(at) => {
            let path = in_project(at)?;
            let recipe = sw_recipes::get(store, &path)?;
            Ok((recipe, Some(path)))
        }
        RecipeFromOwned::Given(recipe) => Ok((recipe, None)),
        RecipeFromOwned::Unknown(_) => Err(RecipesErrorOwned::NoRecipe),
    }
}

/// A recipe that its caller may run.
struct LetRun {
    session: Arc<Session>,
    me: ActorInfoOwned,
    ready: Ready,
    /// The path of the table it runs on.
    table: String,
    by: StartedBy,
}

/// The area `data.recipes` of a caller.
pub struct RecipesLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> RecipesLevel<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// Who the caller of `cx` is.
    fn me(&self, cx: &CallContext) -> Reply<ActorInfoOwned> {
        let me = self.process.actors.me(connection(cx));
        Ok(me.map_err(|unknown| Error::denied(unknown.to_string()))?)
    }

    /// Runs `work` on the project of the caller of `cx` where it may wait for the disk.
    async fn on_disk<T: Send + 'static>(
        &self,
        cx: &CallContext,
        work: impl FnOnce(&Store) -> Result<T, RecipesErrorOwned> + Send + 'static,
    ) -> Reply<T> {
        let session = self.process.session(cx)?;
        let store = Arc::clone(session.tapes().captures().store());
        blocking(&*session.tasks, TABLE_TASK, move || work(&store)).await?.map_err(CallError::Api)
    }

    /// The recipe `from` names, once the caller of `cx` may run it by the command `path` on `table`.
    fn let_run(&self, cx: &CallContext, path: &str, (from, table): (RecipeFromOwned, DataRefOwned)) -> Reply<LetRun> {
        let me = self.me(cx)?;
        let session = self.process.session(cx)?;
        let store = Arc::clone(session.tapes().captures().store());
        let modules = self.process.modules_in_use();
        let ready = recipe(&store, from).and_then(|(recipe, at)| Ready::new(&modules, recipe, at));
        let ids: BTreeSet<&str> = ready.iter().flat_map(|ready| ready.modules()).map(|module| module.id.as_str()).collect();
        let sent_to = with_network(&modules, |id| ids.contains(id));
        let key = BindingKey::of(cx, Access::Call, path).with_module(&sent_to);
        // taken for every call, so that no later one finds the leave of one that went no further
        let is_judged_so = is_let(self.process, &key, !sent_to.is_empty());
        let ready = ready.map_err(CallError::Api)?;
        let table = in_project(table).map_err(CallError::Api)?;
        if ready.starts_a_program() && self.process.actors.is_far(connection(cx)) {
            return Err(Error::denied(FarRefusal::StartsAProgram.to_string()).into());
        }
        if !sent_to.is_empty() && !is_judged_so {
            return Err(Error::denied(SENDS_NOW.to_owned()).into());
        }
        let by = if me.kind == ActorKind::Person {
            StartedBy::Person
        } else {
            StartedBy::Other
        };
        Ok(LetRun { session, me, ready, table, by })
    }

    /// The job of the command `command` for `caller`.
    fn new_try<'n>(command: &'static str, caller: Caller, goes_on: &'n (dyn Fn(ActorId) -> bool + Sync)) -> NewTry<'n> {
        NewTry { command, task: TASK, caller, goes_on }
    }

    /// The work of what is `let_run` for `caller`: its steps, then `then` with what they came to.
    fn work(
        &self,
        let_run: LetRun,
        caller: Caller,
        then: impl FnOnce(&InProject, sw_recipes::Ran, &Stopping) -> Outcome + Send + 'static,
    ) -> impl FnOnce(&Stopping, Tell<'_>) -> Tried + Send + 'static {
        let LetRun { session, ready, table, by, .. } = let_run;
        let memory = self.process.tries.memory();
        let host = Arc::new(InSession::new(self.process, session));
        let project = InProject { store: host.store(), host };
        move |stopping, tell| {
            let (asked, own) = (Arc::clone(stopping), project.clone());
            // a project that closed takes no result
            let stopping: Stopping = Arc::new(move || asked() || !own.is_open());
            let room = Room::new(&memory, caller);
            let runs = Runs { store: &project.store, table: &table, by, room: &room };
            let ran = ready.run(&runs, &stopping, tell);
            Tried::Recipe(ran.and_then(|ran| {
                tell(Done::bounded(1_000), KEEPING);
                then(&project, ran, &stopping)
            }))
        }
    }
}

/// The project a recipe runs in, as it was when it began.
#[derive(Clone)]
struct InProject {
    store: Arc<Store>,
    host: Arc<InSession>,
}

impl InProject {
    /// Whether the session still has it.
    fn is_open(&self) -> bool {
        Arc::ptr_eq(&self.host.store(), &self.store)
    }
}

impl sw_data_api::Recipes for RecipesLevel<'_> {
    async fn get(&self, cx: &CallContext, at: DataRefOwned) -> Reply<RecipeOwned> {
        self.on_disk(cx, move |store| sw_recipes::get(store, &in_project(at)?)).await
    }

    async fn put(&self, cx: &CallContext, path: DataPathOwned, recipe: RecipeOwned, replace: bool) -> Reply<()> {
        let me = self.me(cx)?;
        let session = self.process.session(cx)?;
        let by = InSession::new(self.process, Arc::clone(&session)).maker(me.id).by;
        let modules = self.process.modules_in_use();
        let at = path.0.as_str().to_owned();
        self.on_disk(cx, move |store| sw_recipes::put(store, (&at, replace), &recipe, &modules, by)).await?;
        crate::data_tables::changed(&session, path.0.as_str());
        Ok(())
    }

    async fn try_recipe(&self, cx: &CallContext, new: NewRecipeTryOwned) -> Reply<RecipeAnswerOwned> {
        let let_run = self.let_run(cx, TRYING, (new.recipe, new.table))?;
        let (process, session) = (self.process, Arc::clone(&let_run.session));
        let is_awaited = !let_run.ready.starts_a_program();
        let rows = usize::from(new.rows.get()).min(TRY_ROWS_SHOWN_MAX);
        let caller = caller_of(&process.actors, &let_run.me);
        let goes_on = |actor| process.actors.goes_on(actor);
        let new = Self::new_try(TRYING, caller, &goes_on);
        let work = self.work(let_run, caller, move |_, ran, _| ran.tried(rows).map(RecipeAnswerOwned::Tried));
        let stands = if is_awaited {
            let late = process.clock.sleep_until(process.clock.now() + AT_ONCE_WAIT_MAX);
            process.tries.begin_short(&session, &new, late, work).await
        } else {
            process.tries.begin(&session, &new, work)
        };
        answer(stands.map_err(|error| not_begun(&error))?)
    }

    async fn run(&self, cx: &CallContext, new: NewRecipeRunOwned) -> Reply<JobId> {
        let let_run = self.let_run(cx, RUNNING, (new.recipe, new.table))?;
        let (process, session) = (self.process, Arc::clone(&let_run.session));
        let result = NewResult {
            path: new.path.0.into_inner(),
            replace: new.replace,
            note: new.note.into_inner(),
            maker: InSession::new(process, Arc::clone(&session)).maker(let_run.me.id),
        };
        let caller = caller_of(&process.actors, &let_run.me);
        let goes_on = |actor| process.actors.goes_on(actor);
        let new = Self::new_try(RUNNING, caller, &goes_on);
        // told now, not after the steps ran
        let store = Arc::clone(session.tapes().captures().store());
        sw_data::tables::check_new(&store, &result.path, result.replace).map_err(|why| CallError::Api(RecipesErrorOwned::Data { why }))?;
        let work = self.work(let_run, caller, move |project, ran, stopping| {
            let host = Arc::clone(&project.host);
            let mut go = || {
                if stopping() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            };
            let kept = ran.keep(&project.store, result, &move || host.room(), &mut go)?;
            kept.iter().for_each(|kept| project.host.listed(&kept.path));
            Ok(RecipeAnswerOwned::Kept(sw_recipes::stored(&kept)))
        });
        process.tries.begin_job(&session, &new, work).map_err(|error| not_begun(&error))
    }

    async fn tried(&self, cx: &CallContext, job: JobId) -> Reply<RecipeAnswerOwned> {
        let me = self.me(cx)?;
        let session = self.process.session(cx)?;
        let stands = self.process.tries.answer(&session, job, &me);
        answer(stands.ok_or(CallError::Api(RecipesErrorOwned::UnknownTry))?)
    }

    async fn made(&self, cx: &CallContext, at: DataRefOwned, from: Option<Index<Item, u32>>) -> Reply<RecipeMadeOwned> {
        self.on_disk(cx, move |store| sw_recipes::made(store, &in_project(at)?, from)).await
    }
}
