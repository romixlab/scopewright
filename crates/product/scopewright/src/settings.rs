//! The settings from their layers (PLAT-18), and their pages in the Settings window: each value with the place it
//! came from. The rows are vhrd_egui's `ve_settings`; a change goes into the user's file, which keeps its comments,
//! and the layers load again.

use ve_theme::settings::SettingsUi;

pub use ve_settings::Sources;

/// The settings from their layers, and the rows of the Settings window that show and change them.
pub type Layered = ve_settings::Layered<sw_settings::Settings>;

/// The Settings window's pages: the section of the settings each shows, its title and what it is about.
const PAGES: [(&str, &str, &str); 6] = [
    ("mcp", "Agents", "How agents reach this app over MCP, and how much one tool call may ask for"),
    (
        "session",
        "Sessions",
        "How a session groups its runs into tapes, how much it keeps in RAM, and when it moves to disk",
    ),
    (
        "projects",
        "Projects",
        "How the window opens projects: a project similar to an open one in a tab or compared",
    ),
    (
        "updates",
        "Updates",
        "Whether and how often the app looks for a new release, on which channel, and how many releases it keeps",
    ),
    ("start", "Start page", "Whether the start page plays the demo loop while the session has no track"),
    (
        "timeline",
        "Timeline",
        "How the timeline draws its lanes, such as the levels a spectrogram shows; a lane's menu sets its own",
    ),
];

/// Declares the pages of `layered` on the Settings window, and those of the devices and the page `ctx` keeps.
pub fn declare(ctx: &egui::Context, layered: &mut Layered, s: &mut SettingsUi<'_>) {
    for (section, title, about) in PAGES {
        layered.category(s, section, title, about);
    }
    crate::puck::declare(s);
    crate::drawing::declare(ctx, s);
    crate::export_modules::declare(ctx, s);
}
