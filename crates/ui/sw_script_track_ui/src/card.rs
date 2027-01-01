//! The card that says what the scripts of the timeline do: it holds the first play until the person decided, and it can be
//! looked at again. It lies over the lanes and stops no other work.

use crate::known::{Known, Report};
use crate::on_item::Waits;
use crate::play::Resume;
use egui::{Align2, Area, Id, Key, Order, Rect, RichText, ScrollArea, Ui, vec2};
use sw_api_types::EntryRef;
use sw_script_api::{CallListId, CommandCallOwned, EntriesReportOwned, EntryRuns, EntryScriptOwned};
use ve_theme::{ActionButton, Tone, UiExt as _};

/// The button that agrees.
pub const RUN_THEM: &str = "Run them";
/// The button that plays and starts none.
pub const PLAY_WITHOUT: &str = "Play without them";
/// The widest the card gets, in points.
const CARD_PX: f32 = 460.0;
/// The most of the lanes' height its list takes; past it the list scrolls.
const LIST_SHARE: f32 = 0.55;
/// Room under the card, in points.
const UNDER_PX: f32 = 12.0;

/// Why the card shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum For {
    /// A play that waits for the answer.
    Play(Resume),
    /// The person asked what the scripts do.
    Look,
    /// This one is to run now.
    Run(EntryRef),
}

/// The card while it shows.
#[derive(Debug)]
pub(crate) struct AskCard {
    pub(crate) why: For,
    /// The scripts changed since the person saw what they do.
    pub(crate) is_changed: bool,
    /// The answer is on its way.
    pub(crate) is_sent: bool,
}

/// What the person decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Run what the list says.
    Agree(CallListId),
    /// Play and start none.
    Without,
    Close,
}

impl AskCard {
    pub(crate) const fn new(why: For) -> Self {
        Self { why, is_changed: false, is_sent: false }
    }

    /// Draws the card over `lanes` with what is `known` of the scripts, and gives the answer once there is one.
    pub(crate) fn show(&self, ui: &Ui, lanes: Rect, known: &Known) -> Option<Answer> {
        let area = Area::new(Id::unique("sw-scripts-card").with(ui.scope_id()))
            .order(Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(lanes.center_bottom() - vec2(0.0, UNDER_PX))
            .constrain_to(lanes);
        let height = lanes.height() * LIST_SHARE;
        let shown = area.show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(CARD_PX.min(lanes.width()));
                self.contents(ui, height, known)
            })
        });
        shown.inner.inner
    }

    fn contents(&self, ui: &mut Ui, height: f32, known: &Known) -> Option<Answer> {
        if self.is_changed {
            ui.badge("changed", Tone::Warn, "What the scripts do is not what the card said before: read it again");
        }
        match known.report() {
            Report::Known(report) => {
                let played = report.scripts.iter().filter(|script| known.has(script.script, EntryRuns::InPlay)).count();
                ui.label(RichText::new(self.title(report, played)).strong());
                ScrollArea::vertical().max_height(height).show(ui, |ui| scripts(ui, report, known));
                self.buttons(ui, report)
            }
            Report::Failed(why) => {
                ui.label(format!("What the scripts do could not be read: {why}"));
                self.close(ui)
            }
            Report::Reading => {
                ui.label("Reading what the scripts do");
                self.close(ui)
            }
        }
    }

    /// What the card is about: the scripts of `report`, of which play starts `played`.
    fn title(&self, report: &EntriesReportOwned, played: usize) -> String {
        let count = report.scripts.len();
        match (self.why, count) {
            (_, 0) => "No script on this timeline starts".to_owned(),
            (For::Play(_), _) if played == 1 => "Playing will run a script".to_owned(),
            (For::Play(_), _) => format!("Playing will run {played} scripts"),
            (_, 1) => "One script on this timeline starts by itself".to_owned(),
            _ => format!("{count} scripts on this timeline start by themselves"),
        }
    }

    fn buttons(&self, ui: &mut Ui, report: &EntriesReportOwned) -> Option<Answer> {
        let is_asking = !report.is_agreed && !report.scripts.is_empty();
        if !is_asking {
            if report.is_agreed && !report.scripts.is_empty() {
                ui.weak("You agreed to this on this PC");
            }
            return self.close(ui);
        }
        let sent = self.is_sent.then_some("The answer is on its way");
        ui.horizontal(|ui| {
            let does = "Play and recordings start the scripts from now on, on this PC. When one does something else by then, it asks \
                        again";
            let run = ui.add(ActionButton::new(RUN_THEM, does).disabled_because(sent));
            // a person may still press Return for something else
            if run.clicked() && !ui.input(|input| input.key_pressed(Key::Enter)) {
                return Some(Answer::Agree(report.list));
            }
            if matches!(self.why, For::Play(_)) {
                let does = "Plays, and starts no script until they are switched on in their lane's menu";
                if ui.add(ActionButton::new(PLAY_WITHOUT, does).disabled_because(sent)).clicked() {
                    return Some(Answer::Without);
                }
            }
            self.close_button(ui)
        })
        .inner
    }

    fn close(&self, ui: &mut Ui) -> Option<Answer> {
        ui.horizontal(|ui| self.close_button(ui)).inner
    }

    fn close_button(&self, ui: &mut Ui) -> Option<Answer> {
        let does = match self.why {
            For::Play(_) => "Closes the card. Nothing plays and no script runs",
            For::Look | For::Run(_) => "Closes the card. Nothing changes",
        };
        ui.add(ActionButton::new("Close", does)).clicked().then_some(Answer::Close)
    }
}

/// What each script of `report` does, under its name, and which of them a recording or an item of one starts, as is `known`.
fn scripts(ui: &mut Ui, report: &EntriesReportOwned, known: &Known) {
    for script in report.scripts.iter() {
        ui.push_id(script.script.0, |ui| {
            one(ui, script, report);
            if known.has(script.script, EntryRuns::WhileRecording) {
                ui.weak("Each recording starts it");
            }
            for waits in known
                .entries()
                .iter()
                .filter(|entry| entry.is_on && entry.script == script.script)
                .filter_map(Waits::of)
            {
                ui.weak(format!("An item of a recording that matches \"{}\" starts it, {}", waits.filter, waits.how_often()));
            }
        });
    }
    ui.weak("A script may also move the view and the tiles");
    if report.more {
        ui.badge("not all", Tone::Warn, "The scripts do more than this list holds");
    }
}

pub(crate) fn one(ui: &mut Ui, script: &EntryScriptOwned, report: &EntriesReportOwned) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(script.name.as_str());
        if script.entries.get() > 1 {
            ui.weak(format!("at {} places", script.entries.get()))
                .on_hover_text("Play starts it at each of them");
        }
    });
    if let Some(error) = &script.error {
        let line = error.at.map(|at| format!("line {}: ", at.line)).unwrap_or_default();
        ui.label(format!("does not start, {line}{}", error.message.as_str()));
        return;
    }
    let of = |call: &&sw_script_api::EntryCallOwned| call.script == script.script;
    let calls: Vec<CommandCallOwned> = report
        .calls
        .iter()
        .filter(of)
        .map(|call| CommandCallOwned {
            at: call.at,
            path: call.path.clone(),
            effects: call.effects,
            changed_by: None,
            is_new: false,
        })
        .collect();
    sw_script_ui::commands_list(ui, &calls);
}
