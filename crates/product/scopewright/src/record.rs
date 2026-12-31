//! The bottom bar's record key, on every page, which opens and closes the Record panel docked in the left panel, and the
//! action that opens it from the View menu, the command palette and the keyboard (REC-20). None of them records anything.
//! The key is the first of the transport.
//!
//! Its light is grey while nothing records, red while the window's session does and a red ring while another open
//! session does.

use sw_commands::Commands;
use ve_basics::actions::Action;
use ve_dash::Item;
use ve_theme::transport::{KeyText, RecordKey, RecordLight};

/// The bottom bar's slot of the transport.
pub(crate) const TRANSPORT: &str = "transport";

/// The id of the action that opens the Record panel.
pub(crate) const OPEN: &str = "record.open";

/// The id of the bottom bar's entry for live traffic.
const TRAFFIC: &str = "live-traffic";

/// Its place in the View menu, after the pages.
const ORDER: i32 = 5;

/// The action that opens the Record panel and records nothing: "Record" in the View menu and the command palette.
pub(crate) const fn action() -> Action {
    Action::new(OPEN, "Record")
        .group("View")
        .order(ORDER)
        .keys(&["Ctrl+R"])
        .help("Opens the Record panel: every input with its level. Nothing records until you press Record there")
}

/// The record key as `commands`' window sees what records, pressed while the Record panel is `open`.
pub(crate) fn key(commands: &Commands, open: bool) -> RecordKey {
    let (light, tip) = if commands.records() {
        (RecordLight::Recording, "This project records. Opens or closes the Record panel, where Stop ends it")
    } else if commands.any_records() {
        (
            RecordLight::Elsewhere,
            "Another open project records: show its tab to stop it. Opens or closes this project's Record panel",
        )
    } else {
        (
            RecordLight::Idle,
            "Nothing records. Opens or closes the Record panel: pick an input and start there",
        )
    };
    RecordKey { light, open, text: KeyText::new(tip) }
}

/// The bottom bar's entry while live traffic is captured, on every page: what is captured and where it goes (NET-8).
pub(crate) fn traffic_item(commands: &Commands) -> Option<Item> {
    let run = commands.live_traffic()?;
    let label = if run.is_open {
        "Captures live traffic"
    } else {
        "Starts to capture"
    };
    let hover = format!(
        "{} {} Stop in the Record panel or in the Live traffic view ends it",
        run.what.as_str(),
        run.goes_to.as_str()
    );
    Some(Item::text(label).id(TRAFFIC).hover(hover))
}

/// The bottom bar's slot of `transport`, one piece with the bar.
pub(crate) fn item(transport: &sw_timeline_ui::TransportBar) -> Item {
    Item::slot(TRANSPORT, "Transport", transport.width()).flush()
}
