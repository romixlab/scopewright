//! The areas a person drew around in a window (PLAT-79): kept with their pictures and those that hold them, who may see
//! one, and what a comment on one keeps of it.
//!
//! [Areas] holds them; an [AreaHold] keeps one there. [about] and [shown] write and read what a comment on an area is
//! about (TL-364), [outlined] the outline of a shape drawn on the lanes (TL-12). The commands over them are
//! `sw_commands`'.

mod comment;
mod note;
mod pixels;
mod shapes;
mod store;
mod viewer;

pub use comment::{AreaShown, about, shown};
pub use pixels::AreaPixels;
pub use shapes::{Outline, outlined, seated};
pub use store::{AREA_BYTES_MAX, AreaHold, AreaKept, AreaNoRoom, AreaPictures, Areas, ForAgents, ReportPngs, Seen};
pub use viewer::{Terminal, TileSeen, Viewer};

use sw_session_api::SessionError;
use wire_weaver::call::CallError;

/// What the commands of `session.threads` answer.
type Reply<T> = Result<T, CallError<SessionError>>;
