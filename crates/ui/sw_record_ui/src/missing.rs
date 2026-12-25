//! The devices, and the parts of them, that the session lists no inputs of, each with the reason (AI-7).

use crate::model::Shown;
use egui::Ui;
use sw_api::sw_session_api::{MissingCause, MissingSourcesOwned};
use ve_theme::Tone;

/// Tells what `shown` lacks. The parts of an API this app does not know are one line for each device, which unfolds.
/// Beside inputs only what the app could not read: a device that is away or sends nothing is no news there, but says why
/// the list is empty.
pub(crate) fn notices(ui: &mut Ui, shown: &Shown) {
    let mut told: Vec<&str> = Vec::new();
    for missing in &shown.missing {
        let role = missing.role.0.as_str();
        if part(missing).is_some() {
            if !told.contains(&role) {
                told.push(role);
                let of_role = shown.missing.iter().filter(|other| other.role == missing.role);
                let parts: Vec<_> = of_role.filter_map(part).collect();
                ui.push_id(("record.unknown", role), |ui| sw_panels::unknown_parts(ui, shown.called(role), &parts));
            }
            continue;
        }
        let is_unread = matches!(missing.cause, MissingCause::Unread | MissingCause::Undefined);
        if is_unread || shown.sources.is_empty() {
            let tone = if is_unread { Tone::Warn } else { Tone::Neutral };
            ve_theme::props::notice(ui, tone, said(shown.called(role), missing));
        }
    }
}

/// The name of the part `missing` is and why it is not known; `None` where something else is missing.
fn part(missing: &MissingSourcesOwned) -> Option<(&str, &str)> {
    let path = missing.path.as_ref().filter(|_| missing.cause == MissingCause::Undefined)?;
    Some((path.as_str(), missing.why.as_str()))
}

/// What `missing` of the device `called` lacks and why, in words.
fn said(called: &str, missing: &MissingSourcesOwned) -> String {
    let part = missing.path.as_ref().map(|path| format!(" {}", path.as_str())).unwrap_or_default();
    format!("{called}{part}: {}.", missing.why.as_str())
}
