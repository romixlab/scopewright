//! What the page asks the app to open: a file dialog, a window and another crate's tile are the app's. And what the app made,
//! for the page to pick.

use sw_across::Across;
use sw_api::sw_api_types::{DataPathOwned, DataRefOwned, SessionId};
use sw_api::sw_script_api::ScriptId;
use sw_recipe_ui::StepName;

/// What a click on the Data page asks the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataWish {
    /// Choose a file to import and open the import window on it.
    Import,
    /// Choose a file for the project to keep as it is.
    KeepFile,
    /// Open the tile of this table or grid of the project.
    Entry(DataPathOwned),
    /// Open the tile of this entry of another place.
    Elsewhere(DataRefOwned),
    /// Open the view that runs a step on this entry of the project.
    Step(DataPathOwned),
    /// Open that view with this step, which the person chose in the menu of the table there.
    StepOf(DataPathOwned, StepName),
    /// Open the panel of the recipe there, of the one that made the table there, or of a new one on that table.
    Recipe(DataPathOwned),
    /// Open the settings of the project, in the Settings window.
    Settings,
    /// Open the tile of this script, or one that offers a new script.
    Script(Option<ScriptId>),
}

/// The entry the app made last in a session, for the page there to pick.
#[derive(Default)]
struct Made(Option<(SessionId, DataPathOwned)>);

/// Tells the Data page of `session` that the app put an entry at `path`: the page shows and picks it, now or once it is open.
pub fn show_entry(ctx: &egui::Context, session: SessionId, path: DataPathOwned) {
    Across::of(ctx).change(|Made(held)| *held = Some((session, path)));
}

/// The entry to pick in `session`, told since the last call.
pub(crate) fn take_made(ctx: &egui::Context, session: SessionId) -> Option<DataPathOwned> {
    Across::of(ctx).show(ctx, |Made(held)| held.take_if(|(of, _)| *of == session).map(|(_, path)| path))
}

/// The last wish no window took yet, with the session it was made in.
#[derive(Default)]
struct Wished(Option<(SessionId, DataWish)>);

/// Keeps `wish`, made in `session`, for the app, over an earlier one it did not take.
pub(crate) fn tell(ctx: &egui::Context, session: SessionId, wish: DataWish) {
    Across::of(ctx).change(|Wished(held)| *held = Some((session, wish)));
}

/// What the Data page asked since the last call, in any window, in a session that `is_own`; the app follows it.
pub fn take_wish(ctx: &egui::Context, is_own: impl Fn(SessionId) -> bool) -> Option<DataWish> {
    Across::of(ctx).show(ctx, |Wished(held)| held.take_if(|(session, _)| is_own(*session)).map(|(_, wish)| wish))
}

#[cfg(test)]
mod tests {
    use super::{DataWish, take_wish, tell};
    use sw_api::sw_api_types::SessionId;

    #[test]
    fn a_wish_goes_once_to_the_window_of_its_session() {
        let ctx = egui::Context::default();
        tell(&ctx, SessionId(3), DataWish::Import);
        assert_eq!(take_wish(&ctx, |id| id == SessionId(4)), None, "another session's window leaves it");
        assert_eq!(take_wish(&ctx, |id| id == SessionId(3)), Some(DataWish::Import));
        assert_eq!(take_wish(&ctx, |_| true), None, "taken once");
    }
}
