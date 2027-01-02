//! What a person chose in a lane's menu of how its track says an orientation (TL-384): the timeline asks for the change, and it is
//! made here as the person's own, so that one undo of theirs takes it back.

use eventfull_timeline::widget::EditEvent;
use eventfull_view::comments::Written;
use eventfull_view::edit::{EditError, PathWriter};
use sw_api::sw_api_types::eventfull_core::PathEditOwned;
use sw_capture::eventfull_store::Store;
use sw_commands::Commands;

/// Writes what the menu of a lane changes of the project's named values, as the person of these commands.
pub(crate) struct AsPerson(pub(crate) Commands);

impl PathWriter for AsPerson {
    fn write(&mut self, _store: &Store, edit: PathEditOwned) -> Result<Written, EditError> {
        self.0.edit_path(edit).map(Written::Made).map_err(EditError::Store)
    }
}

/// Tells in the window `ctx` draws what the project refused of the change that `edited` tells of; one made there reaches whoever
/// follows the session of `commands`.
pub(crate) fn tell_edit(ctx: &egui::Context, commands: &Commands, edited: Option<EditEvent>) {
    let why = match edited {
        Some(EditEvent::Refused(why)) => why,
        Some(EditEvent::Conflict) => "somebody else changed it in the meantime: choose again".to_owned(),
        // TODO(REC-27): "Keep it" and "Let it go" in the menus of the widget write as the store's own actor, so Ctrl+Z of the person
        // passes them over: eventfull names a person only with an editor of items, which this timeline has none of
        Some(EditEvent::Made(entry)) => return commands.made_on_timeline(entry),
        Some(EditEvent::Host(_) | EditEvent::Sent) | None => return,
    };
    sw_panels::notice::raise(ctx, "The lane was not changed", why);
}
