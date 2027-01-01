//! The four pages on the left panel's rail (`vhrd_egui` CHR-36): Timeline, Data, Devices and Captures; the
//! Record panel, docked in the left panel's lower split (`vhrd_egui` CHR-37) by the bottom bar's record button.
//!
//! Each page has tiles of its own (`ve_app` WID-15). The Timeline page always holds the timeline, which offers the
//! ways to start while nothing is recorded, the Data page the list of the project's data and the Devices page the device
//! list; the app opens each again where a layout lacks it. Another page with no widget open shows its empty state: what will appear there.

use egui::Ui;
use ve_app::ve_shell::{PaletteItem, Tab};
use ve_basics::actions::Action;
use ve_theme::EmptyState;
use ve_theme::icons::ph;

/// The pages' title as the shell's places.
pub(crate) const PAGES_TITLE: &str = "Pages";

/// The command palette's group of pages, which `@` narrows to.
pub(crate) const PAGES_GROUP: &str = "Pages";

/// The Record panel's id among the tools, from before it replaced the Sources tree, so a saved layout still opens it; a
/// fresh layout picks it, closed.
pub(crate) const RECORD_TOOL: &str = "sources";

/// A page: an icon on the left panel's rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// What is happening now: the timeline, with the item table and the control widgets beside it.
    Timeline,
    /// What is in the project beside its recordings: tables, pictures, files, scripts, settings.
    Data,
    /// What is connected and what it is.
    Devices,
    /// What was recorded before: saved sessions and imports.
    Captures,
}

impl Page {
    /// Every page, in the rail's order; the first is the default.
    pub const ALL: [Self; 4] = [Self::Timeline, Self::Data, Self::Devices, Self::Captures];

    /// The page's id: the place's on the rail and in the saved layout, its desk's in `ve_app`. The Timeline page
    /// keeps `session`, its id from before it was renamed, so a saved layout opens it with its tiles.
    /// The Data page keeps `library`, the id of the empty page it took the place of.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Timeline => "session",
            Self::Data => "library",
            Self::Devices => "devices",
            Self::Captures => "captures",
        }
    }

    /// The id of every page, in the rail's order.
    pub(crate) fn keys() -> [&'static str; 4] {
        Self::ALL.map(Self::key)
    }

    /// The page with the id `key`.
    pub fn of(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }

    /// The page's name on its rail icon's hover card, the palette and the View menu.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Timeline => "Timeline",
            Self::Data => sw_data_ui::DATA_TITLE,
            Self::Devices => "Devices",
            Self::Captures => "Captures",
        }
    }

    /// The page's icon on the rail and in the palette.
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Timeline => ph::WAVEFORM,
            Self::Data => ph::TABLE,
            Self::Devices => ph::CPU,
            Self::Captures => ph::ARCHIVE,
        }
    }

    /// What the page answers, on its rail icon's hover card and in the palette.
    pub const fn about(self) -> &'static str {
        match self {
            Self::Timeline => "What is happening now: the session's tracks on one time axis, tables and controls beside",
            Self::Data => "What is in this project beside its recordings: tables, pictures, files, scripts, settings",
            Self::Devices => "What is connected and what it is: label, firmware, settings, its interface tree",
            Self::Captures => "What was recorded before: saved sessions and imports to open, compare, export",
        }
    }

    /// The id of the View menu's action that shows the page.
    pub const fn action_id(self) -> &'static str {
        match self {
            Self::Timeline => "page.timeline",
            Self::Data => "page.data",
            Self::Devices => "page.devices",
            Self::Captures => "page.captures",
        }
    }

    /// The page whose View menu action is `id`.
    pub fn of_action(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.action_id() == id)
    }

    /// The View menu's action that shows the page, Ctrl+1 to Ctrl+4 in the rail's order.
    pub const fn action(self) -> Action {
        let (keys, order): (&'static [&'static str], i32) = match self {
            Self::Timeline => (&["Ctrl+1"], 1),
            Self::Data => (&["Ctrl+2"], 2),
            Self::Devices => (&["Ctrl+3"], 3),
            Self::Captures => (&["Ctrl+4"], 4),
        };
        Action::new(self.action_id(), self.title())
            .group("View")
            .order(order)
            .keys(keys)
            .toggle()
            .help(self.about())
    }

    /// Whether the page always holds a widget of its own, so it never shows an empty state.
    pub const fn is_anchored(self) -> bool {
        matches!(self, Self::Timeline | Self::Data | Self::Devices)
    }

    /// What the page says while it has no widget open; nothing for a page that always holds one.
    fn empty(self) -> Option<EmptyState> {
        Some(match self {
            Self::Timeline | Self::Data | Self::Devices => return None,
            Self::Captures => EmptyState::new("No captures yet").text(
                "Saved sessions and imported files show here to open, compare and export, once captures \
                 (PLAT-11) are built.",
            ),
        })
    }
}

/// Draw the empty state of the page `key` into the centre; it offers nothing to click.
pub(crate) fn empty(ui: &mut Ui, key: &str) {
    let Some(page) = Page::of(key) else {
        ui.weak(format!("No page {key} in this build"));
        return;
    };
    if let Some(empty) = page.empty() {
        let shown = empty.show(ui);
        debug_assert!(shown.clicked.is_none(), "the pages' empty states have no action");
    }
}

/// The pages as the shell's places on the rail; a page with widgets open or one of its own shows its tiles
/// (`body`), the others their empty state.
pub(crate) fn places(is_empty: impl Fn(&str) -> bool) -> Vec<Tab> {
    Page::ALL
        .into_iter()
        .map(|p| {
            let tab = Tab::new(p.key(), p.icon(), p.title()).summary(p.about());
            if is_empty(p.key()) && !p.is_anchored() { tab } else { tab.body() }
        })
        .collect()
}

/// The Agent panel's id: it starts an agent in a tile (AI-38).
pub(crate) const AGENT_TOOL: &str = "agent";

/// The left panel's tools: the Agent panel with its icon on the rail, and the Record panel, which the record button
/// opens ([crate::record]), so it has no toggle on the rail; the Share panel ([crate::sharing]) has none either. The Agents panel opens from the Edit menu ([crate::edit]).
pub(crate) fn tools() -> Vec<Tab> {
    vec![
        Tab::new(RECORD_TOOL, ph::RECORD, sw_record_ui::RECORD_TITLE)
            .summary("Every input with its level: what to record, how, and Record and Stop")
            .off_rail(),
        Tab::new(AGENT_TOOL, ph::ROBOT, sw_agent_ui::AGENT_INFO.base_title)
            .summary("Start Claude, Codex, Gemini or a shell in a tile, on this project, or open a terminal on a serial port"),
        crate::sharing::tab(),
    ]
}

/// The pages as entries of the command palette.
pub(crate) fn palette() -> impl Iterator<Item = PaletteItem<'static>> {
    Page::ALL.into_iter().map(|p| PaletteItem::new(p.key(), p.title()).icon(p.icon()).help(p.about()))
}

/// The View menu's actions that show the pages.
pub(crate) fn actions() -> [Action; 4] {
    Page::ALL.map(Page::action)
}
