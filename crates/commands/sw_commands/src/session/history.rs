//! `session.history`: the caller's entries taken back and done again, and the feed of what changed.

use super::{Reply, edit_in};
use crate::decoders;
use crate::edits::{self, Args};
use crate::following;
use crate::lane_checks::Before;
use crate::process::Process;
use crate::state::Session;
use crate::undo_next;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::eventfull_core::UndoKinds;
use sw_api_types::{ActorId, EntryRef, LookupError, RunId};
use sw_capture::eventfull_store::Store;
use sw_entries::{AsksSteps, MayGo, StepsError};
use sw_session::{Editor, ItemError, RunKind, TakeBackError, Tapes};
use sw_session_api::{Change, ChangeKind, Revision, SessionError, StepPageOwned, StepStays, StepStop, WentTo};
use sw_session_host::calls::{connection, wrong_state};
use sw_session_host::host::blocking;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};
use wire_weaver::stream::{Cursor, Positioned};
use ww_si::Count;

/// The name of the read of a project's history, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const HISTORY_TASK: &str = "sw-project-history";

/// The `history` level of `session`, as [Commands](crate::Commands) serves it.
pub struct HistoryLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> HistoryLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// The kinds of edits that the caller's undo and redo step over, as the settings say now.
    fn stepped_over(&self, cx: &CallContext) -> Reply<UndoKinds> {
        let session = self.process.session(cx)?;
        let me = self.process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
        Ok(undo_next::stepped_over(self.process, session.id, me.kind))
    }

    /// Takes entries back or does them again by `edit`, and tells the scripts and the attached decoders that this changed.
    async fn back(
        &self,
        (cx, is_redo): (&CallContext, bool),
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<Vec<EntryRef>, ItemError>,
    ) -> Reply<()> {
        let session = self.process.session(cx)?;
        let me = self.process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
        let before = Before::of(&session);
        let held = runs(&session);
        let made = edit_in(&session, cx, Args::FIRST, edit)?;
        // the newest is noted already
        for entry in made.iter().rev().skip(1) {
            session.note(ChangeKind::Entry(*entry));
        }
        follow_runs(&session, me.id, &held);
        let store = Arc::clone(session.tapes().captures().store());
        if made.iter().any(|entry| !store.paths_changed_by(*entry).is_empty()) {
            session.note(ChangeKind::Data);
            sw_data_commands::settings::follow(&**self.process, &*session);
        }
        sw_scripts::project_changed(&**self.process, &session, me.id).await;
        decoders::follow(self.process, &session, me.id).await;
        before.settle(self.process, &session, (me.id, connection(cx), is_redo));
        // the entry may have chosen a look, or set a filter
        self.process.looks.moved();
        self.process.lane_filters.moved();
        let followed = session.tapes().follow_keep_rules();
        // what was taken back stays taken back; a rule that does not follow is a fault the caller hears of
        followed.map_err(|error| Error::internal(format!("the recording that runs does not follow its keep rules: {error}")).into())
    }
}

/// Runs `read` of the history of the caller's project off the thread that serves calls: a long one reads the disk.
async fn of_history<T: Send + 'static>(
    level: &HistoryLevel<'_>,
    cx: &CallContext,
    read: impl FnOnce(&Store, AsksSteps) -> Result<T, StepsError> + Send + 'static,
) -> Reply<T> {
    let over = level.stepped_over(cx)?;
    let session = level.process.session(cx)?;
    let me = level.process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    let (store, app) = {
        let tapes = session.tapes();
        (Arc::clone(tapes.captures().store()), tapes.captures().actor().id)
    };
    let asks = AsksSteps { me: me.id, app, over };
    let read = blocking(&*session.tasks, HISTORY_TASK, move || read(&store, asks)).await?;
    read.map_err(|error| match error {
        StepsError::Unknown => CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownEntry }),
        StepsError::Store(ref cause) => Error::internal(format!("{error}: {cause}")).into(),
    })
}

/// Why `go_to` does not take a step that stays for `why`, and what does.
fn refused(why: StepStays) -> CallError<SessionError> {
    wrong_state(match why {
        StepStays::NotYours => "another actor's step: session.history.revert takes it back",
        StepStays::SteppedOver => "undo.step_over leaves steps of this kind as they are",
        StepStays::DataGone => "what this step needs was deleted for good",
        StepStays::NoRedo => "no redo reaches this step any more",
        StepStays::Final => "nothing takes this step back",
        StepStays::Unknown(_) => "a newer version of the app says why this step stays",
    })
}

/// What stopped a way through the history, as its answer says it; the error itself where the store failed.
fn stop_of(error: &ItemError) -> Reply<StepStop> {
    match error {
        ItemError::TakeBack(TakeBackError::ChangedSince { by: Some(entry) }) => Ok(StepStop::ChangedSince { entry: *entry }),
        ItemError::TakeBack(_) => Ok(StepStop::DataGone),
        other => Err(edits::answer(other, Args::FIRST)),
    }
}

/// The runs of files on the tapes of `session`.
fn runs(session: &Session) -> BTreeSet<RunId> {
    let tapes = session.tapes();
    let of_files = tapes.list().iter().flat_map(|tape| tape.runs()).filter(|run| run.kind() == RunKind::File);
    of_files.map(sw_session::Run::id).collect()
}

/// Has the analyses of `session` follow the runs of files that an entry took off its tapes or brought back, which were `held` before:
/// a file's import undone or done again (FILE-2). The new parts are jobs of `actor` (TL-244).
fn follow_runs(session: &Arc<Session>, actor: ActorId, held: &BTreeSet<RunId>) {
    let now = runs(session);
    if now == *held {
        return;
    }
    let gone: Vec<RunId> = held.difference(&now).copied().collect();
    if !gone.is_empty() {
        sw_jobs::drop_of_runs(&**session, &gone);
    }
    sw_jobs::fill(session, actor);
}

impl sw_session_api::history::History for HistoryLevel<'_> {
    async fn undo(&self, cx: &CallContext) -> Reply<()> {
        let over = self.stepped_over(cx)?;
        self.back((cx, false), |tapes, by| tapes.undo_over(by, over).map(|entry| vec![entry])).await
    }

    async fn redo(&self, cx: &CallContext) -> Reply<()> {
        let over = self.stepped_over(cx)?;
        self.back((cx, true), |tapes, by| tapes.redo_over(by, over).map(|entry| vec![entry])).await
    }

    async fn revert(&self, cx: &CallContext, entry: EntryRef) -> Reply<()> {
        self.back((cx, false), |tapes, by| tapes.revert(by, entry).map(|entry| vec![entry])).await
    }

    async fn steps(&self, cx: &CallContext, before: Option<EntryRef>) -> Reply<StepPageOwned> {
        of_history(self, cx, move |store, asks| sw_entries::steps(store, asks, before)).await
    }

    async fn go_to(&self, cx: &CallContext, step: Option<EntryRef>) -> Reply<WentTo> {
        let is_redo = match of_history(self, cx, move |store, asks| sw_entries::may_go(store, asks, step)).await? {
            MayGo::There => return Ok(WentTo { steps: Count::new(0), stopped: None }),
            MayGo::Back => false,
            MayGo::Forward => true,
            MayGo::No(why) => return Err(refused(why)),
        };
        let over = self.stepped_over(cx)?;
        let (mut steps, mut stopped) = (0, None);
        self.back((cx, is_redo), |tapes, by| {
            let gone = tapes.go_to(by, over, step)?;
            steps = u32::try_from(gone.entries.len()).unwrap_or(u32::MAX);
            stopped = gone.stopped.as_ref().map(stop_of);
            Ok(gone.entries)
        })
        .await?;
        Ok(WentTo { steps: Count::new(steps), stopped: stopped.transpose()? })
    }

    async fn changes(
        &self,
        cx: &CallContext,
        after: Option<Revision>,
    ) -> Result<Result<((), ItemStream<Positioned<Change>>), SessionError>, Error> {
        let of = self.process.fixed(cx)?;
        let changes = of.1.feed.changes(after, following::reader_of(self.process, connection(cx)))?;
        Ok(Ok(((), following::follow(self.process, connection(cx), &of, changes))))
    }

    async fn changes_resume(&self, cx: &CallContext, cursor: Cursor) -> Result<ItemStream<Positioned<Change>>, Error> {
        let of = self.process.fixed(cx)?;
        let changes = of.1.feed.resume(cursor, following::reader_of(self.process, connection(cx)))?;
        Ok(following::follow(self.process, connection(cx), &of, changes))
    }
}
