//! Sharing by link in the app (SHR-1, SHR-2): the Share panel of each window, its words on the bottom bar, and the links
//! themselves, which the main window holds as long as the app runs.

use eframe::egui;
use sw_commands::Commands;
use sw_panels::Api;
use sw_settings::ShareSettings;
use sw_share_ui::SharePanel;
use ve_app::ve_shell::Tab;
use ve_basics::actions::Action;
use ve_dash::Item;
use ve_theme::Tone;
use ve_theme::icons::ph;

/// The panel's id among the left panel's tools.
pub(crate) const SHARE_TOOL: &str = "share";
/// The File menu's Share by a link….
pub(crate) const OPEN: &str = "share.open";
/// The bottom bar's entry while a link lives.
pub(crate) const GUESTS: &str = "share.guests";

/// The File menu's Share by a link….
pub(crate) fn action() -> Action {
    Action::new(OPEN, "Share by a link…")
        .group("File")
        .order(11)
        .help("Let somebody look at this project from another PC, see who looks, and end it")
}

/// The panel among the left panel's tools: the File menu and the bottom bar open it, so it has no toggle on the rail.
pub(crate) fn tab() -> Tab {
    Tab::new(SHARE_TOOL, ph::SHARE_NETWORK, sw_share_ui::SHARE_TITLE)
        .summary(sw_share_ui::SHARE_ABOUT)
        .off_rail()
}

/// The sharing of one window.
pub(crate) struct Sharing {
    pub(crate) panel: SharePanel,
    /// The links of the app; the main window's alone.
    #[cfg(not(target_arch = "wasm32"))]
    links: Option<Links>,
}

/// The links of the app, with the settings they were given.
#[cfg(not(target_arch = "wasm32"))]
struct Links {
    shares: std::sync::Arc<sw_share::Shares>,
    given: Option<ShareSettings>,
}

impl Sharing {
    /// The sharing of the window of `commands`, which calls on `api`.
    pub(crate) fn new(commands: &Commands, api: Api) -> Self {
        Self {
            panel: SharePanel::new(commands, api),
            #[cfg(not(target_arch = "wasm32"))]
            links: None,
        }
    }

    /// Gives the links the settings `now`, where they changed.
    pub(crate) fn follow(&mut self, now: Option<&ShareSettings>) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(links) = self.links.as_mut().filter(|links| links.given.as_ref() != now) {
            links.given = now.cloned();
            links.shares.use_settings(now.cloned());
        }
        #[cfg(target_arch = "wasm32")]
        let _ = now;
    }

    /// Ends the links with the app.
    pub(crate) fn exit(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(links) = self.links.take() {
            links.shares.exit();
        }
    }

    /// The bottom bar's entry; a click opens the panel.
    pub(crate) fn item(&self) -> Option<Item> {
        let summary = self.panel.summary()?;
        let tone = if summary.is_asked { Tone::Warn } else { Tone::Accent };
        let hover = "A project of this PC is shared by a link; click to see who looks, to answer and to end it";
        Some(Item::button(GUESTS, summary.text).tone(tone).hover(hover))
    }
}

/// Gives the timelines whether the cursors of others show and the own one is sent, as `settings` say, and keeps what the person
/// switched there (SHR-3). Called in each frame of a window, before anything draws.
pub(crate) fn cursors(ctx: &egui::Context, settings: &crate::settings::Copy) {
    let choice = if let Some(switched) = sw_timeline_ui::take_cursor_choice(ctx) {
        settings.shared().keep_cursors(ctx, switched);
        switched
    } else {
        let given = settings.values().share();
        given.map_or_else(sw_timeline_ui::CursorChoice::default, sw_timeline_ui::CursorChoice::from)
    };
    sw_timeline_ui::give_cursor_choice(ctx, choice);
}

/// Opens the panel in the left panel of `shell`.
pub(crate) fn open(ctx: &egui::Context, shell: &mut ve_app::Shell) {
    shell.chrome_mut().open_tool(SHARE_TOOL);
    // this frame drew the left panel as it was
    ctx.request_repaint();
}

#[cfg(not(target_arch = "wasm32"))]
impl crate::App {
    /// Shares projects by link (SHR-1) and opens those of others (SHR-2), over the networks of this PC, with files under
    /// `folder`; takes up the links kept from an earlier run.
    pub(crate) fn share_by_links(&mut self, ctx: &egui::Context, folder: std::path::PathBuf) {
        let settings = self.settings().settings().share().cloned();
        let across = sw_across::Across::of(ctx);
        let shares = sw_share::Shares::new(sw_paths::Folders::under(folder), settings, move || across.wake_all());
        let resumed = shares.resume();
        self.use_shares(std::sync::Arc::new(shares));
        if let Err(error) = resumed {
            self.warn(format!("The links you kept were not taken up: {error}"));
        }
    }

    /// Answers the `share` commands from `shares`, such as a test's on the loopback of this PC, until the app ends.
    pub fn use_shares(&mut self, shares: std::sync::Arc<sw_share::Shares>) {
        let given = self.settings().settings().share().cloned();
        self.session().commands().use_sharer(shares.clone());
        self.main_sharing().links = Some(Links { shares, given });
    }
}
