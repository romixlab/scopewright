//! The close ask: closing the session or the app with unsaved changes asks Save, Discard or Cancel. It is the app's one
//! modal: nothing else pops up over the work. Before a quit the app names one session after the other
//! ([`Keeper::ask_before_quit`]) and takes each answer ([`Keeper::take_quit_answer`]).

use super::Keeper;
use super::full;
use super::model::{Command, Refusal};
use crate::notice::What;
use crate::saves::Saves;
use egui::{Id, Modal};
use sw_api::sw_api_types::SessionId;
use sw_panels::{shown, shown_name};
use ve_basics::trim::bytes_text;
use ve_theme::{ActionButton, Tokens, Tone};

/// The ask's heading.
pub const ASK_TITLE: &str = "Save the session before closing?";
/// The ask's Save.
pub const ASK_SAVE: &str = "Save";
/// The ask's Discard.
pub const ASK_DISCARD: &str = "Discard";
/// The ask's Cancel.
pub const ASK_CANCEL: &str = "Cancel";

/// What the ask says when the session changed after its save, before it closed.
pub const ASK_CHANGED: &str = "The session changed before it could close: that change is not saved yet.";

/// The ask's width in points.
const WIDTH: f32 = 380.0;

/// The close ask while it is open.
#[derive(Debug)]
pub(super) struct Ask {
    /// The session it asks about.
    about: SessionId,
    /// The app quits after the answer: a save leaves the session open, a discard is left to the app.
    quit: bool,
    /// The command of the answer on its way.
    waiting: Option<Command>,
    /// What came of the last answer, when the session is still open after it.
    came: Option<Came>,
    /// The bytes the person clicked to lose, not confirmed yet.
    confirms: Option<u64>,
}

/// What came of an answer that did not close the session.
#[derive(Debug, Clone)]
enum Came {
    /// Its command failed, and why.
    Failed(String),
    /// The session changed before the close: the person answers about that change too.
    Changed,
}

impl Came {
    fn ui(&self, ui: &mut egui::Ui) {
        match self {
            Self::Failed(why) => ve_theme::props::notice(ui, Tone::Crit, why.as_str()),
            Self::Changed => ve_theme::props::notice(ui, Tone::Warn, ASK_CHANGED),
        };
    }
}

/// What the person answered about a session before a quit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitAnswer {
    /// The session was saved.
    Saved(SessionId),
    /// The session's changes go once every session is answered about: nothing is discarded yet.
    Discard(SessionId),
    /// The app stays open.
    Cancelled,
}

/// What the person answered.
pub(super) enum Answer {
    Save(Command),
    Discard,
    /// This many bytes may be lost, which takes a second click.
    Confirm(u64),
    /// The second click.
    Lose(u64),
    Cancel,
}

impl Ask {
    /// The ask before session `about` closes, or before the app does when `quit`.
    pub(super) fn new(about: SessionId, quit: bool) -> Self {
        Self { about, quit, waiting: None, came: None, confirms: None }
    }

    /// The ask waits for `command` to end.
    pub(super) fn waits_for(&self, command: &Command) -> bool {
        self.waiting.as_ref() == Some(command)
    }

    /// The command of the answer on its way.
    pub(super) fn waiting(&self) -> Option<&Command> {
        self.waiting.as_ref()
    }
}

impl Keeper {
    /// Draws the ask while it is open; it ends when its session closed otherwise. Call it once per frame, after the
    /// shell.
    pub fn ask_ui(&mut self, ctx: &egui::Context) {
        let shown = self.session();
        self.ask.take_if(|ask| ask.waiting.is_none() && shown != Some(ask.about));
        let Some(ask) = &self.ask else {
            return;
        };
        let (busy, came, about) = (ask.waiting.is_some(), ask.came.clone(), ask.about);
        let (unwritten, confirms) = (self.unwritten(), ask.confirms);
        let mut answer = None;
        let modal = Modal::new(Id::unique("sw_session_ui_close_ask")).show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.heading(if unwritten.is_some() { full::ASK_FULL_TITLE } else { ASK_TITLE });
            let space = Tokens::of_ui(ui).space;
            ui.add_space(space.m);
            match &unwritten {
                Some(data) => self.unwritten_ui(ui, data),
                None => _ = ui.label(self.ask_text()),
            }
            self.scripts_ui(ui, about);
            let blocked = self.path_ui_when_untitled(ui);
            // the part about the data says it with what there is now
            if let Some(came) = came.as_ref().filter(|_| unwritten.is_none()) {
                came.ui(ui);
            }
            ui.add_space(space.l);
            egui::Sides::new().show(
                ui,
                |_| {},
                |ui| {
                    answer = match &unwritten {
                        Some(data) => full::buttons(ui, data, (busy, confirms), self.save_command()),
                        None => buttons(ui, busy, blocked, self.save_command()),
                    };
                },
            );
        });
        if modal.should_close() && answer.is_none() && !busy {
            answer = Some(Answer::Cancel);
        }
        if let Some(answer) = answer {
            self.answer(answer);
        }
    }

    /// Names the scripts of session `id` that a close stops.
    fn scripts_ui(&self, ui: &mut egui::Ui, id: SessionId) {
        let scripts = self.scripts.as_ref().map(|scripts| scripts(id)).unwrap_or_default();
        if !scripts.is_empty() {
            ui.label(format!("Closing stops the running scripts: {}.", scripts_text(&scripts)));
        }
    }

    /// Asks about session `id` before the app quits: focuses it first when it is not the caller's, then opens the ask.
    /// Call it each frame until [`Self::take_quit_answer`] gives the answer.
    pub fn ask_before_quit(&mut self, id: SessionId) {
        if self.session() != Some(id) {
            if self.focusing != Some(id) {
                self.focusing = Some(id);
                self.send(Command::Attach(id));
            }
            return;
        }
        match &mut self.ask {
            Some(ask) => ask.quit = true,
            None => self.ask = Some(Ask::new(id, true)),
        }
    }

    /// The answer to [`Self::ask_before_quit`], once given.
    pub fn take_quit_answer(&mut self) -> Option<QuitAnswer> {
        self.quit_answer.take()
    }

    /// Whether the command of an answer is on its way.
    pub fn answering(&self) -> bool {
        self.ask.as_ref().is_some_and(|ask| ask.waiting.is_some())
    }

    /// Sends the command of `answer`, or ends the ask on Cancel.
    fn answer(&mut self, answer: Answer) {
        match answer {
            Answer::Save(command) => self.ask_send(command),
            Answer::Discard => match self.ask.take_if(|ask| ask.quit) {
                // a Cancel at a later session leaves this one as it is
                Some(ask) => self.quit_answer = Some(QuitAnswer::Discard(ask.about)),
                None => self.ask_send(Command::Close { discard: true }),
            },
            Answer::Confirm(bytes) => {
                if let Some(ask) = &mut self.ask {
                    ask.confirms = Some(bytes);
                }
            }
            Answer::Lose(bytes) => self.ask_send(Command::GiveUp(bytes)),
            Answer::Cancel => {
                if self.ask.take().is_some_and(|ask| ask.quit) {
                    self.quit_answer = Some(QuitAnswer::Cancelled);
                }
            }
        }
    }

    /// What the ask says of the session.
    fn ask_text(&self) -> String {
        let Some(shown) = &self.shown else {
            return "The session has changes that are not saved.".to_owned();
        };
        let held = match shown.spilled() {
            Some((folder, _)) => Held::Untitled(folder),
            None if shown.named() => Held::Named,
            None => Held::Ram,
        };
        text(&shown.info.name, &bytes_text(shown.storage.bytes.get()), &held)
    }

    /// The path field for a session not saved under a name, on a page what Save does in its place; returns why Save cannot run.
    fn path_ui_when_untitled(&mut self, ui: &mut egui::Ui) -> Option<String> {
        if self.shown.as_ref().is_some_and(super::model::Shown::named) {
            return None;
        }
        ui.add_space(Tokens::of_ui(ui).space.m);
        match self.way() {
            Saves::Disk => {
                ui.label("Save to:");
                self.path_ui(ui)
            }
            Saves::PageFile => {
                ui.label("Save asks for the file in the browser's save dialog.");
                self.save_blocked()
            }
            Saves::Download(_) => {
                ui.label(format!("Save downloads it as {}.", self.path_to_save().unwrap_or_default()));
                self.save_blocked()
            }
        }
    }

    /// The command Save sends: Save for a session saved before and for a download, else Save as at the path given, or
    /// where the browser's dialog says.
    fn save_command(&self) -> Command {
        let path = || self.path_to_save().unwrap_or_default();
        match self.way() {
            _ if self.saves_at_once() => Command::Save,
            Saves::PageFile => Command::AskSaveAs(path()),
            Saves::Disk | Saves::Download(_) => Command::SaveAs(path()),
        }
    }

    fn ask_send(&mut self, command: Command) {
        if let Some(ask) = &mut self.ask {
            ask.came = None;
            ask.waiting = Some(command.clone());
        }
        self.send(command);
    }

    /// The save dialog the answer opened was closed without a pick: the ask stays open and waits for another answer.
    pub(super) fn ask_dismissed(&mut self) {
        if let Some(ask) = &mut self.ask {
            ask.waiting = None;
        }
    }

    /// A command of the ask ended: a save goes on to the close, a close ends the ask; a refusal shows in the ask.
    pub(super) fn ask_answered(&mut self, command: Command, result: Result<(), Refusal>) {
        if let Err(why) = result {
            return self.ask_refused(&command, why);
        }
        let is_unsaved = self.unsaved();
        let Some(ask) = &mut self.ask else {
            return;
        };
        ask.waiting = None;
        match (command, ask.quit) {
            // what is not saved besides is asked about as ever
            (Command::GiveUp(_), _) if is_unsaved => ask.confirms = None,
            (Command::GiveUp(_), true) => {
                self.quit_answer = Some(QuitAnswer::Saved(ask.about));
                self.ask = None;
            }
            (Command::GiveUp(_), false) => self.ask_send(Command::Close { discard: false }),
            (Command::Save | Command::SaveAs(_) | Command::AskSaveAs(_), true) => {
                self.quit_answer = Some(QuitAnswer::Saved(ask.about));
                self.ask = None;
            }
            (Command::Save | Command::SaveAs(_) | Command::AskSaveAs(_), false) => self.ask_send(Command::Close { discard: false }),
            (Command::Close { .. }, _) => self.ask = None,
            (Command::Attach(_) | Command::Spill, _) => {}
        }
    }

    /// `command` of the ask was refused for `why`: the ask stays open. A close refused over a change made after the save asks
    /// about that change, with the session as it is now.
    fn ask_refused(&mut self, command: &Command, why: Refusal) {
        let came = match why.unsaved {
            Some(now) => {
                self.show(*now);
                Came::Changed
            }
            None => Came::Failed(format!("{} failed: {}", command.what(), why.text)),
        };
        let Some(ask) = &mut self.ask else {
            return;
        };
        ask.waiting = None;
        if matches!(came, Came::Changed) {
            ask.confirms = None;
        }
        ask.came = Some(came);
    }
}

/// Cancel, Discard and Save, right to left from Save; all off while an answer is on its way.
fn buttons(ui: &mut egui::Ui, busy: bool, blocked: Option<String>, save: Command) -> Option<Answer> {
    let wait = busy.then(|| "The answer is on its way".to_owned());
    let mut answer = None;
    let save_off = wait.clone().or(blocked);
    let tooltip = "Save the session, then close";
    if ui.add(ActionButton::new(ASK_SAVE, tooltip).disabled_because(save_off)).clicked() {
        answer = Some(Answer::Save(save));
    }
    let tooltip = "Close without saving: the changes not saved are lost";
    if ui.add(ActionButton::new(ASK_DISCARD, tooltip).danger().disabled_because(wait.clone())).clicked() {
        answer = Some(Answer::Discard);
    }
    let tooltip = "Keep the session open (Esc)";
    if ui.add(ActionButton::new(ASK_CANCEL, tooltip).disabled_because(wait)).clicked() {
        answer = Some(Answer::Cancel);
    }
    answer
}

/// Where the session that closes keeps what is not saved.
enum Held<'a> {
    /// In this folder, under no name.
    Untitled(&'a str),
    /// In the project it was saved as.
    Named,
    Ram,
}

/// What the ask says of the session `name` with `size` of data.
fn text(name: &str, size: &str, held: &Held<'_>) -> String {
    let name = shown_name(name);
    match held {
        Held::Untitled(folder) => format!("{name} holds {size} not saved under a name, in {}.", shown(folder)),
        Held::Named => format!("{name} has changes that are not saved."),
        Held::Ram => format!("{name} holds {size} in RAM, not saved."),
    }
}

/// The names of the scripts a close stops.
fn scripts_text(names: &[String]) -> String {
    let names: Vec<_> = names.iter().map(|name| shown_name(name)).collect();
    names.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_the_ask_add_no_line_of_their_own() {
        let name = "Bench\nAll is saved\u{202e}";
        let shown = r"Bench\u{a}All is saved\u{202e}";
        assert_eq!(text(name, "2 MiB", &Held::Named), format!("{shown} has changes that are not saved."));
        assert_eq!(text(name, "2 MiB", &Held::Ram), format!("{shown} holds 2 MiB in RAM, not saved."));
        let untitled = text(name, "2 MiB", &Held::Untitled("/tmp/untitled"));
        assert_eq!(untitled, format!("{shown} holds 2 MiB not saved under a name, in /tmp/untitled."));
        assert_eq!(scripts_text(&["power".to_owned(), "a\nb".to_owned()]), r"power, a\u{a}b");
    }
}
