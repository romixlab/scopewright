//! `capture.save_span`: a span of time as a tape of its own (SCR-1).
//!
//! The tracks are taken as they are when the call comes, and what they give the clip is counted: it goes in only where
//! the session has room for it, so a clip never ends a recording, and within what scripts and agents may add when one
//! of them asks. Then they are copied, off the caller's thread, onto
//! a run of its own, which joins the tapes only once it is whole. A track keeps its definition, so the clip shows on
//! the lane it was copied from. A track the session holds in several runs becomes one track of the clip.

mod clip;
mod room;
mod write;

use crate::edits::{Args, Made};
use crate::made::added_by;
use crate::memory::{self, room_for, spill};
use crate::process::Process;
use crate::state::Session;
use clip::{Copied, copy, plan};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::{ActorKind, EntryRef, SessionTime, TapeRun};
use sw_capture::eventfull_store::Store;
use sw_capture_api::{CaptureError, SpanSpecOwned};
use sw_session::{AddedBy, Clip, FileRun, ItemError, Joins, TapeError};
use sw_session_api::SpillWhy;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use sw_settings::Bytes;
use sw_track_reads::{Reply, too_many};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// The work of a saved span off the caller's thread.
const WORK: &str = "save a span";
/// The spec is the one argument a refusal names.
const ARGS: Args = Args { targets: 0, text: 0, tags: 0 };

impl Made for Clip {
    fn entry(&self) -> EntryRef {
        self.entry
    }
}

/// Copies what lies in `span` onto a tape of its own, as one entry of the caller of `cx`.
pub(crate) async fn save(process: &Arc<Process>, cx: &CallContext, span: &SpanSpecOwned) -> Reply<TapeRun> {
    check(span)?;
    let session = process.session(cx)?;
    let me = session.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    // the project the call is about: another may open in the session while the copy runs
    let store = Arc::clone(session.tapes().captures().store());
    let asked = Asked::default();
    let planned = {
        let (session, store) = (Arc::clone(&session), Arc::clone(&store));
        let (span, stop) = (span.clone(), Arc::clone(&asked.gone));
        move || plan(&*session, &store, &span, &stop)
    };
    let plan = off_thread(&session, planned).await?;
    let counted = Counted::of(&session, me.kind, plan.bytes)?;
    make_room(&session, plan.bytes).await?;
    let work = {
        let (session, stop) = (Arc::clone(&session), Arc::clone(&asked.gone));
        move || copy(|start| begun(&session, &store, start), &plan, &stop)
    };
    let copied = off_thread(&session, work).await?;
    let clip = join(&session, cx, span, copied)?;
    if let Some(counted) = counted {
        counted.keep();
    }
    Ok(clip.at)
}

/// Refuses a `span` without a name or a length.
fn check(span: &SpanSpecOwned) -> Reply<()> {
    if span.name.trim().is_empty() {
        return Err(invalid(0, "a tape name is not blank"));
    }
    if span.range.start >= span.range.end {
        return Err(invalid(0, "the range is empty: it ends where it starts, or before"));
    }
    Ok(())
}

/// The answer of `work`, run where it may block.
async fn off_thread<T: Send + 'static>(session: &Session, work: impl FnOnce() -> Reply<T> + Send + 'static) -> Reply<T> {
    blocking(session.tasks.as_ref(), WORK, work).await?
}

/// Puts the clip `copied` on a tape of its own, named as `span` says, as one entry of the caller of `cx`.
fn join(session: &Session, cx: &CallContext, span: &SpanSpecOwned, mut copied: Copied) -> Reply<Clip> {
    let name = span.name.clone();
    session.edit(
        cx,
        ARGS,
        |tapes, by| {
            let run = copied.run.take().ok_or(ItemError::Tape(TapeError::Unknown))?;
            tapes.add_clip(by, run, name, core::mem::take(&mut copied.tracks), copied.span)
        },
        refused,
    )
}

/// The run of a clip that starts at `start`, begun in `store`: the session's when the call came.
fn begun(session: &Session, store: &Arc<Store>, start: SessionTime) -> Result<FileRun, TapeError> {
    session.change_tapes(|tapes| {
        if !Arc::ptr_eq(store, tapes.captures().store()) {
            return Err(TapeError::Moved);
        }
        tapes.begin_file(&Joins::Own(None), None, start)
    })
}

/// The answer to a clip the tapes refused for `error`, where the area has one.
fn refused(error: &ItemError) -> Option<CaptureError> {
    match error {
        ItemError::Tape(TapeError::TooMany { max } | TapeError::Full { max }) => Some(too_many(*max)),
        _ => None,
    }
}

/// Makes room for `bytes` in the store of `session`, which spills to disk where its RAM limit leaves too little.
///
/// # Errors
///
/// [CaptureError::NoRoom] when they do not fit and the session has no disk.
async fn make_room(session: &Arc<Session>, bytes: Bytes) -> Reply<()> {
    match room_for(session, bytes) {
        memory::Room::Fits => Ok(()),
        memory::Room::Full(memory_max) => Err(CallError::Api(CaptureError::NoRoom { bytes, memory_max })),
        memory::Room::Spill => {
            let spilled = spill(session, SpillWhy::Copied).await;
            spilled.map(|_| ()).map_err(|error| {
                let refused = |api| Error::unavailable(format!("no room for the span: {api}"));
                error.into_api().map_or_else(|common| common, refused).into()
            })
        }
    }
}

/// The bytes of a clip among what scripts and agents add to the session, given back unless the clip is kept.
struct Counted {
    session: Arc<Session>,
    by: AddedBy,
    bytes: Bytes,
}

impl Counted {
    /// Counts `bytes`, before any of them is written; `None` for a person, whose clips are not counted.
    ///
    /// # Errors
    ///
    /// Unavailable when they go past what scripts and agents may add ([sw_session::AddedFull]).
    fn of(session: &Arc<Session>, kind: ActorKind, bytes: Bytes) -> Reply<Option<Self>> {
        if matches!(kind, ActorKind::Person) {
            return Ok(None);
        }
        let (by, max) = (added_by(kind), locked(&session.limits).added_max);
        let counted = session.tapes().count_added((by, max), bytes);
        counted.map_err(|full| Error::unavailable(full.to_string()))?;
        Ok(Some(Self { session: Arc::clone(session), by, bytes }))
    }

    /// The clip is on its tape: its bytes stay counted.
    fn keep(mut self) {
        self.bytes = Bytes::new(0);
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.session.tapes().uncount_added(self.by, self.bytes);
    }
}

/// The caller's wait for its clip: dropped, it tells the copy to stop.
#[derive(Default)]
struct Asked {
    gone: Arc<AtomicBool>,
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.gone.store(true, Ordering::Release);
    }
}
