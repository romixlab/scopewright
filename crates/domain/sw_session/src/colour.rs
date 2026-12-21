//! A project's own colour (PLAT-8): an index into the host's palette, kept as a user item of the project, the way
//! a comparison's layout is, so a default picked when the session opens stays across save and reopen like one the
//! person set.

use crate::item::put_payload;
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use sw_api_types::eventfull_core::{EntryRef, ProjectState, TypeRefOwned, TypedItemOwned};
use sw_items::colour::{PROJECT_COLOUR_PATH, ProjectColour};
use sw_items::{ITEMS_CRATE, ITEMS_VERSION, WIRE};
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use ww_si::Index;
use ww_si::units::Entry;

impl Tapes {
    /// This project's own colour, an index into the host's palette; `None` for a project that never had one.
    pub fn colour(&self) -> Option<Index<Entry, u8>> {
        colour_of(&self.captures().store().project().state()).map(|(_, index)| index)
    }

    /// Gives this project colour `index`: an entry of the app's, its own item when it has one.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for.
    pub fn set_colour(&mut self, index: Index<Entry, u8>) -> Result<(), TapeError> {
        let value = ProjectColour { index }.to_ww_bytes_owned().map_err(TapeError::Encode)?;
        let payload = TypedItemOwned { ty: colour_type(), value };
        let had = colour_of(&self.captures().store().project().state()).map(|(id, _)| id);
        put_payload(self.captures(), had, payload)?;
        Ok(())
    }
}

/// The colour item of the project of `state` and its index; `None` for a project with none.
fn colour_of(state: &ProjectState) -> Option<(EntryRef, Index<Entry, u8>)> {
    state.items.iter().find_map(|(id, item)| {
        let ty = &item.payload.ty;
        if ty.krate.crate_id != ITEMS_CRATE || ty.path != PROJECT_COLOUR_PATH {
            return None;
        }
        ProjectColour::from_ww_bytes_owned(&item.payload.value).ok().map(|colour| (*id, colour.index))
    })
}

/// The type of the colour item: `sw_items::ProjectColour` on the crate's stable line.
fn colour_type() -> TypeRefOwned {
    TypeRefOwned {
        bundle: Vec::new(),
        krate: ITEMS_VERSION.make_owned(),
        path: PROJECT_COLOUR_PATH.into(),
        wire: Some(WIRE),
    }
}

#[cfg(test)]
mod tests {
    use crate::Tapes;
    use sw_capture::Captures;
    use ww_si::Index;

    /// A session on the project file at `path`.
    fn on(path: &std::path::Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), crate::fixtures::clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    #[test]
    fn a_set_colour_opens_again_with_the_project() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("coloured.wwt");
        let mut tapes = on(&path, 1);
        assert_eq!(tapes.colour(), None, "no colour until one is set");
        tapes.set_colour(Index::new(2)).expect("kept");
        assert_eq!(tapes.colour(), Some(Index::new(2)));
        drop(tapes);
        let mut tapes = on(&path, 2);
        assert_eq!(tapes.colour(), Some(Index::new(2)), "the colour opens again with the project");
        tapes.set_colour(Index::new(4)).expect("kept again");
        assert_eq!(tapes.colour(), Some(Index::new(4)), "the item is replaced, not added to");
    }
}
