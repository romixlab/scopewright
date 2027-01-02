//! The end of the app, on every way out of the window (PLAT-8): its close button, a menu or shortcut of the system,
//! and the update's Restart.
//!
//! A close of the main window asks first about every open project with unsaved changes, in the window that shows it,
//! one after the other, and waits for the saves that run ([App::ask_before_quit]). Discard is only noted until every
//! project is answered about, so a Cancel leaves the projects as they were.
//! The last question is about the agents that still work (AI-25). Then the scripts end ([App::after_scripts]).

#[cfg(not(target_arch = "wasm32"))]
use core::time::Duration;
use eframe::egui::{Context, ViewportCommand, ViewportId};
use sw_agent_ui::{EndAnswer, EndQuestion};
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{Project as _, Session as _, SessionError};
use sw_panels::{Failed, Started};
use sw_session_ui::{Notice, QuitAnswer};
use ve_theme::Tone;
use wire_weaver::call::CallError;
use ww_si::Millis;

use super::App;

/// How soon a quit that waits for a save looks again: the save may be of a project no window shows.
const SAVED_YET: Millis<u32> = Millis::new(100);

/// How long a quit waits for the agents' programs: a program that ignores the hang-up is killed after
/// [ve_pty::GRACE], and the app has to be there to do it.
#[cfg(not(target_arch = "wasm32"))]
const PROGRAMS_MAX: Duration = ve_pty::GRACE.saturating_add(Duration::from_secs(1));

/// A close of the main window on its way.
#[derive(Default)]
pub(super) struct Quitting {
    /// The sessions the person answered about.
    pub(super) settled: Vec<SessionId>,
    /// Those of them to discard, once nothing is left to ask and no save runs.
    pub(super) noted: Vec<SessionId>,
    /// The discard of the noted ones, while it runs.
    discarding: Started<()>,
    /// The write of what ended recordings hold in RAM only, while it runs: the session whose disk refused it, and why.
    writing: Started<Option<(SessionId, String)>>,
    /// The disk has all of them.
    written: bool,
    /// The session asked about now.
    asking: Option<SessionId>,
    /// The question about the agents that work.
    agents: AgentsAsk,
    /// The end of the scripts.
    pub(super) scripts: sw_script_ui::QuitScripts,
    /// The person was told that a save is waited for.
    told: bool,
    /// Nothing is left to ask: the window closes.
    over: bool,
}

/// The question about the agents that end with the app, once per quit.
#[derive(Default)]
enum AgentsAsk {
    /// It did not come up.
    #[default]
    NotYet,
    /// It is open, about the agents that worked as it came up.
    Open(EndQuestion),
    /// The person answered.
    Answered(EndAnswer),
}

/// What a quit does next.
pub(super) enum Next {
    /// Asks about the session.
    Ask(SessionId),
    /// Waits for a save, or for an answer on its way.
    Wait {
        /// A save is waited for.
        saving: bool,
    },
    /// Asks about the agents that work.
    AskAgents(EndQuestion),
    /// Discards the sessions noted.
    Discard(Vec<SessionId>),
    /// Closes the window.
    Close,
}

/// Closes session `id` without its unsaved changes, as the caller `window`.
async fn discard(window: &sw_commands::Window, id: SessionId) -> Result<(), CallError<SessionError>> {
    let api = window.commands().caller();
    let cx = api.cx();
    api.session().attach(&cx, id).await?;
    api.session().project().discard_and_close(&cx).await
}

/// Draws `question` over the main window and notes the answer for the next frame.
fn ask_about_agents(ctx: &Context, quitting: &mut Quitting, question: EndQuestion) {
    if matches!(quitting.agents, AgentsAsk::NotYet) {
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
    }
    quitting.agents = match question.modal(ctx, "Scopewright") {
        Some(answer) => {
            ctx.request_repaint();
            AgentsAsk::Answered(answer)
        }
        None => AgentsAsk::Open(question),
    };
}

impl App {
    /// Holds a close of the main window until the person answered about every open project with unsaved changes and
    /// no save runs; Cancel at any one keeps the app open. Call it once per frame, after the windows.
    pub(super) fn ask_before_quit(&mut self, ctx: &Context) {
        #[cfg(unix)]
        if self.stopped.is_set() {
            return; // the projects are closed: nothing to ask, nobody to answer
        }
        let requested = ctx.input(|input| input.viewport().close_requested());
        if self.quitting.is_none() && !requested {
            return;
        }
        let mut quitting = self.quitting.take().unwrap_or_default();
        if !quitting.over {
            let next = self.goes_on(&mut quitting).then(|| self.next_of(&quitting));
            let next = next.and_then(|next| self.after_scripts(ctx, &mut quitting, next));
            let next = next.map(|next| self.after_writes(&mut quitting, next));
            let closes = matches!(next, Some(Next::Close));
            self.hand_ask(next.as_ref());
            if requested && !closes {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            let Some(next) = next else {
                #[cfg(not(target_arch = "wasm32"))]
                self.main.updates.iter().for_each(crate::updates::Updates::cancel_restart);
                return;
            };
            self.go_on(ctx, &mut quitting, next);
            if closes && !requested {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        self.quitting = Some(quitting);
    }

    /// Takes the answer given and the end of the discard since the last frame; whether the quit goes on. It does not
    /// after a Cancel, a "Keep open", or a discard that failed, which the main window says.
    fn goes_on(&mut self, quitting: &mut Quitting) -> bool {
        match self.quit_answer() {
            Some(QuitAnswer::Cancelled) => return false,
            Some(QuitAnswer::Saved(id)) => quitting.settled.push(id),
            Some(QuitAnswer::Discard(id)) => {
                quitting.settled.push(id);
                quitting.noted.push(id);
            }
            None => {}
        }
        if matches!(quitting.agents, AgentsAsk::Answered(EndAnswer::Stay)) {
            return false;
        }
        for refused in quitting.writing.poll() {
            match refused {
                Ok(None) => quitting.written = true,
                // it holds the quit as a project with unsaved changes does, and its ask says why
                Ok(Some((id, _))) if self.session.commands().unfinished().iter().any(|left| left.session == id) => {
                    quitting.settled.retain(|settled| *settled != id);
                }
                Ok(Some((_, why))) => {
                    self.not_discarded(&why);
                    return false;
                }
                Err(failure) => {
                    self.not_discarded(&failure.to_string());
                    return false;
                }
            }
        }
        match quitting.discarding.poll().into_iter().find_map(Result::err) {
            Some(failure) => {
                self.not_discarded(&failure.to_string());
                false
            }
            None => true,
        }
    }

    /// Says in the main window that the app stays open, as a discard or the last write failed with `error`.
    fn not_discarded(&mut self, error: &str) {
        let text = format!("The app stays open: {error}");
        self.main.tell([Notice::new(Tone::Crit, text)]);
    }

    /// Tells each project window whether `next` is to ask there, hidden ones too: they ask until they are answered.
    fn hand_ask(&self, next: Option<&Next>) {
        let asks = match next {
            Some(Next::Ask(id)) => Some(*id),
            _ => None,
        };
        for window in &self.windows {
            window.ask_before_quit(asks.filter(|id| window.session() == Some(*id)));
        }
    }

    /// The answer given in a window since the last frame.
    fn quit_answer(&mut self) -> Option<QuitAnswer> {
        let own = self.main.keeper.take_quit_answer();
        own.or_else(|| self.windows.iter().find_map(|window| window.link().answer.take()))
    }

    /// Whether an answer is on its way in a window.
    fn is_answering(&self) -> bool {
        self.main.keeper.answering() || self.windows.iter().any(|window| window.link().told.answering)
    }

    /// What `quitting` does next: the project asked about stays until it is settled, then the main window's comes
    /// before the others, and the agents last.
    fn next_of(&mut self, quitting: &Quitting) -> Next {
        if !quitting.discarding.is_empty() || self.is_answering() {
            return Next::Wait { saving: false };
        }
        let left = self.session.commands().unfinished();
        if let Some(next) = self.next_project(quitting, &left) {
            return next;
        }
        let agents = match &quitting.agents {
            AgentsAsk::NotYet => self.end_question(),
            AgentsAsk::Open(question) => Some(question.clone()),
            AgentsAsk::Answered(_) => None,
        };
        if let Some(question) = agents {
            return Next::AskAgents(question);
        }
        let noted: Vec<SessionId> = left.iter().map(|found| found.session).filter(|id| quitting.noted.contains(id)).collect();
        if !noted.is_empty() {
            return Next::Discard(noted);
        }
        Next::Close
    }

    /// The project among those `left` with unsaved changes to ask about, or the wait for one being saved; `None` once none
    /// holds the quit.
    fn next_project(&mut self, quitting: &Quitting, left: &[sw_commands::Unfinished]) -> Option<Next> {
        let others = self.windows.iter().filter_map(|window| window.link().told.saves);
        let sent: Vec<SessionId> = self.main.keeper.saves().into_iter().chain(others).collect();
        let shown = self.main.tabs.current();
        let saves = |id: SessionId| sent.contains(&id);
        let asked = left.iter().filter(|found| !found.saving && !saves(found.session)).map(|found| found.session);
        let asked = asked.filter(|id| !quitting.settled.contains(id));
        if let Some(id) = asked.min_by_key(|id| (quitting.asking != Some(*id), shown != Some(*id))) {
            return Some(Next::Ask(id));
        }
        let is_saving = !sent.is_empty() || left.iter().any(|found| found.saving);
        is_saving.then_some(Next::Wait { saving: true })
    }

    /// What `quitting` does before the window closes: it ends the recordings under a keep rule and writes what they hold in RAM
    /// only (REC-27).
    fn after_writes(&self, quitting: &mut Quitting, next: Next) -> Next {
        let commands = self.session.commands();
        if !matches!(next, Next::Close) || quitting.written || !commands.holds_in_ram() {
            return next;
        }
        if quitting.writing.is_empty() {
            let commands = commands.clone();
            let call = async move { Ok(commands.finish().await.err().map(|(id, error)| (id, error.to_string()))) };
            let api = self.session.commands().caller().promises(self.host.calls.clone());
            // one that found no room is tried again at the next frame
            quitting.writing.start(|| sw_panels::spawn(&api, "session.quit.write", |_| call)).ok();
        }
        Next::Wait { saving: false }
    }

    /// Does `next` of `quitting`.
    fn go_on(&mut self, ctx: &Context, quitting: &mut Quitting, next: Next) {
        match next {
            Next::Ask(id) => self.ask_about(ctx, quitting, id),
            Next::Wait { saving } => {
                if saving && !core::mem::replace(&mut quitting.told, true) {
                    let text = "The window closes once the save ends".to_owned();
                    self.main.tell([Notice::new(Tone::Neutral, text)]);
                }
                ctx.request_repaint_after(SAVED_YET.into());
            }
            Next::AskAgents(question) => ask_about_agents(ctx, quitting, question),
            Next::Discard(noted) => {
                self.discard(quitting, noted);
                ctx.request_repaint();
            }
            Next::Close => quitting.over = true,
        }
    }

    /// Asks about session `id` in the window that shows it, brought to the front as the question comes up.
    fn ask_about(&mut self, ctx: &Context, quitting: &mut Quitting, id: SessionId) {
        let first = quitting.asking.replace(id) != Some(id);
        if let Some(window) = self.own_window(id) {
            // it asks by itself, as [Self::hand_ask] told it
            if first {
                window.raise();
            }
        } else {
            if first {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
            }
            self.main.keeper.ask_before_quit(id);
        }
        if first {
            ctx.request_repaint();
        }
    }

    /// Discards and closes the sessions `noted`, one after the other, up to the first that fails.
    fn discard(&self, quitting: &mut Quitting, noted: Vec<SessionId>) {
        let commands = self.session.commands();
        let named = noted.into_iter().filter_map(|id| Some((id, commands.session_info(id)?.name.as_str().to_owned())));
        let named: Vec<_> = named.collect();
        // a caller of its own: the windows stay on their sessions
        let window = commands.window();
        let api = commands.caller().promises(self.host.calls.clone());
        let call = async move {
            let window = window.map_err(|error| Failed::new(format!("nothing was discarded: {error}")))?;
            for (id, name) in named {
                discard(&window, id)
                    .await
                    .map_err(|error| Failed::new(format!("{name} was not discarded: {error}")))?;
            }
            Ok(())
        };
        // one that found no room is tried again at the next frame
        if quitting.discarding.start(|| sw_panels::spawn(&api, "session.quit.discard", |_| call)).is_ok() {
            quitting.noted.clear();
        }
    }

    /// Closes the open projects and the window without an ask once the system asks the app to stop, as at a logout or
    /// a shutdown.
    ///
    /// # Errors
    ///
    /// When the system refuses the signal handler or its thread: a stop then ends the app as a crash does.
    #[cfg(unix)]
    pub fn follow_stops(&self, ctx: &Context) -> std::io::Result<()> {
        let ctx = ctx.clone();
        crate::stop::follow(self.session.commands().clone(), self.stopped.clone(), move || ctx.request_repaint())
    }

    /// Closes the window once the system stopped the app.
    #[cfg(unix)]
    pub(super) fn close_stopped(&self, ctx: &Context) {
        if self.stopped.is_set() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// Lets no agent call any more and asks their programs to end, then closes the file of every open project. The app
    /// waits for the programs last, at most [PROGRAMS_MAX].
    pub(super) fn quit(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        let programs = {
            if let Some(agents) = self.agents.take() {
                agents.close();
            }
            self.end_programs()
        };
        self.session.commands().quit();
        self.main.sharing.exit();
        if let Some(films) = self.main.films.take() {
            films.end();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !programs.wait(PROGRAMS_MAX) {
            logweaver_marks::warn!("an agent's program did not end with the app");
        }
    }
}
