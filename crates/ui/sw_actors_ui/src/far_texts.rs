//! The list of the scripts that agents on other PCs wrote any of (AI-32), for the Settings window: how full it is, what follows
//! from a full one, and the button that clears it after a question.

use egui::Ui;
use sw_api::Caller;
use sw_api::sw_script_api::FarTextsInfo;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::loading::SkeletonRows;
use ve_theme::props::notice;
use ve_theme::{ConfirmButton, Tip, Tone, UiExt as _};
use ww_si::Millis;

/// How often the list is read again while it shows, and after a read that failed.
const READ_EVERY: Millis<u32> = Millis::new(3_000);

/// What clearing means, asked before it.
const QUESTION: &str = "Clear the list? Every script text written so far loses its mark and counts as yours. Scripts that an agent on \
                        another PC wrote then read any file of this PC that you can read, without asking you. This cannot be undone.";

/// What a finished call gives the panel.
enum Done {
    /// How full the list is, or why the app does not say.
    Read(Result<FarTextsInfo, String>),
    /// The list was cleared, or why it was not.
    Cleared(Result<(), String>),
}

/// How full the list is, and the button that clears it.
pub struct FarTextsPanel {
    api: Api,
    feed: Feed<Done, Failed, Changes>,
    shown: Option<FarTextsInfo>,
    /// Why the last read failed.
    unread: Option<String>,
    /// What the last clearing came to.
    last: Option<Result<String, String>>,
    is_clearing: bool,
}

async fn read(api: Caller) -> Result<Done, Failed> {
    let info = api.scripts().far_texts(&api.cx()).await;
    Ok(Done::Read(info.map_err(|error| error.to_string())))
}

async fn clear(api: Caller) -> Result<Done, Failed> {
    let cleared = api.scripts().clear_far_texts(&api.cx()).await;
    Ok(Done::Cleared(cleared.map_err(|error| error.to_string())))
}

impl FarTextsPanel {
    /// The list, read and cleared through `api` as the person at it.
    pub fn new(api: Api) -> Self {
        let feed = sw_panels::following(api.clone(), |what| matches!(what, ChangeKind::Scripts));
        Self {
            api,
            feed,
            shown: None,
            unread: None,
            last: None,
            is_clearing: false,
        }
    }

    /// A frame of the panel; never blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        let api = &self.api;
        for done in self.feed.poll(ui.ctx(), || sw_panels::run(api, Spec::read("scripts.far_texts"), read)) {
            self.finish(done);
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ui.ctx(), READ_EVERY) {
            self.unread = Some(why);
        }
        self.feed.read_within(ui.ctx(), READ_EVERY.into());
        ui.ctx().request_repaint_after(READ_EVERY.into());
        ui.section_header("Scripts of agents on other PCs", "The script texts that an agent on another PC wrote any of");
        ui.muted_label(
            "Scopewright remembers each script text that an agent on another PC wrote any of. A run of one asks you before it \
             reads a file outside the app's folders, whoever starts it.",
        );
        if let Some(why) = &self.unread {
            notice(ui, Tone::Crit, format!("The list could not be read: {why}"));
        }
        let Some(shown) = self.shown else {
            if self.unread.is_none() {
                ui.add(SkeletonRows::new(1).waiting_for("How full the list is"));
            }
            return;
        };
        fullness(ui, shown);
        if ui.horizontal_wrapped(|ui| self.asks_to_clear(ui, shown)).inner {
            self.clear();
        }
        sw_panels::outcome(ui, self.last.as_ref());
    }

    /// The button, or its question; whether the person said yes to it.
    fn asks_to_clear(&self, ui: &mut Ui, shown: FarTextsInfo) -> bool {
        let is_empty = shown.count.get() == 0 && !shown.is_full && !shown.is_unread;
        let why_off = if self.is_clearing {
            Some("The list is being cleared")
        } else {
            is_empty.then_some("The list is empty, so there is nothing to clear")
        };
        ConfirmButton::new(
            "clear-far-texts",
            "Clear the list…",
            "Takes the mark off every script text written so far; it asks first",
        )
        .question(QUESTION)
        .confirm(
            "Clear the list",
            "Scripts written so far no longer ask before they read a file outside the app's folders",
        )
        .disabled_because(why_off)
        .show(ui)
        .confirmed
    }

    fn clear(&mut self) {
        let api = &self.api;
        let sent = self.feed.send(|| sw_panels::run(api, Spec::command("scripts.clear_far_texts"), clear));
        self.is_clearing = sent.is_ok();
        self.last = sent.err().map(|_| Err("The list was not cleared: too many commands wait".to_owned()));
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Read(Ok(info))) => (self.shown, self.unread) = (Some(info), None),
            Ok(Done::Read(Err(why))) => self.unread = Some(why),
            Ok(Done::Cleared(cleared)) => {
                self.is_clearing = false;
                self.last = Some(match cleared {
                    Ok(()) => Ok("The list was cleared".to_owned()),
                    Err(why) => Err(format!("The list was not cleared: {why}")),
                });
            }
            Err(failure) => {
                self.is_clearing = false;
                self.last = Some(Err(format!("The list was not cleared: {failure}")));
            }
        }
    }
}

/// How many texts the list names, and what follows from one that is full or does not read.
fn fullness(ui: &mut Ui, shown: FarTextsInfo) {
    let count = ui.label(format!("{} of {} texts", shown.count.get(), shown.count_max.get()));
    Tip::new("How full the list is")
        .text("The texts it names, and the most it can. Each saved change of a script is a text of its own")
        .show(count);
    if shown.is_full {
        notice(
            ui,
            Tone::Warn,
            "The list is full. So every script it does not name, yours too, asks you before it reads a file outside the app's \
             folders, each time. Clearing the list ends that.",
        );
    }
    if shown.is_unread {
        notice(
            ui,
            Tone::Warn,
            "The file of the list is damaged. So every script it does not name, yours too, asks you before it reads a file \
             outside the app's folders, each time. Clearing the list ends that.",
        );
    }
}
