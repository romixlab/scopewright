//! A panel's feed that follows the session, and the frame of a panel in its widget.

use crate::Api;
use crate::changes::{self, Changes};
use egui::Ui;
use sw_api::sw_session_api::ChangeKind;
use ve_basics::calls::Feed;
use ve_theme::Tone;

/// A feed of reads and commands that reads in the first frame, then when the session of `api` changed in a way
/// `shows` is true for.
pub fn following<T>(api: Api, shows: fn(&ChangeKind) -> bool) -> Feed<T, Changes> {
    Feed::with_trigger(Changes::new(changes::opener(api), shows))
}

/// A frame of a widget's `panel`, drawn by `draw`; without one, the reason: the widget's context holds no session.
pub fn show<P>(panel: Option<&mut P>, ui: &mut Ui, draw: impl FnOnce(&mut P, &mut Ui)) {
    match panel {
        Some(panel) => draw(panel, ui),
        None => {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this panel no command API.");
        }
    }
}
