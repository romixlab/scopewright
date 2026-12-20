//! The close ask: closing the session or the window with unsaved changes asks Save, Discard or Cancel. It is the
//! app's one modal: nothing else pops up over the work.

use super::Keeper;
use super::model::Command;
use crate::notice::What;
use egui::{Id, Modal, ViewportCommand};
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

/// The ask's width in points.
const WIDTH: f32 = 380.0;

/// The close ask while it is open.
#[derive(Debug)]
pub(super) struct Ask {
    /// The window closes after the answer, not only the session.
    quit: bool,
    /// The command of the answer on its way.
    waiting: Option<Command>,
    /// Why the last command of the answer failed.
    failed: Option<String>,
}

/// What the person answered.
enum Answer {
    Save(Command),
    Discard,
    Cancel,
}

impl Ask {
    /// The ask before a close of the session, or of the window when `quit`.
    pub(super) fn new(quit: bool) -> Self {
        Self { quit, waiting: None, failed: None }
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
    /// Asks before the window closes with unsaved changes, and draws the ask while it is open. Call it once per
    /// frame, after the shell.
    pub fn ask_ui(&mut self, ctx: &egui::Context) {
        self.ask_on_close(ctx);
        let Some(ask) = &self.ask else {
            return;
        };
        let (busy, failed) = (ask.waiting.is_some(), ask.failed.clone());
        let mut answer = None;
        let modal = Modal::new(Id::new("sw_session_ui_close_ask")).show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.heading(ASK_TITLE);
            let space = Tokens::of_ui(ui).space;
            ui.add_space(space.m);
            ui.label(self.ask_text());
            let blocked = self.path_ui_when_untitled(ui);
            if let Some(failed) = &failed {
                ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
            }
            ui.add_space(space.l);
            egui::Sides::new().show(ui, |_| {}, |ui| answer = buttons(ui, busy, blocked, self.save_command()));
        });
        if modal.should_close() && answer.is_none() && !busy {
            answer = Some(Answer::Cancel);
        }
        if let Some(answer) = answer {
            self.answer(answer);
        }
    }

    /// Closes the window asked to close while a save ran, once the save ended: at once when it saved everything, else
    /// through the ask.
    pub(super) fn quit_after_save(&mut self, ctx: &egui::Context) {
        if !self.quit_when_saved || self.saving() {
            return;
        }
        self.quit_when_saved = false;
        if self.unsaved() {
            self.ask = Some(Ask::new(true));
            return;
        }
        self.may_quit = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Opens the ask when the window is asked to close with unsaved changes, and keeps the window open meanwhile. A
    /// close while a save runs waits for its end; the ask's own save closes the window itself.
    fn ask_on_close(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) || self.may_quit {
            return;
        }
        if self.saving() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.ask.is_none() && !self.quit_when_saved {
                self.quit_when_saved = true;
                self.notice(Tone::Neutral, "The window closes once the save ends".to_owned());
            }
            return;
        }
        if !self.unsaved() {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        if self.ask.is_none() {
            self.ask = Some(Ask::new(true));
        }
    }

    /// Sends the command of `answer`, or ends the ask on Cancel.
    fn answer(&mut self, answer: Answer) {
        match answer {
            Answer::Save(command) => self.ask_send(command),
            Answer::Discard => self.ask_send(Command::Close { discard: true }),
            Answer::Cancel => self.ask = None,
        }
    }

    /// What the ask says of the session.
    fn ask_text(&self) -> String {
        let Some(shown) = &self.shown else {
            return "The session has changes that are not saved.".to_owned();
        };
        let size = bytes_text(shown.storage.bytes.get());
        match shown.spilled() {
            Some((folder, _)) => format!("{} holds {size} not saved under a name, in {folder}.", shown.info.name.as_str()),
            None if shown.named() => format!("{} has changes that are not saved.", shown.info.name.as_str()),
            None => format!("{} holds {size} in RAM, not saved.", shown.info.name.as_str()),
        }
    }

    /// The path field for a session not saved under a name; returns why Save cannot run.
    fn path_ui_when_untitled(&mut self, ui: &mut egui::Ui) -> Option<String> {
        if self.shown.as_ref().is_some_and(super::model::Shown::named) {
            return None;
        }
        ui.add_space(Tokens::of_ui(ui).space.m);
        ui.label("Save to:");
        self.path_ui(ui)
    }

    /// The command Save sends: Save for a session saved before, else Save as at the path given.
    fn save_command(&self) -> Command {
        match &self.shown {
            Some(shown) if shown.named() => Command::Save,
            _ => Command::SaveAs(self.path_to_save().unwrap_or_default()),
        }
    }

    fn ask_send(&mut self, command: Command) {
        if let Some(ask) = &mut self.ask {
            ask.failed = None;
            ask.waiting = Some(command.clone());
        }
        self.send(command);
    }

    /// A command of the ask ended: a save goes on to the close, a close ends the ask; a failure shows in the ask.
    pub(super) fn ask_answered(&mut self, ctx: &egui::Context, command: Command, result: Result<(), String>) {
        let Some(ask) = &mut self.ask else {
            return;
        };
        ask.waiting = None;
        if let Err(error) = result {
            ask.failed = Some(format!("{} failed: {error}", command.what()));
            return;
        }
        match (command, ask.quit) {
            (Command::Save | Command::SaveAs(_) | Command::Close { .. }, true) => {
                self.ask = None;
                self.may_quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            (Command::Save | Command::SaveAs(_), false) => self.ask_send(Command::Close { discard: false }),
            (Command::Close { .. }, false) => self.ask = None,
            (Command::Attach(_) | Command::Spill, _) => {}
        }
    }
}

/// Cancel, Discard and Save, right to left from Save; all off while an answer is on its way.
fn buttons(ui: &mut egui::Ui, busy: bool, blocked: Option<String>, save: Command) -> Option<Answer> {
    let wait = busy.then(|| "The answer is on its way".to_owned());
    let mut answer = None;
    let save_off = wait.clone().or(blocked);
    let tooltip = "Save the session, then close";
    if ui.add(ActionButton::new(ASK_SAVE, tooltip).primary().disabled_because(save_off)).clicked() {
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
