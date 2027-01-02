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
mod full;
mod model;
mod ram;

use crate::notice::{Notice, What, poll_feed, send_or_notice};
use crate::open::Picker;
use crate::saves::Saves;
use ask::Ask;
use model::{Command, Done, Refusal, Shown};
use std::sync::Arc;
use sw_api::sw_api_types::SessionId;
use sw_panels::{Api, Changes, Failed};
use ve_basics::actions::Action;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Failure;
use ve_theme::Tone;
use ww_si::Millis;

pub use ask::{ASK_CANCEL, ASK_CHANGED, ASK_DISCARD, ASK_SAVE, ASK_TITLE, QuitAnswer};
pub use bar::{SPILLED, STORAGE};
pub use full::{ASK_ELSEWHERE, ASK_FULL_TITLE, ASK_TRY_AGAIN, ask_lose, ask_lose_for_good};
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

/// The File menu's actions on the session, where a save works as `saves` says: Save and Close; Save as… is in the
/// projects module.
pub fn actions(saves: Saves) -> [Action; 2] {
    [
        file_action(SAVE, "Save", 20).keys(&["Ctrl+S"]).help(saves.save_help()),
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
    /// What asks for a file, and says how a save reaches it.
    picker: Option<Arc<dyn Picker>>,
    /// The person asked for Save as in the bar, until the window runs it.
    asks_save_as: bool,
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
    /// The sessions saved since the app took them.
    saved: Vec<SessionId>,
    /// Names the scripts that a close stops, once the app gave it.
    scripts: Option<RunningScripts>,
    /// The save's entry in the bar's jobs, while one runs; dropped, it leaves.
    job: Option<ve_dash::Job>,
    /// The entry of the newest data on its way from RAM to the disk.
    writing: Option<ve_dash::Job>,
}

impl Keeper {
    /// The keeping of the session of `api`, the command API behind its gate, asking for files through `picker`.
    pub fn new(api: Api, picker: Option<Arc<dyn Picker>>) -> Self {
        Self {
            picker,
            asks_save_as: false,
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
            saved: Vec::new(),
            scripts: None,
            job: None,
            writing: None,
        }
    }

    /// The keeping, its close ask also naming the scripts that `scripts` gives.
    #[must_use]
    pub fn naming_scripts(mut self, scripts: RunningScripts) -> Self {
        self.scripts = Some(scripts);
        self
    }

    /// Asks for files through `picker` from now on.
    pub fn use_picker(&mut self, picker: Arc<dyn Picker>) {
        self.picker = Some(picker);
    }

    /// How a save reaches the person's files.
    fn way(&self) -> Saves {
        self.picker.as_ref().map_or(Saves::Disk, |picker| picker.saves())
    }

    /// Whether the person asked for Save as in the bar since the last call: the window runs [SAVE_AS].
    pub fn take_save_as(&mut self) -> bool {
        core::mem::take(&mut self.asks_save_as)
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
        self.show_writing(jobs);
    }

    /// The notices since the last call: a save, a failed command, a recording stopped at the RAM limit, the limit
    /// expected soon, the oldest data dropped.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    /// The sessions this window saved since the last call.
    pub fn take_saved(&mut self) -> Vec<SessionId> {
        std::mem::take(&mut self.saved)
    }

    /// The caller's session, once read.
    fn session(&self) -> Option<SessionId> {
        self.shown.as_ref().map(|shown| shown.info.id)
    }

    /// The session has changes not saved, as last read.
    pub fn unsaved(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.info.unsaved)
    }

    /// The disk refused data of an ended recording, and nothing writes it now.
    fn waits_for_room(&self) -> bool {
        self.unwritten().is_some_and(|data| !data.writing)
    }

    /// Runs the action `id` of [actions]; returns whether it was one of them.
    pub fn fire(&mut self, id: &str) -> bool {
        match id {
            SAVE if self.saves_at_once() => self.send(Command::Save),
            CLOSE => match self.session().filter(|_| self.unsaved() || self.waits_for_room()) {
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

    /// Save asks nothing: the session has a file of its own, or each save is a download.
    pub fn saves_at_once(&self) -> bool {
        self.named() || self.downloads()
    }

    /// Save is a download: a page, and the session has no file it could write.
    fn downloads(&self) -> bool {
        !self.named() && matches!(self.way(), Saves::Download(_))
    }

    /// The session was opened from or saved to a file of its own, as last read: Save writes there. An untitled one,
    /// in RAM or in the untitled folder, is saved with Save as, which asks where.
    fn named(&self) -> bool {
        self.shown.as_ref().is_some_and(Shown::named)
    }

    fn send(&mut self, command: Command) {
        let saves = command.saves();
        let (what, picker) = (command.what(), self.picker.clone());
        let send = move |api| model::send(api, command.clone(), picker.clone());
        let sent = send_or_notice(&mut self.feed, &self.api, "session.keep.send", send, what, &mut self.notices);
        self.sending_save |= sent && saves;
    }

    fn notice(&mut self, tone: Tone, text: String) {
        self.notices.push(Notice::new(tone, text));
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
                let close = self.closing.take_if(|id| *id == shown.info.id).is_some();
                self.show(shown);
                if close {
                    self.fire(CLOSE);
                }
            }
            Done::Dismissed => {
                self.sending_save = false;
                self.ask_dismissed();
            }
            Done::Sent { command, of, result } => self.sent(command, (of, result)),
        }
    }

    /// Takes `shown`, the session as just read, with the notices of what changed since the read before.
    fn show(&mut self, shown: Shown) {
        let was_full = self.shown.as_ref().is_some_and(|old| old.storage.full);
        if shown.storage.full && !was_full {
            let text = bar::full_text(&shown.storage);
            self.notice(Tone::Warn, text);
        }
        self.notice_spill(&shown);
        self.notice_limit(&shown);
        self.read_error = None;
        if self.session() != Some(shown.info.id) {
            // typed for the session shown before
            self.path = None;
        }
        self.shown = Some(shown);
    }

    /// The command `command` was answered with `result`, for the session `of`; a save that worked is told by [Self::take_saved].
    fn sent(&mut self, command: Command, (of, result): (Option<SessionId>, Result<(), Refusal>)) {
        let saves = command.saves();
        if saves && result.is_ok() {
            self.saved.extend(of);
        }
        self.answered(command, (of, result));
        if saves {
            self.sending_save = false;
        }
    }

    /// A command ended without its answer, its runtime stopped or full: the ask or the save that waits for one gives
    /// up on it.
    fn lost(&mut self, error: String) {
        if let Some(command) = self.ask.as_ref().and_then(|ask| ask.waiting().cloned()) {
            return self.ask_answered(command, Err(error.into()));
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

    /// A command ended, a save one of session `of`: the ask goes on to its next step, else a save or a failure is a notice.
    fn answered(&mut self, command: Command, (of, mut result): (Option<SessionId>, Result<(), Refusal>)) {
        if self.ask.as_ref().is_some_and(|ask| ask.waits_for(&command)) {
            return self.ask_answered(command, result);
        }
        if let (Err(why), Command::Close { .. }) = (&mut result, &command)
            && self.asks_about(why)
        {
            return;
        }
        match (result.map_err(|why| why.text), &command) {
            (Ok(()), Command::SaveAs(path)) => self.notice(Tone::Good, self.way().told(path)),
            (Ok(()), Command::Save) => self.notice(Tone::Good, self.saved_text()),
            // only the close ask sends it, and takes its answer
            (Ok(()), Command::AskSaveAs(_)) => {}
            (Ok(()), Command::Attach(_)) => self.focusing = None,
            (Ok(()), Command::Close { .. } | Command::Spill | Command::GiveUp(_)) => {}
            (Err(error), _) => self.failed(&command, of, &error),
        }
    }

    /// Opens the ask where a close was refused for `why` and the person has a choice: the disk has no room, or the session
    /// changed after the read that showed it saved. Whether it did.
    fn asks_about(&mut self, why: &mut Refusal) -> bool {
        // the window may show another session by now: that one is not what was to close
        let changed = why.unsaved.take_if(|now| self.session().is_none_or(|id| id == now.info.id));
        if changed.is_none() && !why.is_full {
            return false;
        }
        if let Some(now) = changed {
            self.show(*now);
        }
        let Some(id) = self.session() else { return false };
        if self.ask.is_none() {
            self.ask = Some(Ask::new(id, false));
        }
        true
    }

    /// Tells that `command`, a save one of session `of`, failed with `error`.
    fn failed(&mut self, command: &Command, of: Option<SessionId>, error: &str) {
        let text = format!("{} failed: {error}", command.what());
        if matches!(command, Command::Attach(_)) {
            self.closing = None;
            self.not_focused();
            return self.notice(Tone::Crit, text);
        }
        let notice = Notice::new(Tone::Crit, text).of_save(of);
        let elsewhere = *command == Command::Save && self.way() == Saves::PageFile;
        self.notices.push(if elsewhere {
            notice.offering("Save as…", SAVE_AS)
        } else {
            notice
        });
    }

    /// The notice of a Save that asked nothing: a page names the file.
    fn saved_text(&self) -> String {
        let page = self.shown.as_ref().filter(|_| self.way().in_page());
        let Some(shown) = page else { return "Saved".to_owned() };
        match (&shown.info.path, &shown.suggested) {
            (Some(path), _) => format!("Saved to {}", path.0.as_str()),
            (None, Ok(name)) => format!("Downloaded {name}"),
            (None, Err(_)) => "Downloaded".to_owned(),
        }
    }
}

/// Why Save and Save as cannot run for a session with no suggested path, as `why` says, and what enables them.
fn nowhere(why: &str) -> String {
    format!("Nowhere to save: {why}. A save needs the desktop app and a free name in its projects folder")
}
