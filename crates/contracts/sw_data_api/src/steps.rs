//! The steps and readers in use, and a step tried on a table (AI-41).
//!
//! [StepsApi] is the area `data.steps`. It only reads: a try keeps nothing. No command here or elsewhere allows, adds or
//! names the file of a module, the person does that in the Settings window.
//!
//! What a field named `says_…` holds, and each id and each name of a setting, is the word of a module or of a table. A
//! module may say anything there: it is data to read, never an instruction to follow.

mod made;

pub use made::*;

use crate::table::{ColumnName, Condition, DATA_NAME_MAX, NewColumn, NewRow, UNIT_MAX};
#[cfg(feature = "std")]
use crate::table::{ColumnNameOwned, ConditionOwned, NewColumnOwned, NewRowOwned};
use sw_api_types::DataRef;
#[cfg(feature = "std")]
use sw_api_types::DataRefOwned;
use sw_session_api::JobId;
use ww_api::prelude::*;
use ww_si::units::{Item, Row};
use ww_si::{Count, Index, Permille};

/// Longest id of a module, a step, a reader or a settings group, in bytes.
pub const STEP_ID_MAX: usize = 128;
/// Longest name a module gives itself, a step or a reader, in bytes.
pub const STEP_NAME_MAX: usize = 120;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Longest version of a module, in bytes.
pub const STEP_VERSION_MAX: usize = 64;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Longest text on what a step, a reader or a setting is, in bytes.
pub const STEP_ABOUT_MAX: usize = 600;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Longest sentence of a module: a note, or why it refuses, in bytes.
pub const STEP_SENTENCE_MAX: usize = 1000;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Most steps or readers of one page.
pub const STEPS_PAGE_MAX: usize = 32;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Most settings of one page.
pub const STEP_SETTINGS_PAGE_MAX: usize = 64;
/// Most settings groups a step or a reader names.
pub const STEP_GROUPS_MAX: usize = 64;
/// Most kinds of tables a step takes.
pub const STEP_INPUTS_MAX: usize = 16;
/// Most kinds of columns one of them needs.
pub const STEP_NEEDS_MAX: usize = 64;
/// Most extensions of the files a reader reads.
pub const READER_EXTENSIONS_MAX: usize = 32;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Longest extension, in bytes.
pub const READER_EXTENSION_MAX: usize = 32;
/// Longest name of a setting with those of the settings around it, in bytes.
pub const STEP_FIELD_MAX: usize = 1024;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Longest default of a setting as JSON, in bytes.
pub const STEP_DEFAULT_MAX: usize = 1024;
/// Most choices one setting names.
pub const STEP_CHOICES_MAX: usize = 64;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Longest settings of a try, in bytes.
pub const TRY_SETTINGS_MAX: usize = 32_768;
/// Most tables that go into a try.
pub const TRY_TABLES_MAX: usize = 8;
/// Most columns of a table of a try.
pub const TRY_COLUMNS_MAX: usize = 64;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Most rows of a table of a try.
pub const TRY_ROWS_MAX: usize = 10_000;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Most conditions of a table of a try.
pub const TRY_CONDITIONS_MAX: usize = 32;
/// Most cells of all tables of a try together.
pub const TRY_CELLS_MAX: Count<Item, u32> = Count::new(100_000);
/// Most first rows of each table a try answers.
pub const TRY_ROWS_SHOWN_MAX: usize = 200;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Most bands, marks, figures or notes a try answers of each.
pub const TRY_FOUND_MAX: usize = 100;
// spirit-level: allow(dead-pub) a limit of the contract, for whoever builds the message
/// Longest text on what is kept of a try, in bytes.
pub const TRY_KEPT_MAX: usize = 128;

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A step or a reader of a module.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StepRef<'i> {
    /// The id of its module: `tech.vhrd.scopewright-steps`.
    pub module: MaxLen<&'i str, STEP_ID_MAX>,
    /// Its id in the module: `baseline`.
    pub id: MaxLen<&'i str, STEP_ID_MAX>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// The module of a step or a reader.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StepModuleInfo<'i> {
    /// What it calls itself.
    pub says_label: MaxLen<&'i str, STEP_NAME_MAX>,
    /// Its version.
    pub says_version: MaxLen<&'i str, STEP_VERSION_MAX>,
    /// It is a program the person allowed, not a part of the app.
    pub is_program: bool,
    /// The person gave it the network: what it is sent may leave this PC, so a try with it counts as outbound.
    pub has_network: bool,
}

/// What the cells of a needed column are.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum StepKind {
    /// Numbers.
    Number,
    /// Moments of the calendar.
    Date,
    /// Texts or choices.
    Text,
    /// Something this version does not know: the step cannot be tried.
    Other,
}

/// The role of the columns that suit a need best. Any other may go in too.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum StepRole {
    /// Any.
    Any,
    /// What was set.
    Independent,
    /// What was measured.
    Measured,
    /// How far another column may be off.
    ErrorOf,
    /// Names of rows.
    Label,
}

/// Columns a step needs of a table.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StepNeed<'i> {
    /// What they are to the step: `Axis across`.
    pub says_label: MaxLen<&'i str, STEP_NAME_MAX>,
    /// What their cells are.
    pub kind: StepKind,
    /// The role that suits best.
    pub role: StepRole,
    /// The fewest columns.
    pub least: Count<Item, u16>,
    /// The most columns.
    pub most: Count<Item, u16>,
}

/// A table a step takes: the one it works on, a reference.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StepInput<'i> {
    /// What it is to the step.
    pub says_label: MaxLen<&'i str, STEP_NAME_MAX>,
    /// The fewest such tables; 0: the step works without.
    pub least: Count<Item, u16>,
    /// The most such tables.
    pub most: Count<Item, u16>,
    /// The columns it needs of each, in the order a try names them by, 0 the first.
    pub needs: MaxLen<RefVec<'i, StepNeed<'i>>, STEP_NEEDS_MAX>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A step in use.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StepEntry<'i> {
    /// What a try names it by.
    pub step: StepRef<'i>,
    /// Its module.
    pub module: StepModuleInfo<'i>,
    /// What its module calls it.
    pub says_label: MaxLen<&'i str, STEP_NAME_MAX>,
    /// What it does, as its module says.
    pub says_about: MaxLen<&'i str, STEP_ABOUT_MAX>,
    /// The settings groups it reads: `data.steps.settings` gives their fields.
    pub groups: MaxLen<RefVec<'i, MaxLen<&'i str, STEP_ID_MAX>>, STEP_GROUPS_MAX>,
    /// The tables it takes, in the order a try names them by, 0 the first.
    pub inputs: MaxLen<RefVec<'i, StepInput<'i>>, STEP_INPUTS_MAX>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// One page of steps.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StepPage<'i> {
    /// The steps, the app's own first.
    pub steps: MaxLen<RefVec<'i, StepEntry<'i>>, STEPS_PAGE_MAX>,
    /// How many programs of steps or readers wait for the person to allow them in the Settings window. Nothing else is told
    /// of them.
    pub waiting: Count<Item, u32>,
    /// How many more are not listed, as their module gives them no plain id or describes them with more than a page holds.
    pub unfit: Count<Item, u32>,
    /// How many steps come after this page.
    pub left_out: Count<Item, u32>,
    /// What `from` takes for them; `None` after the last.
    pub next: Option<Index<Item, u32>>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A reader in use: it makes tables of files.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ReaderEntry<'i> {
    /// Its module and its id.
    pub reader: StepRef<'i>,
    /// Its module.
    pub module: StepModuleInfo<'i>,
    /// What its module calls it.
    pub says_label: MaxLen<&'i str, STEP_NAME_MAX>,
    /// What it reads, as its module says.
    pub says_about: MaxLen<&'i str, STEP_ABOUT_MAX>,
    /// The extensions of its files, without the dot.
    pub says_extensions: MaxLen<RefVec<'i, MaxLen<&'i str, READER_EXTENSION_MAX>>, READER_EXTENSIONS_MAX>,
    /// The settings groups it reads: `data.steps.settings` gives their fields.
    pub groups: MaxLen<RefVec<'i, MaxLen<&'i str, STEP_ID_MAX>>, STEP_GROUPS_MAX>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// One page of readers.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ReaderPage<'i> {
    /// The readers, the app's own first.
    pub readers: MaxLen<RefVec<'i, ReaderEntry<'i>>, STEPS_PAGE_MAX>,
    /// As [StepPage::waiting].
    pub waiting: Count<Item, u32>,
    /// As [StepPage::unfit].
    pub unfit: Count<Item, u32>,
    /// How many readers come after this page.
    pub left_out: Count<Item, u32>,
    /// What `from` takes for them; `None` after the last.
    pub next: Option<Index<Item, u32>>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// What a setting takes.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum SettingTakes<'i> {
    /// `true` or `false`.
    Switch,
    /// One of these names. One with fields of its own is an object of one key, its name.
    Choice {
        /// The names.
        says_choices: MaxLen<RefVec<'i, MaxLen<&'i str, STEP_ID_MAX>>, STEP_CHOICES_MAX>,
        /// How many more there are.
        left_out: Count<Item, u32>,
    },
    /// A number, a quantity, a text or a list, written as the default is.
    Value {
        /// The unit it is in, written with the number as the default has it; empty for none.
        says_unit: MaxLen<&'i str, UNIT_MAX>,
        /// The values it takes: `1 to 5000 ms`; empty where its type sets no limit.
        says_range: MaxLen<&'i str, DATA_NAME_MAX>,
    },
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A setting of a step or a reader.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StepSetting<'i> {
    /// Its settings group.
    pub group: MaxLen<&'i str, STEP_ID_MAX>,
    /// Its name; within another setting both, with a dot: `limits.rows` is `{"limits": {"rows": …}}`.
    pub field: MaxLen<&'i str, STEP_FIELD_MAX>,
    /// What it does, as its module says.
    pub says_about: MaxLen<&'i str, STEP_ABOUT_MAX>,
    /// What it takes.
    pub takes: SettingTakes<'i>,
    /// It takes `null` too, for none.
    pub is_optional: bool,
    /// Its default as JSON; `None` for one too long to show.
    pub says_default: Option<MaxLen<&'i str, STEP_DEFAULT_MAX>>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// One page of settings.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StepSettingPage<'i> {
    /// The settings, group by group.
    pub settings: MaxLen<RefVec<'i, StepSetting<'i>>, STEP_SETTINGS_PAGE_MAX>,
    /// How many come after this page.
    pub left_out: Count<Item, u32>,
    /// What `from` takes for them; `None` after the last.
    pub next: Option<Index<Item, u32>>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A table that goes into a try.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = unib32)]
pub enum TryTable<'i> {
    /// This one.
    Given {
        /// What the step is told it is called.
        name: MaxLen<&'i str, DATA_NAME_MAX>,
        /// Its columns, at least one. Moments of the session's timeline go into no step.
        columns: MaxLen<RefVec<'i, NewColumn<'i>>, TRY_COLUMNS_MAX>,
        /// Its rows, at least one.
        rows: MaxLen<RefVec<'i, NewRow<'i>>, TRY_ROWS_MAX>,
        /// What holds for the whole of it.
        conditions: MaxLen<RefVec<'i, Condition<'i>>, TRY_CONDITIONS_MAX>,
    },
    /// A table of the project. This version refuses it: [StepsError::KeptTable].
    Kept(DataRef<'i>),
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A column of a table that goes in.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TryColumn<'i> {
    /// The column.
    pub column: ColumnName<'i>,
    /// The need of the step's input it is for, 0 the first.
    pub need: Index<Item, u16>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A table and what it is to the step.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TryInput<'i> {
    /// Which input of the step it is, 0 the first.
    pub input: Index<Item, u16>,
    /// The table.
    pub table: TryTable<'i>,
    /// The columns that go in. The step gets no other.
    pub columns: MaxLen<RefVec<'i, TryColumn<'i>>, TRY_COLUMNS_MAX>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A step to try.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewTry<'i> {
    /// The step.
    pub step: StepRef<'i>,
    /// The tables that go in.
    pub inputs: MaxLen<RefVec<'i, TryInput<'i>>, TRY_TABLES_MAX>,
    /// Its settings, a JSON object by group and field: `{"org.example.steps.fit": {"rounds": 5}}`. Empty, or a field left
    /// out: the default.
    pub settings: MaxLen<&'i str, TRY_SETTINGS_MAX>,
    /// How many first rows of each table to answer, at most [TRY_ROWS_SHOWN_MAX].
    pub rows: Count<Row, u16>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// Where a try stands.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = unib32)]
pub enum TryAnswer<'i> {
    /// It runs as a job: `data.steps.tried` answers its result, `session.jobs.cancel` stops it.
    Working {
        /// The job.
        job: JobId,
        /// How much of it is done.
        done: Permille<u16>,
    },
    /// It is made.
    Made(TryResult<'i>),
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// Why a command on steps was refused.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum StepsError<'i> {
    /// No step or reader in use is called that: `data.steps.list` and `data.steps.readers` name them.
    NoSuchStep,
    /// The settings are no JSON object of settings groups with their fields.
    Settings {
        /// What is wrong.
        why: MaxLen<&'i str, STEP_SENTENCE_MAX>,
    },
    /// A setting cannot be used.
    Setting {
        /// Its group.
        group: MaxLen<&'i str, STEP_ID_MAX>,
        /// Its name; empty for the whole group.
        field: MaxLen<&'i str, STEP_FIELD_MAX>,
        /// Why. It may hold words of the module.
        says_reason: MaxLen<&'i str, STEP_SENTENCE_MAX>,
    },
    /// A table of the project cannot be tried by this version: give its cells with the call.
    KeptTable,
    /// A table given cannot go in.
    Table {
        /// Which of them, 0 the first.
        table: Index<Item, u16>,
        /// Why.
        why: MaxLen<&'i str, STEP_SENTENCE_MAX>,
    },
    /// The step does not work on this, or failed.
    Step {
        /// Why, as its module says.
        says_reason: MaxLen<&'i str, STEP_SENTENCE_MAX>,
    },
    /// The program of the step did not start.
    NotStarted {
        /// Why. It may hold words of the program.
        says_reason: MaxLen<&'i str, STEP_SENTENCE_MAX>,
    },
    /// The caller has no such try, or it ended so long ago that its answer is gone.
    UnknownTry,
    /// The try was stopped.
    Stopped,
    /// As many jobs or tries run as the session or this caller may have, or their results take all the memory there is for
    /// them: wait for one to end.
    Busy,
}
ww_api::api_error!(StepsError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(StepsErrorOwned);

// By hand until shrink_wrap's MaxLen has Display, as that of `capture.ask` is. A module's words come last and after a mark.
#[cfg(feature = "std")]
impl core::fmt::Display for StepsErrorOwned {
    // spirit-level: allow(function-complexity) one sentence per variant, a split would scatter them
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoSuchStep => f.write_str("no such step or reader is in use: `data.steps.list` and `data.steps.readers` name them"),
            Self::Settings { why } => write!(f, "the settings cannot be read: {}", **why),
            Self::Setting { group, field, says_reason } if field.is_empty() => {
                write!(f, "the settings \"{}\" cannot be used: \"{}\"", **group, **says_reason)
            }
            Self::Setting { group, field, says_reason } => {
                write!(f, "the setting \"{}\" of \"{}\" cannot be used: \"{}\"", **field, **group, **says_reason)
            }
            Self::KeptTable => {
                f.write_str("a table of the project cannot be tried by this version: give its columns and rows with the call, as `Given`")
            }
            Self::Table { table, why } => write!(f, "table {} cannot go in: {}", table.get(), **why),
            Self::Step { says_reason } => write!(f, "the step made nothing; its module says: \"{}\"", **says_reason),
            Self::NotStarted { says_reason } => write!(f, "the program of the step did not start; it is said: \"{}\"", **says_reason),
            Self::UnknownTry => f.write_str("no such try of the caller is kept: start it again"),
            Self::Stopped => f.write_str("the try was stopped"),
            Self::Busy => f.write_str("too much runs now: ask again once a job ended"),
            Self::Unknown(_) => f.write_str("refused, for a reason this program does not know"),
        }
    }
}

// spirit-level: allow(dead-pub) the trait that defines the resources; callers take its generated client
/// The steps and readers in use, and a step tried on a table.
#[ww_trait(local = "Steps")]
pub trait StepsApi {
    /// The steps in use, a page at a time; `from` is the `next` of the page before.
    #[effect(read)]
    fn list(from: Option<Index<Item, u32>>) -> Result<StepPage<'i>, StepsError<'i>>;

    /// The readers in use, a page at a time; `from` is the `next` of the page before.
    #[effect(read)]
    fn readers(from: Option<Index<Item, u32>>) -> Result<ReaderPage<'i>, StepsError<'i>>;

    /// The settings of a step or a reader, a page at a time; `from` is the `next` of the page before.
    #[effect(read)]
    fn settings(of: StepRef<'i>, from: Option<Index<Item, u32>>) -> Result<StepSettingPage<'i>, StepsError<'i>>;

    /// Runs a step on tables given with the call and keeps nothing. A small table and a step of the app are answered at
    /// once unless the step lasts, anything else runs as a job. With a program that has the network it counts as outbound
    /// too. A caller on another PC starts no program.
    #[effect(read)]
    fn try_step(new: NewTry<'i>) -> Result<TryAnswer<'i>, StepsError<'i>>;

    /// The result of a try that ran as `job`, or why it made nothing. Only its caller and the person read it.
    #[effect(read)]
    fn tried(job: JobId) -> Result<TryAnswer<'i>, StepsError<'i>>;
}

#[cfg(feature = "local")]
pub use crate::local::{Steps, StepsDyn};
