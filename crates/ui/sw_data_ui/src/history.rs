//! The undo history of the project in front (DATA-12): every step with who made it and when, the newest first. A click on one
//! of the person's own goes back or forward to it; a step that undo leaves says why.

use crate::inspect::when;
use crate::undo_words::{UndoEdit, went_words};
use egui::{RichText, ScrollArea, Ui};
use sw_api::sw_api_types::{EntryRef, SessionId};
use sw_api::sw_session_api::{History as _, STEPS_PAGE_MAX, Session as _, SessionError, StepInfoOwned, StepStays, StepStop, WentTo};
use sw_panels::{Api, Failed, outcome, shown_name};
use sw_settings::EditKind;
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::{ActionButton, Tip, UiExt as _};
use wire_weaver::call::CallError;
use ww_si::Count;
use ww_si::units::Entry;

/// Most pages read into the list, which is as many steps as the app looks through.
const PAGES_MAX: usize = 65_536 / STEPS_PAGE_MAX + 1;

const ABOUT: &str = "Click a step of yours to go back or forward to it. Changes of others stay.";
const FIRST: &str = "Before your first change";

/// What the list is read for: another one is read again.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryOf {
    /// The session in front.
    pub session: SessionId,
    /// The count of its project's edits.
    pub edits: u64,
    /// The kinds of changes that the person's undo steps over.
    pub step_over: Vec<EditKind>,
}

/// The steps as read.
struct Listed {
    of: HistoryOf,
    steps: Vec<StepInfoOwned>,
    /// How many older ones are not read.
    older: Count<Entry, u64>,
}

/// What a command of the list came to.
enum Done {
    Went(WentTo),
    /// This later change stands in the way; nothing changed.
    Blocked(EntryRef),
    Reverted,
}

/// What a click asks for.
enum Asked {
    Go(Option<EntryRef>),
    Revert(EntryRef),
    Older,
}

/// The list of the steps.
pub struct HistoryPanel {
    api: Api,
    listed: Option<Listed>,
    reading: Option<(HistoryOf, Promise<Listed, Failed>)>,
    /// The pages to read, one more with each press on the older ones.
    pages: usize,
    sent: Option<Promise<Done, Failed>>,
    last: Option<Result<String, String>>,
    /// What the last read failed for: it is not read again until something changes.
    failed: Option<HistoryOf>,
}

impl HistoryPanel {
    /// The list, which calls through `api`.
    pub const fn new(api: Api) -> Self {
        Self {
            api,
            listed: None,
            reading: None,
            pages: 1,
            sent: None,
            last: None,
            failed: None,
        }
    }

    /// Takes the answers and draws the list for `of`.
    pub fn ui(&mut self, ui: &mut Ui, of: &HistoryOf) {
        self.poll_read(of);
        self.poll_sent();
        ui.muted_label(ABOUT);
        outcome(ui, self.last.as_ref());
        ui.separator();
        let Some(listed) = self.listed.as_ref().filter(|listed| listed.of.session == of.session) else {
            if self.failed.is_none() {
                ui.muted_label("The history is being read");
            }
            return;
        };
        let busy = self.sent.as_ref().map(|_| "The last step is still on its way");
        let asked = ScrollArea::both().auto_shrink(false).show(ui, |ui| list_ui(ui, listed, busy)).inner;
        if let Some(asked) = asked {
            self.ask(asked);
            ui.ctx().request_repaint();
        }
    }

    /// Takes the list read, and reads it again once it is for something else.
    fn poll_read(&mut self, of: &HistoryOf) {
        if let Some((for_what, promise)) = &mut self.reading {
            if promise.is_waiting() {
                return;
            }
            match promise.take() {
                Some(Ok(listed)) => {
                    if self.failed.take().is_some() {
                        self.last = None;
                    }
                    self.listed = Some(listed);
                }
                Some(Err(error)) => {
                    self.failed = Some(for_what.clone());
                    self.last = Some(Err(format!("The history was not read: {error}")));
                }
                None => {}
            }
            self.reading = None;
        }
        let is_read = self.listed.as_ref().is_some_and(|listed| listed.of == *of);
        if is_read || self.failed.as_ref() == Some(of) {
            return;
        }
        if self.listed.as_ref().is_none_or(|listed| listed.of.session != of.session) {
            self.pages = 1;
            self.last = None;
        }
        self.reading = Some((of.clone(), self.read(of)));
    }

    fn read(&self, of: &HistoryOf) -> Promise<Listed, Failed> {
        let (of, pages) = (of.clone(), self.pages);
        sw_panels::run(&self.api, Spec::read("session.history.steps"), move |caller| {
            let of = of.clone();
            async move {
                let (cx, session) = (caller.cx(), caller.session());
                let (mut steps, mut before, mut older) = (Vec::new(), None, Count::new(0));
                for _ in 0..pages {
                    let page = session.history().steps(&cx, before).await.map_err(Failed::from)?;
                    steps.extend(page.steps.into_inner());
                    (before, older) = (page.next, page.left_out);
                    if before.is_none() {
                        break;
                    }
                }
                Ok(Listed { of, steps, older })
            }
        })
    }

    /// Takes the answer of the step sent, in words.
    fn poll_sent(&mut self) {
        let Some(promise) = &mut self.sent else { return };
        if promise.is_waiting() {
            return;
        }
        let answer = promise.take();
        self.sent = None;
        self.last = match answer {
            Some(Ok(Done::Went(went))) => {
                let blocks = match went.stopped {
                    Some(StepStop::ChangedSince { entry }) => self.step(entry),
                    Some(StepStop::DataGone | StepStop::Unknown(_)) | None => None,
                };
                let words = went_words(went, blocks.map(edit_of));
                Some(if went.stopped.is_none() { Ok(words) } else { Err(words) })
            }
            Some(Ok(Done::Blocked(entry))) => {
                let stopped = WentTo {
                    steps: Count::new(0),
                    stopped: Some(StepStop::ChangedSince { entry }),
                };
                Some(Err(went_words(stopped, self.step(entry).map(edit_of))))
            }
            Some(Ok(Done::Reverted)) => Some(Ok("The step is taken back".to_owned())),
            Some(Err(error)) => Some(Err(format!("It did not work: {error}"))),
            None => None,
        };
    }

    fn step(&self, entry: EntryRef) -> Option<&StepInfoOwned> {
        self.listed.as_ref()?.steps.iter().find(|step| step.entry == entry)
    }

    fn ask(&mut self, asked: Asked) {
        let to = match asked {
            Asked::Older => {
                self.pages = self.pages.saturating_add(1).min(PAGES_MAX);
                if let Some(listed) = &self.listed {
                    self.reading = Some((listed.of.clone(), self.read(&listed.of)));
                }
                return;
            }
            Asked::Go(to) => Ok(to),
            Asked::Revert(entry) => Err(entry),
        };
        let command = if to.is_ok() {
            "session.history.go_to"
        } else {
            "session.history.revert"
        };
        self.sent = Some(sw_panels::run(&self.api, Spec::command(command), move |caller| async move {
            let (cx, session) = (caller.cx(), caller.session());
            let done = match to {
                Ok(step) => session.history().go_to(&cx, step).await.map(Done::Went),
                Err(entry) => session.history().revert(&cx, entry).await.map(|()| Done::Reverted),
            };
            match done {
                Err(CallError::Api(SessionError::ChangedSince { entry })) => Ok(Done::Blocked(entry)),
                done => done.map_err(Failed::from),
            }
        }));
    }
}

/// Draws the steps of `listed`, all off while `busy`; what a click asks for.
fn list_ui(ui: &mut Ui, listed: &Listed, busy: Option<&str>) -> Option<Asked> {
    let mut asked = None;
    for step in &listed.steps {
        let row = ui.push_id(step.entry, |ui| ui.horizontal(|ui| step_ui(ui, step, busy)).inner).inner;
        asked = asked.or(row);
    }
    if listed.older.get() > 0 {
        let label = format!("Show older steps ({})", listed.older.get());
        let help = format!("Reads the next {STEPS_PAGE_MAX} older steps into the list");
        return asked.or(ui.add(ActionButton::new(label, help)).clicked().then_some(Asked::Older));
    }
    // where everything of the person is undone, the project stands before the first of them
    let is_here = !listed.steps.iter().any(|step| step.is_here);
    let first = ui.add_enabled(busy.is_none(), egui::Button::selectable(is_here, FIRST));
    let first = Tip::new(FIRST)
        .text("Takes back every change of yours that undo reaches. A click on a step brings them back")
        .off_because(busy)
        .show(first);
    asked.or(first.clicked().then_some(Asked::Go(None)))
}

/// Draws one step: what it did, its revert, who made it and when.
fn step_ui(ui: &mut Ui, step: &StepInfoOwned, busy: Option<&str>) -> Option<Asked> {
    let name = shown_name(step.did.as_str());
    let why_not = busy.map(str::to_owned).or_else(|| (!step.can_go).then(|| stays_words(step)));
    let text = RichText::new(&name);
    let text = if step.is_in_force { text } else { text.weak().strikethrough() };
    let go = ui.add_enabled(why_not.is_none(), egui::Button::selectable(step.is_here, text));
    let does = match (step.is_here, step.is_in_force) {
        (true, _) => "The project is at this step: it is your last change in force",
        (false, true) => "Goes back to here: your later changes are undone",
        (false, false) => "Goes forward to here: your changes up to this one are done again",
    };
    let go = Tip::new(name.as_str())
        .value(when(step.at))
        .text(does)
        .off_because(why_not)
        // it can be gone to, and it stays when the way leads further back
        .foot(step.stays.filter(|_| step.can_go).map(|_| stays_words(step)))
        .show(go);
    let revert = ActionButton::icon(
        "Revert",
        format!("Revert: {name}"),
        "Takes back this change alone, whoever made it; later changes stay. Undo brings it back",
    );
    let revert = ui.add(revert.disabled_because(busy.map(str::to_owned).or_else(|| no_revert(step))));
    let by = step.by_name.as_ref().map_or_else(|| "somebody".to_owned(), |by| shown_name(by.as_str()));
    let state = if step.is_in_force { "" } else { ", undone" };
    ui.muted_label(format!("{by}, {}{state}", when(step.at)))
        .on_hover_text("Who made the change and when, and whether it is undone");
    if revert.clicked() {
        return Some(Asked::Revert(step.entry));
    }
    go.clicked().then_some(Asked::Go(Some(step.entry)))
}

/// Why `step` cannot be reverted, if it cannot.
fn no_revert(step: &StepInfoOwned) -> Option<String> {
    if step.stays == Some(StepStays::Final) {
        return Some(stays_words(step));
    }
    (!step.is_in_force).then(|| "It is taken back already".to_owned())
}

/// Why undo and redo leave `step` as it is.
fn stays_words(step: &StepInfoOwned) -> String {
    let why = match step.stays {
        Some(StepStays::NotYours) => "Another made this change, and your undo leaves it. Revert takes it back",
        Some(StepStays::SteppedOver) => "Undo steps over changes of this kind, as Settings, Editing says",
        Some(StepStays::DataGone) => "What this needs was deleted for good, so no undo or redo turns it",
        Some(StepStays::NoRedo) => "It was taken back, and you changed something since, so no redo reaches it",
        Some(StepStays::Final) => "It deleted data for good, and nothing brings that back",
        Some(StepStays::Unknown(_)) => "A newer version of Scopewright says why this stays as it is",
        None => "",
    };
    why.to_owned()
}

/// `step` as the words take it.
fn edit_of(step: &StepInfoOwned) -> UndoEdit<'_> {
    UndoEdit {
        did: step.did.as_str(),
        at: Some(step.at),
        by: step.by_name.as_ref().map(|name| name.as_str()),
    }
}
