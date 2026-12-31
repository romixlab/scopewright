//! A step tried on a table given with a call (AI-41): the lists of steps, readers and settings, the checks of what was given,
//! the run and its answer.
//!
//! Nothing here allows, adds or looks for a module: [InUse](sw_modules::InUse) has those the person allowed, and of the others
//! their number alone. What a module says goes through `text` before anyone reads it.

mod entries;
mod given;
mod importers;
mod made;
mod options;
mod room;
mod text;
mod work;

pub use entries::{module_info, readers, reference, settings, steps};
pub use given::{Unsuited, suits};
pub use importers::{ChosenImporter, all_importers, chosen_importer, importers};
pub use made::{first_rows, kind_of};
pub use room::{Memory, Over, Room, TRY_BYTES_MAX};
pub use text::{AnswerRoom, ITEMS_BYTES_MAX, Page, count, fits, page, said};
pub use work::{Caller, Chosen, Done, Outcome, Tell, WORKING, Work, broke_off};
