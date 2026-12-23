//! The question before a button acts on several dongles, and what became of each after it.

use egui::style::ScrollAnimation;
use egui::{Color32, Frame, Key, RichText, Sense, Ui, vec2};
use sw_portwright::farm::{Act, Outcome, Target};
use ve_device::PanelButton;
use ve_theme::{Tip, Tokens, UiExt as _};

/// A question: the act and the dongles it is about. They stay the same while it is open.
pub(super) struct Question {
    pub act: Act,
    pub targets: Vec<Target>,
    /// What the act does, in a sentence.
    pub about: String,
    /// Whether Cancel has had the keyboard.
    pub is_shown: bool,
}

/// The word of the button that does `act`.
pub(super) fn verb(act: Act) -> &'static str {
    match act {
        Act::Cut => "Cut",
        Act::Cycle => "Cycle",
        Act::Update => "Update",
    }
}

/// How many dongles `all` are, in words.
pub(super) fn dongles<T>(all: &[T]) -> String {
    match all {
        [_] => "1 dongle".to_owned(),
        all => format!("{} dongles", all.len()),
    }
}

/// Draws `question`; answers whether to go on. `has_left` says of a dongle named in it that it is no longer there.
pub(super) fn question(ui: &mut Ui, question: &mut Question, has_left: impl Fn(&Target) -> bool) -> Option<bool> {
    let tokens = ui.tokens();
    let is_new = !std::mem::replace(&mut question.is_shown, true);
    let mut answer = None;
    let shown = Frame::group(ui.style()).stroke((1.0, tokens.colors.warn)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let title = format!("{} {}?", verb(question.act), dongles(&question.targets));
        ui.label(RichText::new(title).strong());
        ui.label(question.about.as_str());
        ui.horizontal_wrapped(|ui| {
            for target in &question.targets {
                let left = has_left(target).then_some(("left", tokens.colors.crit));
                name(ui, &tokens, target, left);
            }
        });
        ui.horizontal(|ui| {
            let cancel = ui.add(PanelButton::new("Cancel", "Nothing is sent. Enter and Escape do the same."));
            if is_new {
                cancel.request_focus();
            }
            let go = ui.add(PanelButton::new(verb(question.act), "Does it to the dongles named above and to no other."));
            if go.clicked() {
                answer = Some(true);
            } else if cancel.clicked() || ui.input(|input| input.key_pressed(Key::Escape)) {
                answer = Some(false);
            }
        });
    });
    if is_new {
        // a jump: a slow scroll would move the buttons under the pointer
        shown.response.scroll_to_me_animation(None, ScrollAnimation::none());
    }
    answer
}

/// Draws what became of each of `targets` that `act` was done to, with `step` in place of "asked" where an update says
/// more. Answers whether it is closed; it cannot be while it runs.
pub(super) fn report(ui: &mut Ui, act: Act, targets: &[(Target, Outcome)], step: impl Fn(&Target) -> Option<String>) -> bool {
    let tokens = ui.tokens();
    let is_over = targets.iter().all(|(_, outcome)| outcome.is_final());
    let done = targets.iter().filter(|(_, outcome)| *outcome == Outcome::Done).count();
    let mut is_closed = false;
    Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let title = format!("{}: {done} of {} done", verb(act), dongles(targets));
            ui.label(RichText::new(title).strong());
            let close = PanelButton::new("Close", "Closes this report. The dongles stay as they are.");
            let close = close.state(if is_over {
                ve_device::State::Ready
            } else {
                ve_device::State::not_now("It closes once every dongle has answered.")
            });
            is_closed = ui.add(close).clicked();
        });
        ui.horizontal_wrapped(|ui| {
            for (target, outcome) in targets.iter().filter(|(_, outcome)| !matches!(outcome, Outcome::Refused(_))) {
                let step = step(target).filter(|_| *outcome == Outcome::Asked);
                let (word, ink) = word(&tokens, outcome);
                name(ui, &tokens, target, Some((step.as_deref().unwrap_or(word), ink)));
            }
        });
        for (target, outcome) in targets {
            if let Outcome::Refused(why) = outcome {
                ui.horizontal_wrapped(|ui| {
                    name(ui, &tokens, target, Some(("failed", tokens.colors.crit)));
                    ui.label(why.as_str());
                });
            }
        }
    });
    is_closed
}

/// `outcome` in a word, and its ink.
fn word(tokens: &Tokens, outcome: &Outcome) -> (&'static str, Color32) {
    let c = &tokens.colors;
    match outcome {
        Outcome::Waiting => ("waits", c.text_muted),
        Outcome::Asked => ("asked", c.status.info.solid),
        Outcome::Done => ("done", c.good),
        Outcome::Refused(_) => ("failed", c.crit),
        Outcome::Left => ("left", c.crit),
        Outcome::NotStarted => ("not started", c.warn),
    }
}

/// A dongle by its colour, its role and its serial number, with a `word` on it.
fn name(ui: &mut Ui, tokens: &Tokens, target: &Target, word: Option<(&str, Color32)>) {
    let colour = sw_panels::role_colour(&target.role, tokens).unwrap_or(tokens.colors.text_muted);
    let text = |text: String| RichText::new(text).monospace().size(tokens.type_scale.caption.size);
    // one piece, so that a line never breaks inside of it
    let mut job = egui::text::LayoutJob::default();
    let style = ui.style();
    let align = egui::Align::Center;
    text(target.role.clone()).strong().append_to(&mut job, style, egui::FontSelection::Default, align);
    let serial = text(format!(" {}", target.serial)).color(tokens.colors.text_muted);
    serial.append_to(&mut job, style, egui::FontSelection::Default, align);
    if let Some((word, ink)) = word {
        text(format!(" {word}")).color(ink).append_to(&mut job, style, egui::FontSelection::Default, align);
    }
    let (rect, _) = ui.allocate_exact_size(vec2(3.0, 14.0), Sense::hover());
    ui.painter().rect_filled(rect, 1.0, colour);
    Tip::new(target.role.as_str())
        .text("The dongle by its colour, its role and its serial number.")
        .show(ui.add(egui::Label::new(job).extend()));
    ui.add_space(tokens.space.s);
}
