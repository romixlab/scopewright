//! The tile of a project that closed: it says so as its owner, and the app closes it (PLAT-8).

use ve_widget::{Owner, Widget};

/// The owner's key of a tile whose project closed; a project's own is its session's number.
const CLOSED: &str = "closed";

/// What a widget gives as its owner once its project closed ([sw_commands::Holding::has_closed]).
pub fn closed_project() -> Owner {
    Owner::new(CLOSED, "Closed project")
}

/// Whether the project `widget` belonged to closed, so its tile closes too. A view whose run left a project still open,
/// such as with a tape removed, stays: an undo brings the run back.
pub fn outlived_project(widget: &dyn Widget) -> bool {
    widget.owner().is_some_and(|owner| owner.key == CLOSED)
}
