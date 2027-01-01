//! `session`: the sessions of the process, and the caller's: its tapes through [sw_session::Tapes], its jobs and
//! what changed in it.
//!
//! Sessions are made, opened, attached to and closed through [crate::opening], a project saved through
//! [crate::project], and its comments and markers are edited through [crate::edits] (PLAT-8). A session's jobs are
//! long commands in the background, such as a spectrogram (TL-10). Decoders answer `unimplemented` until their
//! feature lands.

mod analyses;
mod can;
pub(crate) mod can_acts;
mod can_open;
mod dbc;
pub(crate) mod decoders;
mod delays;
mod fields;
mod history;
mod jobs;
mod keep_rules;
mod lane_filters;
mod logic;
mod looks;
mod orientations;
mod project;
mod sources;
mod spi;
mod splits;
mod tapes;
mod threads;

pub use analyses::KEEP_TASK;
pub(crate) use analyses::{drop_lane, known as known_analyses};
pub(crate) use can_open::HeldBefore;
pub use fields::TrackFields;
pub(crate) use fields::unit_of_number;
pub(crate) use keep_rules::{decoded_tracks, infos as keep_rules_of, lacks as lacks_keep_rule};
pub(crate) use lane_filters::{fields_of as filter_fields_of, followed as lane_filters_of};
pub(crate) use looks::lane_decoders;
pub(crate) use sources::host_of;
pub use tapes::FILE_OPEN_TASK;

use crate::edits::{self, Args, Made};
use crate::process::Process;
use crate::state::Session;
use crate::{colour, compare, opening, similar, tabs};
use std::sync::Arc;
use sw_api_types::{LimitError, SessionId, SessionTime, SourceRefOwned, TAPE_NAME_MAX, TargetOwned, TrackRef};
use sw_capture::Tick;
use sw_items::tape::FileDate;
use sw_session::{Editor, ItemError, TakeBackError, Tape, Tapes, ThreadError};
use sw_session_api::{
    AlignmentOwned, COMPARED_MAX, ComparisonOwned, DemoKind, FileTimeSource, NOTICE_MAX, ProjectPathOwned, RECENT_MAX, RUNS_MAX,
    RecentProjectOwned, RunDate, RunInfo, RunKind, SESSION_NAME_MAX, SESSIONS_MAX, SessionError, SessionInfoOwned, TAPES_MAX, TARGETS_MAX,
    TapeInfoOwned, UNTITLED_MAX, UntitledInfoOwned, ViewLayoutOwned,
};
use sw_session_host::calls::{connection, invalid, too_many};
#[cfg(not(target_arch = "wasm32"))]
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::Nanos;
#[cfg(not(target_arch = "wasm32"))]
use ww_si::Secs;
use ww_si::units::Entry;

/// The name of `session.open`'s work on the disk, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub const OPEN_TASK: &str = "sw-project-open";
/// The name of `session.recent`'s read of the projects folder, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub const RECENT_TASK: &str = "sw-projects-recent";
/// The name of a session that has no project yet.
pub const UNTITLED: &str = "untitled";

const _: () = assert!(sw_session::TAPES_MAX <= TAPES_MAX, "every tape of the session fits in `session.tapes.list`");
const _: () = assert!(sw_session::RUNS_MAX <= RUNS_MAX, "every run of a tape fits in its `TapeInfo`");

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The sources of all devices that have the trait `port`, by its crate and its name; at most `MAX`.
async fn with_trait<const MAX: usize>(process: &Process, cx: &CallContext, port: (&str, &str)) -> Reply<MaxLen<Vec<SourceRefOwned>, MAX>> {
    let found = sw_logic_commands::sources_with(process, cx, port, MAX).await;
    MaxLen::new(found).map_err(|_more| too_many(MAX))
}

/// The `session` area, as [Commands](crate::Commands) serves it.
pub struct SessionArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> SessionArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// The caller's session.
    fn session(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        self.process.session(cx)
    }

    /// The actor the caller is, who a job it starts is of.
    fn me(&self, cx: &CallContext) -> Reply<sw_api_types::ActorId> {
        let me = self.process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        Ok(me.id)
    }

    /// The session an analysis of `track` runs in: the caller's, or in a comparison the compared project's.
    fn analysed(&self, cx: &CallContext, track: TrackRef) -> Reply<Arc<Session>> {
        Ok(compare::route(self.process, cx, &self.session(cx)?, &[TargetOwned::Track(track)])?.0)
    }

    /// Runs `edit` of the project's comments and markers as the caller.
    fn edit<T: Made>(&self, cx: &CallContext, edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>) -> Reply<T> {
        self.edit_at(cx, Args::FIRST, edit)
    }

    /// [Self::edit] of a command that takes its targets, text and tags as `args` says.
    fn edit_at<T: Made>(
        &self,
        cx: &CallContext,
        args: Args,
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>,
    ) -> Reply<T> {
        edit_in(&*self.session(cx)?, cx, args, edit)
    }
}

/// Refuses a blank text of a comment or marker, the argument `arg` of its command.
fn worded(arg: u8, text: &str) -> Reply<()> {
    if text.trim().is_empty() {
        Err(invalid(arg, "the text is not blank"))
    } else {
        Ok(())
    }
}

/// What dates `run` of a session whose time 0 stands at `wall_zero` in UTC (FILE-13). A device's run is dated by the
/// host's clock, so not when that clock was never set: zero is not a time.
pub(crate) fn run_date(run: &sw_session::Run, wall_zero: Tick) -> Option<RunDate> {
    let source = match run.kind() {
        sw_session::RunKind::Recording | sw_session::RunKind::Bench => {
            return sw_items::tape::is_date(&Nanos::new(wall_zero.0)).then_some(RunDate::Device);
        }
        sw_session::RunKind::File => run.dated()?,
    };
    Some(RunDate::File(match source {
        FileDate::Bext => FileTimeSource::Bext,
        FileDate::ListInfo => FileTimeSource::ListInfo,
        FileDate::FlacTag => FileTimeSource::FlacTag,
        FileDate::Modified => FileTimeSource::Modified,
        FileDate::Packets => FileTimeSource::Packets,
        FileDate::CanLog => FileTimeSource::CanLog,
        FileDate::Mcap => FileTimeSource::Mcap,
        FileDate::Unknown(n) => FileTimeSource::Unknown(n),
    }))
}

/// `tape` of a session whose time 0 stands at `wall_zero` in UTC, as `session.tapes.list` lists it.
fn tape_info(tape: &Tape, wall_zero: Tick) -> TapeInfoOwned {
    let runs = tape.runs().iter().map(|run| RunInfo {
        run: run.id(),
        kind: match run.kind() {
            sw_session::RunKind::Recording => RunKind::Recording,
            sw_session::RunKind::Bench => RunKind::Bench,
            sw_session::RunKind::File => RunKind::File,
        },
        start: run.start(),
        end: run.end(),
        dated: run_date(run, wall_zero),
    });
    TapeInfoOwned {
        tape: tape.id(),
        name: tape_name(tape),
        start: tape.start(),
        end: tape.end(),
        estimated: tape.runs().iter().any(|run| run.place().is_estimated()),
        gathers: tape.gathers(),
        runs: MaxLen::new(runs.collect()).expect("a tape holds at most RUNS_MAX runs"),
    }
}

/// The name of `tape` on the wire.
pub(crate) fn tape_name(tape: &Tape) -> MaxLen<String, TAPE_NAME_MAX> {
    tape.name().clone()
}

impl sw_session_api::Session for SessionArea<'_> {
    type Analyses<'a>
        = analyses::AnalysesLevel<'a>
    where
        Self: 'a;

    fn analyses(&self) -> analyses::AnalysesLevel<'_> {
        analyses::AnalysesLevel::new(self.process)
    }

    type Tapes<'a>
        = tapes::TapesLevel<'a>
    where
        Self: 'a;

    fn tapes(&self) -> tapes::TapesLevel<'_> {
        tapes::TapesLevel::new(self.process)
    }

    type Sources<'a>
        = sources::SourcesLevel<'a>
    where
        Self: 'a;

    fn sources(&self) -> sources::SourcesLevel<'_> {
        sources::SourcesLevel::new(self.process)
    }

    type Inputs<'a>
        = sw_recording::readings::InputsLevel<'a, Process>
    where
        Self: 'a;

    fn inputs(&self) -> sw_recording::readings::InputsLevel<'_, Process> {
        sw_recording::readings::InputsLevel::new(self.process)
    }

    type Can<'a>
        = can::CanLevel<'a>
    where
        Self: 'a;

    fn can(&self) -> can::CanLevel<'_> {
        can::CanLevel::new(self.process)
    }

    type Logic<'a>
        = logic::LogicLevel<'a>
    where
        Self: 'a;

    fn logic(&self) -> logic::LogicLevel<'_> {
        logic::LogicLevel::new(self.process)
    }

    type Spi<'a>
        = spi::SpiLevel<'a>
    where
        Self: 'a;

    fn spi(&self) -> spi::SpiLevel<'_> {
        spi::SpiLevel::new(self.process)
    }

    type Threads<'a>
        = threads::ThreadsLevel<'a>
    where
        Self: 'a;

    fn threads(&self) -> threads::ThreadsLevel<'_> {
        threads::ThreadsLevel::new(self.process)
    }

    type Jobs<'a>
        = jobs::JobsLevel<'a>
    where
        Self: 'a;

    fn jobs(&self) -> jobs::JobsLevel<'_> {
        jobs::JobsLevel::new(self.process)
    }

    type History<'a>
        = history::HistoryLevel<'a>
    where
        Self: 'a;

    fn history(&self) -> history::HistoryLevel<'_> {
        history::HistoryLevel::new(self.process)
    }

    type Project<'a>
        = project::ProjectLevel<'a>
    where
        Self: 'a;

    fn project(&self) -> project::ProjectLevel<'_> {
        project::ProjectLevel::new(self.process)
    }

    type Exports<'a>
        = sw_export_programs::ExportsLevel<'a, Process>
    where
        Self: 'a;

    fn exports(&self) -> sw_export_programs::ExportsLevel<'_, Process> {
        sw_export_programs::ExportsLevel::new(self.process)
    }

    type Looks<'a>
        = looks::LooksLevel<'a>
    where
        Self: 'a;

    fn looks(&self) -> looks::LooksLevel<'_> {
        looks::LooksLevel::new(self.process)
    }

    type Orientations<'a>
        = orientations::OrientationsLevel<'a>
    where
        Self: 'a;

    fn orientations(&self) -> orientations::OrientationsLevel<'_> {
        orientations::OrientationsLevel::new(self.process)
    }

    type Splits<'a>
        = splits::SplitsLevel<'a>
    where
        Self: 'a;

    fn splits(&self) -> splits::SplitsLevel<'_> {
        splits::SplitsLevel::new(self.process)
    }

    type Fields<'a>
        = fields::FieldsLevel<'a>
    where
        Self: 'a;

    fn fields(&self) -> fields::FieldsLevel<'_> {
        fields::FieldsLevel::new(self.process)
    }

    type LaneFilters<'a>
        = lane_filters::LaneFiltersLevel<'a>
    where
        Self: 'a;

    fn lane_filters(&self) -> lane_filters::LaneFiltersLevel<'_> {
        lane_filters::LaneFiltersLevel::new(self.process)
    }

    type KeepRules<'a>
        = keep_rules::KeepRulesLevel<'a>
    where
        Self: 'a;

    fn keep_rules(&self) -> keep_rules::KeepRulesLevel<'_> {
        keep_rules::KeepRulesLevel::new(self.process)
    }

    async fn list(&self, _cx: &CallContext) -> Result<MaxLen<Vec<SessionInfoOwned>, SESSIONS_MAX>, Error> {
        let sessions = self.process.sessions();
        let infos = sessions.iter().map(|session| self.process.told_of(session)).take(SESSIONS_MAX).collect();
        Ok(MaxLen::new(infos).expect("at most SESSIONS_MAX"))
    }

    async fn current(&self, cx: &CallContext) -> Reply<SessionInfoOwned> {
        Ok(self.process.told_of(&*self.session(cx)?))
    }

    async fn now(&self, cx: &CallContext) -> Reply<SessionTime> {
        Ok(self.session(cx)?.clock.now())
    }

    async fn similar(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SessionId>, SESSIONS_MAX>> {
        let similar = similar::to(self.process, &*self.session(cx)?)?;
        Ok(MaxLen::new(similar).expect("at most SESSIONS_MAX sessions are open"))
    }

    async fn notify(&self, cx: &CallContext, text: MaxLen<String, NOTICE_MAX>) -> Reply<()> {
        crate::notify::notify(self.process, cx, &text)
    }

    async fn attach(&self, cx: &CallContext, session: SessionId) -> Reply<()> {
        opening::attach(self.process, cx, session)
    }

    async fn tab(&self, cx: &CallContext, session: SessionId) -> Reply<()> {
        tabs::asked(self.process, cx, session)
    }

    async fn set_colour(&self, cx: &CallContext, session: SessionId, index: Index<Entry, u8>) -> Reply<()> {
        colour::set_colour(self.process, cx, (session, index))
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn compare(
        &self,
        cx: &CallContext,
        sessions: MaxLen<Vec<SessionId>, COMPARED_MAX>,
        alignment: AlignmentOwned,
    ) -> Reply<SessionId> {
        #[cfg(not(target_arch = "wasm32"))]
        return compare::compare(self.process, cx, &sessions, &alignment).await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }

    async fn compared(&self, cx: &CallContext) -> Reply<ComparisonOwned> {
        compare::compared(self.process, &*self.session(cx)?)
    }

    async fn align(&self, cx: &CallContext, alignment: AlignmentOwned) -> Reply<()> {
        compare::align(&*self.session(cx)?, cx, &alignment)
    }

    async fn set_layout(&self, cx: &CallContext, layout: ViewLayoutOwned) -> Reply<()> {
        compare::set_layout(&*self.session(cx)?, &layout)
    }

    async fn new(&self, cx: &CallContext, name: MaxLen<String, SESSION_NAME_MAX>) -> Reply<SessionId> {
        opening::new(self.process, cx, name)
    }

    async fn demo(&self, cx: &CallContext, which: Option<DemoKind>) -> Reply<SessionId> {
        crate::demo::open(self.process, cx, which.unwrap_or(DemoKind::Scenes)).await
    }

    async fn reset_demo(&self, cx: &CallContext) -> Reply<()> {
        crate::demo_reset::reset(self.process, cx).await
    }

    async fn open(&self, cx: &CallContext, path: ProjectPathOwned) -> Reply<SessionId> {
        if let Some(files) = crate::page_files::of(self.process) {
            return crate::page_files::open(self.process, cx, &*files, &path.0);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (process, cx) = (Arc::clone(self.process), *cx);
            let tasks = Arc::clone(&process.tasks);
            return sw_session_host::host::blocking(&*tasks, OPEN_TASK, move || opening::open(&process, &cx, &path.0)).await?;
        }
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }

    async fn untitled(&self, _cx: &CallContext) -> Result<MaxLen<Vec<UntitledInfoOwned>, UNTITLED_MAX>, Error> {
        #[cfg(not(target_arch = "wasm32"))]
        let list = self
            .process
            .recoverable()
            .into_iter()
            .filter_map(|found| {
                let path = ProjectPathOwned(MaxLen::new(found.path.to_str()?.to_owned()).ok()?);
                let age = u32::try_from(found.age.get()).unwrap_or(u32::MAX);
                Some(UntitledInfoOwned { path, bytes: found.bytes, age: Secs::new(age) })
            })
            .collect();
        #[cfg(target_arch = "wasm32")]
        let list: Vec<UntitledInfoOwned> = Vec::new();
        Ok(MaxLen::new(list).expect("the process keeps at most UNTITLED_MAX"))
    }

    async fn recent(&self, cx: &CallContext) -> Result<MaxLen<Vec<RecentProjectOwned>, RECENT_MAX>, Error> {
        #[cfg(not(target_arch = "wasm32"))]
        let folders = locked(&self.process.folders).clone();
        #[cfg(not(target_arch = "wasm32"))]
        let list = match folders {
            Some(folders) => {
                let (untitled, is_person) = (self.process.recoverable(), self.process.is_person(connection(cx)));
                let list = move || {
                    let opened = if is_person {
                        crate::opened_elsewhere::noted(&folders)
                    } else {
                        Vec::new()
                    };
                    crate::recent::list(&folders, &opened, &untitled)
                };
                sw_session_host::host::blocking(&*self.process.tasks, RECENT_TASK, list).await?
            }
            None => Vec::new(),
        };
        #[cfg(target_arch = "wasm32")]
        let list: Vec<RecentProjectOwned> = {
            let _no_disk = cx;
            Vec::new()
        };
        Ok(MaxLen::new(list).expect("the list holds at most RECENT_MAX"))
    }

    async fn open_projects_folder(&self, _cx: &CallContext) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let folders = locked(&self.process.folders).clone().ok_or_else(|| Error::unavailable(crate::project::NO_FILES))?;
            crate::recent::show(&folders.projects()).map_err(|error| crate::project::io("shown", &error))
        }
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn discard_untitled(&self, cx: &CallContext, path: ProjectPathOwned) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let folders = locked(&self.process.folders).clone().ok_or_else(|| Error::unavailable(crate::project::NO_FILES))?;
            let file = crate::project::file_for(&folders, &self.process.actors, (cx, sw_actors::Access::Write), &path.0)?;
            let found = self.process.take_recoverable(&file).ok_or(CallError::Api(SessionError::NotFound))?;
            sw_project_file::remove(&found.path).map_err(|error| crate::project::io("removed", &error))
        }
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }
}

/// [SessionArea::edit_at] in `session`, which a comparison routes an edit to.
pub(super) fn edit_in<T: Made>(
    session: &Session,
    cx: &CallContext,
    args: Args,
    edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>,
) -> Reply<T> {
    session.edit(cx, args, edit, |error| match error {
        ItemError::TakeBack(TakeBackError::Nothing) => Some(SessionError::NothingToUndo),
        ItemError::TakeBack(TakeBackError::ChangedSince { by: Some(entry) }) => Some(SessionError::ChangedSince { entry: *entry }),
        ItemError::Thread(ThreadError::Conflict) => Some(SessionError::Conflict),
        ItemError::Thread(ThreadError::TooManyTargets) => {
            let max = u32::try_from(TARGETS_MAX).expect("the limit fits u32");
            Some(SessionError::Limit { limit: LimitError::TooMany { max } })
        }
        other => edits::lookup(other).map(|lookup| SessionError::Lookup { lookup }),
    })
}
