//! A comment on an area of a window: placed at the time it names, with what it is about as a child item (TL-364).
//!
//! The comment and its [AreaNoteOwned] are one entry of the project, so they are deleted, undone and copied together.
//! The note keeps what the widgets under the area told, as text, and names the picture, which the store keeps beside
//! the items. Nothing here chooses the time: a call without one is refused, and [Commands::proposed_times] only says
//! what to offer the person.
//!
//! A comment on a shape drawn on the lanes keeps its outline the same way ([outlined], TL-12).

mod note;
mod pixels;
mod shapes;
mod shown;

pub use pixels::AreaPixels;
pub(crate) use shapes::{outlined, seated};
pub use shown::AreaShown;

use crate::Commands;
use crate::areas::{AreaKept, Seen};
use crate::edits::Args;
use crate::pictures::PictureArea;
use crate::process::Process;
use crate::session::edit_in;
use crate::state::Session;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::eventfull_core::{BlobRef, CommentOwned, TypedItemOwned};
use sw_api_types::{AreaId, AreaOwned, EntryRef, LookupError, ProposedTime, SessionTime, TargetOwned, TimeFrom, TimeRange};
use sw_capture::eventfull_store::{Refused, Store, StoreError};
use sw_items::area_note::{AREA_NOTE_PATH, AREA_PICTURE_MAX, AREA_PICTURES_MAX};
use sw_session::Child;
use sw_session_api::SessionError;
use sw_session_host::calls::{invalid, wrong_state};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::Nanos;

/// What the work that puts a comment's picture into the project is called.
const KEEP_TASK: &str = "area.comment";

/// Why a comment names no area beside other targets.
const ALONE: &str = "a comment on an area has no other target";
/// Why a comment on an area without a time is refused.
const NO_TIME: &str = "a comment on an area names its time";
/// Why a comment on an area of no project is refused.
const NO_PROJECT: &str = "the area is of no project: a comment is saved in one";
/// Why a comment on an area of another project is refused.
const ELSEWHERE: &str = "the area is of another project than the call";
/// Why a comment on an area is refused once its project holds [AREA_PICTURES_MAX].
const PICTURES_FULL: &str = "the pictures of this project's comments take 64 MiB: delete some";
/// Why a project that lets go of its oldest data takes no picture.
const NOT_KEPT: &str = "this project drops its oldest data: save it as a file first";
/// Why a picture too big to keep, which cannot be made smaller, is refused.
const PICTURE_UNREAD: &str = "the area's picture cannot be made small enough to keep";

/// What the commands of `session.threads` answer.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The area a comment is on and the time it is placed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AreaSpot {
    area: AreaId,
    at: SessionTime,
}

/// The area among `targets`; `None` for a comment on none.
///
/// # Errors
///
/// When it is not the only target, or names no time.
pub(crate) fn area_in(targets: &[TargetOwned]) -> Reply<Option<AreaSpot>> {
    let area = targets.iter().find_map(|target| match target {
        TargetOwned::Area { area, at } => Some((*area, *at)),
        _ => None,
    });
    match area {
        None => Ok(None),
        Some(_) if targets.len() > 1 => Err(invalid(0, ALONE)),
        Some((_, None)) => Err(invalid(0, NO_TIME)),
        Some((area, Some(at))) => Ok(Some(AreaSpot { area, at })),
    }
}

/// Starts a thread that says `comment` on the area and at the time of `spot`, in `session`, the caller's.
pub(crate) async fn comment(
    process: &Arc<Process>,
    cx: &CallContext,
    session: &Arc<Session>,
    (spot, comment): (AreaSpot, CommentOwned),
) -> Reply<EntryRef> {
    let viewer = PictureArea::new(process).viewer(cx)?;
    let seen = locked(&process.areas).seen(spot.area, &viewer);
    let Seen::Open(kept) = seen else {
        // an area that is not the agent's is told as one that is not there
        return Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownItem }));
    };
    match kept.area.project {
        None => return Err(wrong_state(NO_PROJECT)),
        Some(project) if project != session.id => return Err(wrong_state(ELSEWHERE)),
        Some(_) => {}
    }
    let store = Arc::clone(session.tapes().captures().store());
    let child = blocking(&*process.tasks, KEEP_TASK, move || about(&store, &kept)).await??;
    let targets = [TargetOwned::Time(spot.at)];
    let placed = edit_in(session, cx, Args::FIRST, |tapes, by| {
        tapes.comment_with(by, &targets, comment, core::slice::from_ref(&child))
    })?;
    Ok(placed.item)
}

/// What the comment on `kept` is about, its picture put into `store`.
fn about(store: &Store, kept: &AreaKept) -> Reply<Child> {
    let value = note::of(&kept.area).to_ww_bytes_owned();
    let value = value.map_err(|error| Error::internal(format!("the area's note does not encode: {error:?}")))?;
    let png = pixels::fitted(&kept.picture.png, AREA_PICTURE_MAX).map_err(|_| wrong_state(PICTURE_UNREAD))?;
    room_for(pictures_in(store), u64::try_from(png.len()).unwrap_or(u64::MAX))?;
    let picture = store.put_attachment(&png).map_err(|error| not_put(&error))?;
    Ok(Child {
        on: None,
        payload: TypedItemOwned { ty: sw_items::type_ref_owned(AREA_NOTE_PATH), value },
        attachments: vec![picture],
    })
}

/// The bytes the pictures of the comments in `store` take, one kept twice counted once.
fn pictures_in(store: &Store) -> u64 {
    let items = store.project().user_items();
    let notes = items.iter().filter(|(item, _)| note::is_note(&item.payload.ty));
    let pictures: BTreeSet<BlobRef> = notes.flat_map(|(item, _)| item.attachments.iter().copied()).collect();
    pictures.iter().fold(0, |sum, picture| sum.saturating_add(picture.len))
}

/// Whether a project whose comments' pictures take `held` bytes takes one of `more`.
fn room_for(held: u64, more: u64) -> Reply<()> {
    if held.saturating_add(more) > AREA_PICTURES_MAX {
        Err(wrong_state(PICTURES_FULL))
    } else {
        Ok(())
    }
}

/// Why the store did not take a picture, as the command answers it.
fn not_put(error: &StoreError) -> CallError<SessionError> {
    match error {
        StoreError::Refused(Refused::AttachmentsFull { .. } | Refused::AttachmentAboveMax { .. }) => wrong_state(PICTURES_FULL),
        StoreError::Refused(Refused::InMemory { .. }) => wrong_state(NOT_KEPT),
        other => Error::internal(format!("the area's picture was not kept: {other}")).into(),
    }
}

impl Commands {
    /// The times to offer for a comment on `area`, the one to propose first: that of the drawing or of what its widgets
    /// told, the playhead of its project, the middle of what the project's timeline shows. Empty for an area of no open
    /// project. The person chooses: no comment is placed at one of them by itself.
    ///
    /// `moving` is the cursor and the window of a timeline that moves by itself: the shared view, which hears of them
    /// once it rests, is not asked for them then.
    pub fn proposed_times(&self, area: &AreaOwned, moving: Option<(Option<SessionTime>, TimeRange)>) -> Vec<ProposedTime> {
        let session = area.project.and_then(|id| self.process.with_sessions(|sessions| sessions.get(id).cloned()));
        let Some(session) = session else { return Vec::new() };
        let view = session.view();
        let state = view.get();
        let (cursor, visible) = moving.unwrap_or((state.cursors.playhead, state.visible.range));
        let proposed = |from| move |at| ProposedTime { at, from };
        let cursor = cursor.map(proposed(TimeFrom::Cursor));
        let shown = middle(visible).map(proposed(TimeFrom::Shown));
        [area.time, cursor, shown].into_iter().flatten().collect()
    }
}

/// The middle of `range`; `None` for an empty one, as that of a timeline that showed nothing yet.
fn middle(range: TimeRange) -> Option<SessionTime> {
    let (start, end) = (range.start.raw(), range.end.raw());
    (start < end).then(|| SessionTime::new(Nanos::new(start.midpoint(end))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    fn area(at: Option<SessionTime>) -> TargetOwned {
        TargetOwned::Area { area: AreaId(3), at }
    }

    #[test]
    fn an_area_is_commented_on_alone_and_at_a_time() {
        assert_eq!(area_in(&[TargetOwned::Time(at(1))]).expect("no area"), None);
        let spot = AreaSpot { area: AreaId(3), at: at(7) };
        assert_eq!(area_in(&[area(Some(at(7)))]).expect("its time is there"), Some(spot));
        assert!(area_in(&[area(None)]).is_err(), "nothing picks a time for the caller");
        assert!(area_in(&[TargetOwned::Time(at(1)), area(Some(at(7)))]).is_err(), "it is the only target");
    }

    #[test]
    fn the_pictures_of_a_project_fill_up() {
        assert!(room_for(AREA_PICTURES_MAX - 4, 4).is_ok());
        assert!(room_for(AREA_PICTURES_MAX - 4, 5).is_err());
        assert!(room_for(u64::MAX, 1).is_err(), "nothing wraps around");
    }

    #[test]
    fn the_middle_of_what_nothing_shows_is_no_time() {
        assert_eq!(middle(TimeRange { start: at(0), end: at(0) }), None);
        assert_eq!(middle(TimeRange { start: at(-10), end: at(30) }), Some(at(10)));
        let whole = TimeRange { start: at(i64::MIN), end: at(i64::MAX) };
        assert!(middle(whole).is_some(), "the longest range has one too");
    }

    #[test]
    fn a_reason_is_told_whole() {
        for why in [ALONE, NO_TIME, NO_PROJECT, ELSEWHERE, PICTURES_FULL, NOT_KEPT, PICTURE_UNREAD] {
            assert!(why.len() <= 64, "an answer holds 64 bytes of {why:?}");
        }
    }
}
