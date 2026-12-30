//! `data.recipes`: steps in their order, kept in the project, tried and run (DATA-20).
//!
//! [sw_recipes] keeps, checks and runs them. Here are who may, on which project, and the job of a run, which has its place
//! among the tries of steps.

use crate::host::{DataHost, DataSession};
use crate::import::InSession;
use crate::shown::{self, KEEPING_A_RECIPE, RUNNING_A_RECIPE as RUNNING, RUNNING_ON_EACH};
use crate::steps::{AT_ONCE_WAIT_MAX, Tried, not_begun, stands};
use crate::tables::{self, TABLE_TASK};
use core::ops::ControlFlow;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind, DataPathOwned, DataRefOwned, Effects};
use sw_calls::BindingKey;
use sw_calls::caller;
use sw_calls::{SENDS_NOW, carried};
use sw_capture::eventfull_store::Store;
use sw_data::seen::Mark;
use sw_data_api::{
    DataError, NewRecipeRunOwned, NewRecipeSeriesOwned, NewRecipeTryOwned, PathError, RecipeAnswerOwned, RecipeFromOwned, RecipeMadeOwned,
    RecipesErrorOwned, TRY_ROWS_SHOWN_MAX,
};
use sw_data_jobs::JobSession;
use sw_data_jobs::{NewTry, Stands, caller_of};
use sw_imports::ImportHost;
use sw_items::recipe::RecipeOwned;
use sw_modules::{InUse, StartedBy, Stopping};
use sw_recipes::{Lies, NewResult, NewSeries, Ready, Runs, SeriesKept, SeriesRuns, series_paths};
use sw_scripts::ScriptedSession;
use sw_session_api::JobId;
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
pub type Outcome = Result<RecipeAnswerOwned, RecipesErrorOwned>;

const TRYING: &str = "data.recipes.try_recipe";
/// The name of the work of either, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-recipe";
/// Why the job failed; the words of a module are in `data.recipes.tried` alone.
pub(crate) const FAILED: &str = "the recipe made nothing: `data.recipes.tried` says why";
/// What a run says of its work once its steps ran.
const KEEPING: &str = "writing the result";
const BROKE_OFF: &str = "the recipe broke off, which is a fault of the app or of a module";

/// Whether the command at `path` runs a recipe, and so may start a program with the data.
pub fn is_one(path: &str) -> bool {
    path == TRYING || path == RUNNING || path == RUNNING_ON_EACH
}

/// To which modules with the network the recipe of the call at `path` with `args` gives data of `session`, as the name its
/// leave has: empty for none, `None` for a call that runs no recipe. One that cannot be read may go to any.
pub fn sent_to<'a, H: DataHost>(
    process: &H,
    session: Option<&H::Session>,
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
pub fn judged(effects: Effects, sent_to: Option<&str>) -> Effects {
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
fn modules_named(session: Option<&impl DataSession>, args: &str) -> Option<BTreeSet<String>> {
    let args: Value = serde_json::from_str(args).ok()?;
    let from = args.get("new")?.get("recipe")?;
    if let Some(at) = from.get("Kept") {
        return Some(modules_kept(session?, at.get("path")?.as_str()?));
    }
    modules_given(from.get("Given")?)
}

/// The modules of the steps that are on in the recipe at `path`: none where none lies there, as that runs nothing. One put
/// there meanwhile is compared again before it runs.
fn modules_kept(session: &impl DataSession, path: &str) -> BTreeSet<String> {
    let recipe = sw_recipes::get(session.tapes().captures().store(), path).ok();
    let steps = recipe.iter().flat_map(|recipe| recipe.steps.iter()).filter(|step| step.is_on);
    steps.map(|step| step.module.as_str().to_owned()).collect()
}

/// The modules of the steps that are on in `recipe`, given with the call.
fn modules_given(recipe: &Value) -> Option<BTreeSet<String>> {
    let steps = recipe.get("steps")?.as_array()?.iter();
    let steps = steps.filter(|step| step.get("is_on").and_then(Value::as_bool) != Some(false));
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

/// The path `at` names in the project; no other place has recipes or tables yet.
fn in_project(at: DataRefOwned) -> Result<String, RecipesErrorOwned> {
    tables::in_project(&at).map_err(|why| RecipesErrorOwned::Data { why })?;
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

/// `error` of what lies at a path, as `data.recipes` answers it.
fn of_data(error: CallError<DataError>) -> CallError<RecipesErrorOwned> {
    error.map_api(|why| RecipesErrorOwned::Data { why })
}

/// Takes what let the call of `key` run, also where that goes no further, so that no later one finds it. It has to be for what
/// is `seen` to lie where the result goes, and for a call that `sends` its data away if this one does.
fn check_leave(process: &impl DataHost, key: &BindingKey, seen: Option<&Mark>, sends: bool) -> Reply<()> {
    let mut lets = seen.map_or_else(Vec::new, |seen| seen.as_bytes().to_vec());
    lets.extend_from_slice(carried(sends));
    let left = process.leaves().take_like(key, &lets, &[]);
    if seen.is_some_and(|seen| !left.as_ref().is_some_and(|left| left.is_on(seen))) {
        let why = DataError::Path { why: PathError::Changed };
        return Err(CallError::Api(RecipesErrorOwned::Data { why }));
    }
    if sends && !left.is_some_and(|left| left.carries(&lets)) {
        return Err(Error::denied(SENDS_NOW.to_owned()).into());
    }
    Ok(())
}

/// A recipe that its caller may run.
struct LetRun<S, T> {
    session: Arc<S>,
    me: ActorInfoOwned,
    ready: Ready,
    /// What it runs on: the path of its table, or of each.
    on: T,
    by: StartedBy,
}

/// The area `data.recipes` of a caller.
pub struct RecipesLevel<'a, H> {
    process: &'a Arc<H>,
}

impl<'a, H: DataHost> RecipesLevel<'a, H> {
    pub(crate) fn new(process: &'a Arc<H>) -> Self {
        Self { process }
    }

    /// Runs `work` on the project of the caller of `cx` where it may wait for the disk.
    async fn on_disk<T: Send + 'static>(
        &self,
        cx: &CallContext,
        work: impl FnOnce(&Store) -> Result<T, RecipesErrorOwned> + Send + 'static,
    ) -> Reply<T> {
        let session = self.process.session_of(cx)?;
        let store = Arc::clone(session.tapes().captures().store());
        blocking(&**session.tasks(), TABLE_TASK, move || work(&store)).await?.map_err(CallError::Api)
    }

    /// The recipe `from` names, once the caller of `cx` may run it by the command `path` on what `on` gives, its result in the
    /// place of what was `seen`.
    fn let_run<T>(
        &self,
        cx: &CallContext,
        (path, seen): (&str, Option<&Mark>),
        (from, on): (RecipeFromOwned, impl FnOnce() -> Result<T, RecipesErrorOwned>),
    ) -> Reply<LetRun<H::Session, T>> {
        let me = caller(self.process.actors(), cx)?;
        let session = self.process.session_of(cx)?;
        let store = Arc::clone(session.tapes().captures().store());
        let modules = self.process.modules_in_use();
        let ready = recipe(&store, from).and_then(|(recipe, at)| Ready::new(&modules, recipe, at));
        let ids: BTreeSet<&str> = ready.iter().flat_map(|ready| ready.modules()).map(|module| module.id.as_str()).collect();
        let sent_to = with_network(&modules, |id| ids.contains(id));
        let key = BindingKey::of(cx, Access::Call, path).with_module(&sent_to);
        let is_let = check_leave(&**self.process, &key, seen, !sent_to.is_empty());
        let ready = ready.map_err(CallError::Api)?;
        let on = on().map_err(CallError::Api)?;
        is_let?;
        let by = if me.kind == ActorKind::Person {
            StartedBy::Person
        } else {
            StartedBy::Other
        };
        Ok(LetRun { session, me, ready, on, by })
    }

    /// The job of the command `command` for `caller`.
    fn new_try<'n>(command: &'static str, caller: Caller, goes_on: &'n (dyn Fn(ActorId) -> bool + Sync)) -> NewTry<'n> {
        NewTry { command, task: TASK, caller, goes_on }
    }

    /// The work of what is `let_run` for `caller`: its steps, then `then` with what they came to.
    fn work(
        &self,
        let_run: LetRun<H::Session, String>,
        caller: Caller,
        then: impl FnOnce(&InProject<H>, sw_recipes::Ran, &Stopping) -> Outcome + Send + 'static,
    ) -> impl FnOnce(&Stopping, Tell<'_>) -> Tried + Send + 'static {
        let LetRun { session, ready, on: table, by, .. } = let_run;
        let memory = self.process.desk().tries.memory();
        let project = InProject::new(self.process, session);
        move |stopping, tell| {
            let stopping = project.stopping(stopping);
            let room = Room::new(&memory, caller);
            let runs = Runs { store: &project.store, table: &table, by, room: &room };
            let ran = ready.run(&runs, &stopping, tell);
            Tried::Recipe(ran.and_then(|ran| {
                tell(Done::bounded(1_000), KEEPING);
                then(&project, ran, &stopping)
            }))
        }
    }

    /// The work of the run of `series` that is `let_run` for `caller`: its tables one after the other.
    fn series_work(
        &self,
        let_run: LetRun<H::Session, ()>,
        series: NewSeries,
        caller: Caller,
    ) -> impl FnOnce(&Stopping, Tell<'_>) -> Tried + Send + 'static {
        let LetRun { session, ready, by, .. } = let_run;
        let memory = self.process.desk().tries.memory();
        let project = InProject::new(self.process, session);
        move |stopping, tell| {
            let stopping = project.stopping(stopping);
            let runs = SeriesRuns {
                store: &project.store,
                by,
                memory: &memory,
                caller,
                may_keep: &|| project.is_open() && project.host.goes_on(caller.id),
            };
            let host = Arc::clone(&project.host);
            let kept = series.run(&ready, &runs, &move || host.room(), &stopping, tell);
            Tried::Recipe(kept.map(|SeriesKept { answer, paths }| {
                paths.iter().for_each(|path| project.host.listed(path));
                RecipeAnswerOwned::Series(answer)
            }))
        }
    }
}

/// The project a recipe runs in, as it was when it began.
struct InProject<H: DataHost> {
    store: Arc<Store>,
    host: Arc<InSession<H>>,
}

impl<H: DataHost> InProject<H> {
    /// The project that `session` has now.
    fn new(process: &Arc<H>, session: Arc<H::Session>) -> Self {
        let host = Arc::new(InSession::new(process, session));
        Self { store: host.store(), host }
    }

    /// What stops work that `asked` stops: a project that closed takes no result.
    fn stopping(&self, asked: &Stopping) -> Stopping {
        let (asked, own) = (Arc::clone(asked), Self { store: Arc::clone(&self.store), host: Arc::clone(&self.host) });
        Arc::new(move || asked() || !own.is_open())
    }

    /// Whether the session still has it.
    fn is_open(&self) -> bool {
        Arc::ptr_eq(&self.host.store(), &self.store)
    }
}

impl<H: DataHost> sw_data_api::Recipes for RecipesLevel<'_, H> {
    async fn get(&self, cx: &CallContext, at: DataRefOwned) -> Reply<RecipeOwned> {
        self.on_disk(cx, move |store| sw_recipes::get(store, &in_project(at)?)).await
    }

    async fn put(&self, cx: &CallContext, path: DataPathOwned, recipe: RecipeOwned, replace: bool) -> Reply<()> {
        let me = caller(self.process.actors(), cx)?;
        let session = self.process.session_of(cx)?;
        let by = InSession::new(self.process, Arc::clone(&session)).maker(me.id).by;
        let modules = self.process.modules_in_use();
        let at = path.0.as_str().to_owned();
        let seen = if replace {
            shown::held(&**self.process, cx, &*session, (KEEPING_A_RECIPE, &at)).await.map_err(of_data)?
        } else {
            None
        };
        self.on_disk(cx, move |store| sw_recipes::put(store, (&at, replace, seen), &recipe, &modules, by))
            .await?;
        crate::tables::changed(&*session, path.0.as_str());
        Ok(())
    }

    async fn try_recipe(&self, cx: &CallContext, new: NewRecipeTryOwned) -> Reply<RecipeAnswerOwned> {
        let let_run = self.let_run(cx, (TRYING, None), (new.recipe, || in_project(new.table)))?;
        let (process, session) = (self.process, Arc::clone(&let_run.session));
        let is_awaited = !let_run.ready.starts_a_program();
        let rows = usize::from(new.rows.get()).min(TRY_ROWS_SHOWN_MAX);
        let caller = caller_of(process.actors(), &let_run.me);
        let goes_on = |actor| process.actors().goes_on(actor);
        let new = Self::new_try(TRYING, caller, &goes_on);
        let work = self.work(let_run, caller, move |_, ran, _| ran.tried(rows).map(RecipeAnswerOwned::Tried));
        let stands = if is_awaited {
            let late = process.clock().sleep_until(process.clock().now() + AT_ONCE_WAIT_MAX);
            process.desk().tries.begin_short(&session, &new, late, work).await
        } else {
            process.desk().tries.begin(&session, &new, work)
        };
        answer(stands.map_err(|error| not_begun(&error, RecipesErrorOwned::Busy))?)
    }

    async fn run(&self, cx: &CallContext, new: NewRecipeRunOwned) -> Reply<JobId> {
        let (process, session) = (self.process, self.process.session_of(cx)?);
        let seen = if new.replace {
            let path = new.path.0.to_string();
            let look = move |store: &Store| Lies::at(store, &path);
            shown::looked_at(&**process, cx, &*session, look).await.map_err(of_data)?
        } else {
            None
        };
        let let_run = self.let_run(cx, (RUNNING, seen.as_ref().map(Lies::mark)), (new.recipe, || in_project(new.table)))?;
        let result = NewResult {
            path: new.path.0.into_inner(),
            replace: new.replace,
            seen,
            note: new.note.into_inner(),
            maker: InSession::new(process, Arc::clone(&session)).maker(let_run.me.id),
        };
        let caller = caller_of(process.actors(), &let_run.me);
        let goes_on = |actor| process.actors().goes_on(actor);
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
        process
            .desk()
            .tries
            .begin_job(&session, &new, work)
            .map_err(|error| not_begun(&error, RecipesErrorOwned::Busy))
    }

    async fn run_each(&self, cx: &CallContext, new: NewRecipeSeriesOwned) -> Reply<JobId> {
        let (process, session) = (self.process, self.process.session_of(cx)?);
        let tables = new.tables.into_inner().into_iter().map(in_project).collect::<Result<Vec<_>, _>>();
        let tables = tables.map_err(CallError::Api)?;
        let results = new.results.map(|folder| folder.0.into_inner());
        let seen = if new.replace {
            let paths = series_paths(new.path.0.as_str(), results.as_deref(), tables.iter().map(String::as_str));
            shown::looked_at(&**process, cx, &*session, move |store: &Store| Lies::all_at(store, paths))
                .await
                .map_err(of_data)?
        } else {
            None
        };
        let let_run = self.let_run(cx, (RUNNING_ON_EACH, seen.as_ref().map(Lies::mark)), (new.recipe, || Ok(())))?;
        let series = NewSeries {
            tables,
            path: new.path.0.into_inner(),
            results,
            replace: new.replace,
            seen,
            note: new.note.into_inner(),
            matching: new.matching,
            maker: InSession::new(process, Arc::clone(&session)).maker(let_run.me.id),
        };
        // told now, not after the steps ran
        let store = Arc::clone(session.tapes().captures().store());
        series.check(&store, &let_run.ready).map_err(CallError::Api)?;
        let caller = caller_of(process.actors(), &let_run.me);
        let goes_on = |actor| process.actors().goes_on(actor);
        let new = Self::new_try(RUNNING_ON_EACH, caller, &goes_on);
        process
            .desk()
            .tries
            .begin_job(&session, &new, self.series_work(let_run, series, caller))
            .map_err(|error| not_begun(&error, RecipesErrorOwned::Busy))
    }

    async fn tried(&self, cx: &CallContext, job: JobId) -> Reply<RecipeAnswerOwned> {
        answer(stands(&**self.process, cx, job, RecipesErrorOwned::UnknownTry)?)
    }

    async fn made(&self, cx: &CallContext, at: DataRefOwned, from: Option<Index<Item, u32>>) -> Reply<RecipeMadeOwned> {
        let modules = self.process.modules_in_use();
        self.on_disk(cx, move |store| {
            let path = in_project(at)?;
            let mut made = sw_recipes::made(store, &path, from)?;
            sw_recipes::add_lack(&mut made.stale, store, &modules, &path);
            Ok(made)
        })
        .await
    }
}
