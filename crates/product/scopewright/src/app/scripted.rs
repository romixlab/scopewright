//! What the app does about scripts that run as a project or the window closes (SCR-1). The commands stop them, on every way
//! out; here the person is told of them.

use eframe::egui::Context;
use sw_agent_ui::EndQuestion;
use sw_script_ui::QuitStep;
use sw_session_ui::Notice;
use ve_theme::Tone;

use super::App;
use super::quit::{Next, Quitting};

impl App {
    /// The question about the agents that work in any project; it names the scripts that stop too. `None` when no agent works.
    pub(super) fn end_question(&self) -> Option<EndQuestion> {
        let question = EndQuestion::new(self.working_agents())?;
        Some(question.and_scripts(self.session.commands().running_scripts(None)))
    }

    /// What `quitting` does before `next`, once every question is answered: it ends the scripts and tells what they left
    /// on. `None` when the person keeps the app open to switch it off.
    pub(super) fn after_scripts(&self, ctx: &Context, quitting: &mut Quitting, next: Next) -> Option<Next> {
        if !matches!(next, Next::Discard(_) | Next::Close) {
            return Some(next);
        }
        match quitting.scripts.step(ctx, self.session.commands()) {
            QuitStep::Wait => Some(Next::Wait { saving: false }),
            QuitStep::Ended => {
                // a project the end of a script changed is asked about again, but for one to discard
                let noted = &quitting.noted;
                quitting.settled.retain(|id| noted.contains(id));
                Some(Next::Wait { saving: false })
            }
            QuitStep::Stay => None,
            QuitStep::Go => Some(next),
        }
    }

    /// Tells in the main window what the scripts of a project that closed left on. Call it once per frame.
    pub(super) fn tell_left_on(&mut self) {
        let left = self.session.commands().take_left_on();
        self.main
            .tell(left.into_iter().map(|left| Notice::new(Tone::Warn, sw_script_ui::left_on_text(&left))));
    }

    /// Offers the newer release after the person was refused a project of a newer build (PLAT-48). Call it once per
    /// frame.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn offer_newer(&self) {
        if self.session.commands().take_newer_refused()
            && let Some(updates) = self.main.updates.as_ref()
        {
            self.main.shell.messages().push(updates.newer_project());
        }
    }

    /// Shows in the main window, which `ctx` draws, what scripts and agents tell the person, each with who says it: as a toast, and in
    /// the bottom bar's messages, which keep it. Call it once per frame.
    pub(super) fn tell_notices(&mut self, ctx: &Context) {
        let commands = self.session.commands();
        let said = commands.take_notices().into_iter().map(|notice| {
            let by = commands
                .actors()
                .get(notice.by)
                .map_or_else(|| "A script that ended".to_owned(), |actor| actor.name.to_string());
            let kept = Notice::new(Tone::Accent, format!("{by}: {}", notice.text));
            sw_panels::notice::say(ctx, by, notice.text);
            kept
        });
        self.main.tell(said);
        let of_rules = commands.take_keep_told().into_iter().map(|(_, text)| {
            sw_panels::notice::say(ctx, "Keep rule".to_owned(), text.clone());
            Notice::new(Tone::Warn, format!("Keep rule: {text}"))
        });
        self.main.tell(of_rules);
    }
}
