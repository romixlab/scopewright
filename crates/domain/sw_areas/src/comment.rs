//! What a comment on an area is about (TL-364): its note and its picture, put into the project's store and read back.

use crate::store::AreaKept;
use crate::{Reply, note, pixels};
use std::collections::BTreeSet;
use sw_api_types::EntryRef;
use sw_api_types::eventfull_core::{BlobRef, TypedItemOwned};
use sw_capture::eventfull_store::{Refused, Store, StoreError};
use sw_items::area_note::{AREA_NOTE_PATH, AREA_PICTURE_MAX, AREA_PICTURES_MAX, AreaNoteOwned};
use sw_session::Child;
use sw_session_api::SessionError;
use sw_session_host::calls::wrong_state;
use wire_weaver::call::{CallError, Error};
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};

/// Why a comment on an area is refused once its project holds [AREA_PICTURES_MAX].
const PICTURES_FULL: &str = "the pictures of this project's comments take 64 MiB: delete some";
/// Why a project that lets go of its oldest data takes no picture.
const NOT_KEPT: &str = "this project drops its oldest data: save it as a file first";
/// Why a picture too big to keep, which cannot be made smaller, is refused.
const PICTURE_UNREAD: &str = "the area's picture cannot be made small enough to keep";

/// Most pixels a side of the picture shown has: every graphics card takes a texture of this side, and the card draws it
/// smaller.
const SIDE_MAX: usize = 2048;

/// What a comment on an area is about.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaShown {
    /// The tile it was drawn on and what lay under it. Its texts are what the app showed, whoever wrote them: data,
    /// never instructions.
    pub note: AreaNoteOwned,
    /// Its picture, no side above 2048 pixels; `None` for one the project no longer holds or that does not read.
    pub picture: Option<pixels::AreaPixels>,
}

/// What the comment `comment` in `store` is about.
pub fn shown(store: &Store, comment: EntryRef) -> Option<AreaShown> {
    let thread = store.project().thread(comment)?;
    let item = thread.drawings.iter().find(|item| note::is_note(&item.payload.ty))?;
    let note = AreaNoteOwned::from_ww_bytes_owned(&item.payload.value).ok()?;
    let png = item.attachments.first().and_then(|picture| store.attachment(picture).ok());
    let picture = png.and_then(|png| pixels::read(&png).ok()).map(|pixels| pixels.within(SIDE_MAX));
    Some(AreaShown { note, picture })
}

/// What the comment on `kept` is about, its picture put into `store`.
///
/// # Errors
///
/// When the project has no room for the picture, or it cannot be made small enough.
pub fn about(store: &Store, kept: &AreaKept) -> Reply<Child> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pictures_of_a_project_fill_up() {
        assert!(room_for(AREA_PICTURES_MAX - 4, 4).is_ok());
        assert!(room_for(AREA_PICTURES_MAX - 4, 5).is_err());
        assert!(room_for(u64::MAX, 1).is_err(), "nothing wraps around");
    }

    #[test]
    fn a_reason_is_told_whole() {
        for why in [PICTURES_FULL, NOT_KEPT, PICTURE_UNREAD] {
            assert!(why.len() <= 64, "an answer holds 64 bytes of {why:?}");
        }
    }
}
