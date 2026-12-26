//! What the page asks the app to open: a file dialog, a window and another crate's tile are the app's.

use sw_across::Across;
use sw_api::sw_api_types::{DataPathOwned, SessionId};
use sw_api::sw_script_api::ScriptId;

/// What a click on the Data page asks the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataWish {
    /// Choose a file to import and open the import window on it.
    Import,
    /// Open the view that runs a step on this entry of the project.
    Step(DataPathOwned),
    /// Open the tile of this script, or one that offers a new script.
    Script(Option<ScriptId>),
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
