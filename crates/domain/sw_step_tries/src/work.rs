//! A step to run for a try.

use crate::given::Given;
use crate::options::{has, unusable};
use crate::room::{Over, Room, TRY_BYTES_MAX};
use crate::text::said;
use crate::{entries, made, options};
use core::cell::Cell;
use core::ops::ControlFlow;
use eventfull_module_api::{GroupValueOwned, SettingsGroupOwned};
use eventfull_step_api::{StepInfoOwned, StepModuleDyn};
use eventfull_table_api::JobErrorOwned;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data_api::{NewTryOwned, StepRefOwned, StepsErrorOwned, TRY_ROWS_SHOWN_MAX, TryResultOwned};
use sw_modules::{InUse, StartedBy, StepModule, Stopping};
use sw_step_run::{Progress, RunError, StepError};
use ww_si::prefix::Milli;
use ww_si::units::Ratio;
use ww_si::{Fixed, Range};

/// Most cells that a step of the app is given for an answer at once.
const AT_ONCE_CELLS_MAX: u64 = 4_096;
/// Most rows a step may make in a try.
const ROWS_OUT_MAX: u64 = 1_000_000;

/// The job's phase while the program starts.
const STARTING: &str = "starting";
/// The job's phase while the step works.
pub const WORKING: &str = "working";
/// Why a try made nothing whose work ended without an outcome.
const BROKE_OFF: &str = "the step broke off by a fault of its own, not of the table";

/// What a try came to.
pub type Outcome = Result<TryResultOwned, StepsErrorOwned>;

/// What a try came to whose run ended without an outcome.
///
/// # Errors
///
/// Always: it made nothing.
pub fn broke_off() -> Outcome {
    Err(StepsErrorOwned::Step { says_reason: said(BROKE_OFF) })
}

/// Who began a try.
#[derive(Debug, Clone, Copy)]
pub struct Caller {
    pub id: ActorId,
    /// Whose share the try counts to: whoever started it for a script, else itself.
    pub counts_to: ActorId,
    /// A person called by hand: no script.
    pub is_person: bool,
}

impl Caller {
    /// Whether the tries of both are of one share.
    pub fn shares_with(self, other: Self) -> bool {
        self.counts_to == other.counts_to && self.is_person == other.is_person
    }
}

/// Hears how far a step is, and in which phase.
pub type Tell<'a> = &'a dyn Fn(Done, &'static str);

/// How much of a step's work is done, in thousandths: 0 to 1000.
pub type Done = Fixed<Ratio, Milli, u16, Range<0, 1000>>;

/// A step to run.
pub struct Work {
    module: StepModule,
    info: StepInfoOwned,
    step: StepRefOwned,
    given: Given,
    settings: Vec<GroupValueOwned>,
    /// How many first rows of each table are answered.
    rows: usize,
    /// Who a program is started for.
    by: StartedBy,
}

impl Work {
    /// What `new` asks for, checked as far as it goes without the module: a try for whoever is `by`.
    ///
    /// # Errors
    ///
    /// The step is not in use, or the settings or tables cannot go in.
    pub fn new(modules: &InUse, new: NewTryOwned, by: StartedBy) -> Result<Self, StepsErrorOwned> {
        let NewTryOwned { step, inputs, settings, rows } = new;
        let (module, info) = entries::step(modules, &step)?;
        let settings = options::chosen(&entries::groups(module, &info.settings)?, &settings)?;
        let given = Given::new(inputs.into_inner())?;
        given.suits(info)?;
        Ok(Self {
            module: module.clone(),
            info: info.clone(),
            step,
            given,
            settings,
            rows: usize::from(rows.get()).min(TRY_ROWS_SHOWN_MAX),
            by,
        })
    }

    /// Whether its answer is worth waiting for.
    #[must_use]
    pub fn is_short(&self) -> bool {
        !self.module.is_program && self.given.cells() <= AT_ONCE_CELLS_MAX
    }

    /// The module of the step, ready to run it: a program is started for this alone.
    fn started(&self, stopping: &Stopping, tell: Tell<'_>) -> Result<Box<dyn StepModuleDyn>, StepsErrorOwned> {
        tell(Done::bounded(0), if self.module.is_program { STARTING } else { WORKING });
        let module = self.module.start_for(self.by, Arc::clone(stopping));
        let module = module.map_err(|error| {
            if stopping() {
                StepsErrorOwned::Stopped
            } else {
                StepsErrorOwned::NotStarted { says_reason: said(&error.to_string()) }
            }
        })?;
        tell(Done::bounded(0), WORKING);
        Ok(module)
    }

    /// The module of the step, which nothing was asked of yet.
    #[must_use]
    pub fn module(&self) -> &StepModule {
        &self.module
    }

    /// Runs the step, until `stopping` says to stop; `tell` hears how far it is.
    ///
    /// It takes as long as the step does: call it on a thread of its own.
    ///
    /// # Errors
    ///
    /// Why the step made nothing.
    pub fn run(self, room: &Room, stopping: &Stopping, tell: Tell<'_>) -> Outcome {
        let module = self.started(stopping, tell)?;
        let is_too_much = Cell::new(false);
        let pace = |progress: Progress| {
            is_too_much.set(progress.rows_out > ROWS_OUT_MAX);
            if is_too_much.get() || stopping() {
                return ControlFlow::Break(());
            }
            tell(permille(progress), WORKING);
            ControlFlow::Continue(())
        };
        // the module was asked for by these, so it has them
        let groups = entries::groups(&self.module, &self.info.settings).unwrap_or_default();
        let takes = |more| room.takes(more);
        let made = sw_step_run::run_within(&*module, &self.info, &self.given.goes_in(), self.settings, &takes, &pace);
        let made = made.map_err(|error| match room.over() {
            Some(Over::One) => too_much(&format!("{} MiB of memory", TRY_BYTES_MAX.get() >> 20)),
            // others take it
            Some(Over::All) => StepsErrorOwned::Busy,
            None if is_too_much.get() => too_much(&format!("{ROWS_OUT_MAX} rows")),
            // the call of a program that is stopped fails as one of a program that ended does
            None if stopping() => StepsErrorOwned::Stopped,
            None => refused(&error, &groups),
        })?;
        made::answer(self.step, &self.given, &made, self.rows).map_err(|error| refused(&StepError::Table(error), &groups))
    }
}

/// How much of its work the module says is done.
fn permille(progress: Progress) -> Done {
    let done = progress.done.map_or(0, |done| done.get() / 1_000).min(1_000);
    Done::try_new(u16::try_from(done).unwrap_or(1_000)).unwrap_or(Done::bounded(1_000))
}

/// Why a step made nothing that made more than `most`.
fn too_much(most: &str) -> StepsErrorOwned {
    StepsErrorOwned::Step {
        says_reason: said(&format!("it made more than {most}, the most of a try")),
    }
}

/// Why the step of the settings `groups` made nothing. A setting that the step does not have is no name a caller can use: what
/// the module calls so stays among its words.
fn refused(error: &StepError, groups: &[&SettingsGroupOwned]) -> StepsErrorOwned {
    match error {
        StepError::Run(RunError::Stopped) => StepsErrorOwned::Stopped,
        StepError::Run(RunError::Module(JobErrorOwned::Setting { group, field, reason })) if has(groups, group, field) => {
            unusable(group, field, reason)
        }
        _ => StepsErrorOwned::Step { says_reason: said(&error.to_string()) },
    }
}
