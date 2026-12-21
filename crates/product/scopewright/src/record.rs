//! The bottom bar's record button, on every page, which opens and closes the Sources tool docked in the left panel:
//! what to record, Record and Stop.
//!
//! The button is a grey dot while nothing records, and red with the word "Recording" while a session of the app does.

use egui::Ui;
use sw_commands::Commands;
use ve_dash::Item;
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tone};

/// The bottom bar's slot of the record button and the transport.
pub(crate) const TRANSPORT: &str = "transport";

/// What the button is named while nothing records.
const RECORD_NAME: &str = "Record: Sources";
/// What the button is named while a session records.
const RECORDING_NAME: &str = "Recording: Sources";

/// What records now, for the button's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recording {
    Nothing,
    /// The session the window shows.
    Shown,
    /// Another open session.
    Other,
}

impl Recording {
    /// What records as `commands`' window sees it.
    fn of(commands: &Commands) -> Self {
        if commands.records() {
            Self::Shown
        } else if commands.any_records() {
            Self::Other
        } else {
            Self::Nothing
        }
    }

    /// The record button.
    fn button(self) -> ActionButton {
        let recording = format!("{} Recording", ph::RECORD);
        let (text, name, tone, hover) = match self {
            Self::Nothing => (
                ph::RECORD.to_owned(),
                RECORD_NAME,
                Tone::Neutral,
                "Nothing records. Opens or closes Sources: tick what to record and start",
            ),
            Self::Shown => (
                recording,
                RECORDING_NAME,
                Tone::Crit,
                "This project records. Opens or closes Sources, where Stop ends it",
            ),
            Self::Other => (
                recording,
                RECORDING_NAME,
                Tone::Crit,
                "Another open project records: show its tab to stop it. Opens or closes this project's Sources",
            ),
        };
        ActionButton::icon(text, name, hover).tone(tone)
    }
}

/// Draws the record button into the bottom bar as `commands` tell what records; whether it was pressed.
pub(crate) fn button(ui: &mut Ui, commands: &Commands) -> bool {
    ui.add(Recording::of(commands).button()).clicked()
}

/// The bottom bar's slot of the record button and `transport`.
pub(crate) fn item(transport: &sw_timeline_ui::TransportBar) -> Item {
    Item::slot(TRANSPORT, "Transport", transport.width())
}
