//! What is wrong with an input: a line for each, with the button that helps, and nothing while all is well.

use crate::drawn::Drawn;
use crate::model::Ask;
use crate::parts::Trouble;
use egui::Ui;
use sw_api::sw_session_api::SourceInfoOwned;
use ve_theme::ActionButton;

/// Draws the trouble of `source`; what the person asked for.
// TODO(REC-6): the common lines: a gap, held by a program, unplugged, waiting
pub(crate) fn trouble(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let part = drawn.parts.of(source)?;
    let clicked: Vec<&'static str> = part.trouble(source).iter().filter_map(|trouble| line(ui, trouble)).collect();
    for action in clicked {
        part.act(source, action);
    }
    None
}

/// One line; the action of its button when it was clicked.
fn line(ui: &mut Ui, trouble: &Trouble) -> Option<&'static str> {
    ve_theme::props::notice(ui, trouble.tone, trouble.text.as_str());
    let help = trouble.help.as_ref()?;
    ui.add(ActionButton::new(help.label.as_str(), help.tip.as_str())).clicked().then_some(help.action)
}
