//! The bottom bar's record key, on every page, which opens and closes the Sources tool docked in the left panel:
//! what to record, Record and Stop. It is the first key of the transport.
//!
//! Its light is grey while nothing records, red while the window's session does and a red ring while another open
//! session does.

use sw_commands::Commands;
use ve_dash::Item;
use ve_theme::transport::{KeyText, RecordKey, RecordLight};

/// The bottom bar's slot of the transport.
pub(crate) const TRANSPORT: &str = "transport";

/// The record key as `commands`' window sees what records, pressed while Sources is `open`.
pub(crate) fn key(commands: &Commands, open: bool) -> RecordKey {
    let (light, tip) = if commands.records() {
        (RecordLight::Recording, "This project records. Opens or closes Sources, where Stop ends it")
    } else if commands.any_records() {
        (
            RecordLight::Elsewhere,
            "Another open project records: show its tab to stop it. Opens or closes this project's Sources",
        )
    } else {
        (RecordLight::Idle, "Nothing records. Opens or closes Sources: tick what to record and start")
    };
    RecordKey { light, open, text: KeyText::new(tip) }
}

/// The bottom bar's slot of `transport`, one piece with the bar.
pub(crate) fn item(transport: &sw_timeline_ui::TransportBar) -> Item {
    Item::slot(TRANSPORT, "Transport", transport.width()).flush()
}
