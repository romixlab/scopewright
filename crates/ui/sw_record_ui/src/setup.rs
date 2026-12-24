//! Set up of an input: its name, its rate and bits, its tracks, then what its kind adds, and Technical details.

use crate::drawn::Drawn;
use crate::model::{Ask, Key};
use crate::parts::Input;
use crate::tracks;
use egui::Ui;
use sw_api::sw_session_api::SourceInfoOwned;

/// Draws the set-up of `source`; what the person asked for.
// TODO(REC-4): the name, the rate and bits with the time that fits, the note, the fold of Technical details
pub(crate) fn set_up(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let off = drawn.off(source);
    let input = Input { source, info: drawn.shown.input(&source.source), off };
    let mut ask = tracks::tracks(ui, input);
    let details = drawn.view.details.contains(&Key::of(&source.source));
    if let Some(part) = drawn.parts.of(source) {
        ask = ask.or(part.set_up(ui, input));
        if details {
            part.details(ui, input);
        }
    }
    ask
}
