//! One step of the person that arranges a panel, as it changes the text.

use crate::add::{Addition, with_part};
use crate::edit::EditError;
use crate::place::with_places;
use crate::remove::without_part;
use ww_panel::Position;

/// One step: an undo takes it back as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// These parts stand in these places.
    Place(Vec<(String, Position)>),
    /// A new part.
    Add(Box<Addition>),
    /// The part with this id goes, with what stands in it.
    Remove(String),
}

impl Step {
    /// The text of the panel `text` after this step.
    ///
    /// # Errors
    ///
    /// [EditError] when the text does not take it. The text stays as it was then.
    pub fn on(&self, text: &str) -> Result<String, EditError> {
        match self {
            Self::Place(places) => with_places(text, places),
            Self::Add(new) => with_part(text, new).map(|added| added.text),
            Self::Remove(id) => without_part(text, id),
        }
    }
}
