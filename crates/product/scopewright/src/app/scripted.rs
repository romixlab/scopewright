//! What the app does about scripts that run as a project or the window closes (SCR-1). The commands stop them, on every way
//! out; here the person is told of them.

use eframe::egui::Context;
use sw_agent_ui::EndQuestion;
use sw_api::sw_api_types::SessionId;
use sw_commands::StaysOn;
use sw_script_ui::QuitStep;
use sw_session_ui::Notice;
use ve_theme::Tone;

use super::App;
use super::quit::{Next, Quitting};

impl App {
    /// The question about the agents that work in the project of `session`, or in every one; it names the scripts that
    /// stop too. `None` when no agent works.
    pub(super) fn end_question(&self, session: Option<SessionId>) -> Option<EndQuestion> {
        let question = EndQuestion::new(self.working_agents(session))?;
        Some(question.and_scripts(self.session.commands().running_scripts(session)))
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
    pub(super) fn tell_left_on(&self) {
        let left = self.session.commands().take_left_on();
        self.main.tell(left.into_iter().map(|StaysOn { project, path }| Notice {
            tone: Tone::Warn,
            text: format!("{path} is still on: a script of {project} left it so"),
        }));
    }
}
