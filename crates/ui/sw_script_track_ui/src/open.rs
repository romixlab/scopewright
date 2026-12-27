//! The wish to see a script in its tile, which the app's window opens.

use sw_across::Across;
use sw_api_types::SessionId;
use sw_script_api::ScriptId;

/// The wish for the tile of a script.
struct Wished(ScriptId);

/// Asks the window of `session` to open the tile of `script`.
pub(crate) fn open(ctx: &egui::Context, session: SessionId, script: ScriptId) {
    Across::of(ctx).hand(session, Wished(script));
    ctx.request_repaint();
}

/// The script whose tile was asked for since the last call, in a session that `is_own`.
pub fn take_script(ctx: &egui::Context, is_own: impl Fn(SessionId) -> bool) -> Option<ScriptId> {
    Across::of(ctx).take(ctx, is_own).map(|Wished(script)| script)
}

#[cfg(test)]
mod tests {
    use super::{open, take_script};
    use sw_api_types::SessionId;
    use sw_script_api::ScriptId;

    #[test]
    fn a_wish_goes_once_to_the_window_of_its_session() {
        let ctx = egui::Context::default();
        open(&ctx, SessionId(3), ScriptId(1));
        assert_eq!(take_script(&ctx, |id| id == SessionId(4)), None, "another session's window leaves it");
        assert_eq!(take_script(&ctx, |id| id == SessionId(3)), Some(ScriptId(1)));
        assert_eq!(take_script(&ctx, |_| true), None, "taken once");
    }
}
