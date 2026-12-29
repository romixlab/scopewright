//! The ways into a project's data (DATA-1): files dropped on the page, what the clipboard holds, and the cards that ask about
//! them.
//!
//! One file goes into the import window at once. Several stand on a [card](pile_ui) that says what they are and what they take.
//! What is large, or takes from the room that is kept free, is [asked for](size_ui) once, with its size and what is left.
//! The cards only draw: the app has the files.

mod card;
mod paste;
mod pile;
mod size;

pub(crate) use paste::{Came, Pasting};
pub use pile::{PileAnswer, Weighed, pile_ui};
pub use size::{SizeAnswer, size_ui};

use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::{ImportAsOwned, ImportFromOwned, NewImportOwned};
use sw_data::names;
use ww_api::prelude::MaxLen;

/// Most files that wait on the card at once, as many as one import of many files takes; more are refused, each by name.
pub const DROPS_MAX: usize = 1000;

/// What keeps the file called `name` as it is, under `files/` by its own name. It is read where it was opened, so nothing here
/// says where that is.
///
/// # Errors
///
/// Why no file of a project may have that name, in words.
pub fn kept_as_it_is(name: &str) -> Result<NewImportOwned, String> {
    let name = names::check(name).map_err(|error| error.to_string())?;
    let to = MaxLen::new(format!("files/{name}")).map_err(|error| error.to_string())?;
    Ok(NewImportOwned {
        from: ImportFromOwned::Text(MaxLen::default()),
        becomes: ImportAsOwned::File,
        path: DataPathOwned(to),
        conditions: MaxLen::default(),
        note: MaxLen::default(),
        replace: false,
    })
}
