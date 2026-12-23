//! Where a widget opens that an agent asked for, and the widgets it asks to bring to the front (AI-28).

use sw_api::sw_api_types::SessionId;
use sw_commands::{Placement, Reveal};
use sw_panels::Opener;
use ve_app::Shell;
use ve_app::prelude::Widget;

use super::App;
use crate::own_tabs;
use crate::pages::Page;
use crate::project_window::ProjectWindow;
use crate::window::Window;

impl App {
    /// The project of the agent whose tile `placement` names.
    pub(super) fn session_of(&self, placement: Option<Placement>) -> Option<SessionId> {
        let tile = placement?.at?;
        let seats = self.session.commands().agents().seats();
        seats.into_iter().find(|seat| seat.tile == tile).map(|seat| seat.session)
    }

    /// The window that shows session `of`: one of its own, else the main one.
    pub(super) fn window_of(&mut self, of: Option<SessionId>) -> &mut Window {
        let own = self.windows.iter_mut().find(|own| of.is_some() && own.session() == of);
        own.map_or(&mut self.main, ProjectWindow::window_mut)
    }

    /// Every window, the main one first.
    pub(super) fn all_windows(&mut self) -> Vec<&mut Window> {
        core::iter::once(&mut self.main)
            .chain(self.windows.iter_mut().map(ProjectWindow::window_mut))
            .collect()
    }

    /// Brings each widget asked for since the last frame to the front of its tile, page and project. No window is raised
    /// over another.
    pub(super) fn reveal_asked(&mut self) {
        let asked = self.session.commands().take_reveals();
        for reveal in self.opener.to_reveal(asked) {
            if !self.reveal(&reveal) {
                // the layout has it, but its tile did not open or is on its way out
                self.warn(format!("No tile shows the {} asked for", reveal.widget.kind.as_str()));
            }
        }
    }

    /// Brings the tile of `reveal` to the front in the window that shows it, that of its caller's project first; whether
    /// one does.
    fn reveal(&mut self, Reveal { widget, session }: &Reveal) -> bool {
        let own = self.windows.iter().position(|own| own.session() == Some(*session));
        let mut windows: Vec<&mut Window> = Vec::with_capacity(self.windows.len() + 1);
        windows.push(&mut self.main);
        windows.extend(self.windows.iter_mut().map(ProjectWindow::window_mut));
        if let Some(own) = own {
            windows.swap(0, own + 1);
        }
        let opener = &self.opener;
        let is_it = |tile: &dyn Widget| opener.is_built_for(widget, tile);
        // a saved arrangement puts a tile of its own in the place of the one built
        let is_like_it = |tile: &dyn Widget| opener.is_alone(widget) && Opener::is_shown_as(widget, tile);
        windows.iter_mut().any(|window| bring(window, *session, &is_it))
            || windows.iter_mut().any(|window| bring(window, *session, &is_like_it))
    }
}

/// Brings the tile of `window` that `is_asked` for to the front, one on the desk of `session` before one on another;
/// whether there is one.
pub(super) fn bring(window: &mut Window, session: SessionId, is_asked: &dyn Fn(&dyn Widget) -> bool) -> bool {
    let front = window.shell.owner().to_owned();
    // the pages asked for, and the search of `reveal_widget`, start at the desk in front
    window.shell.show_owner(&session.to_string());
    let tile = tile_of(&window.shell, is_asked);
    let revealed = tile.and_then(|tile| window.shell.reveal_widget(|widget| core::ptr::eq(address(widget), tile)));
    // the tabs bring the project's desk to the front once the window is bound to its session
    window.shell.show_owner(&front);
    let Some(revealed) = revealed else {
        return false;
    };
    if let Some(page) = Page::of(&revealed.page) {
        window.show_page(page);
    }
    if revealed.owner != front
        && let Some(id) = own_tabs::session_of(&revealed.owner)
    {
        window.tabs.focus(id);
    }
    true
}

/// The tile of `shell` that `is_asked` for: the first on the desk in front, else on another.
fn tile_of(shell: &Shell, is_asked: &dyn Fn(&dyn Widget) -> bool) -> Option<*const ()> {
    let mut here = Page::ALL.into_iter().flat_map(|page| shell.page_widgets(page.key()));
    let found = here.find(|tile| is_asked(*tile));
    found.or_else(|| shell.widgets().find(|tile| is_asked(*tile))).map(address)
}

/// Where `widget` is held, which tells it from an equal one. A tile stays there while it is open.
fn address(widget: &dyn Widget) -> *const () {
    core::ptr::from_ref(widget).cast()
}
