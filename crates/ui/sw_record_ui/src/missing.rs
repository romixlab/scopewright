//! The devices, and the parts of them, that the session lists no inputs of, each with the reason (AI-7).

use crate::model::Shown;
use egui::Ui;
use sw_api::sw_session_api::{MissingCause, MissingSourcesOwned};
use ve_theme::Tone;

/// Tells what `shown` lacks. Beside inputs only what the app could not read: a device that is away or sends nothing is no
/// news there, but says why the list is empty.
pub(crate) fn notices(ui: &mut Ui, shown: &Shown) {
    for missing in &shown.missing {
        let is_unread = matches!(missing.cause, MissingCause::Unread | MissingCause::Undefined);
        if is_unread || shown.sources.is_empty() {
            let tone = if is_unread { Tone::Warn } else { Tone::Neutral };
            ve_theme::props::notice(ui, tone, said(shown.called(missing.role.0.as_str()), missing));
        }
    }
}

/// What `missing` of the device `called` lacks and why, in words.
fn said(called: &str, missing: &MissingSourcesOwned) -> String {
    let part = missing.path.as_ref().map(|path| format!(" {}", path.as_str())).unwrap_or_default();
    format!("{called}{part}: {}.", missing.why.as_str())
}
