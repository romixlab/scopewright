//! The Record panel (REC-1): every input with its live level, its own record button, its set-up and its trouble.
//!
//! [`RecordPanel`] reads the session's inputs and follows their levels through the command API behind its gate, as an
//! agent does; every click is an [`Ask`], sent the same way. A part of the panel is a module of its own that draws
//! from `drawn::Drawn` and gives back what the person asked for.
//!
//! [`InputParts`] is what one kind of input adds: a sound card its gain, its knob and its driver. The product crate
//! hands the parts in, so this crate depends on no kind of input.
//!
//! [level_bar] and [card_choice] are the panel's level and choice of a card for a voice that is in no recording (PLAT-82).

mod delay;
mod drawn;
mod empty;
mod follow;
mod header;
mod inputs;
mod laid;
mod lanes;
mod level;
mod list;
mod meter;
mod missed;
mod missing;
mod mode;
mod model;
mod offer;
mod panel;
mod parts;
mod preview;
mod refusals;
mod row;
mod setup;
mod strays;
mod ticks;
mod tracks;
mod trouble;
mod verdict;
mod wide;

pub use empty::{NO_INPUT, Way};
pub use header::{RECORD, STOP};
pub use level::{card_choice, level_bar};
pub use model::{Ask, Key};
pub use panel::{RECORD_TITLE, RecordPanel};
pub use parts::{Help, Input, InputParts, LevelControl, PicturePlace, Trouble};
pub use preview::preview_chip;
pub use strays::ADOPT;
pub use ticks::Ticks;
pub use wide::WIDE_FROM;
