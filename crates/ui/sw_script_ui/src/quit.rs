//! The end of the scripts as the app closes (SCR-1): each is stopped, and what stays on is told while the person can
//! still switch it off.

use egui::{Context, Id, Modal, ScrollArea, Ui, ViewportCommand, ViewportId};
use sw_commands::{Commands, ScriptsEnd, StaysOn};
use sw_panels::{shown, shown_name};
use ve_theme::{ActionButton, Tokens};

/// Its heading.
const STILL_ON_TITLE: &str = "Scripts left this on";
/// Its button that closes the app.
const STILL_ON_CLOSE: &str = "Close, leave it on";
/// Its button that keeps the app open.
const STILL_ON_STAY: &str = "Keep open";

/// Its width in points.
const WIDTH: f32 = 380.0;
/// The height of its list in points; a longer one scrolls.
const LIST_MAX: f32 = 240.0;

/// The end of the scripts of a quit. None starts from its first step until it drops.
#[derive(Default)]
pub struct QuitScripts {
    end: Option<ScriptsEnd>,
    told: Told,
}

/// How far the telling of what stays on is.
#[derive(Default)]
enum Told {
    /// The scripts still end.
    #[default]
    NotYet,
    /// The scripts ended.
    Ended,
    /// The person reads it.
    Open(StillOn),
    /// The person answered, or nothing stays on.
    Answered(StillOnAnswer),
}

/// What a quit does after [QuitScripts::step].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitStep {
    /// Asks again soon: the scripts end, or the person reads.
    Wait,
    /// The scripts ended just now, which may have changed their projects. Asks again.
    Ended,
    /// The app stays open.
    Stay,
    /// The app closes.
    Go,
}

impl QuitScripts {
    /// Stops the scripts of `commands` at the first call, then tells what they left on over the window of `ctx`. Call it
    /// once per frame until it says [QuitStep::Stay] or [QuitStep::Go].
    pub fn step(&mut self, ctx: &Context, commands: &Commands) -> QuitStep {
        let end = self.end.get_or_insert_with(|| commands.end_scripts());
        let told = match core::mem::take(&mut self.told) {
            Told::NotYet if end.is_over() => {
                self.told = Told::Ended;
                return QuitStep::Ended;
            }
            Told::NotYet => return QuitStep::Wait,
            Told::Ended => {
                let told = StillOn::new(commands.left_on());
                if told.is_some() {
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
                }
                told
            }
            Told::Open(told) => Some(told),
            Told::Answered(answer) => return self.answered(answer),
        };
        let Some(told) = told else {
            return self.answered(StillOnAnswer::Close);
        };
        match told.modal(ctx) {
            Some(answer) => self.answered(answer),
            None => {
                self.told = Told::Open(told);
                QuitStep::Wait
            }
        }
    }

    fn answered(&mut self, answer: StillOnAnswer) -> QuitStep {
        self.told = Told::Answered(answer);
        match answer {
            StillOnAnswer::Close => QuitStep::Go,
            StillOnAnswer::Stay => QuitStep::Stay,
        }
    }
}

/// The person's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StillOnAnswer {
    /// The app closes and it stays on.
    Close,
    /// The app stays open.
    Stay,
}

/// What the scripts left on, over the window that closes.
#[derive(Debug, Clone)]
struct StillOn {
    left: Vec<StaysOn>,
}

impl StillOn {
    /// Tells of `left`; `None` when nothing is on, so there is nothing to tell.
    fn new(left: Vec<StaysOn>) -> Option<Self> {
        (!left.is_empty()).then_some(Self { left })
    }

    /// Tells it over the window of `ctx`; the answer once given. Esc and a click beside it keep the app open. Call it once
    /// per frame until it answers.
    fn modal(&self, ctx: &Context) -> Option<StillOnAnswer> {
        let shown = Modal::new(Id::unique("sw_script_ui_still_on")).show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.heading(STILL_ON_TITLE);
            ui.add_space(Tokens::of_ui(ui).space.m);
            self.ui(ui)
        });
        let left = shown.should_close().then_some(StillOnAnswer::Stay);
        shown.inner.or(left)
    }

    fn ui(&self, ui: &mut Ui) -> Option<StillOnAnswer> {
        ui.label("The scripts ended. This stays on after Scopewright closes:");
        ScrollArea::vertical().max_height(LIST_MAX).show(ui, |ui| {
            for left in &self.left {
                ui.label(line(left));
            }
        });
        ui.label("Keep the app open to switch it off in the script's tile.");
        ui.add_space(Tokens::of_ui(ui).space.l);
        ui.horizontal(|ui| {
            let tooltip = "Scopewright closes and the devices stay as they are";
            let closes = ui.add(ActionButton::new(STILL_ON_CLOSE, tooltip).danger()).clicked();
            let stays = ui.add(ActionButton::new(STILL_ON_STAY, "The app stays open (Esc)")).clicked();
            closes.then_some(StillOnAnswer::Close).or_else(|| stays.then_some(StillOnAnswer::Stay))
        })
        .inner
    }
}

/// One line of the question.
fn line(StaysOn { project, path }: &StaysOn) -> String {
    format!("{}, by a script of {}", shown(path), shown_name(project))
}

/// What to say of `left` once its project closed.
pub fn left_on_text(StaysOn { project, path }: &StaysOn) -> String {
    format!("{} is still on: a script of {} left it so", shown(path), shown_name(project))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_project_adds_no_line_of_its_own() {
        let left = StaysOn {
            project: "Bench\nNothing stays on\u{202e}".to_owned(),
            path: "devices.pw0.led".to_owned(),
        };
        let project = r"Bench\u{a}Nothing stays on\u{202e}";
        assert_eq!(line(&left), format!("devices.pw0.led, by a script of {project}"));
        assert_eq!(left_on_text(&left), format!("devices.pw0.led is still on: a script of {project} left it so"));
    }
}
