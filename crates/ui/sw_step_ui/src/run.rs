//! A run of a step on a thread of its own: what it is asked, how far it is, and what it ends with.
//!
//! One run goes at a time. The newest question takes the place of it: the run is told to stop, and the new one follows.

use super::columns::{Given, given_at};
use super::layers::{self, Layers};
use super::tables::{TableId, Tables};
use core::ops::ControlFlow;
use eventfull_dataset::RowCount;
use eventfull_module_api::GroupValueOwned;
use eventfull_step_api::{StepInfoOwned, StepModuleDyn};
use eventfull_table_api::{JobErrorOwned, NoteOwned, Place};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use sw_modules::{StartedBy, StepModule, Stopping};
use sw_plot_ui::{Reader, Reading};
use sw_step_run::{GoesIn, Made, Progress, RunError, StepError};

/// The progress of a run that said none.
const UNKNOWN: u32 = u32::MAX;
/// The whole of a work, in the millionths a module counts it in.
const WHOLE: f32 = 1e6;

/// The step and its tables, the same for every run until a table comes, goes or is another one.
pub(super) struct Subject {
    pub(super) tables: Tables,
    pub(super) module: StepModule,
    pub(super) info: StepInfoOwned,
}

/// What a run is asked. The same question has the same answer.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Question {
    pub(super) given: Vec<Given>,
    pub(super) settings: Vec<GroupValueOwned>,
    /// How many rows each table that goes in has: a table that grows is another question.
    pub(super) rows: Vec<RowCount>,
}

impl Question {
    /// Whether only rows came since `other`.
    pub(super) fn is_grown_from(&self, other: &Self) -> bool {
        self.given == other.given && self.settings == other.settings && self.rows != other.rows
    }
}

/// What a fault is about, where it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum About {
    /// A setting, by the id of its group and its field.
    Setting { group: String, field: String },
    /// The column of a need of an input, in one of its tables.
    Need { input: u16, table: TableId, need: u16 },
    /// A table of an input.
    Table { input: u16, table: TableId },
    /// The step as a whole.
    Step,
}

/// Why a run made nothing, in words for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Fault {
    pub(super) about: About,
    pub(super) text: String,
}

impl Fault {
    /// One of the step as a whole.
    pub(super) fn of_step(text: &str) -> Self {
        Self { about: About::Step, text: sw_recipe_ui::said(text) }
    }
}

/// What a run made, and how it is drawn.
pub(super) struct Done {
    pub(super) made: Arc<Made>,
    /// What the step said before it began.
    pub(super) forewarned: Vec<NoteOwned>,
    pub(super) layers: Layers,
}

/// How a run ended.
pub(super) enum End {
    Done(Box<Done>),
    Failed(Fault),
    /// It was told to stop.
    Stopped,
}

/// The end of a run, what it ran on and what it was asked.
pub(super) struct Answer {
    pub(super) subject: Arc<Subject>,
    pub(super) question: Arc<Question>,
    pub(super) end: End,
}

/// What the view and the thread of a run tell each other.
struct Signs {
    is_stopped: AtomicBool,
    /// Millionths of the most work there can be, or [UNKNOWN].
    done: AtomicU32,
}

impl Signs {
    const fn new() -> Self {
        Self {
            is_stopped: AtomicBool::new(false),
            done: AtomicU32::new(UNKNOWN),
        }
    }

    /// Takes the progress of the run; whether it goes on.
    fn pace(&self, progress: Progress) -> ControlFlow<()> {
        if let Some(done) = progress.done {
            self.done.store(done.get(), Ordering::Relaxed);
        }
        if self.is_stopped.load(Ordering::Relaxed) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

/// The run asked for last.
struct Newest {
    subject: Arc<Subject>,
    question: Arc<Question>,
    signs: Arc<Signs>,
}

/// The runs of a view, one at a time.
pub(super) struct Runner {
    reading: Reading<Answer>,
    newest: Option<Newest>,
}

impl Drop for Runner {
    /// A run nobody waits for ends soon.
    fn drop(&mut self) {
        self.stop();
    }
}

impl Runner {
    pub(super) fn new(reader: Reader) -> Self {
        Self { reading: Reading::new(reader), newest: None }
    }

    /// Runs `subject` with `question` in the place of the run that goes, which is stopped.
    pub(super) fn ask(&mut self, subject: Arc<Subject>, question: Question) {
        self.stop();
        let (question, signs) = (Arc::new(question), Arc::new(Signs::new()));
        self.newest = Some(Newest {
            subject: Arc::clone(&subject),
            question: Arc::clone(&question),
            signs: Arc::clone(&signs),
        });
        self.reading.ask(move || {
            let end = work(&subject, &question, &signs);
            Ok(Answer { subject, question, end })
        });
    }

    /// Tells the run that goes to stop.
    pub(super) fn stop(&self) {
        if let Some(newest) = &self.newest {
            newest.signs.is_stopped.store(true, Ordering::Relaxed);
        }
    }

    /// Whether a run goes or waits.
    pub(super) fn is_running(&self) -> bool {
        self.reading.is_reading()
    }

    /// The most of its work that the newest run may have done, 0 to 1, where it is known. A run may end far below 1.
    pub(super) fn done(&self) -> Option<f32> {
        let done = self.newest.as_ref()?.signs.done.load(Ordering::Relaxed);
        (done != UNKNOWN).then(|| (done as f32 / WHOLE).min(1.0))
    }

    /// The run that ended since the last call. Never waits; call it once a frame.
    pub(super) fn poll(&mut self) -> Option<Answer> {
        match self.reading.poll()? {
            Ok(answer) => Some(answer),
            // the thread did not start, or the module broke down in it
            Err(why) => self.newest.as_ref().map(|newest| Answer {
                subject: Arc::clone(&newest.subject),
                question: Arc::clone(&newest.question),
                end: End::Failed(Fault::of_step(&format!("The step broke down: {why}"))),
            }),
        }
    }
}

/// The run itself. It takes as long as the step does.
fn work(subject: &Subject, question: &Question, signs: &Arc<Signs>) -> End {
    let told = Arc::clone(signs);
    let stopping: Stopping = Arc::new(move || told.is_stopped.load(Ordering::Relaxed));
    if stopping() {
        return End::Stopped;
    }
    // the person tries it by hand, and may stop it while a program starts
    let module = match subject.module.start_for(StartedBy::Person, Arc::clone(&stopping)) {
        Ok(module) => module,
        Err(_) if stopping() => return End::Stopped,
        Err(error) => return End::Failed(Fault::of_step(&format!("The module did not start: {error}."))),
    };
    match made(&*module, subject, question, signs) {
        Ok(done) => End::Done(Box::new(done)),
        Err(StepError::Run(RunError::Stopped)) => End::Stopped,
        Err(error) => End::Failed(fault(&error, question)),
    }
}

/// What `module` makes, with the notes it had before it began.
fn made(module: &dyn StepModuleDyn, subject: &Subject, question: &Question, signs: &Signs) -> Result<Done, StepError> {
    let Subject { tables, info, .. } = subject;
    let goes_in = question.given.iter().map(|given| {
        let table = tables.get(given.table).expect("a question names tables of its own subject");
        GoesIn {
            input: given.input,
            name: eventfull_table_api::name(&table.name()),
            table: &*table.source,
            columns: given.columns.clone(),
        }
    });
    let goes_in: Vec<_> = goes_in.collect();
    let forewarned = sw_step_run::plan(module, info, &goes_in, question.settings.clone())?.notes;
    let pace = |progress| signs.pace(progress);
    let made = sw_step_run::run(module, info, &goes_in, question.settings.clone(), &pace)?;
    let layers = layers::laid(tables, info, &question.given, &made)?;
    Ok(Done { made: Arc::new(made), forewarned, layers })
}

/// `error` in words, at the setting or the column it is about.
fn fault(error: &StepError, question: &Question) -> Fault {
    let StepError::Run(RunError::Module(refusal)) = error else {
        return Fault::of_step(&format!("The step made nothing: {error}."));
    };
    match refusal {
        // the form has no place for a group that did not go in
        JobErrorOwned::Setting { group, reason, .. } if !question.settings.iter().any(|set| set.group == *group) => Fault::of_step(reason),
        JobErrorOwned::Setting { group, field, reason } => Fault {
            about: About::Setting { group: group.clone(), field: field.clone() },
            text: sw_recipe_ui::said(reason),
        },
        JobErrorOwned::Unfit { place, reason } => Fault { about: about(*place, question), text: sw_recipe_ui::said(reason) },
        other => Fault::of_step(&other.to_string()),
    }
}

/// What a place of a refusal is in the request of `question`.
fn about(place: Place, question: &Question) -> About {
    let found = match place {
        Place::Table(table) => question
            .given
            .get(usize::from(table))
            .map(|given| About::Table { input: given.input, table: given.table }),
        Place::Column(at) => {
            given_at(&question.given, at).map(|(given, _, need)| About::Need { input: given.input, table: given.table, need })
        }
        Place::All | Place::Band(_) | Place::Unknown(_) => None,
    };
    found.unwrap_or(About::Step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset::ColumnIndex;
    use eventfull_table_api::ColumnAt;

    const FIRST: TableId = TableId(0);
    const SECOND: TableId = TableId(4);

    fn question() -> Question {
        let columns = [(1, 0), (3, 1)].map(|(column, need)| (ColumnIndex::new(column), need));
        Question {
            given: [FIRST, SECOND].map(|table| Given { input: 2, table, columns: columns.to_vec() }).to_vec(),
            settings: vec![GroupValueOwned { group: "g".into(), value: Vec::new() }],
            rows: vec![RowCount::new(5); 2],
        }
    }

    fn refused(refusal: JobErrorOwned) -> Fault {
        fault(&StepError::Run(RunError::Module(refusal)), &question())
    }

    #[test]
    fn a_refusal_is_told_at_what_it_is_about() {
        let place = Place::Column(ColumnAt { table: 1, column: 1 });
        let unfit = refused(JobErrorOwned::Unfit { place, reason: "It falls.".into() });
        assert_eq!(
            unfit,
            Fault {
                about: About::Need { input: 2, table: SECOND, need: 1 },
                text: "It falls.".into()
            }
        );
        let unfit = refused(JobErrorOwned::Unfit { place: Place::Table(0), reason: "Too short.".into() });
        assert_eq!(unfit.about, About::Table { input: 2, table: FIRST });
        let unfit = refused(JobErrorOwned::Unfit { place: Place::Table(9), reason: "Too short.".into() });
        assert_eq!(unfit.about, About::Step, "a table that did not go in");
        let setting = refused(JobErrorOwned::Setting { group: "g".into(), field: "f".into(), reason: "No.".into() });
        assert_eq!(setting.about, About::Setting { group: "g".into(), field: "f".into() });
    }

    #[test]
    fn a_refusal_of_a_group_that_did_not_go_in_is_one_of_the_step() {
        let setting = refused(JobErrorOwned::Setting { group: "x".into(), field: "f".into(), reason: "No.".into() });
        assert_eq!(setting, Fault::of_step("No."));
    }

    #[test]
    fn only_new_rows_are_growth() {
        let grown = Question { rows: vec![RowCount::new(5), RowCount::new(6)], ..question() };
        assert!(grown.is_grown_from(&question()));
        assert!(!question().is_grown_from(&question()));
        assert!(!Question { given: Vec::new(), ..grown }.is_grown_from(&question()));
    }
}
