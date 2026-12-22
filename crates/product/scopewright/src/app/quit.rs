//! The end of the app, on every way out of the window (PLAT-8): its close button, a menu or shortcut of the system,
//! and the update's Restart.
//!
//! A close of the main window asks first about every open project with unsaved changes, in the window that shows it,
//! one after the other, and waits for the saves that run ([App::ask_before_quit]).

use eframe::egui::{Context, ViewportCommand, ViewportId};
use sw_api::sw_api_types::SessionId;
use sw_session_ui::{Keeper, Notice, QuitAnswer};
use ve_theme::Tone;
use ww_si::Millis;

use super::App;

/// How soon a quit that waits for a save looks again: the save may be of a project no window shows.
const SAVED_YET: Millis<u32> = Millis::new(100);

/// A close of the main window on its way.
#[derive(Debug, Default)]
pub(super) struct Quitting {
    /// The sessions the person answered about.
    settled: Vec<SessionId>,
    /// The session asked about now.
    asking: Option<SessionId>,
    /// The person was told that a save is waited for.
    told: bool,
    /// Nothing is left to ask: the window closes.
    over: bool,
}

/// What a quit does next.
enum Next {
    /// Asks about the session.
    Ask(SessionId),
    /// Waits for a save, or for an answer on its way.
    Wait {
        /// A save is waited for.
        saving: bool,
    },
    /// Closes the window.
    Close,
}

impl App {
    /// Holds a close of the main window until the person answered about every open project with unsaved changes and
    /// no save runs; Cancel at any one keeps the app open. Call it once per frame, after the windows.
    pub(super) fn ask_before_quit(&mut self, ctx: &Context) {
        let requested = ctx.input(|input| input.viewport().close_requested());
        if self.quitting.is_none() && !requested {
            return;
        }
        let mut quitting = self.quitting.take().unwrap_or_default();
        if !quitting.over {
            let next = match self.quit_answer() {
                Some(QuitAnswer::Cancelled) => None,
                Some(QuitAnswer::Settled(id)) => {
                    quitting.settled.push(id);
                    Some(self.next_of(&quitting))
                }
                None => Some(self.next_of(&quitting)),
            };
            let closes = matches!(next, Some(Next::Close));
            if requested && !closes {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            let Some(next) = next else { return };
            self.go_on(ctx, &mut quitting, &next);
            if closes && !requested {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        self.quitting = Some(quitting);
    }

    /// The keeping of each window, the main one's first.
    fn keepers(&mut self) -> impl Iterator<Item = &mut Keeper> {
        core::iter::once(&mut self.main.keeper).chain(self.windows.iter_mut().map(crate::project_window::ProjectWindow::keeper_mut))
    }

    /// The answer given in a window since the last frame.
    fn quit_answer(&mut self) -> Option<QuitAnswer> {
        self.keepers().find_map(Keeper::take_quit_answer)
    }

    /// What `quitting` does next: the project asked about stays until it is settled, then the main window's comes
    /// before the others.
    fn next_of(&mut self, quitting: &Quitting) -> Next {
        if self.keepers().any(|keeper| keeper.answering()) {
            return Next::Wait { saving: false };
        }
        let sent: Vec<SessionId> = self.keepers().filter_map(|keeper| keeper.saves()).collect();
        let left = self.session.commands().unfinished();
        let shown = self.main.tabs.current();
        let saves = |id: SessionId| sent.contains(&id);
        let asked = left.iter().filter(|found| !found.saving && !saves(found.session)).map(|found| found.session);
        let asked = asked.filter(|id| !quitting.settled.contains(id));
        if let Some(id) = asked.min_by_key(|id| (quitting.asking != Some(*id), shown != Some(*id))) {
            return Next::Ask(id);
        }
        if !sent.is_empty() || left.iter().any(|found| found.saving) {
            return Next::Wait { saving: true };
        }
        Next::Close
    }

    /// Does `next` of `quitting`.
    fn go_on(&mut self, ctx: &Context, quitting: &mut Quitting, next: &Next) {
        match *next {
            Next::Ask(id) => {
                let window = self.windows.iter_mut().find(|window| window.session() == Some(id));
                let first = quitting.asking.replace(id) != Some(id);
                match window {
                    Some(window) => {
                        if first {
                            window.raise(ctx);
                        }
                        window.keeper_mut().ask_before_quit(id);
                    }
                    None => {
                        if first {
                            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
                        }
                        self.main.keeper.ask_before_quit(id);
                    }
                }
                if first {
                    ctx.request_repaint();
                }
            }
            Next::Wait { saving } => {
                if saving && !core::mem::replace(&mut quitting.told, true) {
                    let text = "The window closes once the save ends".to_owned();
                    self.main.tell([Notice { tone: Tone::Neutral, text }]);
                }
                ctx.request_repaint_after(SAVED_YET.into());
            }
            Next::Close => quitting.over = true,
        }
    }

    /// Lets no agent call any more, then closes the file of every open project.
    pub(super) fn quit(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(agents) = self.agents.take() {
            agents.close();
        }
        self.session.commands().quit();
    }
}
