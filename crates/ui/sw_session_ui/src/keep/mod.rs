//! Where the session's data lies, Save, Save as and Close (PLAT-8).
//!
//! [`Keeper`] reads the caller's session when the change feed tells of a change in its data. The bottom bar shows its
//! size and whether it is in RAM, in the untitled folder or saved. While in RAM an item says what happens at the RAM
//! limit, when it is due and what was dropped, and offers Save as and Spill to disk (PLAT-39); once it moved to the
//! untitled folder a quiet item says so and offers Save as there. Save, Save as and Close are actions of the File menu:
//! Save writes where the session was opened or saved; an untitled one goes to Save as, whose dialog asks where. Closing the session or the app with unsaved changes asks Save, Discard or Cancel: the app's one modal. A tab's
//! close focuses its session first, so the ask names the session it closes. A save runs as a job of the session: the
//! bar shows how far it got, the window works on, and quitting waits for its end. Every step is a command of
//! the session area, sent through the gate as the person at the window.

mod ask;
mod bar;
mod model;
mod ram;

use crate::notice::{Notice, What, poll_feed, send_command};
use ask::Ask;
use model::{Command, Done, Shown};
use std::sync::Arc;
use sw_api::sw_api_types::SessionId;
use sw_panels::{Api, Changes, Failed};
use ve_basics::actions::Action;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Failure;
use ve_theme::Tone;
use ww_si::Millis;

pub use ask::{ASK_CANCEL, ASK_DISCARD, ASK_SAVE, ASK_TITLE, QuitAnswer};
pub use bar::{SPILLED, STORAGE};
pub(crate) use model::shows;
pub use ram::MEMORY;

/// The File menu's Save.
pub const SAVE: &str = "session.project.save";
/// The File menu's Save as…, and the path of a save's job: its action is in the projects module.
pub const SAVE_AS: &str = "session.project.save_as";
/// The File menu's Close session.
pub const CLOSE: &str = "session.project.close";

/// How long after a failed read the keeping reads again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// A File menu action `label` at `order`, to give its keys and help.
pub(crate) fn file_action(id: &'static str, label: &'static str, order: i32) -> Action {
    Action::new(id, label).group("File").order(order)
}

/// The File menu's actions on the session: Save and Close; Save as… is in the projects module.
pub fn actions() -> [Action; 2] {
    [
        file_action(SAVE, "Save", 20).keys(&["Ctrl+S"]).help(
            "Save the session where it was opened or saved; an untitled one asks for a name in the save dialog, in the projects folder",
        ),
        file_action(CLOSE, "Close session", 30)
            .keys(&["Ctrl+W"])
            .help("Close the session; with unsaved changes it asks to save, discard or cancel first"),
    ]
}

/// Gives the names of the scripts that run in a session.
pub type RunningScripts = Arc<dyn Fn(SessionId) -> Vec<String> + Send + Sync>;

/// The session's keeping: where its data lies, Save, Save as and the close ask.
pub struct Keeper {
    api: Api,
    feed: Feed<Done, Failed, Changes>,
    shown: Option<Shown>,
    read_error: Option<String>,
    /// The path Save as writes, once the person typed one; else the suggested one.
    path: Option<String>,
    /// The close ask, while it is open.
    ask: Option<Ask>,
    /// The person's answer to the ask before a quit, until the app takes it.
    quit_answer: Option<QuitAnswer>,
    /// The session a quit asks about, while the caller is bound to it.
    focusing: Option<SessionId>,
    /// The session of a tab to close, once the caller is bound to it.
    closing: Option<SessionId>,
    /// A save this window sent waits for its answer.
    sending_save: bool,
    notices: Vec<Notice>,
    /// Names the scripts that a close stops, once the app gave it.
    scripts: Option<RunningScripts>,
    /// The save's entry in the bar's jobs, while one runs; dropped, it leaves.
    job: Option<ve_dash::Job>,
}

impl Keeper {
    /// The keeping of the session of `api`, the command API behind its gate.
    pub fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), model::shows),
            api,
            shown: None,
            read_error: None,
            path: None,
            ask: None,
            quit_answer: None,
            focusing: None,
            closing: None,
            sending_save: false,
            notices: Vec::new(),
            scripts: None,
            job: None,
        }
    }

    /// The keeping, its close ask also naming the scripts that `scripts` gives.
    #[must_use]
    pub fn naming_scripts(mut self, scripts: RunningScripts) -> Self {
        self.scripts = Some(scripts);
        self
    }

    /// Takes the answers of finished reads and commands, and reads when the session changed; never blocks. Call it
    /// once per frame, before the bar is built. A save that runs is shown in `jobs`, with its progress and no Cancel.
    pub fn poll(&mut self, ctx: &egui::Context, jobs: &ve_dash::Jobs) {
        for done in poll_feed((&mut self.feed, &mut self.read_error), ctx, &self.api, "session.keep.read", model::read) {
            self.finish(done);
        }
        // The text is kept by the poll; a failed read is due again after RETRY.
        sw_panels::failed_read(&mut self.feed, ctx, RETRY);
        self.show_save(jobs);
    }

    /// The notices since the last call: a save, a failed command, a recording stopped at the RAM limit, the limit
    /// expected soon, the oldest data dropped.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    /// The caller's session, once read.
    fn session(&self) -> Option<SessionId> {
        self.shown.as_ref().map(|shown| shown.info.id)
    }

    /// The session has changes not saved, as last read.
    pub fn unsaved(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.info.unsaved)
    }

    /// Runs the action `id` of [actions]; returns whether it was one of them.
    pub fn fire(&mut self, id: &str) -> bool {
        match id {
            SAVE if self.named() => self.send(Command::Save),
            CLOSE => match self.session().filter(|_| self.unsaved()) {
                Some(id) => self.ask = Some(Ask::new(id, false)),
                None => self.send(Command::Close { discard: false }),
            },
            _ => return false,
        }
        true
    }

    /// Closes the session `id` of a tab: focuses it first when it is not the caller's, then closes it as
    /// [CLOSE] does, asking when it has unsaved changes.
    pub fn close_tab(&mut self, id: SessionId) {
        if self.session() == Some(id) {
            self.fire(CLOSE);
            return;
        }
        self.closing = Some(id);
        self.send(Command::Attach(id));
    }

    /// A save of the session runs: one this window sent, or one the session lists.
    pub fn saving(&self) -> bool {
        self.sending_save || self.shown.as_ref().is_some_and(|shown| shown.saving.is_some())
    }

    /// The session shown while [`Self::saving`], `None` while no save of it runs.
    pub fn saves(&self) -> Option<SessionId> {
        self.session().filter(|_| self.saving())
    }

    /// Why Save cannot run now, or `None` when it can.
    pub fn save_blocked(&self) -> Option<String> {
        if self.saving() {
            return Some("The session is being saved: the bar's jobs show how far".to_owned());
        }
        let shown = self.shown.as_ref()?;
        if shown.named() {
            return None;
        }
        shown.suggested.as_ref().err().map(String::as_str).map(nowhere)
    }

    /// The session was opened from or saved to a file of its own, as last read: Save writes there. An untitled one,
    /// in RAM or in the untitled folder, is saved with Save as, which asks where.
    pub fn named(&self) -> bool {
        self.shown.as_ref().is_some_and(Shown::named)
    }

    fn send(&mut self, command: Command) {
        let saves = command.saves();
        let sent = send_command((&mut self.feed, &mut self.notices), &self.api, "session.keep.send", command, model::send);
        self.sending_save |= sent && saves;
    }

    fn notice(&mut self, tone: Tone, text: String) {
        self.notices.push(Notice { tone, text });
    }

    /// A notice once the session read before moved to the untitled folder since that read: when and why. Another
    /// session, focused now, says it on the bar alone.
    fn notice_spill(&mut self, shown: &Shown) {
        let Some((_, Some(note))) = shown.spilled() else { return };
        let Some(before) = self.shown.as_ref().filter(|before| before.info.id == shown.info.id) else {
            return;
        };
        if before.spilled().and_then(|(_, old)| old) != Some(note) {
            let text = format!("The session moved to disk. {} Save it as a project from the bottom bar.", bar::spill_text(note));
            self.notice(Tone::Accent, text);
        }
    }

    /// Notices once the session read before is expected to reach its RAM limit within `session.memory_warn`, and
    /// once it begins to drop its oldest data, since that read.
    fn notice_limit(&mut self, shown: &Shown) {
        let Some(before) = self.shown.as_ref().filter(|before| before.info.id == shown.info.id) else {
            return;
        };
        for text in ram::limit_notices(&before.storage, &shown.storage) {
            self.notice(Tone::Warn, text);
        }
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        let done = match done {
            Ok(done) => done,
            Err(failure) => return self.lost(failure.to_string()),
        };
        match done {
            Done::Read(shown) => {
                let was_full = self.shown.as_ref().is_some_and(|old| old.storage.full);
                if shown.storage.full && !was_full {
                    let text = bar::full_text(&shown.storage);
                    self.notice(Tone::Warn, text);
                }
                self.notice_spill(&shown);
                self.notice_limit(&shown);
                self.read_error = None;
                let close = self.closing.take_if(|id| *id == shown.info.id).is_some();
                if self.session() != Some(shown.info.id) {
                    // typed for the session shown before
                    self.path = None;
                }
                self.shown = Some(shown);
                if close {
                    self.fire(CLOSE);
                }
            }
            Done::Sent { command, result } => {
                let saved = command.saves();
                self.answered(command, result);
                if saved {
                    self.sending_save = false;
                }
            }
        }
    }

    /// A command ended without its answer, its runtime stopped or full: the ask or the save that waits for one gives
    /// up on it.
    fn lost(&mut self, error: String) {
        if let Some(command) = self.ask.as_ref().and_then(|ask| ask.waiting().cloned()) {
            return self.ask_answered(command, Err(error));
        }
        self.notice(Tone::Crit, format!("A command failed: {error}"));
        self.sending_save = false;
        self.not_focused();
    }

    /// The caller was not bound to the session a quit asks about: the app stays open.
    fn not_focused(&mut self) {
        if self.focusing.take().is_some() {
            self.quit_answer = Some(QuitAnswer::Cancelled);
        }
    }

    /// A command ended: the ask goes on to its next step, else a save or a failure is a notice.
    fn answered(&mut self, command: Command, result: Result<(), String>) {
        if self.ask.as_ref().is_some_and(|ask| ask.waits_for(&command)) {
            return self.ask_answered(command, result);
        }
        match (result, &command) {
            (Ok(()), Command::SaveAs(path)) => self.notice(Tone::Good, format!("Saved as {path}")),
            (Ok(()), Command::Save) => self.notice(Tone::Good, "Saved".to_owned()),
            (Ok(()), Command::Attach(_)) => self.focusing = None,
            (Ok(()), Command::Close { .. } | Command::Spill) => {}
            (Err(error), Command::Attach(_)) => {
                self.closing = None;
                self.not_focused();
                self.notice(Tone::Crit, format!("{} failed: {error}", command.what()));
            }
            (Err(error), _) => self.notice(Tone::Crit, format!("{} failed: {error}", command.what())),
        }
    }
}

/// Why Save and Save as cannot run for a session with no suggested path, as `why` says, and what enables them.
fn nowhere(why: &str) -> String {
    format!("Nowhere to save: {why}. A save needs the desktop app and a free name in its projects folder")
}
