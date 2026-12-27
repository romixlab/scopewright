//! What a tour asks of the view besides play.

use crate::CAPTION_MAX;
use sw_api_types::ActorId;
use ww_api::prelude::*;

/// What the strip under the timeline shows.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Caption<'i> {
    /// Its text, never empty.
    pub text: MaxLen<&'i str, CAPTION_MAX>,
    /// Somebody waits for its Next button.
    pub waits: bool,
    /// Who set it.
    pub by: ActorId,
}
