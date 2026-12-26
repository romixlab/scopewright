//! What a comment or a marker says, as the project keeps it.

use super::{ArgumentError, ItemError};
use sw_api_types::eventfull_core::{CommentOwned, MarkerOwned, TypeRefOwned, TypedItemOwned, is_comment, type_ref_owned};
use sw_api_types::{LookupError, MarkerKind};
use sw_view_api::MARKER_NAME_MAX;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};

/// The path of eventfull's comment in its crate.
const COMMENT_PATH: &str = "Comment";
/// The path of eventfull's marker in its crate.
const MARKER_PATH: &str = "Marker";

/// A comment or a marker, eventfull's own types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Note {
    /// A text on a target, or a reply.
    Comment(CommentOwned),
    /// A named place.
    Marker(MarkerOwned),
}

impl Note {
    /// What `payload` says; `None` for another type, or one that does not decode, as of a later revision.
    pub(crate) fn of(payload: &TypedItemOwned) -> Option<Self> {
        if is_comment(&payload.ty) {
            CommentOwned::from_ww_bytes_owned(&payload.value).ok().map(Self::Comment)
        } else if is_marker(&payload.ty) {
            MarkerOwned::from_ww_bytes_owned(&payload.value).ok().map(Self::Marker)
        } else {
            None
        }
    }

    /// The payload of the project's item that holds it.
    pub(crate) fn payload(&self) -> Result<TypedItemOwned, ItemError> {
        let (path, value) = match self {
            Self::Comment(comment) => (COMMENT_PATH, comment.to_ww_bytes_owned()),
            Self::Marker(marker) => (MARKER_PATH, marker.to_ww_bytes_owned()),
        };
        Ok(TypedItemOwned {
            ty: type_ref_owned(path),
            value: value.map_err(ItemError::Encode)?,
        })
    }

    /// How many bytes of text it holds.
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Comment(comment) => comment.text.len(),
            Self::Marker(marker) => marker.name.len(),
        }
    }

    /// Changes what it says: a comment's text, a marker's name.
    pub(crate) fn set_text(&mut self, text: &str) -> Result<(), ItemError> {
        match self {
            Self::Comment(comment) => comment.text = text.to_owned(),
            Self::Marker(_) if text.len() > MARKER_NAME_MAX => return Err(ItemError::Argument(ArgumentError::NameTooLong)),
            Self::Marker(marker) => marker.name = text.to_owned(),
        }
        Ok(())
    }

    /// Makes the marker one of `kind`; a comment has no kind and is refused as no marker of the project.
    pub(crate) fn set_kind(&mut self, kind: MarkerKind) -> Result<(), ItemError> {
        match self {
            Self::Comment(_) => Err(ItemError::Lookup(LookupError::UnknownEntry)),
            Self::Marker(marker) => {
                marker.kind = kind;
                Ok(())
            }
        }
    }
}

/// Whether a payload of type `ty` is eventfull's own marker.
fn is_marker(ty: &TypeRefOwned) -> bool {
    ty.path == MARKER_PATH && ty.krate.crate_id == type_ref_owned(MARKER_PATH).krate.crate_id
}
