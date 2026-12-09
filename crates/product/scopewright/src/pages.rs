//! The four pages of the left panel's navigation list (CHR-18): Session, Devices, Library and Captures.
//!
//! Each page has tiles of its own (`ve_app` WID-15). A page with no widget open shows its empty state: what will
//! appear there, and on the Session page the three ways to start, each disabled with its reason until the
//! feature behind it exists.

use egui::Ui;
use ve_app::ve_shell::{PaletteItem, Tab};
use ve_basics::actions::Action;
use ve_theme::icons::ph;
use ve_theme::{EmptyAction, EmptyState};

/// The navigation list's title, in its tab and the left panel's menus.
pub(crate) const PAGES_TITLE: &str = "Pages";

/// The command palette's group of pages, which `@` narrows to.
pub(crate) const PAGES_GROUP: &str = "Pages";

/// The left panel's title, in its menus.
pub(crate) const LEFT_TITLE: &str = "Left panel";

/// The Sources tab's id on the left panel's rail.
pub(crate) const SOURCES_TAB: &str = "sources";

/// The Agents tab's id on the left panel's rail.
pub(crate) const AGENTS_TAB: &str = "agents";

/// The Pages tab's id on the left panel's rail.
pub(crate) const PAGES_TAB: &str = "pages";

/// A page of the navigation list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// What is happening now: the timeline, the item table, the control widgets.
    Session,
    /// What is connected and what it is.
    Devices,
    /// What the app knows: decoders, register maps, DBC files, command lists, layout presets.
    Library,
    /// What was recorded before: saved sessions and imports.
    Captures,
}

impl Page {
    /// Every page, in the list's order; the first is the default.
    pub const ALL: [Self; 4] = [Self::Session, Self::Devices, Self::Library, Self::Captures];

    /// The page's id: the place's in the list and the saved layout, its desk's in `ve_app`.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Devices => "devices",
            Self::Library => "library",
            Self::Captures => "captures",
        }
    }

    /// The page with the id `key`.
    pub fn of(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }

    /// The page's name in the list, the palette and the View menu.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Session => "Session",
            Self::Devices => "Devices",
            Self::Library => "Library",
            Self::Captures => "Captures",
        }
    }

    /// The page's icon in the list and on the rail.
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Session => ph::PULSE,
            Self::Devices => ph::CPU,
            Self::Library => ph::BOOKS,
            Self::Captures => ph::ARCHIVE,
        }
    }

    /// What the page answers, on hover in the list and the palette.
    pub const fn about(self) -> &'static str {
        match self {
            Self::Session => "What is happening now: the timeline, the item table and the control widgets",
            Self::Devices => "What is connected and what it is: label, firmware, settings, its interface tree",
            Self::Library => "What the app knows: decoders, register maps, DBC files, command lists, layouts",
            Self::Captures => "What was recorded before: saved sessions and imports to open, compare, export",
        }
    }

    /// The id of the View menu's action that shows the page.
    pub const fn action_id(self) -> &'static str {
        match self {
            Self::Session => "page.session",
            Self::Devices => "page.devices",
            Self::Library => "page.library",
            Self::Captures => "page.captures",
        }
    }

    /// The page whose View menu action is `id`.
    pub fn of_action(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.action_id() == id)
    }

    /// The View menu's action that shows the page, Ctrl+1 to Ctrl+4 in the list's order.
    pub const fn action(self) -> Action {
        let (keys, order): (&'static [&'static str], i32) = match self {
            Self::Session => (&["Ctrl+1"], 1),
            Self::Devices => (&["Ctrl+2"], 2),
            Self::Library => (&["Ctrl+3"], 3),
            Self::Captures => (&["Ctrl+4"], 4),
        };
        Action::new(self.action_id(), self.title())
            .group("View")
            .order(order)
            .keys(keys)
            .toggle()
            .help(self.about())
    }

    /// What the page says while it has no widget open.
    fn empty(self) -> EmptyState {
        match self {
            Self::Session => session_empty(),
            Self::Devices => EmptyState::new("No devices yet").text(
                "Devices found through the WireWeaver hub show here with label, serial number and firmware, \
                 once the device list (DEV-1) is built.",
            ),
            Self::Library => EmptyState::new("The library is empty").text(
                "Decoders, register maps, DBC files, saved command lists and layout presets show here, \
                 once the library (PLAT-12) is built.",
            ),
            Self::Captures => EmptyState::new("No captures yet").text(
                "Saved sessions and imported files show here to open, compare and export, once captures \
                 (PLAT-11) are built.",
            ),
        }
    }
}

/// Id of the Session page's action that connects a device.
pub(crate) const CONNECT: &str = "session.connect";
/// Id of the Session page's action that opens a capture or imports a file.
pub(crate) const OPEN: &str = "session.open";
/// Id of the Session page's action that starts the demo.
pub(crate) const DEMO: &str = "session.demo";

/// The Session page with no device and no capture: the three ways to start.
fn session_empty() -> EmptyState {
    EmptyState::new("No device and no capture")
        .text("Connect a device to record its buses and signals, open what was recorded before, or try the demo.")
        .action(
            EmptyAction::new(CONNECT, "Connect a device", "Pick a device the WireWeaver hub sees and record from it")
                .disabled_because("Comes with the device list (DEV-1): devices are not found yet."),
        )
        .action(
            EmptyAction::new(OPEN, "Open a capture or import a file", "Open a saved session or import a CSV file")
                .disabled_because("Comes with captures (PLAT-11) and import (FILE-1): nothing can be opened yet."),
        )
        .action(
            EmptyAction::new(DEMO, "Try the demo", "Record a fake Portwright live, with no hardware")
                .disabled_because("Comes with the demo session (PLAT-10): the fake device does not record yet."),
        )
}

/// Draw the empty state of the page `key` into the centre.
pub(crate) fn empty(ui: &mut Ui, key: &str) {
    let Some(page) = Page::of(key) else {
        ui.weak(format!("No page {key} in this build"));
        return;
    };
    let out = page.empty().show(ui);
    // TODO(AI-1): a click runs its action's command (connect, open, demo) once the feature behind it exists.
    debug_assert!(out.clicked.is_none(), "every action of an empty page is off until its feature exists");
}

/// The pages as places of the navigation list; a page with widgets open shows its tiles (`body`), the others
/// their empty state.
pub(crate) fn places(is_empty: impl Fn(&str) -> bool) -> Vec<Tab> {
    Page::ALL
        .into_iter()
        .map(|p| {
            let tab = Tab::new(p.key(), p.icon(), p.title()).summary(p.about());
            if is_empty(p.key()) { tab } else { tab.body() }
        })
        .collect()
}

/// The left panel's tabs: the pages, the Sources tree, and the Agents tab with the count of calls that wait.
pub(crate) fn left_tabs(waiting: u32) -> Vec<Tab> {
    vec![
        Tab::new(PAGES_TAB, ph::LIST, PAGES_TITLE)
            .summary("The pages: Session, Devices, Library, Captures")
            .places(),
        Tab::new(SOURCES_TAB, ph::TREE_STRUCTURE, sw_session_ui::SOURCES_TITLE)
            .summary("The session's devices and captures, with their interfaces and tracks"),
        Tab::new(AGENTS_TAB, ph::ROBOT, sw_actors_ui::AGENTS_TITLE)
            .summary("The calls of agents and tools that wait for your answer; opens the Agents panel")
            .count(waiting),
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
